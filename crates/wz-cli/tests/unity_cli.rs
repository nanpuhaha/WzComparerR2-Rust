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

#[test]
fn unity_compare_prints_changes() {
    use wz_unity::sample::{write_sample, SampleSpec};
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    write_sample(&a, &SampleSpec::default()).unwrap();
    write_sample(
        &b,
        &SampleSpec {
            info: 9,
            ..SampleSpec::default()
        },
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_wz"))
        .env("WZ_DAEMON", "off")
        .arg("unity-compare")
        .arg(&a)
        .arg(&b)
        .output()
        .unwrap();
    let text = ok(&out);
    assert_eq!(
        text,
        "추가 0 · 제거 0 · 변경 1\n~ Character/00002000.img [wzjs]\n    changed info: 7 → 9\n"
    );
}

#[test]
fn unity_compare_pixels_flag_sees_pixel_only_changes() {
    use wz_unity::sample::{write_sample, SampleSpec};
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    write_sample(&a, &SampleSpec::default()).unwrap();
    write_sample(
        &b,
        &SampleSpec {
            corner: [1, 2, 3, 255],
            ..SampleSpec::default()
        },
    )
    .unwrap();
    let run = |extra: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_wz"))
            .env("WZ_DAEMON", "off")
            .arg("unity-compare")
            .arg(&a)
            .arg(&b)
            .args(extra)
            .output()
            .unwrap();
        ok(&out)
    };
    assert_eq!(run(&[]), "추가 0 · 제거 0 · 변경 0\n");
    let text = run(&["--pixels"]);
    assert!(
        text.contains("~ Character/00002000.img [wzjs]") && text.contains("stand/0 [KR]"),
        "{text}"
    );
}

/// 가상 경로 연산(#171)이 CLI `wz call` 과 MCP 에서 Classic World 폴더를 데이터 루트로 받는다.
#[test]
fn virtual_path_ops_take_a_classic_folder_over_cli_and_mcp() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("bundles");
    wz_unity::sample::write_classic_dir(&root).unwrap();
    let input = serde_json::json!({ "root": root, "path": "Character/00002000.img/info" });
    let out = Command::new(env!("CARGO_BIN_EXE_wz"))
        .env("WZ_DAEMON", "off")
        .args(["call", "node.get", "--input", &input.to_string()])
        .output()
        .unwrap();
    let got: serde_json::Value = serde_json::from_str(&ok(&out)).unwrap();
    assert_eq!(got["node"]["value"], 7, "{got}");

    let mut child = Command::new(env!("CARGO_BIN_EXE_wz"))
        .env("WZ_DAEMON", "off")
        .args(["mcp", "--artifact-dir", "artifacts"])
        .current_dir(dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let requests = [
        serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": { "name": "wz-test", "version": "0" } } }),
        serde_json::json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        serde_json::json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
            "name": "wz_node_list",
            "arguments": { "root": root, "path": "Character/00002000.img" } } }),
    ];
    let mut listed = None;
    for request in &requests {
        writeln!(stdin, "{request}").unwrap();
        stdin.flush().unwrap();
        let Some(id) = request.get("id") else {
            continue;
        };
        loop {
            let message: serde_json::Value =
                serde_json::from_str(&lines.next().expect("응답 없이 끝났다").unwrap()).unwrap();
            if message.get("id") == Some(id) {
                if id == 2 {
                    listed = Some(message);
                }
                break;
            }
        }
    }
    drop(stdin);
    assert!(child.wait().unwrap().success());
    let listed = listed.unwrap();
    assert_ne!(listed["result"]["isError"], true, "{listed}");
    let text = listed["result"]["content"][0]["text"].as_str().unwrap();
    let body: serde_json::Value = serde_json::from_str(text).unwrap();
    let names: Vec<&str> = body["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["stand", "walk", "info"], "{body}");
}

#[test]
fn unity_easy_compare_writes_report_pages() {
    let dir = tempfile::tempdir().unwrap();
    let (old, new) = (dir.path().join("old"), dir.path().join("new"));
    wz_unity::sample::write_sample(&old, &wz_unity::sample::SampleSpec::default()).unwrap();
    wz_unity::sample::write_sample(
        &new,
        &wz_unity::sample::SampleSpec {
            info: 8,
            ..wz_unity::sample::SampleSpec::default()
        },
    )
    .unwrap();
    let report = dir.path().join("report");
    let out = Command::new(env!("CARGO_BIN_EXE_wz"))
        .env("WZ_DAEMON", "off")
        .arg("unity-easy-compare")
        .args([&old, &new])
        .arg("--out")
        .arg(&report)
        .output()
        .unwrap();
    let text = ok(&out);
    assert!(
        text.contains("Character: 변경 1 / 추가 0 / 제거 0"),
        "{text}"
    );
    for page in [
        "index.html",
        "style.css",
        "Character.html",
        "Etc.html",
        "Sound.html",
    ] {
        assert!(report.join(page).is_file(), "{page}");
    }
}
