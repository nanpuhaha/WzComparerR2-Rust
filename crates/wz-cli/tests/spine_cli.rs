//! `wz spine-info`·`wz spine-render`(#111).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn data_root(dir: &Path) -> PathBuf {
    let data = dir.join("Data");
    let path = data.join("Effect/Effect_000.wz");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, corpus_builder::spine_pkg1()).unwrap();
    data
}

fn wz(args: &[&str], data: &Path, out: Option<&Path>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_wz"));
    cmd.env("WZ_DAEMON", "off")
        .arg(args[0])
        .arg(data)
        .args(&args[1..]);
    if let Some(out) = out {
        cmd.arg("--out").arg(out);
    }
    cmd.output().unwrap()
}

#[test]
fn spine_info_reports_the_pair() {
    let dir = tempfile::tempdir().unwrap();
    let data = data_root(dir.path());
    let output = wz(
        &["spine-info", "Effect/Spine.img/v4", "--json"],
        &data,
        None,
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["version"], "4.1.0");
    assert_eq!(json["atlas"], "v4/box.atlas");
    assert_eq!(json["runtime"], cfg!(feature = "spine"));
}

#[test]
fn spine_render_writes_frames_or_explains_the_feature() {
    let dir = tempfile::tempdir().unwrap();
    let data = data_root(dir.path());
    let out = dir.path().join("frames");
    let output = wz(
        &[
            "spine-render",
            "Effect/Spine.img/v4/box.json",
            "--fps",
            "10",
            "--json",
        ],
        &data,
        Some(&out),
    );
    if cfg!(feature = "spine") {
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(json["frames"].as_array().unwrap().len(), 10);
        assert!(std::fs::read(out.join("frame_009.png"))
            .unwrap()
            .starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(out.join("frames.json").exists());
    } else {
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("spine"));
    }
}
