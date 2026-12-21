//! `wz mob-model`·`npc-model`·`map-model`·`skill-model` 은 `mob.model` 등과 같은 함수를 쓴다(#64).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::process::Command;

use serde_json::{json, Value};

fn cli(args: &[&std::ffi::OsStr]) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_wz"))
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn op(name: &str, input: Value) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_wz"))
        .args([
            "--daemon",
            "off",
            "call",
            name,
            "--input",
            &input.to_string(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn model_commands_match_the_ops() {
    let dir = tempfile::tempdir().unwrap();
    let wz = dir.path().join("Models.wz");
    std::fs::write(&wz, corpus_builder::models_pkg1()).unwrap();
    let wz_arg = wz.as_os_str();

    for (command, op_name, key, image) in [
        ("mob-model", "mob.model", "mob", "8800000.img"),
        ("npc-model", "npc.model", "npc", "1002000.img"),
        ("map-model", "map.model", "map", "100000000.img"),
    ] {
        let rows = cli(&[command.as_ref(), wz_arg, "--image".as_ref(), image.as_ref()]);
        let model = op(op_name, json!({ "root": wz, "path": image }))["model"].clone();
        assert_eq!(rows, json!([{ "image": image, key: model }]), "{command}");
    }

    // 전체 아카이브: ID 가 7자리인 이미지(몬스터·NPC 모양)만 남고 맵·스킬북은 건너뛴다(예전과 같다).
    let rows = cli(&["mob-model".as_ref(), wz_arg]);
    let images: Vec<_> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["image"].as_str().unwrap())
        .collect();
    assert_eq!(images, ["8800000.img", "1002000.img"]);

    let rows = cli(&[
        "skill-model".as_ref(),
        wz_arg,
        "--image".as_ref(),
        "100.img".as_ref(),
        "--limit".as_ref(),
        "1".as_ref(),
    ]);
    let skills = op(
        "skill.model",
        json!({ "root": wz, "path": "100.img", "limit": 1 }),
    )["skills"]
        .clone();
    assert_eq!(rows, json!([{ "image": "100.img", "skills": skills }]));
}

#[test]
fn item_and_gear_commands_match_the_ops() {
    let dir = tempfile::tempdir().unwrap();
    let wz = dir.path().join("Models.wz");
    std::fs::write(&wz, corpus_builder::models_pkg1()).unwrap();
    let wz_arg = wz.as_os_str();

    let rows = cli(&[
        "items-model".as_ref(),
        wz_arg,
        "--image".as_ref(),
        "0200.img".as_ref(),
    ]);
    let items = op("item.model", json!({ "root": wz, "path": "0200.img" }))["items"].clone();
    assert_eq!(rows, json!([{ "image": "0200.img", "items": items }]));

    let rows = cli(&[
        "gear-model".as_ref(),
        wz_arg,
        "--image".as_ref(),
        "01302000.img".as_ref(),
    ]);
    let model = op("gear.model", json!({ "root": wz, "path": "01302000.img" }))["model"].clone();
    assert_eq!(rows, json!([{ "image": "01302000.img", "gear": model }]));
}

/// `wz item-tooltip --json` 과 `item.tooltip` 은 같은 결과(경로 필드만 다르다).
#[test]
fn item_tooltip_command_matches_the_op() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("Data");
    std::fs::create_dir_all(data.join("String")).unwrap();
    std::fs::create_dir_all(data.join("Item").join("Consume")).unwrap();
    let string_wz = data.join("String").join("String_000.wz");
    let item_wz = data.join("Item").join("Consume").join("Consume_000.wz");
    std::fs::write(&string_wz, corpus_builder::item_strings_pkg1()).unwrap();
    std::fs::write(&item_wz, corpus_builder::models_pkg1()).unwrap();

    let cli_out = cli(&[
        "item-tooltip".as_ref(),
        item_wz.as_os_str(),
        "0200.img".as_ref(),
        "02000000".as_ref(),
        "--string".as_ref(),
        string_wz.as_os_str(),
        "--json".as_ref(),
    ]);
    let mut op_out = op(
        "item.tooltip",
        json!({ "root": data, "path": "Item/Consume/0200.img/02000000" }),
    );
    op_out.as_object_mut().unwrap().remove("path");
    assert_eq!(cli_out, op_out);
    assert_eq!(cli_out["name"], "Red Potion");
}
