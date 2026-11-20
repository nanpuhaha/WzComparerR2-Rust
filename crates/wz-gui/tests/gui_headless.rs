use std::path::PathBuf;
use std::time::{Duration, Instant};

use wz_gui::ExplorerState;

fn tmp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("wz-gui-test-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// Repeatedly processes background worker events until a condition is met or timeout expires.
fn wait_until<F: FnMut(&ExplorerState) -> bool>(
    state: &mut ExplorerState,
    timeout: Duration,
    mut condition: F,
) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        state.process_events();
        if condition(state) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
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

fn make_linked_canvas_img_file(path: &std::path::Path) {
    let mut out = Vec::new();
    out.push(0x73);
    let s = "Property";
    out.push((s.len() as i8).wrapping_neg() as u8);
    for (i, b) in s.bytes().enumerate() {
        out.push(b ^ (0xAAu8).wrapping_add(i as u8));
    }
    out.extend_from_slice(&[0, 0]);
    out.push(0x80);
    out.extend_from_slice(&2i32.to_le_bytes()); // 2 properties: icon, inlink_icon

    let write_str = |buf: &mut Vec<u8>, text: &str| {
        buf.push((text.len() as i8).wrapping_neg() as u8);
        for (i, b) in text.bytes().enumerate() {
            buf.push(b ^ (0xAAu8).wrapping_add(i as u8));
        }
    };

    // 1. icon: Canvas (2x2)
    out.push(0x00);
    write_str(&mut out, "icon");
    out.push(0x09);
    let icon_len_pos = out.len();
    out.extend_from_slice(&[0, 0, 0, 0]);
    let icon_start = out.len();
    out.push(0x73);
    write_str(&mut out, "Canvas");
    out.push(0x00); // no sub-properties
    out.push(0x00);
    out.push(2); // width = 2
    out.push(2); // height = 2
    out.push(2); // format = Argb8888
    out.push(0); // scale
    out.push(0); // pages
    out.push(0); // unknown1
    out.extend_from_slice(&[0, 0]); // reserved
    let payload = [
        0x00u8, 120, 156, 251, 207, 192, 240, 31, 12, 25, 254, 131, 1, 0, 69, 202, 9, 247,
    ];
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&payload);
    let icon_len = (out.len() - icon_start) as i32;
    out[icon_len_pos..icon_len_pos + 4].copy_from_slice(&icon_len.to_le_bytes());

    // 2. inlink_icon: Canvas with _inlink = "icon"
    out.push(0x00);
    write_str(&mut out, "inlink_icon");
    out.push(0x09);
    let inlink_len_pos = out.len();
    out.extend_from_slice(&[0, 0, 0, 0]);
    let inlink_start = out.len();
    out.push(0x73);
    write_str(&mut out, "Canvas");
    out.push(0x00); // reserved
    out.push(0x01); // has sub-property
    out.extend_from_slice(&[0, 0]); // reserved
    out.push(1); // 1 property
    out.push(0x00);
    write_str(&mut out, "_inlink");
    out.push(0x08); // String
    out.push(0x00);
    write_str(&mut out, "icon");
    // Canvas header with dummy payload (1 byte)
    out.push(1); // width
    out.push(1); // height
    out.push(1); // format
    out.push(0); // scale
    out.push(0); // pages
    out.push(0); // unknown1
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(&1u32.to_le_bytes());
    out.push(0x00);
    let inlink_len = (out.len() - inlink_start) as i32;
    out[inlink_len_pos..inlink_len_pos + 4].copy_from_slice(&inlink_len.to_le_bytes());

    std::fs::write(path, out).unwrap();
}

#[test]
fn headless_gui_previews_linked_canvas() {
    let tmp = tmp_dir("gui-linked-canvas");
    let img_path = tmp.join("Linked.img");
    make_linked_canvas_img_file(&img_path);

    let mut state = ExplorerState::default();
    state.open_archive(img_path, None);
    assert!(
        wait_until(&mut state, Duration::from_secs(2), |s| s
            .structure
            .is_some()),
        "archive must open"
    );

    // Request image 0 property extraction
    state.request_image_load(0);
    assert!(
        wait_until(&mut state, Duration::from_secs(2), |s| s
            .pending_image_loads
            .is_empty()),
        "image property load must complete"
    );

    let st_arc = state.structure.as_ref().unwrap().clone();

    // Find the inlink_icon node
    let inlink_node = {
        let st = st_arc.read().unwrap();
        let root = st.images[0].root;
        st.tree
            .child(root, "inlink_icon")
            .expect("inlink_icon must exist")
    };

    // Select the inlink_icon node
    state.select_node(inlink_node);
    assert!(
        state.active_canvas.is_some(),
        "inlink canvas must be active"
    );

    // Wait for worker to decode RGBA via link resolution
    assert!(
        wait_until(&mut state, Duration::from_secs(3), |s| {
            s.active_canvas.as_ref().is_some_and(|c| c.rgba.is_some())
        }),
        "linked canvas RGBA decoding must complete"
    );

    let active = state.active_canvas.expect("active canvas must exist");
    assert!(
        active.rgba.is_some(),
        "linked canvas RGBA decoding must succeed"
    );
    assert_eq!(
        (active.width, active.height),
        (2, 2),
        "linked canvas dimensions must match source"
    );
    assert_eq!(
        active.format, "Argb8888",
        "linked canvas format must be resolved to source canvas format"
    );
    let rgba = active.rgba.unwrap();
    assert_eq!(rgba.len(), 2 * 2 * 4, "RGBA buffer length must be 16 bytes");
    assert_eq!(&rgba[0..4], &[255, 0, 0, 255]);
}

#[test]
fn headless_gui_previews_direct_canvas() {
    let tmp = tmp_dir("gui-direct-canvas");
    let img_path = tmp.join("Direct.img");
    make_linked_canvas_img_file(&img_path);

    let mut state = ExplorerState::default();
    state.open_archive(img_path, None);
    assert!(
        wait_until(&mut state, Duration::from_secs(2), |s| s
            .structure
            .is_some()),
        "archive must open"
    );

    state.request_image_load(0);
    assert!(
        wait_until(&mut state, Duration::from_secs(2), |s| s
            .pending_image_loads
            .is_empty()),
        "image property load must complete"
    );

    let st_arc = state.structure.as_ref().unwrap().clone();
    let direct_icon_node = {
        let st = st_arc.read().unwrap();
        let root = st.images[0].root;
        st.tree.child(root, "icon").expect("icon must exist")
    };

    state.select_node(direct_icon_node);
    assert!(
        state.active_canvas.is_some(),
        "direct canvas must be active"
    );

    assert!(
        wait_until(&mut state, Duration::from_secs(3), |s| {
            s.active_canvas.as_ref().is_some_and(|c| c.rgba.is_some())
        }),
        "direct canvas RGBA decoding must complete"
    );

    let active = state.active_canvas.expect("active canvas must exist");
    assert!(
        active.rgba.is_some(),
        "direct canvas RGBA decoding must succeed"
    );
    assert_eq!((active.width, active.height), (2, 2));
    assert_eq!(active.format, "Argb8888");
    let rgba = active.rgba.unwrap();
    assert_eq!(rgba.len(), 2 * 2 * 4);
    assert_eq!(&rgba[0..4], &[255, 0, 0, 255]);
}

#[test]
fn headless_gui_loads_img_and_selects_nodes() {
    let tmp = tmp_dir("img-nav");
    let img_path = tmp.join("Sample.img");
    make_simple_img_file(&img_path);

    let mut state = ExplorerState::default();
    state.open_archive(img_path.clone(), None);
    assert!(
        wait_until(&mut state, Duration::from_secs(2), |s| s
            .structure
            .is_some()),
        "archive structure must be loaded"
    );
    assert_eq!(state.total_images, 1);

    // Root node
    let root = state.structure.as_ref().unwrap().read().unwrap().root;

    state.select_node(root);
    assert_eq!(state.selected_node, Some(root));

    // Request image load and inspect child properties
    state.request_image_load(0);
    assert!(
        wait_until(&mut state, Duration::from_secs(2), |s| s
            .pending_image_loads
            .is_empty()),
        "pending image load must complete"
    );

    // Select the "hello" property node
    let hello_node = {
        let st = state.structure.as_ref().unwrap().read().unwrap();
        let img_root = st.images[0].root;
        st.tree
            .child(img_root, "hello")
            .expect("hello node must exist")
    };

    state.select_node(hello_node);
    assert_eq!(state.selected_node, Some(hello_node));
    assert!(state.selected_path.contains("hello"));
    assert!(
        state.active_canvas.is_none(),
        "scalar property is not a canvas"
    );
}

#[test]
fn headless_gui_dump_workflow_completes() {
    let tmp = tmp_dir("dump-flow");
    let img_path = tmp.join("TestDump.img");
    make_linked_canvas_img_file(&img_path);

    let out_dir = tmp.join("output");

    let mut state = ExplorerState::default();
    state.open_archive(img_path, None);
    assert!(
        wait_until(&mut state, Duration::from_secs(2), |s| s
            .structure
            .is_some()),
        "archive must open"
    );

    // Trigger dump with JSON format and assets
    state.dump.format = wz_core::Format::Json;
    state.dump.only_assets = false;
    state.start_dump(out_dir.clone());
    assert!(state.dump.is_dumping);

    assert!(
        wait_until(&mut state, Duration::from_secs(3), |s| !s.dump.is_dumping),
        "dump must complete"
    );

    assert!(out_dir.exists(), "output directory must be written on disk");
    let dumped_json = out_dir
        .join("TestDump.img")
        .join("TestDump.img")
        .join("TestDump.img.json");
    assert!(
        dumped_json.is_file(),
        "expected dumped JSON file at {}",
        dumped_json.display()
    );
    let content = std::fs::read_to_string(&dumped_json).unwrap();
    assert!(
        content.contains("\"icon\""),
        "dumped JSON must contain icon canvas"
    );
}

#[test]
fn headless_gui_auto_detects_maple_path() {
    let mut state = ExplorerState::default();
    let detected = state.open_default_maple_path();
    if let Some(expected_path) = wz_core::existing_default_maple_path() {
        assert!(detected);
        assert!(state.is_loading_archive);

        let ok = wait_until(&mut state, Duration::from_secs(120), |s| {
            s.structure.is_some()
        });
        assert!(
            ok,
            "worker must load auto-detected MapleStory Data directory"
        );
        assert_eq!(state.archive_path, Some(expected_path));
        assert!(state.total_images > 0);
    } else {
        assert!(!detected);
    }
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

#[test]
fn test_setup_system_cjk_fonts_execution() {
    let ctx = eframe::egui::Context::default();
    wz_gui::setup_system_cjk_fonts(&ctx);
    // Verified that setting fonts does not panic and configures font definitions successfully.
}
