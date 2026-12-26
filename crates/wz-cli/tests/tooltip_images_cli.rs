//! `wz tooltip-images`(#108): 여러 경로를 `--out` 폴더에 PNG 로 저장하고, 실패한 경로는 알린다.
//!
//! 게임 폰트는 저장소에 없다(ADR-0004). 운영체제 기본 폰트를 `Etc/Etc_001.wz` 에 담아 쓰고,
//! 찾지 못하면 건너뛴다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::process::Command;

fn system_font() -> Option<Vec<u8>> {
    let font = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/Library/Fonts/Arial.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ]
    .into_iter()
    .find_map(|path| std::fs::read(path).ok());
    // CI 에서는 꼭 있어야 한다(없으면 그림 시험이 조용히 빠진다).
    assert!(
        font.is_some() || std::env::var_os("CI").is_none(),
        "CI 에 시험 폰트가 없다"
    );
    font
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

/// 게임 패치 뒤처럼 `Mob` 이미지가 `Packs/*.ms` 에만 있어도 같은 그림을 그린다.
#[test]
fn tooltip_images_reads_mobs_from_packs() {
    let Some(font) = system_font() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let mob = corpus_builder::models_pkg1();
    let packed = corpus_builder::ms_v2_pack_from_pkg1("Mob_00000.ms", "Mob", &mob).unwrap();
    let draw = |name: &str, rel: &str, bytes: &[u8]| {
        let data = dir.path().join(name);
        for (rel, bytes) in [
            (rel, bytes),
            (
                "String/String_000.wz",
                &corpus_builder::world_strings_pkg1(),
            ),
            ("Etc/Etc_000.wz", &corpus_builder::mob_location_pkg1()),
            ("Etc/Etc_001.wz", &corpus_builder::font_etc_pkg1(&font)),
        ] {
            let path = data.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        let out = dir.path().join(format!("{name}-out"));
        let output = Command::new(env!("CARGO_BIN_EXE_wz"))
            .env("WZ_DAEMON", "off")
            .args(["tooltip-images", "--kind", "mob"])
            .arg(&data)
            .args(["Mob/8800000.img", "--out"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(output.status.success(), "{name}: {output:?}");
        std::fs::read(out.join("Mob_8800000.img.png")).unwrap()
    };
    let wz = draw("wz", "Mob/Mob_000.wz", &mob);
    assert!(wz == draw("packs", "Packs/Mob_00000.ms", &packed));
}

/// `wz easy-compare --tooltips … --old-root … --new-root …`(#174): 모은 ID 의 툴팁을
/// `<out>/<종류> 툴팁/` 에 쓴다.
#[test]
fn easy_compare_writes_tooltip_pictures_next_to_the_report() {
    let Some(font) = system_font() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let root = |name: &str, strings: Vec<u8>, mob: bool| {
        let data = dir.path().join(name);
        let mut packs = vec![
            ("String/String_000.wz", strings),
            ("Etc/Etc_000.wz", corpus_builder::mob_location_pkg1()),
            ("Etc/Etc_001.wz", corpus_builder::font_etc_pkg1(&font)),
        ];
        if mob {
            packs.push(("Mob/Mob_000.wz", corpus_builder::models_pkg1()));
        }
        for (rel, bytes) in packs {
            let path = data.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        data
    };
    let old = root("old", corpus_builder::strings_pkg1(), false);
    let new = root("new", corpus_builder::world_strings_pkg1(), true);
    let out = dir.path().join("out");
    let output = Command::new(env!("CARGO_BIN_EXE_wz"))
        .env("WZ_DAEMON", "off")
        .arg("easy-compare")
        .arg(old.join("String/String_000.wz"))
        .arg(new.join("String/String_000.wz"))
        .args(["--tooltips", "mob", "--out"])
        .arg(&out)
        .arg("--old-root")
        .arg(&old)
        .arg("--new-root")
        .arg(&new)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let png = std::fs::read(out.join("몬스터 툴팁").join("몬스터_8800000_추가.png")).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("툴팁 그림: 1개"), "{stdout}");

    // 같은 `--out` 에 다시 비교하면 지난 그림을 그대로 두고 번호 붙은 새 폴더에 쓴다.
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_wz"))
            .env("WZ_DAEMON", "off")
            .arg("easy-compare")
            .arg(old.join("String/String_000.wz"))
            .arg(new.join("String/String_000.wz"))
            .args(["--tooltips", "mob", "--out"])
            .arg(&out)
            .arg("--old-root")
            .arg(&old)
            .arg("--new-root")
            .arg(&new)
            .output()
            .unwrap()
    };
    let again = run();
    assert!(again.status.success());
    assert!(out
        .join("몬스터 툴팁_1")
        .join("몬스터_8800000_추가.png")
        .is_file());
    assert!(String::from_utf8_lossy(&again.stdout).contains("폴더: 몬스터 툴팁_1"));
    // 새 인덱스는 이번 비교의 툴팁 폴더를 가리킨다.
    let index = std::fs::read_to_string(out.join("index.html")).unwrap();
    assert!(index.contains("<a href=\"몬스터%20툴팁_1/\">"), "{index}");
    assert!(!index.contains("<a href=\"몬스터%20툴팁/\">"), "{index}");
    // 세 번째 비교 뒤에도 지난 타입 페이지는 제 툴팁 폴더를 가리킨다(인덱스만 바뀐다, #204 리뷰).
    assert!(run().status.success());
    for (page, folder) in [
        ("String.html", "몬스터%20툴팁/"),
        ("String_1.html", "몬스터%20툴팁_1/"),
        ("String_2.html", "몬스터%20툴팁_2/"),
    ] {
        let html = std::fs::read_to_string(out.join(page)).unwrap();
        assert!(
            html.contains(&format!("<a href=\"{folder}\">")),
            "{page}: {html}"
        );
    }

    // `--new-root` 없이 `--old-root` 만 주면 clap 이 막는다.
    let output = Command::new(env!("CARGO_BIN_EXE_wz"))
        .env("WZ_DAEMON", "off")
        .arg("easy-compare")
        .arg(old.join("String/String_000.wz"))
        .arg(new.join("String/String_000.wz"))
        .args(["--tooltips", "mob", "--out"])
        .arg(&out)
        .arg("--old-root")
        .arg(&old)
        .output()
        .unwrap();
    assert!(!output.status.success());
}
