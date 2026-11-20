use std::path::PathBuf;
use std::process::Command;

fn wzd_bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_wzd"))
}

fn sample_wz() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("samples")
        .join("Sample.wz")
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
fn missing_input_argument_auto_detects_or_exits_two() {
    let output = wzd_bin()
        .env("MAPLE_DATA_PATH", "/does/not/exist/maple/data")
        .args(["info"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("default MapleStory Data path not found"));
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
fn directory_dry_run_uses_core_recursive_plan_and_shows_companions() {
    let dir = tmp_dir("directory-dry-run-plan");
    let mob_dir = dir.join("Mob");
    let deep_ms_dir = dir.join("Skill").join("Client");
    let depth_five_dir = dir.join("d1").join("d2").join("d3").join("d4").join("d5");
    let depth_six_dir = depth_five_dir.join("d6");
    let packs_dir = dir.join("Packs");
    std::fs::create_dir_all(&mob_dir).unwrap();
    std::fs::create_dir_all(&deep_ms_dir).unwrap();
    std::fs::create_dir_all(&depth_five_dir).unwrap();
    std::fs::create_dir_all(&depth_six_dir).unwrap();
    std::fs::create_dir_all(&packs_dir).unwrap();

    let main_inputs = [
        dir.join("Base.wz"),
        dir.join("Preview.img"),
        mob_dir.join("Mob.wz"),
        deep_ms_dir.join("Skill.ms"),
        depth_five_dir.join("Voice.mn"),
        depth_six_dir.join("TooDeep.img"),
        mob_dir.join("Mob_000.wz"),
        packs_dir.join("Mob_pack.ms"),
    ];
    for path in &main_inputs {
        std::fs::write(path, []).unwrap();
    }
    std::fs::write(mob_dir.join("Mob.ini"), "LastWzIndex=0").unwrap();

    let plan = wz_core::plan_inputs(&dir).unwrap();
    let planned_paths: Vec<_> = plan.inputs.iter().map(|input| input.path.clone()).collect();
    assert!(planned_paths.contains(&depth_five_dir.join("Voice.mn")));
    assert!(!planned_paths.contains(&depth_six_dir.join("TooDeep.img")));
    assert!(!planned_paths.contains(&mob_dir.join("Mob_000.wz")));
    assert!(!planned_paths.contains(&packs_dir.join("Mob_pack.ms")));

    let out = dir.join("out");
    for extra in [vec!["--dry-run"], vec!["--dry-run", "--assets"]] {
        let merged_mode = extra.len() == 2;
        let mut args = vec!["dump", dir.to_str().unwrap(), "-o", out.to_str().unwrap()];
        args.extend(extra.iter().copied());
        let output = wzd_bin().args(args).output().unwrap();
        assert!(output.status.success());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains(&format!("{} ", plan.inputs.len())));
        let mut listed: Vec<_> = stdout
            .lines()
            .filter_map(|line| line.strip_prefix("  "))
            .filter(|line| !line.starts_with("  "))
            .map(PathBuf::from)
            .collect();
        let mut expected = planned_paths.clone();
        listed.sort();
        expected.sort();
        assert_eq!(listed, expected, "stdout: {stdout}");
        assert!(stdout.contains("Mob_000.wz"));
        assert!(stdout.contains("Mob_pack.ms"));
        assert!(!stdout.contains("TooDeep.img"));
        if merged_mode {
            assert!(stdout.contains("merged and dumped"));
        }
    }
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

    // Multi-file directory containing both valid and corrupt files
    let multi_dir = dir.join("inputs");
    std::fs::create_dir_all(&multi_dir).unwrap();
    std::fs::write(multi_dir.join("Good.img"), make_simple_img()).unwrap();
    std::fs::write(multi_dir.join("Corrupt.img"), b"corrupted payload").unwrap();

    // Reference dump of the valid file alone for byte-exact parity verification
    let out_ref = dir.join("out-ref");
    let status_ref = wzd_bin()
        .args([
            "dump",
            multi_dir.join("Good.img").to_str().unwrap(),
            "-o",
            out_ref.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(status_ref.success());
    let ref_dumped = out_ref
        .join("Good.img")
        .join("Good.img")
        .join("Good.img.xml");
    assert!(ref_dumped.is_file());

    let out_strict = dir.join("out-multi-strict");
    let status = wzd_bin()
        .args([
            "dump",
            multi_dir.to_str().unwrap(),
            "-o",
            out_strict.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert_eq!(
        status.code(),
        Some(1),
        "strict mode must fail if any input fails"
    );

    let out_isolated = dir.join("out-multi-isolated");
    let status = wzd_bin()
        .args([
            "dump",
            multi_dir.to_str().unwrap(),
            "-o",
            out_isolated.to_str().unwrap(),
            "--ignore-errors",
        ])
        .status()
        .unwrap();
    assert!(
        status.success(),
        "--ignore-errors must isolate failure and exit zero"
    );
    let good_dumped = out_isolated
        .join("Good.img")
        .join("Good.img")
        .join("Good.img.xml");
    assert!(
        good_dumped.is_file(),
        "valid file must be dumped despite sibling error"
    );

    // Parity assertion: error-isolated dump produces byte-exact identical output to reference dump
    let ref_xml = std::fs::read(&ref_dumped).unwrap();
    let isolated_xml = std::fs::read(&good_dumped).unwrap();
    assert_eq!(
        ref_xml, isolated_xml,
        "error-isolated dump must produce byte-exact identical output to reference dump"
    );
}

#[test]
fn dump_full_vs_selective_filter_parity() {
    let sample_wz = sample_wz();
    assert!(sample_wz.is_file(), "samples/Sample.wz must exist");

    let dir = tmp_dir("filter-parity");
    let out_full = dir.join("out-full");
    let out_sel = dir.join("out-sel");

    // Full dump
    let status_full = wzd_bin()
        .args([
            "dump",
            sample_wz.to_str().unwrap(),
            "-o",
            out_full.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(status_full.success());

    let full_flat_xml = out_full
        .join("Sample.wz")
        .join("Sample.wz")
        .join("Flat.img.xml");
    let full_100_xml = out_full
        .join("Sample.wz")
        .join("Sample.wz")
        .join("Item")
        .join("100.img.xml");
    assert!(full_flat_xml.is_file());
    assert!(full_100_xml.is_file());

    // Selective dump with filter "Flat*"
    let status_sel = wzd_bin()
        .args([
            "dump",
            sample_wz.to_str().unwrap(),
            "-o",
            out_sel.to_str().unwrap(),
            "--filter",
            "Flat*",
        ])
        .status()
        .unwrap();
    assert!(status_sel.success());

    let sel_flat_xml = out_sel
        .join("Sample.wz")
        .join("Sample.wz")
        .join("Flat.img.xml");
    let sel_100_xml = out_sel
        .join("Sample.wz")
        .join("Sample.wz")
        .join("Item")
        .join("100.img.xml");
    assert!(sel_flat_xml.is_file());
    assert!(
        !sel_100_xml.exists(),
        "filtered-out image must not be dumped"
    );

    // Parity assertion: the XML produced by selective dump is byte-for-byte identical to full dump
    let full_content = std::fs::read(&full_flat_xml).unwrap();
    let sel_content = std::fs::read(&sel_flat_xml).unwrap();
    assert_eq!(
        full_content, sel_content,
        "selective dump must produce byte-exact identical output to full dump"
    );
}

#[test]
fn dump_skip_canvas_and_skip_sound_options() {
    let sample_wz = sample_wz();
    assert!(sample_wz.is_file(), "samples/Sample.wz must exist");

    let dir = tmp_dir("skips");
    let out_assets = dir.join("out-assets");
    let out_skip_canvas = dir.join("out-skip-canvas");
    let out_skip_sound = dir.join("out-skip-sound");

    // Full asset dump (-a)
    let status = wzd_bin()
        .args([
            "dump",
            sample_wz.to_str().unwrap(),
            "-o",
            out_assets.to_str().unwrap(),
            "-a",
        ])
        .status()
        .unwrap();
    assert!(status.success());
    let icon_png = out_assets
        .join("Sample.wz")
        .join("Sample.wz")
        .join("Flat.img")
        .join("Flat.img")
        .join("icon.png");
    let beep_wav = out_assets
        .join("Sample.wz")
        .join("Sample.wz")
        .join("Flat.img")
        .join("beep.wav");
    assert!(
        icon_png.is_file(),
        "full asset dump must extract canvas PNG"
    );
    assert!(beep_wav.is_file(), "full asset dump must extract sound WAV");

    // Dump with --skip-canvas
    let status = wzd_bin()
        .args([
            "dump",
            sample_wz.to_str().unwrap(),
            "-o",
            out_skip_canvas.to_str().unwrap(),
            "-a",
            "--skip-canvas",
        ])
        .status()
        .unwrap();
    assert!(status.success());
    let icon_png_skipped = out_skip_canvas
        .join("Sample.wz")
        .join("Sample.wz")
        .join("Flat.img")
        .join("Flat.img")
        .join("icon.png");
    let beep_wav_kept = out_skip_canvas
        .join("Sample.wz")
        .join("Sample.wz")
        .join("Flat.img")
        .join("beep.wav");
    assert!(
        !icon_png_skipped.exists(),
        "--skip-canvas must skip canvas PNGs"
    );
    assert!(
        beep_wav_kept.is_file(),
        "--skip-canvas must still extract sound WAVs"
    );

    // Dump with --skip-sound
    let status = wzd_bin()
        .args([
            "dump",
            sample_wz.to_str().unwrap(),
            "-o",
            out_skip_sound.to_str().unwrap(),
            "-a",
            "--skip-sound",
        ])
        .status()
        .unwrap();
    assert!(status.success());
    let icon_png_kept = out_skip_sound
        .join("Sample.wz")
        .join("Sample.wz")
        .join("Flat.img")
        .join("Flat.img")
        .join("icon.png");
    let beep_wav_skipped = out_skip_sound
        .join("Sample.wz")
        .join("Sample.wz")
        .join("Flat.img")
        .join("beep.wav");
    assert!(
        icon_png_kept.is_file(),
        "--skip-sound must still extract canvas PNGs"
    );
    assert!(
        !beep_wav_skipped.exists(),
        "--skip-sound must skip sound WAVs"
    );
}

#[test]
fn dump_asset_layout_flag_flat_and_one_level() {
    let sample_wz = sample_wz();
    assert!(sample_wz.is_file(), "samples/Sample.wz must exist");

    let dir = tmp_dir("asset-layout");
    let out_default = dir.join("out-default");
    let out_flat = dir.join("out-flat");

    // default is one-level
    let status = wzd_bin()
        .args([
            "dump",
            sample_wz.to_str().unwrap(),
            "-o",
            out_default.to_str().unwrap(),
            "-a",
        ])
        .status()
        .unwrap();
    assert!(status.success());

    // explicit flag: flat
    let status = wzd_bin()
        .args([
            "dump",
            sample_wz.to_str().unwrap(),
            "-o",
            out_flat.to_str().unwrap(),
            "-a",
            "--asset-layout",
            "flat",
        ])
        .status()
        .unwrap();
    assert!(status.success());

    // one-level (default): canvas in a sub-folder keeps one directory level
    let one_level_icon = out_default
        .join("Sample.wz")
        .join("Sample.wz")
        .join("Flat.img")
        .join("Flat.img")
        .join("icon.png");
    assert!(
        one_level_icon.is_file(),
        "one-level layout must extract {}",
        one_level_icon.display()
    );

    // flat: same canvas, dotted filename directly under the .img folder
    let flat_icon = out_flat
        .join("Sample.wz")
        .join("Sample.wz")
        .join("Flat.img")
        .join("Flat.img.icon.png");
    assert!(
        flat_icon.is_file(),
        "flat layout must extract {}",
        flat_icon.display()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_wzd_audit_command_markdown() {
    let output = wzd_bin()
        .args(["audit", sample_wz().to_str().unwrap()])
        .output()
        .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("# WZ Real Data Compatibility Audit Report"));
    assert!(stdout.contains("PASS (Clean)"));
}

#[test]
fn test_wzd_audit_command_json() {
    let output = wzd_bin()
        .args(["audit", sample_wz().to_str().unwrap(), "--format", "json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let json: serde_json::Value = serde_json::from_str(&stdout).expect("valid json output");
    assert_eq!(json["archives_scanned"], 1);
    assert_eq!(json["archives_failed"], 0);
    assert_eq!(json["images_failed"], 0);
    assert_eq!(json["canvas_failures"], 0);
}

#[test]
fn test_wzd_audit_command_file_output() {
    let dir = tmp_dir("audit-out");
    let report_file = dir.join("report.txt");
    let status = wzd_bin()
        .args([
            "audit",
            sample_wz().to_str().unwrap(),
            "--format",
            "text",
            "-o",
            report_file.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(status.success());
    assert!(report_file.is_file());
    let text = std::fs::read_to_string(&report_file).unwrap();
    assert!(text.contains("Status: CLEAN"));
    let _ = std::fs::remove_dir_all(&dir);
}
