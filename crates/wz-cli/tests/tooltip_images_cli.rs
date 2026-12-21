//! `wz tooltip-images`(#108): 여러 경로를 `--out` 폴더에 PNG 로 저장하고, 실패한 경로는 알린다.
//!
//! 게임 폰트는 저장소에 없다(ADR-0004). 운영체제 기본 폰트를 `Etc/Etc_001.wz` 에 담아 쓰고,
//! 찾지 못하면 건너뛴다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::process::Command;

fn system_font() -> Option<Vec<u8>> {
    [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/Library/Fonts/Arial.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ]
    .into_iter()
    .find_map(|path| std::fs::read(path).ok())
}

#[test]
fn tooltip_images_writes_each_png_and_reports_failures() {
    // 운영체제 기본 폰트가 없으면 건너뛴다.
    let Some(font) = system_font() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("Data");
    for (rel, bytes) in [
        ("Mob/Mob_000.wz", corpus_builder::models_pkg1()),
        ("String/String_000.wz", corpus_builder::world_strings_pkg1()),
        ("Etc/Etc_000.wz", corpus_builder::mob_location_pkg1()),
        ("Etc/Etc_001.wz", corpus_builder::font_etc_pkg1(&font)),
    ] {
        let path = data.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    let out = dir.path().join("out");
    let output = Command::new(env!("CARGO_BIN_EXE_wz"))
        .env("WZ_DAEMON", "off")
        .args(["tooltip-images", "--kind", "mob"])
        .arg(&data)
        .args(["Mob/8800000.img", "Mob/9999999.img", "--json", "--out"])
        .arg(&out)
        .output()
        .unwrap();
    // 하나가 실패했으니 종료 코드는 0 이 아니지만, 성공한 것은 저장했다.
    assert!(!output.status.success());
    let png = std::fs::read(out.join("Mob_8800000.img.png")).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert!(!out.join("Mob_9999999.img.png").exists());

    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let items = report.as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["path"], "Mob/8800000.img");
    assert!(items[0]["width"].as_u64().unwrap() > 0);
    assert_eq!(items[1]["error"]["code"], "not_found");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("1개 경로"), "{stderr}");
}
