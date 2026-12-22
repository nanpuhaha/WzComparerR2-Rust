//! `wz map-minimap`(#114): `map.minimap` 과 같은 PNG 를 쓴다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::process::Command;

#[test]
fn map_minimap_writes_the_window_png() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("Data");
    let packs = corpus_builder::minimap_pkg1();
    for (rel, bytes) in [
        ("Map/Map/Map1/Map1_000.wz", packs.map),
        ("Map/Map_000.wz", packs.helper),
        ("UI/UI_000.wz", packs.ui),
        ("Npc/Npc_000.wz", packs.npc),
        ("Mob/Mob_000.wz", packs.mob),
    ] {
        let path = data.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    let out = dir.path().join("mini.png");
    let output = Command::new(env!("CARGO_BIN_EXE_wz"))
        .env("WZ_DAEMON", "off")
        .arg("map-minimap")
        .arg(&data)
        .arg("Map/Map/Map1/100000000.img")
        .args(["--mirror", "--center=-50,0", "--json", "--out"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    // 문자열 팩이 없으면 제목 없이 캔버스 크기만으로 창을 잡는다.
    assert_eq!((&json["width"], &json["height"]), (&24.into(), &27.into()));
    assert_eq!(json["icons"], 3);
    assert_eq!(json["names_drawn"], false);
    let png = std::fs::read(&out).unwrap();
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));

    let bad = Command::new(env!("CARGO_BIN_EXE_wz"))
        .env("WZ_DAEMON", "off")
        .arg("map-minimap")
        .arg(&data)
        .arg("Map/Map/Map1/100000000.img")
        .args(["--center", "1", "--out"])
        .arg(dir.path().join("bad.png"))
        .output()
        .unwrap();
    assert!(!bad.status.success());
}
