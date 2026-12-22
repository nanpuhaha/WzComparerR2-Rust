//! `wz chat-balloon-ring`(#129).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::process::{Command, Output};

fn wz(wz_file: &Path, path: &str, format: &str, out: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_wz"))
        .env("WZ_DAEMON", "off")
        .arg("chat-balloon-ring")
        .arg(wz_file)
        .arg(path)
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
    let wz_file = dir.path().join("UI.wz");
    std::fs::write(&wz_file, corpus_builder::chat_balloon_pkg1()).unwrap();

    let apng = dir.path().join("ring.png");
    let output = wz(&wz_file, "ChatBalloon.img/ring", "apng", &apng);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let bytes = std::fs::read(&apng).unwrap();
    assert!(bytes.starts_with(b"\x89PNG"));
    assert!(bytes.windows(4).any(|w| w == b"acTL"), "APNG 이어야 한다");

    let gif = dir.path().join("ring.gif");
    let output = wz(&wz_file, "ChatBalloon.img/ring", "gif", &gif);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(std::fs::read(&gif).unwrap().starts_with(b"GIF89a"));

    let frames = dir.path().join("frames");
    let output = wz(&wz_file, "ChatBalloon.img/ring", "frames", &frames);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let summary: serde_json::Value =
        serde_json::from_slice(&std::fs::read(frames.join("frames.json")).unwrap()).unwrap();
    assert_eq!(summary["width"], 56);
    assert_eq!(summary["height"], 28);
    assert_eq!(summary["delays_ms"], serde_json::json!([150, 150, 90, 120]));
    assert!(frames.join("frame_001.png").is_file());

    // 조각이 모자라면 원본 문구로 실패한다.
    let output = wz(&wz_file, "ChatBalloon.img/broken", "apng", &apng);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("필수 멀티프레임"));
}
