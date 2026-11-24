use std::fs;
use wz_core::node::Value;
use wz_core::Structure;
use wz_patcher::{ParsedPatch, PatchAnalyzer, PatchEngine, RePacker, ReversePatcherBuilder};

#[test]
fn test_wz_patcher_full_lifecycle() {
    let test_dir =
        std::env::temp_dir().join(format!("wz_patcher_lifecycle_{}", std::process::id()));
    let _ = fs::remove_dir_all(&test_dir);
    fs::create_dir_all(&test_dir).unwrap();

    let old_dir = test_dir.join("v100");
    let new_dir = test_dir.join("v101");
    let target_dir = test_dir.join("client");

    fs::create_dir_all(&old_dir).unwrap();
    fs::create_dir_all(&new_dir).unwrap();
    fs::create_dir_all(&target_dir).unwrap();

    // 1. Populate v100 files
    let base_v100 =
        b"MapleStory Base WZ archive file v100. Unchanged header portion. Old Data Section.";
    let skill_v100 = b"Skill 0001000 - Old warrior slash damage = 100%.";
    let deleted_v100 = b"Obsolete sound file to be removed in v101.";

    fs::write(old_dir.join("Base.wz"), base_v100).unwrap();
    fs::write(old_dir.join("Skill.wz"), skill_v100).unwrap();
    fs::write(old_dir.join("OldSound.wz"), deleted_v100).unwrap();

    // Also populate client dir with v100 files (our update target)
    fs::write(target_dir.join("Base.wz"), base_v100).unwrap();
    fs::write(target_dir.join("Skill.wz"), skill_v100).unwrap();
    fs::write(target_dir.join("OldSound.wz"), deleted_v100).unwrap();

    // 2. Populate v101 files
    let base_v101 = b"MapleStory Base WZ archive file v100. Unchanged header portion. New Enhanced Data Section v101!";
    let skill_v101 = b"Skill 0001000 - New warrior slash damage = 250% with explosion!";
    let new_item_v101 = b"New Item: Arcane Shade Two-Handed Sword with 25 Starforce.";

    fs::write(new_dir.join("Base.wz"), base_v101).unwrap();
    fs::write(new_dir.join("Skill.wz"), skill_v101).unwrap();
    fs::write(new_dir.join("NewItem.wz"), new_item_v101).unwrap();

    // 3. Generate forward patch: v100 -> v101
    let forward_patch = ReversePatcherBuilder::build_patch(
        &old_dir,
        &new_dir,
        100,
        101,
        "Official KMST 100 to 101 Update",
    )
    .unwrap();

    // Analyze forward patch
    let analyzer = PatchAnalyzer::new(&forward_patch);
    let summary = analyzer.analyze();
    assert_eq!(summary.version_from, 100);
    assert_eq!(summary.version_to, 101);
    assert_eq!(summary.modified_count, 2); // Base.wz and Skill.wz
    assert_eq!(summary.added_count, 1); // NewItem.wz
    assert_eq!(summary.deleted_count, 1); // OldSound.wz

    let md_report = analyzer.to_markdown();
    assert!(md_report.contains("Official KMST 100 to 101 Update"));
    assert!(md_report.contains("Base.wz"));
    assert!(md_report.contains("NewItem.wz"));

    // Serialize forward patch to disk and read back
    let patch_path = test_dir.join("100to101.patch");
    let mut patch_file = fs::File::create(&patch_path).unwrap();
    forward_patch.write_to(&mut patch_file).unwrap();
    drop(patch_file);

    let mut read_patch_file = fs::File::open(&patch_path).unwrap();
    let reloaded_patch = ParsedPatch::read_from(&mut read_patch_file).unwrap();

    // 4. Apply forward patch to target_dir (client)
    let engine = PatchEngine::new(&reloaded_patch);
    let mut progress_count = 0;
    let report = engine
        .apply(&target_dir, |p| {
            progress_count += 1;
            assert!(p.percentage >= 0.0 && p.percentage <= 100.0);
        })
        .unwrap();

    assert_eq!(report.files_modified, 2);
    assert_eq!(report.files_added, 1);
    assert_eq!(report.files_deleted, 1);
    assert!(progress_count > 0);

    // Verify client files match v101 exactly
    assert_eq!(fs::read(target_dir.join("Base.wz")).unwrap(), base_v101);
    assert_eq!(fs::read(target_dir.join("Skill.wz")).unwrap(), skill_v101);
    assert_eq!(
        fs::read(target_dir.join("NewItem.wz")).unwrap(),
        new_item_v101
    );
    assert!(!target_dir.join("OldSound.wz").exists());

    // 5. Generate reverse patch (rollback): v101 -> v100
    let reverse_patch = ReversePatcherBuilder::build_reverse_patch(
        &old_dir,
        &new_dir,
        101,
        100,
        "Rollback from 101 to 100",
    )
    .unwrap();

    let reverse_engine = PatchEngine::new(&reverse_patch);
    let reverse_report = reverse_engine.apply(&target_dir, |_| {}).unwrap();
    assert_eq!(reverse_report.files_modified, 2);
    assert_eq!(reverse_report.files_added, 1); // OldSound.wz added back
    assert_eq!(reverse_report.files_deleted, 1); // NewItem.wz deleted

    // Verify client files rolled back to v100 exactly!
    assert_eq!(fs::read(target_dir.join("Base.wz")).unwrap(), base_v100);
    assert_eq!(fs::read(target_dir.join("Skill.wz")).unwrap(), skill_v100);
    assert_eq!(
        fs::read(target_dir.join("OldSound.wz")).unwrap(),
        deleted_v100
    );
    assert!(!target_dir.join("NewItem.wz").exists());

    // Clean up
    let _ = fs::remove_dir_all(&test_dir);
}

#[test]
fn test_wz_repacker_nested_properties_round_trip() {
    let mut structure = Structure::empty();
    let root = structure.root;

    // Create Map.img
    let map_img = structure.tree.add_child(root, "100000000.img");
    structure.tree.get_mut(map_img).image = Some(0);

    // Add info sub-property
    let info_id = structure.tree.add_child(map_img, "info");
    let bgm_id = structure.tree.add_child(info_id, "bgm");
    structure.tree.get_mut(bgm_id).value = Some(Value::Text("Bgm00/SleepyWood".to_string()));

    let vr_top = structure.tree.add_child(info_id, "VRTop");
    structure.tree.get_mut(vr_top).value = Some(Value::Int(-300));

    // Pack to bytes
    let client_version = 776;
    let archive_bytes = RePacker::pack_to_bytes(&structure, client_version).unwrap();

    // Verify it is a valid PKG1 archive
    assert_eq!(&archive_bytes[0..4], b"PKG1");

    // Load back with wz-core
    let mut loaded = Structure::from_bytes(archive_bytes, "test.wz").unwrap();
    // Extract image 0 so its properties are available in the tree
    loaded.extract_image(0).unwrap();
    let loaded_root = loaded.tree.get(loaded.root);

    let loaded_img_id = loaded_root.children[0];
    let loaded_img = loaded.tree.get(loaded_img_id);
    assert_eq!(loaded_img.text, "100000000.img");

    let loaded_info_id = loaded_img.children[0];
    let loaded_info = loaded.tree.get(loaded_info_id);
    assert_eq!(loaded_info.text, "info");

    let mut found_bgm = false;
    let mut found_vrtop = false;
    for &prop_id in &loaded_info.children {
        let p = loaded.tree.get(prop_id);
        if p.text == "bgm" {
            assert_eq!(p.value, Some(Value::Text("Bgm00/SleepyWood".to_string())));
            found_bgm = true;
        } else if p.text == "VRTop" {
            assert_eq!(p.value, Some(Value::Int(-300)));
            found_vrtop = true;
        }
    }
    assert!(found_bgm);
    assert!(found_vrtop);
}

#[test]
fn test_wz_repacker_multilingual_and_canvas_subprops() {
    use wz_core::node::Vec2;
    use wz_core::png::{PngInfo, TextureFormat};

    let mut structure = Structure::empty();
    let root = structure.root;

    // Create Item.img
    let item_img = structure.tree.add_child(root, "02000000.img");
    structure.tree.get_mut(item_img).image = Some(0);

    // Multilingual strings (UTF-16 encoding path)
    let info_id = structure.tree.add_child(item_img, "info");
    let name_id = structure.tree.add_child(info_id, "name");
    structure.tree.get_mut(name_id).value = Some(Value::Text("하얀 포션".to_string()));

    let desc_id = structure.tree.add_child(info_id, "desc");
    structure.tree.get_mut(desc_id).value =
        Some(Value::Text("HP를 300 회복시켜 주는 포션이다.".to_string()));

    // Canvas with origin vector and delay sub-properties
    let icon_id = structure.tree.add_child(item_img, "icon");
    structure.tree.get_mut(icon_id).value = Some(Value::Canvas(PngInfo {
        width: 32,
        height: 32,
        data_len: 0,
        format: TextureFormat::Argb8888,
        scale: 0,
        pages: 0,
        unknown1: 0,
        offset: 0,
    }));

    let origin_id = structure.tree.add_child(icon_id, "origin");
    structure.tree.get_mut(origin_id).value = Some(Value::Vector(Vec2 { x: 16, y: 32 }));

    let delay_id = structure.tree.add_child(icon_id, "delay");
    structure.tree.get_mut(delay_id).value = Some(Value::Int(120));

    // UOL reference
    let icon_raw_id = structure.tree.add_child(item_img, "iconRaw");
    structure.tree.get_mut(icon_raw_id).value = Some(Value::Uol("icon".to_string()));

    // Pack to bytes
    let client_version = 776;
    let bytes = RePacker::pack_to_bytes(&structure, client_version).unwrap();

    // Reload and verify
    let mut loaded = Structure::from_bytes(bytes, "test_utf16.wz").unwrap();
    loaded.extract_image(0).unwrap();

    let loaded_root = loaded.tree.get(loaded.root);
    let loaded_img = loaded.tree.get(loaded_root.children[0]);
    assert_eq!(loaded_img.text, "02000000.img");

    // Check name and desc
    let mut found_name = false;
    let mut found_desc = false;
    let mut found_canvas_origin = false;
    let mut found_canvas_delay = false;
    let mut found_uol = false;

    for &child_id in &loaded_img.children {
        let child = loaded.tree.get(child_id);
        if child.text == "info" {
            for &sub_id in &child.children {
                let sub = loaded.tree.get(sub_id);
                if sub.text == "name" {
                    assert_eq!(sub.value, Some(Value::Text("하얀 포션".to_string())));
                    found_name = true;
                } else if sub.text == "desc" {
                    assert_eq!(
                        sub.value,
                        Some(Value::Text("HP를 300 회복시켜 주는 포션이다.".to_string()))
                    );
                    found_desc = true;
                }
            }
        } else if child.text == "icon" {
            assert!(matches!(child.value, Some(Value::Canvas(_))));
            for &sub_id in &child.children {
                let sub = loaded.tree.get(sub_id);
                if sub.text == "origin" {
                    assert_eq!(sub.value, Some(Value::Vector(Vec2 { x: 16, y: 32 })));
                    found_canvas_origin = true;
                } else if sub.text == "delay" {
                    assert_eq!(sub.value, Some(Value::Int(120)));
                    found_canvas_delay = true;
                }
            }
        } else if child.text == "iconRaw" {
            assert_eq!(child.value, Some(Value::Uol("icon".to_string())));
            found_uol = true;
        }
    }

    assert!(found_name);
    assert!(found_desc);
    assert!(found_canvas_origin);
    assert!(found_canvas_delay);
    assert!(found_uol);
}

#[test]
fn test_wz_repacker_nested_subdirectories() {
    let mut structure = Structure::empty();
    let root = structure.root;

    // Root -> Character (dir) -> Cap (dir) -> 01000000.img (image)
    let char_dir = structure.tree.add_child(root, "Character");
    let cap_dir = structure.tree.add_child(char_dir, "Cap");
    let img_id = structure.tree.add_child(cap_dir, "01000000.img");
    structure.tree.get_mut(img_id).image = Some(0);

    let prop = structure.tree.add_child(img_id, "islot");
    structure.tree.get_mut(prop).value = Some(Value::Text("Cp".to_string()));

    let client_version = 776;
    let bytes = RePacker::pack_to_bytes(&structure, client_version).unwrap();

    let mut loaded = Structure::from_bytes(bytes, "nested.wz").unwrap();
    let loaded_root = loaded.tree.get(loaded.root);
    assert_eq!(loaded_root.children.len(), 1);

    let loaded_char = loaded.tree.get(loaded_root.children[0]);
    assert_eq!(loaded_char.text, "Character");
    assert_eq!(loaded_char.children.len(), 1);

    let cap_id = loaded_char.children[0];
    let loaded_cap = loaded.tree.get(cap_id);
    assert_eq!(loaded_cap.text, "Cap");
    assert_eq!(loaded_cap.children.len(), 1);

    let img_id = loaded_cap.children[0];
    let loaded_img_node = loaded.tree.get(img_id);
    assert_eq!(loaded_img_node.text, "01000000.img");

    loaded.extract_image(0).unwrap();
    let extracted_img = loaded.tree.get(img_id);
    assert_eq!(extracted_img.children.len(), 1);
    let islot_id = extracted_img.children[0];
    let islot_node = loaded.tree.get(islot_id);
    assert_eq!(islot_node.text, "islot");
    assert_eq!(islot_node.value, Some(Value::Text("Cp".to_string())));
}

#[test]
fn test_rollback_patch_atomic_generation_and_execution() {
    let test_dir = std::env::temp_dir().join(format!("wz_rollback_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&test_dir);
    fs::create_dir_all(&test_dir).unwrap();

    let client_dir = test_dir.join("client");
    let target_dir = test_dir.join("v201_source");
    fs::create_dir_all(&client_dir).unwrap();
    fs::create_dir_all(&target_dir).unwrap();

    // 1. Initial V200 client state
    let base_v200 = b"Base.wz version 200 initial data content for rollback testing.";
    let skill_v200 = b"Skill.wz version 200: Beginner Three Snails damage 40.";
    let old_v200 = b"Deprecated.wz to be removed in v201.";

    fs::write(client_dir.join("Base.wz"), base_v200).unwrap();
    fs::write(client_dir.join("Skill.wz"), skill_v200).unwrap();
    fs::write(client_dir.join("Deprecated.wz"), old_v200).unwrap();

    // 2. Target V201 state
    let base_v201 = b"Base.wz version 200 initial data content MODIFIED for v201 release.";
    let skill_v201 = b"Skill.wz version 201: Beginner Three Snails damage 100 with snail shell!";
    let new_v201 = b"SixthJob.wz brand new skill animations and sound effects.";

    fs::write(target_dir.join("Base.wz"), base_v201).unwrap();
    fs::write(target_dir.join("Skill.wz"), skill_v201).unwrap();
    fs::write(target_dir.join("SixthJob.wz"), new_v201).unwrap();

    // 3. Build forward patch (v200 -> v201)
    let forward_patch = ReversePatcherBuilder::build_patch(
        &client_dir,
        &target_dir,
        200,
        201,
        "Upgrade v200 to v201",
    )
    .unwrap();

    // 4. Apply forward patch with ATOMIC rollback generation
    let rollback_patch_path = test_dir.join("rollback_201_to_200.patch");
    let engine = PatchEngine::new(&forward_patch);
    let report = engine
        .apply_with_rollback(&client_dir, &rollback_patch_path, |_| {})
        .unwrap();

    assert_eq!(report.files_modified, 2);
    assert_eq!(report.files_added, 1);
    assert_eq!(report.files_deleted, 1);
    assert!(rollback_patch_path.exists());

    // Verify client is now upgraded to v201
    assert_eq!(fs::read(client_dir.join("Base.wz")).unwrap(), base_v201);
    assert_eq!(fs::read(client_dir.join("Skill.wz")).unwrap(), skill_v201);
    assert_eq!(fs::read(client_dir.join("SixthJob.wz")).unwrap(), new_v201);
    assert!(!client_dir.join("Deprecated.wz").exists());

    // 5. Execute generated rollback patch!
    let mut rollback_file = fs::File::open(&rollback_patch_path).unwrap();
    let parsed_rollback = ParsedPatch::read_from(&mut rollback_file).unwrap();
    assert_eq!(parsed_rollback.header.version_from, 201);
    assert_eq!(parsed_rollback.header.version_to, 200);

    let rollback_engine = PatchEngine::new(&parsed_rollback);
    let rollback_report = rollback_engine.apply(&client_dir, |_| {}).unwrap();

    assert_eq!(rollback_report.files_modified, 2);
    assert_eq!(rollback_report.files_added, 1); // Deprecated.wz restored
    assert_eq!(rollback_report.files_deleted, 1); // SixthJob.wz removed

    // Verify client is 100% rolled back to v200!
    assert_eq!(fs::read(client_dir.join("Base.wz")).unwrap(), base_v200);
    assert_eq!(fs::read(client_dir.join("Skill.wz")).unwrap(), skill_v200);
    assert_eq!(
        fs::read(client_dir.join("Deprecated.wz")).unwrap(),
        old_v200
    );
    assert!(!client_dir.join("SixthJob.wz").exists());

    let _ = fs::remove_dir_all(&test_dir);
}
