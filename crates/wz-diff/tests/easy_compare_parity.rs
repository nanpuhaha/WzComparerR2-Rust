//! `EasyComparer` HTML 생성 C#↔Rust 바이트 대조.
//!
//! 픽스처 `fixtures/easy_compare/cases.json` 을 C# 하네스
//! (`tools/csharp-worldmap`, `easycompare` 모드)와 Rust 가 **같은 입력**으로
//! 읽고, 생성된 HTML/CSS/인덱스를 byte-for-byte 로 비교한다.
//!
//! C# 쪽은 `EasyComparer` 본문을 옮긴 참조 구현이다. 원본을 직접 호출하지
//! 못하는 이유는 `WzFileComparer` 의 `StrCmpLogicalW` P/Invoke,
//! `Wz_File` 생성자의 실제 파일 요구, `MessageBoxEx` 참조 때문이다.
//! 자세한 내용은 `tools/csharp-worldmap/EasyCompareReference.cs` 상단 주석.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Deserialize;
use wz_core::image::{SoundRef, Vec2, VideoRef};
use wz_db::{NodeValue, RawDataRef};
use wz_diff::easy_compare::{
    easy_compare_files, easy_compare_structures, EasyFile, EasyNode, EasyOptions, EasyReport,
    EasyStructure, EasyValue, FileMeta, FixedClock,
};
use wz_diff::PngComparison;

#[derive(Deserialize)]
struct Fixture {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    mode: String,
    now: String,
    new_version: i32,
    old_version: i32,
    options: OptionsJson,
    new: Side,
    old: Side,
}

#[derive(Deserialize, Default)]
struct OptionsJson {
    #[serde(default)]
    output_png: bool,
    #[serde(default)]
    output_added_img: bool,
    #[serde(default)]
    output_removed_img: bool,
    #[serde(default)]
    hash_png_file_name: bool,
    #[serde(default)]
    png_comparison: Option<String>,
    #[serde(default)]
    resolve_png_link: Option<bool>,
    #[serde(default)]
    selected_nodes_off: Vec<String>,
    #[serde(default)]
    colors: Vec<String>,
    #[serde(default)]
    os_windows: bool,
}

#[derive(Deserialize)]
struct Side {
    files: Vec<FileJson>,
}

#[derive(Deserialize)]
struct FileJson {
    #[serde(rename = "type")]
    kind: String,
    file_name: String,
    file_size: u64,
    version: i32,
    #[serde(default)]
    merged: Vec<MetaJson>,
    #[serde(default)]
    sub_files: Vec<FileJson>,
    root: NodeJson,
}

#[derive(Deserialize)]
struct MetaJson {
    file_name: String,
    file_size: u64,
    version: i32,
}

#[derive(Deserialize)]
struct NodeJson {
    name: String,
    #[serde(default)]
    value: Option<ValueJson>,
    #[serde(default)]
    link: Option<ValueJson>,
    #[serde(rename = "imageRoot", default)]
    image_root: Option<Box<NodeJson>>,
    #[serde(default)]
    children: Vec<NodeJson>,
}

#[derive(Deserialize)]
struct ValueJson {
    kind: String,
    #[serde(default)]
    value: Option<serde_json::Value>,
    #[serde(default)]
    width: i32,
    #[serde(default)]
    height: i32,
    #[serde(default)]
    len: u32,
    #[serde(default)]
    format: i32,
    #[serde(default)]
    scale: i32,
    #[serde(default)]
    x: i32,
    #[serde(default)]
    y: i32,
    #[serde(default)]
    ms: i32,
    #[serde(default)]
    points: Vec<[i32; 2]>,
    #[serde(default)]
    size: i64,
    #[serde(default)]
    checksum: i32,
    #[serde(default)]
    root: Option<Box<NodeJson>>,
}

fn sound(ms: i32, data_len: u32) -> Arc<SoundRef> {
    Arc::new(SoundRef {
        offset: 0,
        data_len,
        duration: ms,
        sound_decl: 0,
        major_type: [0; 16],
        sub_type: [0; 16],
        fixed_size_samples: false,
        temporal_compression: false,
        format_type: [0; 16],
        fmt_ex: Vec::new(),
    })
}

fn value_json(v: &ValueJson) -> Option<EasyValue> {
    let nv = match v.kind.as_str() {
        "str" => NodeValue::Str(v.value.as_ref()?.as_str()?.into()),
        "int" => NodeValue::Int(v.value.as_ref()?.as_i64()? as i32),
        "short" => NodeValue::Short(v.value.as_ref()?.as_i64()? as i16),
        "long" => NodeValue::Long(v.value.as_ref()?.as_i64()?),
        "uint" => NodeValue::Uint(v.value.as_ref()?.as_i64()? as u32),
        "float" => NodeValue::Float(v.value.as_ref()?.as_f64()? as f32),
        "double" => NodeValue::Double(v.value.as_ref()?.as_f64()?),
        "bool" => NodeValue::Bool(v.value.as_ref()?.as_bool()?),
        "null" => return None,
        "uol" => NodeValue::Uol(v.value.as_ref()?.as_str()?.into()),
        "vector" => NodeValue::Vector(Vec2 { x: v.x, y: v.y }),
        "png" => NodeValue::Canvas(wz_core::image::PngRef {
            width: v.width,
            height: v.height,
            format: v.format,
            scale: v.scale as u8,
            pages: 1,
            unknown1: 0,
            data_len: v.len,
            offset: 0,
            sub_property: None,
        }),
        "sound" => NodeValue::Sound(sound(v.ms, v.len)),
        "convex" => NodeValue::Convex(
            v.points
                .iter()
                .map(|p| Vec2 { x: p[0], y: p[1] })
                .collect::<Vec<_>>()
                .into(),
        ),
        "rawdata" => NodeValue::RawData(RawDataRef {
            offset: 0,
            len: v.len,
        }),
        "video" => NodeValue::Video(VideoRef {
            offset: 0,
            len: v.len,
            unknown: 0,
            sub_property: None,
        }),
        "image" => {
            return Some(EasyValue::Image {
                size: v.size,
                checksum: v.checksum,
            })
        }
        other => panic!("unknown value kind {other}"),
    };
    Some(EasyValue::Value(nv))
}

fn node_json(n: &NodeJson) -> EasyNode {
    let value = n.value.as_ref().and_then(value_json);
    let image_root = n
        .value
        .as_ref()
        .and_then(|v| v.root.as_deref())
        .or(n.image_root.as_deref())
        .map(|r| Box::new(node_json(r)));
    EasyNode {
        match_key: None,
        name: n.name.clone(),
        value,
        link: n.link.as_ref().map(|l| {
            Box::new(EasyNode {
                match_key: None,
                name: "__link".into(),
                value: value_json(l),
                link: None,
                image_root: None,
                children: Vec::new(),
            })
        }),
        image_root,
        children: n.children.iter().map(node_json).collect(),
    }
}

fn file_json(f: &FileJson) -> EasyFile {
    EasyFile {
        kind: f.kind.clone(),
        file_name: f.file_name.clone(),
        file_size: f.file_size,
        version: f.version,
        merged: f
            .merged
            .iter()
            .map(|m| FileMeta::new(m.file_name.clone(), m.file_size, m.version))
            .collect(),
        sub_files: f.sub_files.iter().map(file_json).collect(),
        node: node_json(&f.root),
    }
}

fn options_json(o: &OptionsJson) -> EasyOptions {
    EasyOptions {
        output_png: o.output_png,
        output_added_img: o.output_added_img,
        output_removed_img: o.output_removed_img,
        hash_png_file_name: o.hash_png_file_name,
        png_comparison: match o.png_comparison.as_deref() {
            Some("SizeOnly") => PngComparison::SizeOnly,
            _ => PngComparison::SizeAndDataLength,
        },
        resolve_png_link: o.resolve_png_link.unwrap_or(true),
        selected_nodes_off: o.selected_nodes_off.clone(),
        colors: o.colors.clone(),
        windows: o.os_windows,
        tooltips: None,
    }
}

fn expected_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("easy_compare")
}

fn collect_expected(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(root, &p, out);
            } else {
                let rel = p
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, std::fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

#[test]
fn easy_compare_html_matches_csharp_reference() {
    let fixture_path = expected_dir().join("cases.json");
    let fixture: Fixture =
        serde_json::from_slice(&std::fs::read(&fixture_path).expect("fixture json")).unwrap();
    let base = std::env::temp_dir().join(format!(
        "wz_easy_parity_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut failures = Vec::new();

    for case in &fixture.cases {
        let case_dir = base.join(&case.name);
        let _ = std::fs::remove_dir_all(&case_dir);
        let opts = options_json(&case.options);
        let clock = FixedClock(case.now.clone());
        let mut report = EasyReport::default();

        if case.mode == "structures" {
            let new = EasyStructure::new(case.new.files.iter().map(file_json).collect());
            let old = EasyStructure::new(case.old.files.iter().map(file_json).collect());
            easy_compare_structures(&new, &old, &case_dir, &mut report, &opts, &clock, None)
                .unwrap();
        } else {
            let new = file_json(&case.new.files[0]);
            let old = file_json(&case.old.files[0]);
            easy_compare_files(&new, &old, &case_dir, &mut report, &opts, &clock, None).unwrap();
        }
        let index = report.index_document(case.new_version, case.old_version);
        std::fs::write(case_dir.join("index.html"), index.as_bytes()).unwrap();

        let expected = collect_expected(&expected_dir().join("expected").join(&case.name));
        let mut actual = BTreeMap::new();
        for (rel, bytes) in collect_expected(&case_dir) {
            actual.insert(rel, bytes);
        }

        // 플랫폼 종속 표현 정규화: 크로스플랫폼 byte-for-byte 비교는
        // 1) 줄바꿈(CRLF vs LF) — 모듈 문서 "줄바꿈은 실행 플랫폼을 따른다"
        // 2) 경로 구분자(src 속성의 `\` vs `/`) — C# Path.Combine 와 동일하게
        //    MAIN_SEPARATOR 방식을 쓰는 구현을 픽스처(macOS 생성)와 대조할 때.
        // 양쪽 모두 LF + `/` 로 정규화한다.
        fn normalize(b: &[u8]) -> Vec<u8> {
            String::from_utf8_lossy(b)
                .replace("\r\n", "\n")
                .replace('\\', "/")
                .into_bytes()
        }

        for (rel, want) in &expected {
            match actual.get(rel) {
                Some(got) if normalize(got) == normalize(want) => {}
                Some(got) if got == want => {}
                Some(got) => failures.push(format!(
                    "{} / {rel}: 불일치 (expected {}B, got {}B)\n{}\n--- got ---\n{}",
                    case.name,
                    want.len(),
                    got.len(),
                    String::from_utf8_lossy(want),
                    String::from_utf8_lossy(got)
                )),
                None => failures.push(format!("{} / {rel}: 파일 없음", case.name)),
            }
        }
        for rel in actual.keys() {
            if !expected.contains_key(rel) {
                failures.push(format!("{} / {rel}: 예상에 없는 파일", case.name));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&base);

    if !failures.is_empty() {
        panic!(
            "EasyComparer HTML 대조 실패 {}건:\n\n{}",
            failures.len(),
            failures.join("\n\n")
        );
    }
}
