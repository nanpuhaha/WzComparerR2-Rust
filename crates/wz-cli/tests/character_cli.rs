//! `wz character --json`(#110)은 `character.stats` 와 같은 JSON 을 낸다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

#[test]
fn character_json_matches_the_operation() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("Data");
    let path = data.join("Character/Cap/Cap_000.wz");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, corpus_builder::props_pkg1()).unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_wz"))
        .env("WZ_DAEMON", "off")
        .arg("character")
        .arg(&data)
        .args(["--level", "10", "--eq", "1000000", "--json"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let cli: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(cli["props"]["strength"]["gear"], 3);

    let op = wz_app::Registry::builtin()
        .dispatch(
            &wz_app::Engine::default(),
            "character.stats",
            serde_json::json!({ "root": data.to_str().unwrap(), "level": 10, "equips": [1000000] }),
            &wz_app::OpContext::new(
                Arc::new(AtomicBool::new(false)),
                wz_app::ArtifactPolicy::new(dir.path().to_path_buf()),
            ),
        )
        .unwrap();
    assert_eq!(cli, op);

    let bad = Command::new(env!("CARGO_BIN_EXE_wz"))
        .env("WZ_DAEMON", "off")
        .arg("character")
        .arg(&data)
        .args(["--version", "nope"])
        .output()
        .unwrap();
    assert!(!bad.status.success());
}
