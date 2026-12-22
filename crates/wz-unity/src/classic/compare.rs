//! 원본 `Comparer/UnityFileComparer`: 두 Classic World 데이터의 차이(#152).
//!
//! Unity 이미지에는 WZ 처럼 크기·체크섬이 없어 실제 내용으로 비교한다.
//! - WZJS 이미지: 오브젝트 바이트가 같으면 같다(원본 `UnityEntryPayloadEquals`). 다르면
//!   트리를 이름으로 맞춰 마디마다 값을 비교한다.
//! - 캔버스: 기본은 원본 `CompareCanvasReferences` 처럼 지역판 목록으로, `pixels` 면 지역판마다
//!   그림 픽셀로 비교한다(원본 `WzPngComparison.Pixel`). 픽셀 비교는 WZJS 가 같아도 시트가
//!   바뀌었을 수 있으므로 바이트가 같아도 캔버스를 다시 본다.
//! - TextAsset: 원문 바이트.
//! - 소리 묶음: 조각마다 채널·주파수·`Length`·자원 위치·크기(원본 AudioClip 비교)와 묶음 설명.
//! - WZJS 벡터는 원본처럼 좌표를 반올림한 정수로, NaN 끼리는 같다고 본다.
//!
//! 원본의 HTML 보고서와 툴팁 모으기(`EasyComparer.Unity`)는 아직 옮기지 않았다.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::source::{ClassicSource, SoundClip};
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
    compare_cancellable(old, new, options, &|| false)
}

/// [`compare`] 과 같되 이미지마다, 캔버스 지역판마다 `is_cancelled` 를 보고 참이면 거기서 멈춘다
/// (돌려준 목록은 그때까지의 것이다. 부르는 쪽이 취소를 다시 확인한다).
///
/// # Errors
///
/// 지금은 오류를 쓰지 않는다(이미지마다 `error` 에 적는다).
pub fn compare_cancellable(
    old: &ClassicSource,
    new: &ClassicSource,
    options: CompareOptions,
    is_cancelled: &dyn Fn() -> bool,
) -> Result<Vec<ImageChange>> {
    compare_summary(old, new, options, usize::MAX, is_cancelled).map(|s| s.changes)
}

/// [`compare_summary`] 결과: 종류별 이미지 수는 전부 세고, 내용은 앞 `max_images` 개만 둔다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompareSummary {
    pub changes: Vec<ImageChange>,
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
    /// 이미지 변화가 `max_images` 에서 잘렸는지.
    pub truncated: bool,
}

/// [`compare_cancellable`] 과 같되 이미지 변화는 앞 `max_images` 개만 메모리에 둔다(수는 다 센다).
///
/// # Errors
///
/// 지금은 오류를 쓰지 않는다(이미지마다 `error` 에 적는다).
pub fn compare_summary(
    old: &ClassicSource,
    new: &ClassicSource,
    options: CompareOptions,
    max_images: usize,
    is_cancelled: &dyn Fn() -> bool,
) -> Result<CompareSummary> {
    let old_keys = image_keys(old);
    let new_keys = image_keys(new);
    let keys: BTreeSet<&String> = old_keys.keys().chain(new_keys.keys()).collect();
    let run = Run {
        is_cancelled,
        changed_sheets: changed_sheets(old, new),
    };
    let mut out = CompareSummary::default();
    for key in keys {
        if is_cancelled() {
            break;
        }
        let change = match (old_keys.get(key), new_keys.get(key)) {
            (Some(&c), None) => Some(whole(key, ChangeKind::Removed, c)),
            (None, Some(&c)) => Some(whole(key, ChangeKind::Added, c)),
            (Some(_), Some(_)) => compare_key(old, new, key, options, &run),
            (None, None) => None,
        };
        let Some(change) = change else {
            continue;
        };
        match change.kind {
            ChangeKind::Added => out.added += 1,
            ChangeKind::Removed => out.removed += 1,
            ChangeKind::Changed => out.changed += 1,
        }
        if out.changes.len() < max_images {
            out.changes.push(change);
        } else {
            out.truncated = true;
        }
    }
    Ok(out)
}

/// 두 쪽에 다 있는 열쇠. WZJS·TextAsset 등 항목과 소리 묶음을 따로 보고 합친다
/// (한쪽에만 항목이나 묶음이 있어도 어느 방향으로든 같은 차이가 나온다).
fn compare_key(
    old: &ClassicSource,
    new: &ClassicSource,
    key: &str,
    options: CompareOptions,
    run: &Run<'_>,
) -> Option<ImageChange> {
    let class = |s: &ClassicSource| s.catalog().entries.get(key).map(|l| l.class_id);
    let entry = match (class(old), class(new)) {
        (Some(oc), Some(nc)) => compare_image(old, new, key, oc, nc, options, run),
        (Some(c), None) => Some(one_sided_entry(key, ChangeKind::Removed, c, options)),
        (None, Some(c)) => Some(one_sided_entry(key, ChangeKind::Added, c, options)),
        (None, None) => None,
    };
    let has_group =
        old.catalog().sound.group(key).is_some() || new.catalog().sound.group(key).is_some();
    // 소리 묶음에 들어가기 전에도 취소를 본다(묶음 안에서는 조각마다 본다).
    let sound = if has_group && !(run.is_cancelled)() {
        compare_sound_group(old, new, key, options, run.is_cancelled)
    } else {
        None
    };
    merge_changes(entry, sound, options.max_node_changes)
}

/// 열쇠는 두 쪽에 있지만(소리 묶음 등) 항목은 한쪽에만 있다: 뿌리 마디 하나로 적는다.
fn one_sided_entry(
    key: &str,
    kind: ChangeKind,
    class: i32,
    options: CompareOptions,
) -> ImageChange {
    let mut collector = Collector::new(options.max_node_changes);
    let name = Some(content_name(class).to_string());
    let (old, new) = match kind {
        ChangeKind::Removed => (name, None),
        _ => (None, name),
    };
    collector.push(String::new(), kind, old, new);
    let mut change = whole(key, ChangeKind::Changed, class);
    change.nodes = collector.changes;
    change.truncated = collector.truncated;
    change
}

/// 같은 열쇠의 두 변화(WZJS 와 소리 묶음)를 하나로. 합친 마디 수도 상한을 지킨다.
fn merge_changes(
    a: Option<ImageChange>,
    b: Option<ImageChange>,
    limit: usize,
) -> Option<ImageChange> {
    match (a, b) {
        (Some(mut a), Some(b)) => {
            a.nodes.extend(b.nodes);
            a.truncated |= b.truncated;
            if a.nodes.len() > limit {
                a.nodes.truncate(limit);
                a.truncated = true;
            }
            a.error = a.error.or(b.error);
            Some(a)
        }
        (a, b) => a.or(b),
    }
}

/// 소리 묶음만 따로 비교한다(옛·새 어느 쪽엔 묶음이 없으면 조각이 모두 더해지거나 빠진다).
fn compare_sound_group(
    old: &ClassicSource,
    new: &ClassicSource,
    key: &str,
    options: CompareOptions,
    is_cancelled: &dyn Fn() -> bool,
) -> Option<ImageChange> {
    let mut collector = Collector::new(options.max_node_changes);
    let mut change = whole(key, ChangeKind::Changed, class_id::AUDIO_CLIP);
    // 읽다 실패해도 이미 찾은 조각 변화와 잘림 표시는 남긴다.
    if let Err(e) = compare_sound_clips(old, new, key, is_cancelled, &mut collector) {
        change.error = Some(e.to_string());
    }
    if collector.changes.is_empty() && !collector.truncated && change.error.is_none() {
        return None;
    }
    change.nodes = collector.changes;
    change.truncated = collector.truncated;
    Some(change)
}

/// 한 번 비교하는 동안 함께 쓰는 것.
struct Run<'a> {
    is_cancelled: &'a dyn Fn() -> bool,
    /// 지역판 목록이 달라진 시트 열쇠.
    changed_sheets: Vec<String>,
}

impl Run<'_> {
    /// 이 이미지의 캔버스가 달라진 시트를 후보로 쓸 수 있는지(렌더러의 시트 후보 규칙:
    /// `이미지/안`, `부모/안`, `이미지`).
    fn may_touch_sheets(&self, image_key: &str) -> bool {
        let own = format!("{image_key}/");
        let parent = image_key.rfind('/').map(|i| &image_key[..=i]);
        self.changed_sheets.iter().any(|k| {
            k == image_key || k.starts_with(&own) || parent.is_some_and(|p| k.starts_with(p))
        })
    }
}

/// 두 쪽에서 지역판 목록이 다른 시트 열쇠.
fn changed_sheets(old: &ClassicSource, new: &ClassicSource) -> Vec<String> {
    let regions = |s: &ClassicSource| -> BTreeMap<String, BTreeSet<String>> {
        s.catalog()
            .image
            .sheets_by_path
            .iter()
            .map(|(k, v)| (k.clone(), v.keys().cloned().collect()))
            .collect()
    };
    let (a, b) = (regions(old), regions(new));
    a.keys()
        .chain(b.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|k| a.get(*k) != b.get(*k))
        .cloned()
        .collect()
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
    run: &Run<'_>,
) -> Option<ImageChange> {
    let mut change = whole(key, ChangeKind::Changed, new_class);
    let mut collector = Collector::new(options.max_node_changes);
    if old_class != new_class {
        // 종류가 바뀐 것도 마디 하나로 센다(상한을 지킨다).
        collector.push(
            String::new(),
            ChangeKind::Changed,
            Some(content_name(old_class).into()),
            Some(content_name(new_class).into()),
        );
        change.nodes = collector.changes;
        change.truncated = collector.truncated;
        return Some(change);
    }
    // 소리 묶음은 `compare_key` 가 따로 본다. 묶음에 들지 않은 AudioClip 항목은 바이트로.
    let result = match new_class {
        class_id::MONO_BEHAVIOUR => compare_wzjs(old, new, key, options, run, &mut collector),
        _ => compare_bytes(old, new, key, &mut collector),
    };
    if let Err(e) = result {
        change.error = Some(e.to_string());
        return Some(change);
    }
    // 상한 0 이면 마디는 하나도 없지만 잘렸다는 표시가 남는다. 그때도 바뀐 이미지로 낸다.
    if collector.changes.is_empty() && !collector.truncated && collector.error.is_none() {
        return None;
    }
    change.nodes = collector.changes;
    change.truncated = collector.truncated;
    change.error = collector.error;
    Some(change)
}

struct Collector {
    changes: Vec<NodeChange>,
    limit: usize,
    truncated: bool,
    /// 비교하다 만난 첫 읽기 오류(캔버스 픽셀 등).
    error: Option<String>,
}

impl Collector {
    fn new(limit: usize) -> Self {
        Self {
            changes: Vec::new(),
            limit,
            truncated: false,
            error: None,
        }
    }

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
    run: &Run<'_>,
    out: &mut Collector,
) -> Result<()> {
    // 픽셀 비교는 바이트가 같아도 트리를 걷는다(바이트를 읽을 까닭이 없다).
    // 바이트가 같아도 지역판 시트가 늘거나 줄었으면 캔버스 지역판 목록은 바뀐다.
    if !options.pixels
        && !run.may_touch_sheets(key)
        && entry_bytes(old, key)? == entry_bytes(new, key)?
    {
        return Ok(());
    }
    let a = old.tree(key)?;
    let b = new.tree(key)?;
    let mut cx = TreeCx {
        old,
        new,
        key,
        pixels: options.pixels,
        is_cancelled: run.is_cancelled,
        out,
    };
    // 뿌리 자체가 값이나 캔버스일 수 있으니 뿌리부터 비교한다.
    diff_node(&mut cx, "", &a, &b);
    Ok(())
}

struct TreeCx<'a> {
    old: &'a ClassicSource,
    new: &'a ClassicSource,
    key: &'a str,
    pixels: bool,
    is_cancelled: &'a dyn Fn() -> bool,
    out: &'a mut Collector,
}

fn join(base: &str, name: &str) -> String {
    if base.is_empty() {
        name.to_string()
    } else {
        format!("{base}/{name}")
    }
}

/// 이름 → 첫 자식(`WzjsNode::child` 와 같은 규칙). 형제가 많아도 한 번만 훑는다.
fn by_name(node: &WzjsNode) -> HashMap<&str, &WzjsNode> {
    let mut map = HashMap::with_capacity(node.children.len());
    for c in &node.children {
        map.entry(c.name.as_str()).or_insert(c);
    }
    map
}

fn diff_children(cx: &mut TreeCx<'_>, path: &str, a: &WzjsNode, b: &WzjsNode) {
    let ia = by_name(a);
    let ib = by_name(b);
    // 원래 순서를 살리려고 새 쪽 순서, 그다음 옛 쪽에만 있는 것.
    let order = b
        .children
        .iter()
        .chain(&a.children)
        .map(|c| c.name.as_str());
    let mut seen = HashSet::new();
    for name in order {
        if !seen.insert(name) {
            continue;
        }
        let child = join(path, name);
        match (ia.get(name).copied(), ib.get(name).copied()) {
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

/// 원본처럼 값을 비교한다: 벡터는 좌표를 `Math.Round`(짝수 쪽 반올림)한 정수로,
/// 실수는 둘 다 NaN 이면 같다.
fn same_value(a: &WzjsValue, b: &WzjsValue) -> bool {
    fn same_f64(x: f64, y: f64) -> bool {
        x == y || (x.is_nan() && y.is_nan())
    }
    match (a, b) {
        (WzjsValue::Float(x), WzjsValue::Float(y)) => same_f64(f64::from(*x), f64::from(*y)),
        (WzjsValue::Double(x), WzjsValue::Double(y)) => same_f64(*x, *y),
        (WzjsValue::Vector(ax, ay), WzjsValue::Vector(bx, by)) => {
            let r = |v: f32| f64::from(v).round_ties_even();
            same_f64(r(*ax), r(*bx)) && same_f64(r(*ay), r(*by))
        }
        _ => a == b,
    }
}

fn diff_node(cx: &mut TreeCx<'_>, path: &str, a: &WzjsNode, b: &WzjsNode) {
    if !same_value(&a.value, &b.value) && !(a.is_canvas() && b.is_canvas()) {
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
    }
    if !cx.pixels {
        return;
    }
    // 목록이 달라도 두 쪽에 다 있는 지역판은 픽셀까지 본다(순서는 옛 목록대로).
    let regions: Vec<Option<&str>> = if ra.is_empty() && rb.is_empty() {
        vec![None]
    } else {
        let in_new: HashSet<&str> = rb.iter().map(String::as_str).collect();
        ra.iter()
            .map(String::as_str)
            .filter(|r| in_new.contains(r))
            .map(Some)
            .collect()
    };
    for region in regions {
        if (cx.is_cancelled)() {
            return;
        }
        let (a, b) = match (cx.old.image(&full, region), cx.new.image(&full, region)) {
            (Ok(a), Ok(b)) => (a, b),
            (Err(e), _) | (_, Err(e)) => {
                if cx.out.error.is_none() {
                    cx.out.error = Some(format!("{inner}: {e}"));
                }
                continue;
            }
        };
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

fn compare_sound_clips(
    old: &ClassicSource,
    new: &ClassicSource,
    key: &str,
    is_cancelled: &dyn Fn() -> bool,
    out: &mut Collector,
) -> Result<()> {
    // 원본 `UnityFileComparer.CompareData` 의 AudioClip 비교: 채널·주파수·`Length`(반올림 전
    // 값을 `==` 로)·자원 위치·크기. 오디오 본문은 비교하지 않는다. 보이는 문자열은 바뀐 조각만 만든다.
    fn same(a: &SoundClip, b: &SoundClip) -> bool {
        a.channels == b.channels
            && a.frequency == b.frequency
            && a.length == b.length
            && a.resource_offset == b.resource_offset
            && a.resource_size == b.resource_size
    }
    fn shown(c: &SoundClip) -> Option<String> {
        Some(format!(
            "{}ch {}Hz {}s @{} {}B",
            c.channels, c.frequency, c.length, c.resource_offset, c.resource_size
        ))
    }
    let names = |s: &ClassicSource| -> BTreeSet<String> {
        s.catalog()
            .sound
            .group(key)
            .map(|g| g.clips.keys().cloned().collect())
            .unwrap_or_default()
    };
    let (na, nb) = (names(old), names(new));
    for name in na.union(&nb) {
        // 조각마다 AudioClip 을 읽으므로 그 앞에서 취소를 본다.
        if is_cancelled() {
            return Ok(());
        }
        let a = if na.contains(name) {
            old.sound_clip(key, name)?
        } else {
            None
        };
        let b = if nb.contains(name) {
            new.sound_clip(key, name)?
        } else {
            None
        };
        match (&a, &b) {
            (Some(x), None) => out.push(name.clone(), ChangeKind::Removed, shown(x), None),
            (None, Some(y)) => out.push(name.clone(), ChangeKind::Added, None, shown(y)),
            (Some(x), Some(y)) if !same(x, y) => {
                out.push(name.clone(), ChangeKind::Changed, shown(x), shown(y));
            }
            _ => {}
        }
    }
    // 묶음 설명(MonoBehaviour WZJS)은 entries 가 아니라 묶음에 붙는다. 그 바이트도 본다.
    let meta = |s: &ClassicSource| -> Result<Option<Vec<u8>>> {
        match s.catalog().sound.group(key).and_then(|g| g.metadata) {
            Some(loc) => s.read_entry(&loc).map(Some),
            None => Ok(None),
        }
    };
    let (ma, mb) = (meta(old)?, meta(new)?);
    if ma != mb {
        let len = |v: &Option<Vec<u8>>| v.as_ref().map(|v| format!("설명 {} 바이트", v.len()));
        out.push("(설명)".into(), ChangeKind::Changed, len(&ma), len(&mb));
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
    fn root_value_is_compared() {
        use crate::wzjs::testing::{build, leaf};
        let (src, dir) = open("root", &SampleSpec::default());
        let a = crate::wzjs::parse(&build(&leaf("", WzjsValue::Int(1)))).unwrap();
        let b = crate::wzjs::parse(&build(&leaf("", WzjsValue::Int(2)))).unwrap();
        let mut out = Collector {
            changes: Vec::new(),
            limit: 10,
            truncated: false,
            error: None,
        };
        let mut cx = TreeCx {
            old: &src,
            new: &src,
            key: "Root.img",
            pixels: false,
            is_cancelled: &|| false,
            out: &mut out,
        };
        diff_node(&mut cx, "", &a, &b);
        assert_eq!(out.changes.len(), 1);
        assert_eq!(out.changes[0].path, "");
        assert_eq!(out.changes[0].old.as_deref(), Some("1"));
        assert_eq!(out.changes[0].new.as_deref(), Some("2"));
        std::fs::remove_dir_all(dir).unwrap();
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

        // 상한 0 이어도 바뀐 이미지는 남는다.
        let zero = CompareOptions {
            pixels: false,
            max_node_changes: 0,
        };
        let changes = compare(&a, &b, zero).unwrap();
        assert_eq!(changes.len(), 2);
        assert!(changes.iter().all(|c| c.nodes.is_empty() && c.truncated));
        // 처음부터 취소되면 아무것도 비교하지 않는다.
        assert!(compare_cancellable(&a, &b, zero, &|| true)
            .unwrap()
            .is_empty());

        // WZJS 바이트가 같아도 지역판 시트가 바뀌면 캔버스 지역판 목록이 바뀐다.
        let (j, dj) = open(
            "diff-jp",
            &SampleSpec {
                sheet_region: "JP",
                ..SampleSpec::default()
            },
        );
        let regions = compare(&a, &j, CompareOptions::default()).unwrap();
        assert_eq!(regions.len(), 1);
        let paths: Vec<&str> = regions[0].nodes.iter().map(|n| n.path.as_str()).collect();
        assert_eq!(paths, ["stand/0", "walk/0"]);
        assert_eq!(regions[0].nodes[0].new.as_deref(), Some("지역판 JP"));
        std::fs::remove_dir_all(dj).unwrap();

        // 같은 열쇠에 WZJS 와 소리 묶음이 함께 있으면 둘 다 본다.
        let (s1, ds1) = open(
            "snd-a",
            &SampleSpec {
                sound_json: true,
                ..SampleSpec::default()
            },
        );
        let (s2, ds2) = open(
            "snd-b",
            &SampleSpec {
                sound_json: true,
                extra_clip: true,
                ..SampleSpec::default()
            },
        );
        let sound = compare(&s1, &s2, CompareOptions::default()).unwrap();
        assert_eq!(sound.len(), 1);
        assert_eq!(sound[0].key, "Sound/Bgm00.img");
        assert_eq!(
            sound[0]
                .nodes
                .iter()
                .map(|n| (n.path.as_str(), n.kind))
                .collect::<Vec<_>>(),
            [("Extra", ChangeKind::Added)]
        );
        // WZJS 값과 조각이 함께 바뀌어도 상한 1 을 지킨다.
        let (s3, ds3) = open(
            "snd-c",
            &SampleSpec {
                sound_json: true,
                extra_clip: true,
                info: 8,
                ..SampleSpec::default()
            },
        );
        let one = CompareOptions {
            pixels: false,
            max_node_changes: 1,
        };
        let merged = compare(&s1, &s3, one).unwrap();
        let snd = merged.iter().find(|c| c.key == "Sound/Bgm00.img").unwrap();
        assert_eq!(snd.nodes.len(), 1);
        assert!(snd.truncated);
        for d in [ds1, ds2, ds3] {
            std::fs::remove_dir_all(d).unwrap();
        }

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

    #[test]
    fn sound_json_added_on_one_side_is_reported() {
        let (a, da) = open("dir-a", &SampleSpec::default());
        let (b, db) = open(
            "dir-b",
            &SampleSpec {
                sound_json: true,
                extra_clip: true,
                ..SampleSpec::default()
            },
        );
        let kinds = |changes: &[ImageChange]| {
            let snd = changes.iter().find(|c| c.key == "Sound/Bgm00.img").unwrap();
            snd.nodes
                .iter()
                .map(|n| (n.path.clone(), n.kind))
                .collect::<Vec<_>>()
        };
        let added = compare(&a, &b, CompareOptions::default()).unwrap();
        assert_eq!(
            kinds(&added),
            [
                (String::new(), ChangeKind::Added),
                ("Extra".to_string(), ChangeKind::Added)
            ]
        );
        let removed = compare(&b, &a, CompareOptions::default()).unwrap();
        assert_eq!(
            kinds(&removed),
            [
                (String::new(), ChangeKind::Removed),
                ("Extra".to_string(), ChangeKind::Removed)
            ]
        );
        for d in [da, db] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn cancelling_midway_stops_after_the_current_image() {
        let (a, da) = open("cancel-a", &SampleSpec::default());
        let (b, db) = open(
            "cancel-b",
            &SampleSpec {
                info: 8,
                data_text: b"{\"x\":1}",
                ..SampleSpec::default()
            },
        );
        let calls = std::cell::Cell::new(0);
        let cancel = || {
            calls.set(calls.get() + 1);
            calls.get() > 1
        };
        let changes = compare_cancellable(&a, &b, CompareOptions::default(), &cancel).unwrap();
        assert_eq!(changes.len(), 1, "취소 뒤 남은 이미지는 보지 않는다");
        for d in [da, db] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn vectors_round_like_csharp_and_nan_equals_nan() {
        assert!(same_value(
            &WzjsValue::Double(f64::NAN),
            &WzjsValue::Double(f64::NAN)
        ));
        let v = |x: f32, y: f32| WzjsValue::Vector(x, y);
        assert!(same_value(&v(10.25, 20.0), &v(10.375, 20.0)));
        assert!(!same_value(&v(10.75, 20.0), &v(10.25, 20.0)));
        // C# Math.Round 은 짝수로 반올림한다(10.5 → 10, 11.5 → 12).
        assert!(same_value(&v(10.5, 20.0), &v(10.0, 20.0)));
        assert!(!same_value(&v(10.5, 20.0), &v(11.0, 20.0)));
        assert!(same_value(&v(11.5, 20.0), &v(12.0, 20.0)));
    }

    #[test]
    fn clip_length_sign_of_zero_is_not_a_change() {
        let (a, da) = open(
            "zero-a",
            &SampleSpec {
                clip_length: 0.0,
                ..SampleSpec::default()
            },
        );
        let (b, db) = open(
            "zero-b",
            &SampleSpec {
                clip_length: -0.0,
                ..SampleSpec::default()
            },
        );
        assert!(compare(&a, &b, CompareOptions::default())
            .unwrap()
            .is_empty());
        for d in [da, db] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn summary_counts_past_the_image_limit() {
        let (a, da) = open("sum-a", &SampleSpec::default());
        let (b, db) = open(
            "sum-b",
            &SampleSpec {
                info: 8,
                data_text: b"{\"x\":1}",
                ..SampleSpec::default()
            },
        );
        let opts = CompareOptions::default();
        let one = compare_summary(&a, &b, opts, 1, &|| false).unwrap();
        let two = compare_summary(&a, &b, opts, 2, &|| false).unwrap();
        assert_eq!((one.changed, two.changed), (2, 2));
        assert_eq!((one.changes.len(), one.truncated), (1, true));
        assert_eq!((two.changes.len(), two.truncated), (2, false));
        for d in [da, db] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn sound_group_checks_cancel_and_keeps_errors() {
        let (a, da) = open("sg-a", &SampleSpec::default());
        let (b, db) = open(
            "sg-b",
            &SampleSpec {
                extra_clip: true,
                ..SampleSpec::default()
            },
        );
        let key = "Sound/Bgm00.img";
        let opts = CompareOptions::default();
        assert!(compare_sound_group(&a, &b, key, opts, &|| false).is_some());
        assert!(
            compare_sound_group(&a, &b, key, opts, &|| true).is_none(),
            "취소되면 조각을 읽지 않는다"
        );
        let (c, dc) = open(
            "sg-c",
            &SampleSpec {
                broken_clip: true,
                ..SampleSpec::default()
            },
        );
        let broken = compare_sound_group(&a, &c, key, opts, &|| false).unwrap();
        assert!(broken.error.is_some());
        for d in [da, db, dc] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn region_list_change_still_compares_shared_regions() {
        let (a, da) = open("isect-a", &SampleSpec::default());
        let (b, db) = open(
            "isect-b",
            &SampleSpec {
                extra_region: Some("JP"),
                corner: [1, 2, 3, 255],
                ..SampleSpec::default()
            },
        );
        let pixels = CompareOptions {
            pixels: true,
            ..CompareOptions::default()
        };
        let changes = compare(&a, &b, pixels).unwrap();
        let paths: Vec<&str> = changes[0].nodes.iter().map(|n| n.path.as_str()).collect();
        assert!(paths.contains(&"stand/0"), "{paths:?}");
        assert!(paths.contains(&"stand/0 [KR]"), "{paths:?}");
        for d in [da, db] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn clip_length_is_compared_unrounded() {
        let (a, da) = open("len-a", &SampleSpec::default());
        let (b, db) = open(
            "len-b",
            &SampleSpec {
                clip_length: 1.5004,
                ..SampleSpec::default()
            },
        );
        let changes = compare(&a, &b, CompareOptions::default()).unwrap();
        let snd = changes.iter().find(|c| c.key == "Sound/Bgm00.img").unwrap();
        assert_eq!(snd.nodes.len(), 1);
        assert_eq!(snd.nodes[0].path, "GoPicnic");
        assert_eq!(snd.nodes[0].kind, ChangeKind::Changed);
        for d in [da, db] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }
}
