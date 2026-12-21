//! `wz export-xml`·`wz sound` 는 `node.export_xml`·`sound.export` 와 같은 `wz-app` 함수를 쓴다(#64).
//! 결과가 예전처럼 아카이브를 직접 읽어 만든 것과 같은지 본다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::process::Command;

fn wz() -> Command {
    Command::new(env!("CARGO_BIN_EXE_wz"))
}

fn run(cmd: &mut Command) -> String {
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn export_xml_writes_the_direct_conversion() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Props.wz");
    std::fs::write(&file, corpus_builder::props_pkg1()).unwrap();
    let archive = wz_core::WzArchive::open(&file).unwrap();
    let mut node = archive
        .parse_image_at(archive.find_entry_offset("canvas.img").unwrap())
        .unwrap();
    if node.name.is_empty() {
        node.name = "canvas.img".into();
    }

    for (target, include_png) in [("canvas.img", false), ("canvas", true)] {
        let out = dir.path().join(format!("{target}-{include_png}.xml"));
        let mut cmd = wz();
        cmd.arg("export-xml")
            .arg(&file)
            .arg(target)
            .arg("--out")
            .arg(&out);
        if include_png {
            cmd.arg("--include-png");
        }
        let stdout = run(&mut cmd);
        let expected = wz_image::export_node_to_xml(&node, include_png.then_some(archive.source()));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), expected, "{target}");
        assert_eq!(
            stdout,
            format!(
                "XML 저장 완료: {} ({} 바이트)\n",
                out.display(),
                expected.len()
            )
        );
    }

    // 이미지 안 노드.
    let out = dir.path().join("sub.xml");
    run(wz()
        .arg("export-xml")
        .arg(&file)
        .arg("canvas.img/canvas")
        .arg("--out")
        .arg(&out));
    let sub = node
        .object_children()
        .iter()
        .find(|c| c.name.as_ref() == "canvas")
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        wz_image::export_node_to_xml(sub, None)
    );
}

#[test]
fn sound_prints_and_writes_like_before() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Sound.wz");
    std::fs::write(&file, corpus_builder::sounds_pkg1()).unwrap();
    let archive = wz_core::WzArchive::open(&file).unwrap();
    let node = archive
        .parse_image_at(archive.find_entry_offset("Bgm.img").unwrap())
        .unwrap();
    let Some(wz_core::ImageValue::Sound(sound)) = &node.object_children()[0].value else {
        panic!("Sound_DX8 가 아니다");
    };
    let extracted = wz_core::extract_sound(archive.source(), sound).unwrap();

    let out = dir.path().join("bgm");
    let stdout = run(wz()
        .arg("sound")
        .arg(&file)
        .arg("Bgm/pcm")
        .arg("--out")
        .arg(&out));
    let written = out.with_extension("wav");
    assert_eq!(
        stdout,
        format!(
            "sound: Bgm/pcm codec={:?} ext=wav data_len={} duration_ms={} format={:?}\n저장: {} ({} bytes)\n",
            extracted.codec,
            sound.data_len,
            sound.duration,
            extracted.format,
            written.display(),
            extracted.bytes.len()
        )
    );
    assert_eq!(std::fs::read(&written).unwrap(), extracted.bytes);
}
