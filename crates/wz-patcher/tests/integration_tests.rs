use std::fs;
use wz_core::node::Value;
use wz_core::Structure;
use wz_patcher::{
    ParsedPatch, PatchAnalyzer, PatchEngine, RePacker, ReversePatcherBuilder,
};

#[test]
fn test_wz_patcher_full_lifecycle() {
    let test_dir = std::env::temp_dir().join(format!("wz_patcher_lifecycle_{}", std::process::id()));
    let _ = fs::remove_dir_all(&test_dir);
    fs::create_dir_all(&test_dir).unwrap();

    let old_dir = test_dir.join("v100");
    let new_dir = test_dir.join("v101");
    let target_dir = test_dir.join("client");

    fs::create_dir_all(&old_dir).unwrap();
    fs::create_dir_all(&new_dir).unwrap();
    fs::create_dir_all(&target_dir).unwrap();

    // 1. Populate v100 files
    let base_v100 = b"MapleStory Base WZ archive file v100. Unchanged header portion. Old Data Section.";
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
    assert_eq!(summary.added_count, 1);    // NewItem.wz
    assert_eq!(summary.deleted_count, 1);  // OldSound.wz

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
    assert_eq!(fs::read(target_dir.join("NewItem.wz")).unwrap(), new_item_v101);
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
    assert_eq!(fs::read(target_dir.join("OldSound.wz")).unwrap(), deleted_v100);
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
