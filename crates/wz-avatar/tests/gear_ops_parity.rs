//! `Gear.Upgrade` / `Gear.CombineProperties` / `Gear.Clone` 을 실제 C# 실행과
//! 대조한다.
//!
//! fixture 는 `tools/csharp-worldmap` 의 `gearupgrade` / `gearcombine` /
//! `gearclone` 모드로 캡처했다.
//!
//! - `gear_upgrade_expected.json`: 실제 스크롤 12종 × 실제 장비 41,120개 ×
//!   count 1/2/5 = **1,480,320 케이스**의 파일별 SHA-256 + 샘플 40행
//! - `gear_combine_expected.json`: 실제 `Props`/`PropsV5` 41,120개 결합
//!   파일별 SHA-256 + 합성 34케이스(모든 조합 키/object 타입/오류)
//! - `gear_clone_expected.json`: 기능별 장비 5개의 Clone 후 수정 프로브
//!
//! # Clone 의 의도된 차이
//!
//! 원본 `Clone()` 은 `MemberwiseClone` 뒤 `Props`/`Options`/`Additions` 만
//! 새로 만들고 `VariableStat`/`StandardProps`/`ReqSpecJobs`/`Levels` 등은
//! 참조를 공유한다. Rust 는 값 타입 모델이라 참조 공유를 표현하지 않는다
//! (`docs/parity-inventory.md`). fixture 의 `kind: "alias"` 프로브가 그 차이를
//! 기록하며, 아래 테스트는 **복제본 쪽 값은 C# 과 같고 원본은 바뀌지 않는다**는
//! 것을 확인한다.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use wz_avatar::addition::Addition;
use wz_avatar::chara_node::child;
use wz_avatar::{
    combine_properties, combine_properties_object, is_v5_support_prop_type, AdditionType,
    CombinePropertiesError, Gear, GearDeps, GearLevelInfo, PropValue,
};
use wz_core::image::Node;
use wz_core::WzArchive;
use wz_db::gear_prop::GearPropType;
use wz_db::potential::PotentialOption;

const FS: char = '\u{1f}';
const RS: char = '\u{1e}';

fn data_root() -> Option<PathBuf> {
    std::env::var_os("WZ_DATA_ROOT").map(PathBuf::from)
}

fn fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("fixture 를 읽을 수 없습니다: {}", path.display()));
    serde_json::from_str(&text).expect("fixture JSON 파싱 실패")
}

struct ArchiveEntry {
    archive: WzArchive,
    offsets: HashMap<String, u64>,
    order: Vec<String>,
}

/// `Character/**/*_NNN.wz` 를 상대 경로로 인덱싱한다 (C# `GearFiles` 와 같은 규칙).
fn gear_wz_index(root: &Path) -> HashMap<String, PathBuf> {
    let mut out = HashMap::new();
    fn walk(root: &Path, dir: &Path, out: &mut HashMap<String, PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().and_then(|n| n.to_str()) != Some("_Canvas") {
                    walk(root, &path, out);
                }
            } else if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                let is_split = name.len() > 8
                    && name.ends_with(".wz")
                    && name.as_bytes()[name.len() - 7] == b'_'
                    && name[name.len() - 6..name.len() - 4]
                        .bytes()
                        .all(|b| b.is_ascii_digit());
                if is_split {
                    let relative = path
                        .strip_prefix(root)
                        .expect("root 하위")
                        .to_string_lossy()
                        .replace('\\', "/");
                    out.insert(relative, path);
                }
            }
        }
    }
    walk(root, &root.join("Character"), &mut out);
    out
}

fn open_entry(path: &Path) -> ArchiveEntry {
    let archive = WzArchive::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let tree = archive.read_tree().unwrap();
    let mut offsets = HashMap::new();
    let mut order = Vec::new();
    for entry in &tree.root.entries {
        let Some(name) = entry.name.as_deref() else {
            continue;
        };
        let Some(offset) = entry.offset else { continue };
        offsets.insert(name.to_string(), offset);
        order.push(name.to_string());
    }
    ArchiveEntry {
        archive,
        offsets,
        order,
    }
}

fn load_image(entry: &ArchiveEntry, image: &str) -> Node {
    let offset = *entry
        .offsets
        .get(image)
        .unwrap_or_else(|| panic!("{image} 이 없습니다"));
    let mut node = entry.archive.parse_image_at(offset).unwrap();
    node.name = Arc::from(image);
    node
}

fn load_image_from_file(path: &Path, image: &str) -> Node {
    let entry = open_entry(path);
    load_image(&entry, image)
}

fn push_value(out: &mut String, value: i64) {
    out.push_str(&value.to_string());
    out.push(FS);
}

fn props_json(props: &BTreeMap<GearPropType, i32>) -> Value {
    json!(props
        .iter()
        .map(|(prop, value)| json!([prop.value(), value]))
        .collect::<Vec<_>>())
}

fn object_value_json(prop: GearPropType, value: PropValue) -> Value {
    match value {
        PropValue::Int(v) => json!([prop.value(), "int", v]),
        PropValue::Float(v) => json!([prop.value(), "float", f64::from(v)]),
        PropValue::Double(v) => json!([prop.value(), "double", v]),
    }
}

fn gear_signature(gear: &Gear) -> String {
    let mut out = String::new();
    push_value(&mut out, i64::from(gear.scroll_up));
    let has_tuc = gear.props.get(&GearPropType(200)).copied();
    push_value(&mut out, i64::from(has_tuc.is_some()));
    push_value(&mut out, i64::from(has_tuc.unwrap_or(0)));
    for (prop, value) in &gear.props {
        push_value(&mut out, i64::from(prop.value()));
        push_value(&mut out, i64::from(*value));
    }
    out
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn gear_upgrade_matches_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let expected = fixture("gear_upgrade_expected.json");
    let counts: Vec<i32> = expected["counts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_i64().unwrap() as i32)
        .collect();
    assert_eq!(counts, vec![1, 2, 5]);

    // 스크롤 12종을 실제 WZ 에서 다시 읽고 fixture 의 info 와 맞춘다.
    let scrolls_json = expected["scrolls"].as_array().unwrap();
    assert_eq!(scrolls_json.len(), 12);
    let mut scrolls: Vec<(i32, Node)> = Vec::new();
    let mut scroll_archives: HashMap<String, ArchiveEntry> = HashMap::new();
    for scroll in scrolls_json {
        let file = scroll["file"].as_str().unwrap();
        let image_name = scroll["image"].as_str().unwrap();
        let id = scroll["id"].as_i64().unwrap() as i32;
        let archive = scroll_archives
            .entry(file.to_string())
            .or_insert_with(|| open_entry(&root.join(file)));
        let image = load_image(archive, image_name);
        let item = image
            .object_children()
            .iter()
            .find(|node| node.name.trim().parse::<i32>() == Ok(id))
            .unwrap_or_else(|| panic!("{file}/{image_name}/{id} 없음"));
        let info = child(item, "info").unwrap_or_else(|| panic!("{id} info 없음"));
        let want: Vec<(i64, i64)> = scroll["info"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| (row[0].as_i64().unwrap(), row[2].as_i64().unwrap()))
            .collect();
        let got: Vec<(i64, i64)> = info
            .object_children()
            .iter()
            .filter_map(|sub| {
                if sub.name.trim().parse::<i32>().is_ok() {
                    return None;
                }
                let prop = GearPropType::parse_ci(&sub.name)?;
                if prop.value() >= 100 {
                    return None;
                }
                let value = wz_avatar::chara_node::get_value_i32(Some(sub), 0);
                Some((i64::from(prop.value()), i64::from(value)))
            })
            .collect();
        assert_eq!(got, want, "{file}/{image_name}/{id} info");
        scrolls.push((id, info.clone()));
    }

    let index = gear_wz_index(&root);
    let rows = expected["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 24);
    let samples = expected["samples"].as_array().unwrap();
    let mut sample_cursor = 0usize;
    let mut global_cases = 0u64;
    let mut total_gears = 0u64;
    let mut total_cases = 0u64;

    for row in rows {
        let relative = row["file"].as_str().unwrap();
        let path = index
            .get(relative)
            .unwrap_or_else(|| panic!("{relative} WZ 파일 없음"));
        let entry = open_entry(path);
        let mut hasher = Sha256::new();
        let mut signature = String::new();
        let mut gears = 0u64;
        let mut cases = 0u64;
        for image_name in &entry.order {
            let image = load_image(&entry, image_name);
            let Some(gear) = Gear::create_from_node(&image, &[], &image, &GearDeps::default())
            else {
                continue;
            };
            gears += 1;
            total_gears += 1;
            // Clone 은 `gear_clone_matches_csharp` 가 따로 검증한다. 여기서는
            // 장비마다 한 번만 복제하고 `Props`/`ScrollUp` 만 되돌려 재사용한다.
            let mut work = gear.clone();
            for (scroll_id, info) in &scrolls {
                for count in &counts {
                    work.props = gear.props.clone();
                    work.scroll_up = gear.scroll_up;
                    work.upgrade(info, *count);
                    signature.clear();
                    signature.push_str(&gear_signature(&work));
                    hasher.update(signature.as_bytes());
                    hasher.update([RS as u8]);

                    if global_cases.is_multiple_of(997) && sample_cursor < samples.len() {
                        let want = &samples[sample_cursor];
                        let has_tuc = work.props.get(&GearPropType(200)).copied();
                        let got = json!({
                            "file": relative,
                            "image": image_name,
                            "scroll": scroll_id,
                            "count": count,
                            "scroll_up": work.scroll_up,
                            "has_tuc": has_tuc.is_some(),
                            "tuc": has_tuc.unwrap_or(0),
                            "props": props_json(&work.props),
                        });
                        assert_eq!(&got, want, "{relative}/{image_name} 샘플");
                        sample_cursor += 1;
                    }
                    cases += 1;
                    global_cases += 1;
                }
            }
        }
        total_cases += cases;
        assert_eq!(row["gears"].as_u64().unwrap(), gears, "{relative} 장비 수");
        assert_eq!(
            row["cases"].as_u64().unwrap(),
            cases,
            "{relative} 케이스 수"
        );
        assert_eq!(
            hex(&hasher.finalize()),
            row["sha256"].as_str().unwrap(),
            "{relative} 해시"
        );
    }
    assert_eq!(sample_cursor, samples.len(), "샘플을 모두 확인해야 한다");
    assert_eq!(
        total_gears,
        expected["total_gears"].as_u64().unwrap(),
        "전체 장비 수"
    );
    assert_eq!(
        total_cases,
        expected["total_cases"].as_u64().unwrap(),
        "전체 케이스 수"
    );
    // 스크롤 × 장비 × count. 장비 수는 게임 패치마다 바뀐다(#222).
    assert_eq!(
        total_cases,
        total_gears * (scrolls.len() * counts.len()) as u64
    );
}

fn prop_value_of(kind: &str, value: &Value) -> PropValue {
    match kind {
        "int" => PropValue::Int(value.as_i64().unwrap() as i32),
        "float" => PropValue::Float(value.as_f64().unwrap() as f32),
        other => panic!("알 수 없는 값 타입: {other}"),
    }
}

#[test]
fn gear_combine_matches_csharp() {
    let expected = fixture("gear_combine_expected.json");

    // 합성 케이스 — 모든 조합 키/값 타입/오류.
    let mut int_cases = 0usize;
    let mut object_cases = 0usize;
    for case in expected["cases"].as_array().unwrap() {
        let id = case["id"].as_str().unwrap();
        let input = case["input"].as_array().unwrap();
        let want_error = case["error"].as_str();
        match case["kind"].as_str().unwrap() {
            "int" => {
                let mut props = BTreeMap::new();
                for pair in input {
                    props.insert(
                        GearPropType(pair[0].as_i64().unwrap() as i32),
                        pair[1].as_i64().unwrap() as i32,
                    );
                }
                let got = combine_properties(&props);
                assert!(want_error.is_none(), "{id}: int 케이스는 실패할 수 없다");
                let got: Vec<Value> = got
                    .iter()
                    .map(|(prop, value)| json!([prop.value(), value]))
                    .collect();
                assert_eq!(Value::Array(got), case["output"], "{id}");
                int_cases += 1;
            }
            "object" => {
                let props: Vec<(GearPropType, PropValue)> = input
                    .iter()
                    .map(|row| {
                        (
                            GearPropType(row[0].as_i64().unwrap() as i32),
                            prop_value_of(row[1].as_str().unwrap(), &row[2]),
                        )
                    })
                    .collect();
                match combine_properties_object(&props) {
                    Ok(got) => {
                        assert!(
                            want_error.is_none(),
                            "{id}: Rust 는 성공했는데 C# 은 {want_error:?}"
                        );
                        let want_rows = case["output"].as_array().unwrap();
                        assert_eq!(got.len(), want_rows.len(), "{id} 행 수");
                        for (row, want_row) in got.iter().zip(want_rows) {
                            let got_row = object_value_json(row.0, row.1);
                            assert_eq!(got_row[0], want_row[0], "{id} 키");
                            assert_eq!(got_row[1], want_row[1], "{id} 타입");
                            // C# `Convert.ToDouble` 는 정수값 float 를 `2` 로 쓴다.
                            assert_eq!(
                                got_row[2].as_f64().unwrap(),
                                want_row[2].as_f64().unwrap(),
                                "{id} 값"
                            );
                        }
                    }
                    Err(error) => {
                        let want = match error {
                            CombinePropertiesError::DuplicateKey(_) => "ArgumentException",
                            CombinePropertiesError::NotInt(_) => "InvalidCastException",
                        };
                        assert_eq!(Some(want), want_error, "{id}");
                    }
                }
                object_cases += 1;
            }
            other => panic!("알 수 없는 kind: {other}"),
        }
    }
    assert_eq!(int_cases, 25);
    assert_eq!(object_cases, 9);

    // 실제 데이터 — `Props`/`PropsV5` 결합.
    let Some(root) = data_root() else {
        eprintln!("skip(real): WZ_DATA_ROOT not set");
        return;
    };
    let index = gear_wz_index(&root);
    let rows = expected["rows"].as_array().unwrap();
    let samples = expected["samples"].as_array().unwrap();
    let mut sample_cursor = 0usize;
    let mut gears = 0u64;

    for row in rows {
        let relative = row["file"].as_str().unwrap();
        let path = index
            .get(relative)
            .unwrap_or_else(|| panic!("{relative} WZ 파일 없음"));
        let entry = open_entry(path);
        let mut hasher = Sha256::new();
        let mut count = 0u64;
        let mut signature = String::new();
        for image_name in &entry.order {
            let image = load_image(&entry, image_name);
            let Some(gear) = Gear::create_from_node(&image, &[], &image, &GearDeps::default())
            else {
                continue;
            };
            count += 1;
            gears += 1;
            let combined = combine_properties(&gear.props);
            for (prop, value) in &combined {
                push_value(&mut signature, i64::from(prop.value()));
                push_value(&mut signature, i64::from(*value));
            }
            hasher.update(signature.as_bytes());
            hasher.update([RS as u8]);
            signature.clear();

            let v5: BTreeMap<GearPropType, i32> = gear
                .props
                .iter()
                .filter(|(prop, _)| is_v5_support_prop_type(**prop))
                .map(|(prop, value)| (*prop, *value))
                .collect();
            let combined_v5 = combine_properties(&v5);
            for (prop, value) in &combined_v5 {
                push_value(&mut signature, i64::from(prop.value()));
                push_value(&mut signature, i64::from(*value));
            }
            hasher.update(signature.as_bytes());
            hasher.update([RS as u8]);
            signature.clear();

            if gears.is_multiple_of(2000) && sample_cursor < samples.len() {
                let v5_json: Value = json!(v5
                    .iter()
                    .map(|(prop, value)| json!([prop.value(), value]))
                    .collect::<Vec<_>>());
                let got = json!({
                    "file": relative,
                    "image": image_name,
                    "props": props_json(&gear.props),
                    "combined": json!(combined
                        .iter()
                        .map(|(prop, value)| json!([prop.value(), value]))
                        .collect::<Vec<_>>()),
                    "props_v5": v5_json,
                    "combined_v5": json!(combined_v5
                        .iter()
                        .map(|(prop, value)| json!([prop.value(), value]))
                        .collect::<Vec<_>>()),
                });
                assert_eq!(
                    &got, &samples[sample_cursor],
                    "{relative}/{image_name} 샘플"
                );
                sample_cursor += 1;
            }
        }
        assert_eq!(row["count"].as_u64().unwrap(), count, "{relative} 수");
        assert_eq!(
            hex(&hasher.finalize()),
            row["sha256"].as_str().unwrap(),
            "{relative} 해시"
        );
    }
    assert_eq!(sample_cursor, samples.len(), "샘플을 모두 확인해야 한다");
    // 장비 수는 게임 패치마다 바뀌므로 C# 이 센 값과만 맞춘다(#222).
    assert_eq!(gears, expected["gears"].as_u64().unwrap());
}

/// fixture 의 `"copy"` 프로브는 C# 과 같은 값을, `"alias"` 프로브는 문서화된
/// 차이(복제본 쪽 값만 같고 원본은 그대로)를 확인한다.
#[test]
fn gear_clone_matches_csharp() {
    let Some(root) = data_root() else {
        eprintln!("skip: WZ_DATA_ROOT not set");
        return;
    };
    let expected = fixture("gear_clone_expected.json");
    let deps = GearDeps::load(&root);
    let cases = expected["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 5);

    let mut copy_probes = 0usize;
    let mut alias_probes = 0usize;
    for case in cases {
        let file = case["file"].as_str().unwrap();
        let image_name = case["image"].as_str().unwrap();
        let image = load_image_from_file(&root.join(file), image_name);
        let mut gear = Gear::create_from_node(&image, &[], &image, &deps)
            .unwrap_or_else(|| panic!("{file}/{image_name}"));
        let mut probes = case["probes"].as_array().unwrap().iter();
        assert_eq!(
            case["additions"].as_u64().unwrap() as usize,
            gear.additions.len()
        );

        // snapshot_equal
        let clone = gear.clone();
        let probe = probes.next().unwrap();
        assert_eq!(probe["name"], "snapshot_equal");
        assert_eq!(probe["clone"].as_bool().unwrap(), clone == gear);

        // clone_props_write / original_props_write
        let base = gear.props.get(&GearPropType(3)).copied().unwrap_or(0);
        let mut clone = gear.clone();
        clone.props.insert(GearPropType(3), base + 5);
        let probe = probes.next().unwrap();
        assert_eq!(probe["name"], "clone_props_write");
        assert_eq!(probe["original"].as_i64().unwrap(), i64::from(base));
        assert_eq!(probe["clone"].as_i64().unwrap(), i64::from(base + 5));
        gear.props.insert(GearPropType(3), base + 7);
        let probe = probes.next().unwrap();
        assert_eq!(probe["name"], "original_props_write");
        assert_eq!(probe["original"].as_i64().unwrap(), i64::from(base + 7));
        assert_eq!(probe["clone"].as_i64().unwrap(), i64::from(base + 5));

        // clone_additions_add
        let additions_before = gear.additions.len();
        clone.additions.push(Addition {
            addition_type: Some(AdditionType::Boss),
            con_type: None,
            con_value: Vec::new(),
            props: BTreeMap::new(),
        });
        let probe = probes.next().unwrap();
        assert_eq!(probe["name"], "clone_additions_add");
        assert_eq!(
            probe["original"].as_u64().unwrap() as usize,
            additions_before
        );
        assert_eq!(
            probe["clone"].as_u64().unwrap() as usize,
            additions_before + 1
        );

        // clone_options_slot
        clone.options[0] = Some(PotentialOption {
            code: 0,
            option_type: 0,
            req_level: 0,
            weight: 0,
            summary: None,
            props: Default::default(),
        });
        let probe = probes.next().unwrap();
        assert_eq!(probe["name"], "clone_options_slot");
        assert_eq!(
            probe["original"].as_i64().unwrap(),
            i64::from(gear.options[0].is_some())
        );
        assert_eq!(probe["clone"].as_i64().unwrap(), 1);

        // clone_levels_add — C# 은 Levels 리스트를 공유한다 (`alias`).
        if let Some(levels) = gear.levels.as_ref() {
            let before = levels.len();
            clone
                .levels
                .as_mut()
                .unwrap()
                .push(GearLevelInfo::default());
            let probe = probes.next().unwrap();
            assert_eq!(probe["name"], "clone_levels_add");
            assert_eq!(probe["kind"], "alias");
            // 복제본은 늘어난다.
            assert_eq!(probe["clone"].as_u64().unwrap() as usize, before + 1);
            // 원본은 그대로다 — C# 은 공유하므로 C# 원본도 늘어난다.
            assert_eq!(gear.levels.as_ref().map(Vec::len), Some(before));
            assert_eq!(probe["original"].as_u64().unwrap() as usize, before + 1);
            alias_probes += 1;
        }

        // clone_star
        let star = gear.star;
        clone.star = star + 1;
        let probe = probes.next().unwrap();
        assert_eq!(probe["name"], "clone_star");
        assert_eq!(probe["original"].as_i64().unwrap(), i64::from(star));
        assert_eq!(probe["clone"].as_i64().unwrap(), i64::from(star + 1));

        // clone_variable_stat — C# 은 공유(`alias`), Rust 는 값 복제.
        let var_base = gear
            .variable_stat
            .get(&GearPropType(3))
            .copied()
            .map(|value| value as i64)
            .unwrap_or(0);
        let var_next = gear
            .variable_stat
            .get(&GearPropType(3))
            .copied()
            .unwrap_or(0.0)
            + 1.0;
        clone.variable_stat.insert(GearPropType(3), var_next);
        let probe = probes.next().unwrap();
        assert_eq!(probe["name"], "clone_variable_stat");
        assert_eq!(probe["kind"], "alias");
        // 복제본 쪽 값은 C# 과 같다.
        assert_eq!(
            probe["clone"].as_i64().unwrap(),
            clone.variable_stat[&GearPropType(3)] as i64
        );
        // 원본은 바뀌지 않는다 — C# 은 공유하므로 바뀐다.
        assert_eq!(
            gear.variable_stat
                .get(&GearPropType(3))
                .copied()
                .map(|value| value as i64)
                .unwrap_or(0),
            var_base
        );
        assert_eq!(probe["original"].as_i64().unwrap(), var_base + 1);
        alias_probes += 1;

        // clone_standard_props — 위와 같다.
        let probe = probes.next().unwrap();
        assert_eq!(probe["name"], "clone_standard_props");
        assert_eq!(probe["kind"], "alias");
        let standard = gear.standard_props.as_ref().unwrap();
        let std_base = standard.get(&GearPropType(3)).copied().unwrap_or(0);
        clone
            .standard_props
            .as_mut()
            .unwrap()
            .insert(GearPropType(3), std_base + 1);
        assert_eq!(
            clone
                .standard_props
                .as_ref()
                .unwrap()
                .get(&GearPropType(3))
                .copied()
                .unwrap_or(0),
            probe["clone"].as_i64().unwrap() as i32
        );
        assert_eq!(
            gear.standard_props
                .as_ref()
                .unwrap()
                .get(&GearPropType(3))
                .copied()
                .unwrap_or(0),
            std_base
        );
        assert_eq!(probe["original"].as_i64().unwrap(), i64::from(std_base + 1));
        alias_probes += 1;

        assert!(probes.next().is_none(), "프로브를 모두 확인해야 한다");
        copy_probes += 6;
    }
    assert_eq!(copy_probes, 30);
    assert_eq!(alias_probes, 11);
}
