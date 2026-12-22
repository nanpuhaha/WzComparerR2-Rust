//! `wz overlay`(#134).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::process::{Command, Output};

fn wz(wz_file: &Path, spec: &Path, format: &str, out: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_wz"))
        .env("WZ_DAEMON", "off")
        .arg("overlay")
        .arg(wz_file)
        .arg(spec)
        .arg("--format")
        .arg(format)
        .arg("--out")
        .arg(out)
        .output()
        .unwrap()
}

#[test]
fn writes_apng_gif_and_frames() {
    let dir = tempfile::tempdir().unwrap();
    let wz_file = dir.path().join("Effect.wz");
    std::fs::write(&wz_file, corpus_builder::overlay_pkg1()).unwrap();
    let spec = dir.path().join("scene.json");
    std::fs::write(
        &spec,
        r##"{ "layers": [
            { "path": "Effect.img/anim" },
            { "path": "Effect.img/icon", "offset": 100, "alpha": 50 },
            { "hitbox": { "lt": [-1, -1], "rb": [1, 1] }, "outline": "dashed" }
        ], "background": "#ffffff" }"##,
    )
    .unwrap();

    let apng = dir.path().join("scene.png");
    let output = wz(&wz_file, &spec, "apng", &apng);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let bytes = std::fs::read(&apng).unwrap();
    assert!(bytes.starts_with(b"\x89PNG"));
    assert!(bytes.windows(4).any(|w| w == b"acTL"), "APNG 이어야 한다");

    let gif = dir.path().join("scene.gif");
    let output = wz(&wz_file, &spec, "gif", &gif);
    assert!(output.status.success());
    assert!(std::fs::read(&gif).unwrap().starts_with(b"GIF89a"));

    let frames = dir.path().join("frames");
    let output = wz(&wz_file, &spec, "frames", &frames);
    assert!(output.status.success());
    let summary: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(frames.join("frames.json")).unwrap())
            .unwrap();
    assert_eq!(summary["layers"].as_array().unwrap().len(), 3);
    assert_eq!(summary["layers"][2]["hitbox"], true);
    let count = summary["frames"].as_array().unwrap().len();
    assert!(count >= 2);
    assert!(frames.join("frame_000.png").exists());
}

#[test]
fn reports_bad_specs() {
    let dir = tempfile::tempdir().unwrap();
    let wz_file = dir.path().join("Effect.wz");
    std::fs::write(&wz_file, corpus_builder::overlay_pkg1()).unwrap();
    let spec = dir.path().join("scene.json");
    std::fs::write(
        &spec,
        r#"{ "layers": [{ "path": "Effect.img/anim", "speed": 3 }] }"#,
    )
    .unwrap();
    let output = wz(&wz_file, &spec, "apng", &dir.path().join("x.png"));
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("장면 파일이 올바르지 않다"));

    let output = wz(&wz_file, &spec, "bmp", &dir.path().join("x.bmp"));
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("apng|gif|frames"));
}
