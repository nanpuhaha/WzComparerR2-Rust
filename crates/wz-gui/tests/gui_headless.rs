use std::path::PathBuf;
use std::time::{Duration, Instant};

use wz_gui::ExplorerState;

fn tmp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("wz-gui-test-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn make_simple_img_file(path: &std::path::Path) {
    let mut out = Vec::new();
    out.push(0x73);
    let s = "Property";
    out.push((s.len() as i8).wrapping_neg() as u8);
    for (i, b) in s.bytes().enumerate() {
        out.push(b ^ (0xAAu8).wrapping_add(i as u8));
    }
    out.extend_from_slice(&[0, 0]);
    out.push(0x80);
    out.extend_from_slice(&1i32.to_le_bytes());
    out.push(0x00);
    let k = "hello";
    out.push((k.len() as i8).wrapping_neg() as u8);
    for (i, b) in k.bytes().enumerate() {
        out.push(b ^ (0xAAu8).wrapping_add(i as u8));
    }
    out.push(0x03); // Int
    out.extend_from_slice(&42i32.to_le_bytes());
    std::fs::write(path, out).unwrap();
}

#[test]
fn headless_gui_loads_img_and_selects_nodes() {
    let tmp = tmp_dir("img-nav");
    let img_path = tmp.join("Sample.img");
    make_simple_img_file(&img_path);

    let mut state = ExplorerState::default();
    state.open_archive(img_path.clone(), None);

    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        state.process_events();
        if state.structure.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    assert!(
        state.structure.is_some(),
        "archive structure must be loaded"
    );
    assert_eq!(state.total_images, 1);

    // Root node
    let root = state.structure.as_ref().unwrap().read().unwrap().root;

    state.select_node(root);
    assert_eq!(state.selected_node, Some(root));
}

#[test]
fn headless_gui_dump_workflow_completes() {
    let tmp = tmp_dir("dump-flow");
    let img_path = tmp.join("TestDump.img");
    make_simple_img_file(&img_path);

    let out_dir = tmp.join("output");

    let mut state = ExplorerState::default();
    state.open_archive(img_path, None);

    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        state.process_events();
        if state.structure.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    assert!(state.structure.is_some());

    // Trigger dump
    state.start_dump(out_dir.clone());
    assert!(state.dump.is_dumping);

    let start_dump = Instant::now();
    while start_dump.elapsed() < Duration::from_secs(3) {
        state.process_events();
        if !state.dump.is_dumping {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    assert!(!state.dump.is_dumping, "dump must complete");
    assert!(out_dir.exists(), "output directory must be written on disk");
}

#[test]
fn real_canvas_wz_preview_smoke_test() {
    let test_archive = std::env::var("WZ_TEST_ARCHIVE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(
                "/Users/jwseo/Library/Application Support/MapleStory/Bottles/maplestory/drive_c/Nexon/Maple/Data/_Canvas/_Canvas_042.wz",
            )
        });
    if !test_archive.exists() {
        eprintln!("Skipping real canvas test: file not found at {test_archive:?}");
        return;
    }

    let mut state = ExplorerState::default();
    state.open_archive(test_archive, None);

    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        state.process_events();
        if state.structure.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    assert!(state.structure.is_some());
    assert!(state.total_images > 0);

    // Expand the first image to load properties
    state.request_image_load(0);

    let load_start = Instant::now();
    while load_start.elapsed() < Duration::from_secs(5) {
        state.process_events();
        if state.pending_image_loads.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    // Traverse the first image and find a Canvas node
    let st = state.structure.as_ref().unwrap().read().unwrap();
    let img_root = st.images[0].root;
    let mut canvas_node = None;
    for &child in &st.tree.get(img_root).children {
        if matches!(st.tree.get(child).value, Some(wz_core::Value::Canvas(_))) {
            canvas_node = Some(child);
            break;
        }
    }
    drop(st);

    if let Some(node) = canvas_node {
        state.select_node(node);
        assert!(state.active_canvas.is_some());

        // Wait for worker to decode RGBA
        let decode_start = Instant::now();
        while decode_start.elapsed() < Duration::from_secs(5) {
            state.process_events();
            if let Some(ref active) = state.active_canvas {
                if active.rgba.is_some() {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }

        let active = state.active_canvas.unwrap();
        assert!(active.rgba.is_some(), "canvas RGBA decoding must succeed");
        let rgba = active.rgba.unwrap();
        assert_eq!(
            rgba.len(),
            (active.width * active.height * 4) as usize,
            "RGBA buffer length must match width * height * 4"
        );
    }
}
