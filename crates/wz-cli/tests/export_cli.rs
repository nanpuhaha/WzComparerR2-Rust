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

/// `Data/Mob/Mob_000.wz`(1x1 + `_outlink`)와 `Data/Mob/_Canvas/_Canvas_000.wz`(픽셀) (#52).
fn outlink_data_root(dir: &std::path::Path) -> std::path::PathBuf {
    let data = dir.join("Data");
    let mob = data.join("Mob");
    std::fs::create_dir_all(mob.join("_Canvas")).unwrap();
    let (main, canvas) = corpus_builder::outlink_mob_pkg1();
    std::fs::write(mob.join("Mob_000.wz"), main).unwrap();
    std::fs::write(mob.join("_Canvas").join("_Canvas_000.wz"), canvas).unwrap();
    data
}

#[test]
fn export_anim_follows_outlink_and_keeps_origin_and_delay() {
    // 이슈 #52 재현: 본 팩만 열어도 `_Canvas` 의 픽셀과 본 팩의 origin·delay 로 프레임을 만든다.
    let dir = tempfile::tempdir().unwrap();
    let data = outlink_data_root(dir.path());
    let pack = data.join("Mob").join("Mob_000.wz");
    let frames = dir.path().join("frames");
    let stdout = run(wz()
        .arg("export-anim")
        .arg(&pack)
        .arg("0100100.img/move")
        .args(["--format", "frames", "--out"])
        .arg(&frames));
    assert!(stdout.contains("프레임 2개"), "{stdout}");
    let first = std::fs::read(frames.join("frame_0000.png")).unwrap();
    let image = wz_app::ops::export_png(
        &wz_app::Engine::default(),
        &data,
        "Mob/0100100.img/move/0",
        &wz_app::OpContext::new(
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            wz_app::ArtifactPolicy::new(std::env::temp_dir()),
        ),
    )
    .unwrap();
    assert_eq!((image.width, image.height), (3, 2));
    assert_eq!(first, image.bytes);

    // GIF 는 origin 을 맞춰 겹친 캔버스 크기로 나온다. 프레임 0(3x2, origin 18,26)과
    // 프레임 1(2x2, origin 17,25)을 합치면 왼쪽 -18..-15, 위 -26..-23 이라 3x3 이다.
    let gif = dir.path().join("move.gif");
    let stdout = run(wz()
        .arg("export-anim")
        .arg(&data)
        .arg("Mob/0100100.img/move")
        .arg("--out")
        .arg(&gif));
    assert!(stdout.contains("(3x3, 2프레임"), "{stdout}");
}

#[test]
fn export_png_follows_outlink() {
    let dir = tempfile::tempdir().unwrap();
    let data = outlink_data_root(dir.path());
    let out = dir.path().join("move0.png");
    let stdout = run(wz()
        .arg("export-png")
        .arg(data.join("Mob").join("Mob_000.wz"))
        .arg("0100100.img")
        .args(["--node", "move/0", "--out"])
        .arg(&out));
    assert!(stdout.contains("(3x2,"), "{stdout}");
}

/// 단독 `.img` 파일(#104): `wz tree`·`wz export-png` 가 WZ 팩 안의 같은 이미지와 같게 연다.
#[test]
fn standalone_img_opens_like_the_packed_image() {
    let dir = tempfile::tempdir().unwrap();
    let img = dir.path().join("canvas.img");
    std::fs::write(&img, corpus_builder::canvas_img_body()).unwrap();
    let pack = dir.path().join("Props.wz");
    std::fs::write(&pack, corpus_builder::props_pkg1()).unwrap();

    let tree = run(wz().arg("tree").arg(&img).arg("--json"));
    let tree: serde_json::Value = serde_json::from_str(&tree).unwrap();
    let text = tree.to_string();
    assert!(text.contains("canvas.img"), "{text}");

    let png = |file: &std::path::Path, out: &str| {
        let out = dir.path().join(out);
        run(wz()
            .arg("export-png")
            .arg(file)
            .arg("canvas.img")
            .args(["--node", "canvas", "--out"])
            .arg(&out));
        std::fs::read(out).unwrap()
    };
    assert_eq!(png(&img, "a.png"), png(&pack, "b.png"));
}

/// PNG 헤더(IHDR)의 크기.
fn png_size(bytes: &[u8]) -> (u32, u32) {
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    let be = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    (be(16), be(20))
}

/// #106: 잘라내기(시각·사각형)·출력 크기·배경·한 시점 캡처·팔레트 GIF.
#[test]
fn export_anim_clips_scales_captures_and_writes_index_gif() {
    let dir = tempfile::tempdir().unwrap();
    let data = outlink_data_root(dir.path());
    let anim = |extra: &[&str], out: &std::path::Path| {
        run(wz()
            .arg("export-anim")
            .arg(&data)
            .arg("Mob/0100100.img/move")
            .args(extra)
            .arg("--out")
            .arg(out))
    };

    // 두 프레임(180ms 씩)에서 200ms 부터면 둘째 프레임만, 2x2 를 잘라 4x4 로 늘린다.
    let frames = dir.path().join("clipped");
    let stdout = anim(
        &[
            "--format",
            "frames",
            "--start-ms",
            "200",
            "--clip=-18,-26,-16,-24",
            "--size",
            "4x4",
            "--background",
            "#00ff00",
        ],
        &frames,
    );
    assert!(stdout.contains("프레임 1개"), "{stdout}");
    let png = std::fs::read(frames.join("frame_0000.png")).unwrap();
    assert_eq!(png_size(&png), (4, 4));

    // 캡처: 190ms 의 한 장은 전체 범위(3x3)에 둘째 프레임을 그린 것이고, 같은 범위로 잘라낸
    // 프레임 폴더의 둘째 장과 같다.
    let all = dir.path().join("all");
    anim(&["--format", "frames", "--clip=-18,-26,-15,-23"], &all);
    let cap = dir.path().join("cap.png");
    let stdout = anim(&["--capture-ms", "190"], &cap);
    assert!(stdout.contains("프레임 1, 3x3"), "{stdout}");
    assert_eq!(png_size(&std::fs::read(&cap).unwrap()), (3, 3));
    assert_eq!(
        std::fs::read(&cap).unwrap(),
        std::fs::read(all.join("frame_0001.png")).unwrap()
    );

    let gif = dir.path().join("move.gif");
    let stdout = anim(&["--format", "index-gif"], &gif);
    assert!(stdout.contains("(3x3, 2프레임"), "{stdout}");
    assert!(std::fs::read(&gif).unwrap().starts_with(b"GIF89a"));

    // 잘못된 옵션은 0 이 아닌 코드로 끝난다.
    for bad in [
        &["--clip", "1,2,3"][..],
        &["--size", "4"],
        &["--background", "#12"],
        &["--start-ms", "500", "--stop-ms", "400"],
        &["--format", "webm"],
    ] {
        let out = wz()
            .arg("export-anim")
            .arg(&data)
            .arg("Mob/0100100.img/move")
            .args(bad)
            .arg("--out")
            .arg(dir.path().join("bad.gif"))
            .output()
            .unwrap();
        assert!(!out.status.success(), "{bad:?}");
    }
}

/// `.img` 를 뺀 이름을 고쳐 찾은 뒤의 오류는 "경로 없음"이 아니라 그 오류로 알린다(#239 리뷰).
#[test]
fn export_anim_reports_the_clip_error_after_adding_the_img_suffix() {
    let dir = tempfile::tempdir().unwrap();
    let data = outlink_data_root(dir.path());
    let error = |image: &str| {
        let out = wz()
            .arg("export-anim")
            .arg(data.join("Mob").join("Mob_000.wz"))
            .args([image, "--node", "move", "--start-ms", "900", "--out"])
            .arg(dir.path().join("bad.gif"))
            .output()
            .unwrap();
        assert!(!out.status.success(), "{image}");
        String::from_utf8(out.stderr).unwrap()
    };
    let short = error("0100100");
    assert!(short.contains("900ms"), "{short}");
    assert_eq!(short, error("0100100.img"));
    // 두 이름 모두 없으면 준 이름으로 알린다.
    let missing = error("nope");
    assert!(
        missing.contains("nope") && !missing.contains("nope.img"),
        "{missing}"
    );
}

/// #106: ffmpeg 에 고정 간격 BGRA 프레임을 표준 입력으로 보낸다. 진짜 ffmpeg 대신 받은 인자와
/// 입력을 적는 스크립트를 쓴다.
#[cfg(unix)]
#[test]
fn export_anim_feeds_ffmpeg_fixed_rate_bgra() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let data = outlink_data_root(dir.path());
    let fake = dir.path().join("fake-ffmpeg");
    let args_log = dir.path().join("args.txt");
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\nfor last; do :; done\ncat > \"$last\"\n",
            args_log.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = dir.path().join("move.mp4");
    let stdout = run(wz()
        .arg("export-anim")
        .arg(&data)
        .arg("Mob/0100100.img/move")
        .args(["--format", "ffmpeg", "--ffmpeg"])
        .arg(&fake)
        .arg("--out")
        .arg(&out));
    // 360ms 를 30ms 간격으로: 12장, 3x3x4 바이트씩.
    assert!(stdout.contains("12프레임, 30ms 간격"), "{stdout}");
    assert_eq!(std::fs::read(&out).unwrap().len(), 12 * 3 * 3 * 4);
    let args = std::fs::read_to_string(&args_log).unwrap();
    let args: Vec<&str> = args.lines().collect();
    for want in ["rawvideo", "bgra", "3*3", "1000/30", "pipe:0", "libx264"] {
        assert!(args.contains(&want), "{want}: {args:?}");
    }
    assert_eq!(args.last().copied(), Some(out.to_str().unwrap()));

    // 없는 실행 파일은 오류다.
    let missing = wz()
        .arg("export-anim")
        .arg(&data)
        .arg("Mob/0100100.img/move")
        .args(["--format", "ffmpeg", "--ffmpeg"])
        .arg(dir.path().join("no-such-ffmpeg"))
        .arg("--out")
        .arg(dir.path().join("x.mp4"))
        .output()
        .unwrap();
    assert!(!missing.status.success());
}
