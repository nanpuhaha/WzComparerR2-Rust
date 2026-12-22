//! `wz unity-info`·`wz unity-ls`·`wz unity-image`(#151). 합성 Classic World 폴더만 쓴다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::process::{Command, Output};

fn wz(args: &[&str], root: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_wz"))
        .env("WZ_DAEMON", "off")
        .arg(args[0])
        .arg(root)
        .args(&args[1..])
        .output()
        .unwrap()
}

fn ok(output: &Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout.clone()).unwrap()
}

#[test]
fn unity_commands_list_and_export() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("bundles");
    wz_unity::sample::write_classic_dir(&root).unwrap();

    let info: serde_json::Value =
        serde_json::from_str(&ok(&wz(&["unity-info", "--json"], &root))).unwrap();
    assert_eq!(info["images"], 3);

    assert_eq!(ok(&wz(&["unity-ls"], &root)), "Character/\nEtc/\nSound/\n");
    assert_eq!(
        ok(&wz(&["unity-ls", "Character/00002000.img"], &root)),
        "stand  [sub]\nwalk  [sub]\ninfo  [int]\n"
    );

    let out = dir.path().join("stand.png");
    let text = ok(&wz(
        &[
            "unity-image",
            "Character/00002000.img/stand/0",
            "--out",
            out.to_str().unwrap(),
        ],
        &root,
    ));
    assert!(text.ends_with("(1x2)\n"), "{text}");
    assert_eq!(&std::fs::read(&out).unwrap()[..4], b"\x89PNG");

    let missing = wz(
        &[
            "unity-image",
            "Character/00002000.img/info",
            "--out",
            out.to_str().unwrap(),
        ],
        &root,
    );
    assert!(!missing.status.success());

    let ogg = dir.path().join("bgm.ogg");
    let text = ok(&wz(
        &[
            "unity-sound",
            "Sound/Bgm00.img/GoPicnic",
            "--out",
            ogg.to_str().unwrap(),
        ],
        &root,
    ));
    assert!(text.ends_with("(2ch 44100Hz 1500ms)\n"), "{text}");
    assert_eq!(&std::fs::read(&ogg).unwrap()[..4], b"OggS");
}
