//! 원본 `Comparer/UnityFileComparer`: 두 Classic World 데이터의 차이(#152).
//!
//! Unity 이미지에는 WZ 처럼 크기·체크섬이 없어 실제 내용으로 비교한다.
//! - WZJS 이미지: 오브젝트 바이트가 같으면 같다(원본 `UnityEntryPayloadEquals`). 다르면
//!   트리를 이름으로 맞춰 마디마다 값을 비교한다.
//! - 캔버스: 기본은 원본 `CompareCanvasReferences` 처럼 지역판 목록으로, `pixels` 면 지역판마다
//!   그림 픽셀로 비교한다(원본 `WzPngComparison.Pixel`). 픽셀 비교는 WZJS 가 같아도 시트가
//!   바뀌었을 수 있으므로 바이트가 같아도 캔버스를 다시 본다.
//! - TextAsset: 원문 바이트.
//! - 소리 묶음: 조각마다 채널·주파수·길이·자원 크기(원본 AudioClip 비교).
//!
//! 원본의 HTML 보고서와 툴팁 모으기(`EasyComparer.Unity`)는 아직 옮기지 않았다.

use std::collections::{BTreeMap, BTreeSet};

use super::source::ClassicSource;
use crate::error::Result;
use crate::objects::class_id;
use crate::wzjs::{WzjsNode, WzjsValue};

/// 비교 설정.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompareOptions {
    /// 캔버스를 그림 픽셀로 비교한다(느리다).
    pub pixels: bool,
    /// 이미지 하나에서 모으는 마디 변화 수 상한.
    pub max_node_changes: usize,
}

impl Default for CompareOptions {
    fn default() -> Self {
        Self {
            pixels: false,
            max_node_changes: 200,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChangeKind {
    Added,
    Removed,
    Changed,
}

/// 마디 하나의 변화. 값은 보여 주기용 문자열.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeChange {
    /// 이미지 안 경로(`stand/0/origin`).
    pub path: String,
    pub kind: ChangeKind,
    pub old: Option<String>,
    pub new: Option<String>,
}

/// 이미지(논리 경로 하나)의 변화.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageChange {
    /// 논리 경로(`Character/00002000.img`, `Sound/Bgm00.img`).
    pub key: String,
    pub kind: ChangeKind,
    /// `wzjs`·`text`·`sound`·`object`.
    pub content: &'static str,
    pub nodes: Vec<NodeChange>,
    /// 마디 변화가 상한에서 잘렸는지.
    pub truncated: bool,
    /// 읽지 못해 비교하지 못했으면 그 까닭(원본은 읽기 오류를 "다름"으로 본다).
    pub error: Option<String>,
}

/// 두 데이터의 이미지별 차이(논리 경로 순).
///
/// # Errors
///
/// 지금은 이미지 하나를 읽지 못해도 멈추지 않고 그 이미지에 `error` 를 적는다. 오류는 쓰지 않는다.
pub fn compare(
    old: &ClassicSource,
    new: &ClassicSource,
    options: CompareOptions,
) -> Result<Vec<ImageChange>> {
    let old_keys = image_keys(old);
    let new_keys = image_keys(new);
    let mut out = Vec::new();
    for key in old_keys
        .keys()
        .chain(new_keys.keys())
        .collect::<BTreeSet<_>>()
    {
        let change = match (old_keys.get(key), new_keys.get(key)) {
            (Some(&c), None) => Some(whole(key, ChangeKind::Removed, c)),
            (None, Some(&c)) => Some(whole(key, ChangeKind::Added, c)),
            (Some(&oc), Some(&nc)) => compare_image(old, new, key, oc, nc, options),
            (None, None) => None,
        };
        out.extend(change);
    }
    Ok(out)
}

/// 논리 경로 → 내용 종류(색인 클래스, 소리 묶음은 83).
fn image_keys(source: &ClassicSource) -> BTreeMap<String, i32> {
    let catalog = source.catalog();
    let mut keys: BTreeMap<String, i32> = catalog
        .entries
        .iter()
        .map(|(k, l)| (k.clone(), l.class_id))
        .collect();
    for key in catalog.sound.keys() {
        keys.entry(key.to_string()).or_insert(class_id::AUDIO_CLIP);
    }
    keys
}

fn content_name(class: i32) -> &'static str {
    match class {
        class_id::MONO_BEHAVIOUR => "wzjs",
        class_id::TEXT_ASSET => "text",
        class_id::AUDIO_CLIP => "sound",
        _ => "object",
    }
}

fn whole(key: &str, kind: ChangeKind, class: i32) -> ImageChange {
    ImageChange {
        key: key.to_string(),
        kind,
        content: content_name(class),
        nodes: Vec::new(),
        truncated: false,
        error: None,
    }
}

fn compare_image(
    old: &ClassicSource,
    new: &ClassicSource,
    key: &str,
    old_class: i32,
    new_class: i32,
    options: CompareOptions,
) -> Option<ImageChange> {
    let mut change = whole(key, ChangeKind::Changed, new_class);
    if old_class != new_class {
        change.nodes.push(NodeChange {
            path: String::new(),
            kind: ChangeKind::Changed,
            old: Some(content_name(old_class).into()),
            new: Some(content_name(new_class).into()),
        });
        return Some(change);
    }
    let mut collector = Collector {
        changes: Vec::new(),
        limit: options.max_node_changes,
        truncated: false,
    };
    let result = match new_class {
        class_id::MONO_BEHAVIOUR => compare_wzjs(old, new, key, options, &mut collector),
        class_id::AUDIO_CLIP => compare_sound(old, new, key, &mut collector),
        _ => compare_bytes(old, new, key, &mut collector),
    };
    if let Err(e) = result {
        change.error = Some(e.to_string());
        return Some(change);
    }
    if collector.changes.is_empty() {
        return None;
    }
    change.nodes = collector.changes;
    change.truncated = collector.truncated;
    Some(change)
}

struct Collector {
    changes: Vec<NodeChange>,
    limit: usize,
    truncated: bool,
}

impl Collector {
    fn push(&mut self, path: String, kind: ChangeKind, old: Option<String>, new: Option<String>) {
        if self.changes.len() >= self.limit {
            self.truncated = true;
            return;
        }
        self.changes.push(NodeChange {
            path,
            kind,
            old,
            new,
        });
    }
}

fn entry_bytes(source: &ClassicSource, key: &str) -> Result<Option<Vec<u8>>> {
    match source.catalog().entries.get(key) {
        Some(loc) => source.read_entry(loc).map(Some),
        None => Ok(None),
    }
}

/// 원본은 오브젝트 바이트가 같으면 같다고 본다. 이름 같은 오브젝트(TextAsset 등)도 바이트로.
fn compare_bytes(
    old: &ClassicSource,
    new: &ClassicSource,
    key: &str,
    out: &mut Collector,
) -> Result<()> {
    let a = entry_bytes(old, key)?;
    let b = entry_bytes(new, key)?;
    if a != b {
        let len = |v: &Option<Vec<u8>>| v.as_ref().map(|v| format!("{} 바이트", v.len()));
        out.push(String::new(), ChangeKind::Changed, len(&a), len(&b));
    }
    Ok(())
}

fn compare_wzjs(
    old: &ClassicSource,
    new: &ClassicSource,
    key: &str,
    options: CompareOptions,
    out: &mut Collector,
) -> Result<()> {
    let same_bytes = entry_bytes(old, key)? == entry_bytes(new, key)?;
    if same_bytes && !options.pixels {
        return Ok(());
    }
    let a = old.tree(key)?;
    let b = new.tree(key)?;
    let mut cx = TreeCx {
        old,
        new,
        key,
        pixels: options.pixels,
        out,
    };
    diff_children(&mut cx, "", &a, &b);
    Ok(())
}

struct TreeCx<'a> {
    old: &'a ClassicSource,
    new: &'a ClassicSource,
    key: &'a str,
    pixels: bool,
    out: &'a mut Collector,
}

fn join(base: &str, name: &str) -> String {
    if base.is_empty() {
        name.to_string()
    } else {
        format!("{base}/{name}")
    }
}

fn diff_children(cx: &mut TreeCx<'_>, path: &str, a: &WzjsNode, b: &WzjsNode) {
    let names: BTreeSet<&str> = a
        .children
        .iter()
        .chain(&b.children)
        .map(|c| c.name.as_str())
        .collect();
    // 원래 순서를 살리려고 새 쪽 순서, 그다음 옛 쪽에만 있는 것.
    let mut order: Vec<&str> = b.children.iter().map(|c| c.name.as_str()).collect();
    order.extend(a.children.iter().map(|c| c.name.as_str()));
    let mut seen = BTreeSet::new();
    for name in order.into_iter().filter(|n| names.contains(n)) {
        if !seen.insert(name) {
            continue;
        }
        let child = join(path, name);
        match (a.child(name), b.child(name)) {
            (Some(x), None) => cx
                .out
                .push(child, ChangeKind::Removed, Some(show(&x.value)), None),
            (None, Some(y)) => cx
                .out
                .push(child, ChangeKind::Added, None, Some(show(&y.value))),
            (Some(x), Some(y)) => diff_node(cx, &child, x, y),
            (None, None) => {}
        }
    }
}

fn diff_node(cx: &mut TreeCx<'_>, path: &str, a: &WzjsNode, b: &WzjsNode) {
    if a.value != b.value && !(a.is_canvas() && b.is_canvas()) {
        cx.out.push(
            path.to_string(),
            ChangeKind::Changed,
            Some(show(&a.value)),
            Some(show(&b.value)),
        );
    } else if a.is_canvas() && b.is_canvas() {
        diff_canvas(cx, path);
    }
    diff_children(cx, path, a, b);
}

/// 원본 `CompareCanvasReferences`(지역판 목록) 또는 픽셀 비교.
fn diff_canvas(cx: &mut TreeCx<'_>, inner: &str) {
    let full = join(cx.key, inner);
    let ra = cx.old.image_regions(&full);
    let rb = cx.new.image_regions(&full);
    if ra != rb {
        cx.out.push(
            inner.to_string(),
            ChangeKind::Changed,
            Some(format!("지역판 {}", ra.join(","))),
            Some(format!("지역판 {}", rb.join(","))),
        );
        return;
    }
    if !cx.pixels {
        return;
    }
    let regions: Vec<Option<&str>> = if ra.is_empty() {
        vec![None]
    } else {
        ra.iter().map(|r| Some(r.as_str())).collect()
    };
    for region in regions {
        let a = cx.old.image(&full, region).ok().flatten();
        let b = cx.new.image(&full, region).ok().flatten();
        let same = match (&a, &b) {
            (Some(x), Some(y)) => x.width == y.width && x.height == y.height && x.rgba == y.rgba,
            (None, None) => true,
            _ => false,
        };
        if !same {
            let desc = |i: &Option<std::sync::Arc<crate::texture::RgbaImage>>| {
                i.as_ref().map_or_else(
                    || "그림 없음".into(),
                    |i| format!("{}x{}", i.width, i.height),
                )
            };
            let label = region.map_or_else(|| inner.to_string(), |r| format!("{inner} [{r}]"));
            cx.out
                .push(label, ChangeKind::Changed, Some(desc(&a)), Some(desc(&b)));
        }
    }
}

fn show(value: &WzjsValue) -> String {
    match value {
        WzjsValue::SubTree => "(폴더)".into(),
        WzjsValue::Canvas => "(캔버스)".into(),
        WzjsValue::U8(v) => v.to_string(),
        WzjsValue::U16(v) => v.to_string(),
        WzjsValue::Int(v) => v.to_string(),
        WzjsValue::Long(v) => v.to_string(),
        WzjsValue::Float(v) => v.to_string(),
        WzjsValue::Double(v) => v.to_string(),
        WzjsValue::String(v) => v.clone(),
        WzjsValue::Uol(v) => format!("uol:{v}"),
        WzjsValue::Vector(x, y) => format!("({x}, {y})"),
    }
}

fn compare_sound(
    old: &ClassicSource,
    new: &ClassicSource,
    key: &str,
    out: &mut Collector,
) -> Result<()> {
    let clips = |s: &ClassicSource| -> Result<BTreeMap<String, String>> {
        Ok(s.sound_clips(key)?
            .unwrap_or_default()
            .into_iter()
            .map(|c| {
                (
                    c.name,
                    format!(
                        "{}ch {}Hz {}ms {}B",
                        c.channels, c.frequency, c.duration_ms, c.resource_size
                    ),
                )
            })
            .collect())
    };
    let a = clips(old)?;
    let b = clips(new)?;
    for name in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
        match (a.get(name), b.get(name)) {
            (Some(x), None) => out.push(name.clone(), ChangeKind::Removed, Some(x.clone()), None),
            (None, Some(y)) => out.push(name.clone(), ChangeKind::Added, None, Some(y.clone())),
            (Some(x), Some(y)) if x != y => out.push(
                name.clone(),
                ChangeKind::Changed,
                Some(x.clone()),
                Some(y.clone()),
            ),
            _ => {}
        }
    }
    // 소리 묶음이 entries 에도 있으면(WZJS 설명 등) 그 바이트도 본다.
    if old.catalog().entries.contains_key(key) || new.catalog().entries.contains_key(key) {
        compare_bytes(old, new, key, out)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::{write_sample, SampleSpec};

    fn open(tag: &str, spec: &SampleSpec) -> (ClassicSource, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("wz-unity-cmp-{tag}-{}", std::process::id()));
        write_sample(&dir, spec).unwrap();
        (ClassicSource::open(&dir).unwrap(), dir)
    }

    #[test]
    fn same_data_has_no_changes() {
        let (a, da) = open("same-a", &SampleSpec::default());
        let (b, db) = open("same-b", &SampleSpec::default());
        assert!(compare(&a, &b, CompareOptions::default())
            .unwrap()
            .is_empty());
        let pixels = CompareOptions {
            pixels: true,
            ..CompareOptions::default()
        };
        assert!(compare(&a, &b, pixels).unwrap().is_empty());
        for d in [da, db] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn values_text_and_pixels_are_reported() {
        let (a, da) = open("diff-a", &SampleSpec::default());
        let (b, db) = open(
            "diff-b",
            &SampleSpec {
                info: 8,
                corner: [1, 2, 3, 255],
                data_text: b"{\"x\":1}",
                ..SampleSpec::default()
            },
        );
        let changes = compare(&a, &b, CompareOptions::default()).unwrap();
        let keys: Vec<&str> = changes.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(keys, ["Character/00002000.img", "Etc/Data"]);
        let img = &changes[0];
        assert_eq!(img.content, "wzjs");
        assert_eq!(
            img.nodes,
            [NodeChange {
                path: "info".into(),
                kind: ChangeKind::Changed,
                old: Some("7".into()),
                new: Some("8".into()),
            }],
            "픽셀 비교를 끄면 캔버스는 지역판만 본다"
        );
        assert_eq!(changes[1].content, "text");

        let pixels = CompareOptions {
            pixels: true,
            ..CompareOptions::default()
        };
        let changes = compare(&a, &b, pixels).unwrap();
        let paths: Vec<&str> = changes[0].nodes.iter().map(|n| n.path.as_str()).collect();
        assert_eq!(paths, ["stand/0 [KR]", "info"]);

        let limited = CompareOptions {
            pixels: true,
            max_node_changes: 1,
        };
        let changes = compare(&a, &b, limited).unwrap();
        assert!(changes[0].truncated);
        assert_eq!(changes[0].nodes.len(), 1);

        // 한쪽에만 있는 이미지.
        let (c, dc) = open(
            "diff-c",
            &SampleSpec {
                with_text: false,
                ..SampleSpec::default()
            },
        );
        let removed = compare(&a, &c, CompareOptions::default()).unwrap();
        assert_eq!(removed.len(), 1);
        assert_eq!(
            (removed[0].key.as_str(), removed[0].kind),
            ("Etc/Data", ChangeKind::Removed)
        );
        let added = compare(&c, &a, CompareOptions::default()).unwrap();
        assert_eq!(added[0].kind, ChangeKind::Added);
        std::fs::remove_dir_all(dc).unwrap();
        for d in [da, db] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }
}
