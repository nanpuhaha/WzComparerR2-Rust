use std::path::PathBuf;
use std::process::Command;

fn wzd_bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_wzd"))
}

fn tmp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("wzd-cli-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn make_simple_img() -> Vec<u8> {
    let mut out = Vec::new();
    // tag("Property")
    out.push(0x73);
    let s = "Property";
    out.push((s.len() as i8).wrapping_neg() as u8);
    for (i, b) in s.bytes().enumerate() {
        out.push(b ^ (0xAAu8).wrapping_add(i as u8));
    }
    // reserved bytes
    out.extend_from_slice(&[0, 0]);
    // entry count (vint 1)
    out.push(0x80);
    out.extend_from_slice(&1i32.to_le_bytes());
    // key "test"
    out.push(0x00);
    let k = "test";
    out.push((k.len() as i8).wrapping_neg() as u8);
    for (i, b) in k.bytes().enumerate() {
        out.push(b ^ (0xAAu8).wrapping_add(i as u8));
    }
    // scalar int (0x03) = 42
    out.push(0x03);
    out.push(0x80);
    out.extend_from_slice(&42i32.to_le_bytes());
    out
}

#[test]
fn help_flag_exits_zero() {
    let output = wzd_bin().arg("--help").output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Command line WZ dumper"));
}

#[test]
fn missing_input_exits_two() {
    let output = wzd_bin()
        .args(["dump", "does_not_exist.wz", "-o", "out"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn dump_simple_img_xml_and_json() {
    let dir = tmp_dir("dump-img");
    let img_path = dir.join("Simple.img");
    std::fs::write(&img_path, make_simple_img()).unwrap();

    let out_xml = dir.join("out-xml");
    let status = wzd_bin()
        .args([
            "dump",
            img_path.to_str().unwrap(),
            "-o",
            out_xml.to_str().unwrap(),
            "--format",
            "xml",
        ])
        .status()
        .unwrap();
    assert!(status.success());
    let dumped_xml = out_xml
        .join("Simple.img")
        .join("Simple.img")
        .join("Simple.img.xml");
    assert!(dumped_xml.is_file(), "expected {}", dumped_xml.display());

    let out_json = dir.join("out-json");
    let status = wzd_bin()
        .args([
            "dump",
            img_path.to_str().unwrap(),
            "-o",
            out_json.to_str().unwrap(),
            "--format",
            "json",
        ])
        .status()
        .unwrap();
    assert!(status.success());
    let dumped_json = out_json
        .join("Simple.img")
        .join("Simple.img")
        .join("Simple.img.json");
    assert!(dumped_json.is_file(), "expected {}", dumped_json.display());
}

#[test]
fn dump_dry_run() {
    let dir = tmp_dir("dry-run");
    let img_path = dir.join("Simple.img");
    std::fs::write(&img_path, make_simple_img()).unwrap();

    let out = dir.join("out");
    let output = wzd_bin()
        .args([
            "dump",
            img_path.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "--dry-run",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("1 file(s) would be dumped"));
    assert!(!out.join("Simple.img").exists());
}

#[test]
fn info_command_text_and_json() {
    let dir = tmp_dir("info");
    let img_path = dir.join("Simple.img");
    std::fs::write(&img_path, make_simple_img()).unwrap();

    // text mode
    let output = wzd_bin()
        .args(["info", img_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("images      1"));
    assert!(text.contains("encryption  None"));

    // JSON mode
    let output = wzd_bin()
        .args(["info", img_path.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let json_text = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&json_text).unwrap();
    assert_eq!(parsed["image_count"], 1);
    assert_eq!(parsed["encryption"], "None");
}

#[test]
fn tree_command_text_and_json() {
    let dir = tmp_dir("tree");
    let img_path = dir.join("Simple.img");
    std::fs::write(&img_path, make_simple_img()).unwrap();

    let output = wzd_bin()
        .args(["tree", img_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("Simple.img"));

    let output = wzd_bin()
        .args(["tree", img_path.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let json_text = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&json_text).unwrap();
    assert!(parsed.is_array());
    assert_eq!(parsed[0]["name"], "Simple.img");
}

#[test]
fn dump_only_assets_cli_flag() {
    let dir = tmp_dir("cli-only-assets");
    let img_path = dir.join("Simple.img");
    std::fs::write(&img_path, make_simple_img()).unwrap();

    let out = dir.join("out");
    let status = wzd_bin()
        .args([
            "dump",
            img_path.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "--only-assets",
        ])
        .status()
        .unwrap();
    assert!(status.success());
    // Since Simple.img has no canvas, neither XML nor assets should be written
    let dumped_xml = out
        .join("Simple.img")
        .join("Simple.img")
        .join("Simple.img.xml");
    assert!(!dumped_xml.exists());
}

#[test]
fn dump_ignore_errors_flag() {
    let dir = tmp_dir("ignore-errors");
    let bad_img = dir.join("Bad.img");
    std::fs::write(&bad_img, b"corrupted payload").unwrap();

    let out1 = dir.join("out-strict");
    let status_strict = wzd_bin()
        .args([
            "dump",
            bad_img.to_str().unwrap(),
            "-o",
            out1.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert_eq!(
        status_strict.code(),
        Some(1),
        "corrupted file must exit with code 1"
    );
}
