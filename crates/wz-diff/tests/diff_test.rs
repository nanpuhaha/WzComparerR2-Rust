use wz_core::node::{Value, Vec2};
use wz_core::png::{PngInfo, TextureFormat};
use wz_core::sound::SoundInfo;
use wz_core::tree::Tree;
use wz_diff::{
    diff_trees, format_markdown, from_json, hash_xxh3_64, to_json, to_json_pretty, DiffKind,
    DiffOptions, NumericDelta, ValueDiff, WzDiffer,
};

#[test]
fn test_identical_trees_have_no_diff() {
    let mut tree1 = Tree::new();
    let root1 = tree1.alloc("Base");
    let c1 = tree1.add_child(root1, "info");
    let prop1 = tree1.add_child(c1, "price");
    tree1.get_mut(prop1).value = Some(Value::Int(1000));

    let mut tree2 = Tree::new();
    let root2 = tree2.alloc("Base");
    let c2 = tree2.add_child(root2, "info");
    let prop2 = tree2.add_child(c2, "price");
    tree2.get_mut(prop2).value = Some(Value::Int(1000));

    let diffs = diff_trees(&tree1, root1, &tree2, root2, "Base");
    assert!(diffs.is_empty(), "Identical trees must produce zero diffs");
}

#[test]
fn test_added_and_removed_nodes() {
    let mut old_tree = Tree::new();
    let old_root = old_tree.alloc("Root");
    let old_c1 = old_tree.add_child(old_root, "only_in_old");
    old_tree.get_mut(old_c1).value = Some(Value::Text("legacy".into()));

    let mut new_tree = Tree::new();
    let new_root = new_tree.alloc("Root");
    let new_c1 = new_tree.add_child(new_root, "only_in_new");
    new_tree.get_mut(new_c1).value = Some(Value::Text("fresh".into()));

    let diffs = diff_trees(&old_tree, old_root, &new_tree, new_root, "Root");
    assert_eq!(diffs.len(), 2);

    let removed = diffs.iter().find(|d| d.kind == DiffKind::Removed).unwrap();
    assert_eq!(removed.path, "Root/only_in_old");
    assert_eq!(removed.old_value.as_deref(), Some("legacy"));

    let added = diffs.iter().find(|d| d.kind == DiffKind::Added).unwrap();
    assert_eq!(added.path, "Root/only_in_new");
    assert_eq!(added.new_value.as_deref(), Some("fresh"));
}

#[test]
fn test_numeric_deltas_and_vector() {
    let mut old_tree = Tree::new();
    let old_root = old_tree.alloc("Root");
    let old_int = old_tree.add_child(old_root, "attack");
    old_tree.get_mut(old_int).value = Some(Value::Int(50));
    let old_vec = old_tree.add_child(old_root, "origin");
    old_tree.get_mut(old_vec).value = Some(Value::Vector(Vec2 { x: 10, y: 20 }));

    let mut new_tree = Tree::new();
    let new_root = new_tree.alloc("Root");
    let new_int = new_tree.add_child(new_root, "attack");
    new_tree.get_mut(new_int).value = Some(Value::Int(75));
    let new_vec = new_tree.add_child(new_root, "origin");
    new_tree.get_mut(new_vec).value = Some(Value::Vector(Vec2 { x: 15, y: 18 }));

    let diffs = diff_trees(&old_tree, old_root, &new_tree, new_root, "Root");
    assert_eq!(diffs.len(), 2);

    let int_diff = diffs.iter().find(|d| d.path.ends_with("attack")).unwrap();
    if let Some(ValueDiff::Numeric(NumericDelta::Int { old, new, delta })) = &int_diff.value_diff {
        assert_eq!(*old, 50);
        assert_eq!(*new, 75);
        assert_eq!(*delta, 25);
    } else {
        panic!("expected Int numeric delta");
    }

    let vec_diff = diffs.iter().find(|d| d.path.ends_with("origin")).unwrap();
    if let Some(ValueDiff::Numeric(NumericDelta::Vector { dx, dy, .. })) = &vec_diff.value_diff {
        assert_eq!(*dx, 5);
        assert_eq!(*dy, -2);
    } else {
        panic!("expected Vector numeric delta");
    }
}

#[test]
fn test_csharp_format_parity_floats_and_bools() {
    let mut old_tree = Tree::new();
    let old_root = old_tree.alloc("Root");
    let f1 = old_tree.add_child(old_root, "speed");
    old_tree.get_mut(f1).value = Some(Value::Float(1.25));
    let b1 = old_tree.add_child(old_root, "tradeBlock");
    old_tree.get_mut(b1).value = Some(Value::Bool(false));

    let mut new_tree = Tree::new();
    let new_root = new_tree.alloc("Root");
    let f2 = new_tree.add_child(new_root, "speed");
    new_tree.get_mut(f2).value = Some(Value::Float(1.5));
    let b2 = new_tree.add_child(new_root, "tradeBlock");
    new_tree.get_mut(b2).value = Some(Value::Bool(true));

    let diffs = diff_trees(&old_tree, old_root, &new_tree, new_root, "Root");
    assert_eq!(diffs.len(), 2);

    let speed_diff = diffs.iter().find(|d| d.path.ends_with("speed")).unwrap();
    assert_eq!(speed_diff.old_value.as_deref(), Some("1.25"));
    assert_eq!(speed_diff.new_value.as_deref(), Some("1.5"));

    let bool_diff = diffs
        .iter()
        .find(|d| d.path.ends_with("tradeBlock"))
        .unwrap();
    assert_eq!(bool_diff.old_value.as_deref(), Some("False"));
    assert_eq!(bool_diff.new_value.as_deref(), Some("True"));
}

#[test]
fn test_uol_reference_preservation() {
    let mut old_tree = Tree::new();
    let old_root = old_tree.alloc("Root");
    let u1 = old_tree.add_child(old_root, "link");
    old_tree.get_mut(u1).value = Some(Value::Uol("../0/stand".into()));

    let mut new_tree = Tree::new();
    let new_root = new_tree.alloc("Root");
    let u2 = new_tree.add_child(new_root, "link");
    new_tree.get_mut(u2).value = Some(Value::Uol("../0/alert".into()));

    let diffs = diff_trees(&old_tree, old_root, &new_tree, new_root, "Root");
    assert_eq!(diffs.len(), 1);
    let uol_diff = &diffs[0];
    if let Some(ValueDiff::Uol { old, new }) = &uol_diff.value_diff {
        assert_eq!(old, "../0/stand");
        assert_eq!(new, "../0/alert");
    } else {
        panic!("expected UOL diff");
    }
}

#[test]
fn test_canvas_asset_diff_and_xxhash3() {
    let old_png = PngInfo {
        width: 32,
        height: 32,
        data_len: 256,
        format: TextureFormat::Argb8888,
        scale: 0,
        pages: 1,
        unknown1: 0,
        offset: 100,
    };
    let new_png = PngInfo {
        width: 64,
        height: 64,
        data_len: 1024,
        format: TextureFormat::Argb8888,
        scale: 0,
        pages: 1,
        unknown1: 0,
        offset: 200,
    };

    let mut old_tree = Tree::new();
    let old_root = old_tree.alloc("Root");
    let c1 = old_tree.add_child(old_root, "icon");
    old_tree.get_mut(c1).value = Some(Value::Canvas(old_png));

    let mut new_tree = Tree::new();
    let new_root = new_tree.alloc("Root");
    let c2 = new_tree.add_child(new_root, "icon");
    new_tree.get_mut(c2).value = Some(Value::Canvas(new_png));

    let diffs = diff_trees(&old_tree, old_root, &new_tree, new_root, "Root");
    assert_eq!(diffs.len(), 1);
    let canvas_diff = &diffs[0];
    assert!(canvas_diff.asset_diff.is_some());

    // Test direct xxHash3 payload comparison
    let payload1 = vec![0x12, 0x34, 0x56, 0x78];
    let payload2 = vec![0x12, 0x34, 0x56, 0x99];
    let differ = WzDiffer::new();
    let entry = differ
        .compare_canvas_bytes("icon", &payload1, &payload2, (32, 32), (32, 32))
        .expect("should detect payload hash difference");
    assert_eq!(entry.kind, DiffKind::Modified);
    assert_eq!(
        entry.asset_diff.as_ref().unwrap().summary(),
        format!(
            "hash changed ({:016x} -> {:016x})",
            hash_xxh3_64(&payload1),
            hash_xxh3_64(&payload2)
        )
    );
}

#[test]
fn test_sound_asset_diff() {
    let old_sound = SoundInfo {
        offset: 1000,
        data_len: 4096,
        ms: 1200,
        major_type: [0; 16],
        subtype: [0; 16],
        has_format: false,
        format: None,
        is_mpeg_layer3_format: false,
    };
    let new_sound = SoundInfo {
        offset: 2000,
        data_len: 8192,
        ms: 2400,
        major_type: [0; 16],
        subtype: [0; 16],
        has_format: false,
        format: None,
        is_mpeg_layer3_format: false,
    };

    let mut old_tree = Tree::new();
    let old_root = old_tree.alloc("Root");
    let s1 = old_tree.add_child(old_root, "attack");
    old_tree.get_mut(s1).value = Some(Value::Sound(old_sound));

    let mut new_tree = Tree::new();
    let new_root = new_tree.alloc("Root");
    let s2 = new_tree.add_child(new_root, "attack");
    new_tree.get_mut(s2).value = Some(Value::Sound(new_sound));

    let diffs = diff_trees(&old_tree, old_root, &new_tree, new_root, "Root");
    assert_eq!(diffs.len(), 1);
    assert!(diffs[0].asset_diff.is_some());
}

#[test]
fn test_rayon_parallel_execution_large_tree() {
    // Generate 120 children to exceed default parallel_threshold (16)
    let mut old_tree = Tree::new();
    let old_root = old_tree.alloc("LargeTree");

    let mut new_tree = Tree::new();
    let new_root = new_tree.alloc("LargeTree");

    for i in 0..120 {
        let name = format!("item_{i:04}");
        let o_child = old_tree.add_child(old_root, &name);
        old_tree.get_mut(o_child).value = Some(Value::Int(i * 10));

        let n_child = new_tree.add_child(new_root, &name);
        // Change odd numbered items
        let new_val = if i % 2 == 1 { i * 10 + 5 } else { i * 10 };
        new_tree.get_mut(n_child).value = Some(Value::Int(new_val));
    }

    let differ = WzDiffer::with_options(DiffOptions::default().with_parallel_threshold(16));
    let diffs = differ.diff_trees(&old_tree, old_root, &new_tree, new_root, "LargeTree");

    // Exactly 60 odd-numbered items should be modified
    assert_eq!(diffs.len(), 60);
    for entry in diffs {
        assert_eq!(entry.kind, DiffKind::Modified);
        if let Some(ValueDiff::Numeric(NumericDelta::Int { delta, .. })) = entry.value_diff {
            assert_eq!(delta, 5);
        } else {
            panic!("expected numeric delta");
        }
    }
}

#[test]
fn test_markdown_and_json_reports() {
    let mut old_tree = Tree::new();
    let old_root = old_tree.alloc("Skill");
    let c1 = old_tree.add_child(old_root, "mpCon");
    old_tree.get_mut(c1).value = Some(Value::Int(20));

    let mut new_tree = Tree::new();
    let new_root = new_tree.alloc("Skill");
    let c2 = new_tree.add_child(new_root, "mpCon");
    new_tree.get_mut(c2).value = Some(Value::Int(15));
    let c3 = new_tree.add_child(new_root, "cooltime");
    new_tree.get_mut(c3).value = Some(Value::Int(10));

    let entries = diff_trees(&old_tree, old_root, &new_tree, new_root, "Skill");
    let result = wz_diff::WzDiffResult::new("v380", "v381", entries);

    // Verify summary counts
    assert_eq!(result.summary.total_changes, 2);
    assert_eq!(result.summary.added_nodes, 1);
    assert_eq!(result.summary.modified_nodes, 1);
    assert_eq!(result.summary.numeric_changes, 1);

    // Markdown generation
    let md = format_markdown(&result);
    assert!(md.contains("# WZ Diff Report"));
    assert!(md.contains("## Summary Statistics"));
    assert!(md.contains("## Numerical Changes"));
    assert!(md.contains("mpCon"));
    assert!(md.contains("cooltime"));

    // JSON serialization and roundtrip
    let json_str = to_json(&result).expect("json serialize");
    assert!(json_str.contains("\"total_changes\":2"));
    let pretty_json = to_json_pretty(&result).expect("pretty json");
    assert!(pretty_json.contains("mpCon"));

    let deserialized: wz_diff::WzDiffResult = from_json(&json_str).expect("json deserialize");
    assert_eq!(deserialized.summary, result.summary);
    assert_eq!(deserialized.entries.len(), 2);
}
