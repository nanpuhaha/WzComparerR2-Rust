//! 두 버전의 데이터 폴더를 견줘 바뀐 대상을 종류별로 찾는다.
//!
//! 먼저 이미지마다 길이와 체크섬(디렉터리에 적힌 값)만 견주므로 이미지를 모두 읽지 않는다. 스킬이나
//! 아이템처럼 한 이미지에 여럿이 든 것만 바뀐 이미지를 읽어 대상별로 나눈다. 픽셀은 `_Canvas` 팩에
//! 따로 있으므로, 값은 그대로인데 그림만 바뀐 것도 찾는다.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crossbeam_channel::Receiver;
use wz_core::dirtree::node_type as nt;
use wz_core::image::Node;
use wz_core::WzArchive;
use wz_diff::{DiffEngine, DiffItem, DiffType, PngByteSources, PngComparison};

use crate::app_ops::AppOps;
use crate::async_io;
use crate::kinds::{Kind, KINDS};
use crate::library::{self, Key, Library, Subject};

/// 바뀐 모양.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Added,
    Changed,
    /// 값은 그대로이고 그림만 바뀌었다.
    Redrawn,
    Removed,
}

impl Mark {
    pub fn name(self) -> &'static str {
        match self {
            Self::Added => "새로 생김",
            Self::Changed => "바뀜",
            Self::Redrawn => "그림만 바뀜",
            Self::Removed => "없어짐",
        }
    }
}

/// 이미지 하나의 자리.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Spot {
    file: PathBuf,
    offset: u64,
    /// 읽지 못했을 때 보일 이름.
    name: String,
}

/// 이전과 지금의 이미지.
#[derive(Debug, Clone)]
struct Pair {
    old: Option<Spot>,
    new: Option<Spot>,
    /// 견줄 값이 같다(둘 다 없어도 같다).
    same: bool,
}

/// 이미지가 같은지 견주는 값: 길이와 체크섬.
type Stamp = (i32, i32);

/// 폴더 하나에서 읽은 이미지들: 가상 경로 → (자리, 견줄 값).
type Images = BTreeMap<String, (Spot, Stamp)>;

/// 바뀐 대상 하나.
#[derive(Clone)]
pub struct Change {
    pub kind: &'static Kind,
    pub id: i32,
    pub mark: Mark,
    /// 대상 마디의 가상 경로.
    pub path: String,
    /// 이미지 안에서 대상 마디의 경로.
    inner: String,
    /// 값이 든 이미지와 `_Canvas` 의 이미지.
    pairs: [Pair; 2],
}

impl Change {
    pub fn key(&self) -> Key {
        (self.kind.id, self.id)
    }
}

/// 폴더 둘을 견주는 동안 연 파일과 읽지 못한 것.
#[derive(Default)]
struct Files {
    open: HashMap<PathBuf, Option<Arc<WzArchive>>>,
    unread: Vec<String>,
}

impl Files {
    fn archive(&mut self, path: &Path) -> Option<Arc<WzArchive>> {
        if !self.open.contains_key(path) {
            let archive = WzArchive::open(path).ok().map(Arc::new);
            if archive.is_none() {
                self.unread.push(path.display().to_string());
            }
            self.open.insert(path.to_path_buf(), archive);
        }
        self.open.get(path).cloned().flatten()
    }

    fn image(&mut self, spot: Option<&Spot>) -> Option<Image> {
        let spot = spot?;
        let archive = self.archive(&spot.file)?;
        match archive.parse_image_at(spot.offset) {
            Ok(root) => Some(Image { archive, root }),
            Err(_) => {
                let file = spot.file.display();
                self.unread.push(format!("{file} ({})", spot.name));
                None
            }
        }
    }
}

/// 한 종류에서 바뀐 대상(ID 순서)과 읽지 못한 파일·이미지.
pub fn changes(kind: &'static Kind, old: &Path, new: &Path) -> (Vec<Change>, Vec<String>) {
    let mut files = Files::default();
    let olds = images(old, kind.area, &mut files);
    let news = images(new, kind.area, &mut files);
    let names: BTreeSet<&String> = [&olds, &news]
        .iter()
        .flat_map(|side| side.0.keys().chain(side.1.keys()))
        .collect();
    let mut out = Vec::new();
    for image in names {
        let pair = |old: &Images, new: &Images| {
            let (a, b) = (old.get(image), new.get(image));
            let same = a.map(|(_, s)| s) == b.map(|(_, s)| s);
            Pair {
                old: a.map(|(at, _)| at.clone()),
                new: b.map(|(at, _)| at.clone()),
                same,
            }
        };
        let pairs = [pair(&olds.0, &news.0), pair(&olds.1, &news.1)];
        if pairs.iter().all(|pair| pair.same) {
            continue;
        }
        let stem = image.rsplit('/').next().unwrap_or(image);
        let number = stem.trim_end_matches(".img");
        // `Item/Pet/5000000.img` 처럼 이미지 하나가 대상 하나인 것도 있다.
        let inside = kind.inside.filter(|_| number.len() < 7);
        if inside.is_none() && number.parse::<i32>().is_err() {
            continue;
        }
        for (name, mark) in members(&mut files, inside, &pairs) {
            let Ok(id) = (if name.is_empty() { number } else { &name }).parse() else {
                continue;
            };
            let inner = [inside.unwrap_or(""), name.as_str()].join("/");
            let inner = inner.trim_matches('/').to_owned();
            let path = [image.as_str(), inner.as_str()].join("/");
            out.push(Change {
                kind,
                id,
                mark,
                path: path.trim_end_matches('/').to_owned(),
                inner,
                pairs: pairs.clone(),
            });
        }
    }
    out.sort_by_key(|change| change.id);
    out.dedup_by_key(|change| change.id);
    files.unread.sort();
    files.unread.dedup();
    (out, files.unread)
}

/// 이미지에서 바뀐 대상의 이름과 바뀐 모양. 이미지 하나가 대상 하나면(`inside` 가 없으면) 이름이 비어 있다.
///
/// 견줄 값이 달라도(파일 형식이 바뀌면 모두 다르다) 내용이 같으면 바뀐 것이 아니므로 마디를 견준다.
fn members(files: &mut Files, inside: Option<&str>, pairs: &[Pair; 2]) -> Vec<(String, Mark)> {
    let [data, pixels] = pairs;
    let (old, new) = (
        files.image(data.old.as_ref()),
        files.image(data.new.as_ref()),
    );
    // 한쪽을 읽지 못했으면 생겼는지 없어졌는지도 알 수 없다.
    if old.is_some() != data.old.is_some() || new.is_some() != data.new.is_some() {
        return Vec::new();
    }
    let Some(inside) = inside else {
        let mark = match (&old, &new) {
            (None, None) => return Vec::new(),
            (None, Some(_)) => Mark::Added,
            (Some(_), None) => Mark::Removed,
            (Some(_), Some(_)) => {
                let values = !data.same && {
                    let items = compare(old.as_ref(), new.as_ref(), "");
                    match items.iter().any(is_value) {
                        true => return vec![(String::new(), Mark::Changed)],
                        false => !items.is_empty(),
                    }
                };
                if !values && (pixels.same || differences(files, pixels, "").is_empty()) {
                    return Vec::new();
                }
                Mark::Redrawn
            }
        };
        return vec![(String::new(), mark)];
    };
    let names = |image: &Option<Image>| -> BTreeSet<String> {
        let node = image.as_ref().and_then(|image| image.at(inside));
        node.map(|node| all_children(node).map(|c| c.name.to_string()).collect())
            .unwrap_or_default()
    };
    let (before, after) = (names(&old), names(&new));
    let mut found: BTreeMap<String, Mark> = BTreeMap::new();
    let mut take = |items: Vec<DiffItem>, picture: bool| {
        for item in items {
            let Some(name) = item.path.split('/').find(|s| !s.is_empty()) else {
                continue;
            };
            if !before.contains(name) || !after.contains(name) {
                continue;
            }
            let mark = if picture || !is_value(&item) {
                Mark::Redrawn
            } else {
                Mark::Changed
            };
            let kept = found.entry(name.to_owned()).or_insert(mark);
            if mark == Mark::Changed {
                *kept = mark;
            }
        }
    };
    if !data.same && old.is_some() && new.is_some() {
        take(compare(old.as_ref(), new.as_ref(), inside), false);
    }
    if !pixels.same {
        take(differences(files, pixels, inside), true);
    }
    found.extend(after.difference(&before).map(|n| (n.clone(), Mark::Added)));
    found.extend(
        before
            .difference(&after)
            .map(|n| (n.clone(), Mark::Removed)),
    );
    found.into_iter().collect()
}

/// 대상 하나의 마디에서 바뀐 것(경로는 대상 마디부터)과 읽지 못한 이미지.
pub fn details(change: &Change) -> (Vec<DiffItem>, Vec<String>) {
    let mut files = Files::default();
    let pairs = change.pairs.iter();
    let items = pairs
        .flat_map(|pair| differences(&mut files, pair, &change.inner))
        .collect();
    (items, files.unread)
}

/// 파싱한 이미지.
struct Image {
    archive: Arc<WzArchive>,
    root: Node,
}

impl Image {
    fn at(&self, inner: &str) -> Option<&Node> {
        let mut node = &self.root;
        for seg in inner.split('/').filter(|s| !s.is_empty()) {
            node = all_children(node).find(|c| c.name.as_ref() == seg)?;
        }
        Some(node)
    }
}

fn all_children(node: &Node) -> impl Iterator<Item = &Node> {
    node.children.iter().chain(node.object_children())
}

fn differences(files: &mut Files, pair: &Pair, inner: &str) -> Vec<DiffItem> {
    let (old, new) = (
        files.image(pair.old.as_ref()),
        files.image(pair.new.as_ref()),
    );
    compare(old.as_ref(), new.as_ref(), inner)
}

/// 두 이미지의 `inner` 마디를 견준다.
fn compare(old: Option<&Image>, new: Option<&Image>, inner: &str) -> Vec<DiffItem> {
    DiffEngine::diff_core_nodes_with_sources(
        old.and_then(|image| image.at(inner)),
        new.and_then(|image| image.at(inner)),
        "",
        PngComparison::SizeAndDataLength,
        PngByteSources::new(
            old.map(|image| image.archive.source()),
            new.map(|image| image.archive.source()),
        ),
    )
}

/// 그림이 어디에 있는지 적어 둔 값. 그림이 바뀌면 함께 바뀐다.
const PICTURE_REFS: [&str; 3] = ["_hash", "_outlink", "_inlink"];

/// 값이 바뀐 차이인지(그림이나 소리가 아니라).
pub fn is_value(item: &DiffItem) -> bool {
    let name = item.path.rsplit('/').next().unwrap_or_default();
    let value = item.diff_type != DiffType::Changed || item.old_value != item.new_value;
    value && !PICTURE_REFS.contains(&name)
}

/// `root` 아래 `area` 폴더의 이미지들. (값이 든 팩, `_Canvas` 팩).
fn images(root: &Path, area: &str, files: &mut Files) -> (Images, Images) {
    let (mut data, mut pixels) = (Images::new(), Images::new());
    let (base, rest) = area.split_once('/').unwrap_or((area, ""));
    folder(files, &root.join(area), area, false, &mut data, &mut pixels);
    // 한 파일짜리 옛 배치(`Mob.wz`)와, 이름이 전체 경로인 팩(`Packs/Mob_00000.ms`).
    let old = root.join(format!("{base}.wz"));
    if old.is_file() {
        file(files, &old, base, &mut |path, at, stamp| {
            let inside = path[base.len() + 1..].starts_with(rest);
            if inside {
                data.insert(path, (at, stamp));
            }
        });
    }
    let Ok(packs) = std::fs::read_dir(root.join("Packs")) else {
        return (data, pixels);
    };
    for pack in packs.flatten().map(|e| e.path()) {
        let name = pack.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !name.starts_with(base) {
            continue;
        }
        file(files, &pack, "", &mut |path, at, stamp| {
            let path = path.trim_start_matches('/').to_owned();
            if !path.starts_with(area) {
                return;
            }
            // 같은 이미지가 폴더에도 있으면 팩의 것이 이긴다(`wz_app` 의 가상 경로와 같다).
            if path.contains("/_Canvas/") {
                pixels.insert(path.replace("/_Canvas/", "/"), (at, stamp));
            } else {
                data.insert(path, (at, stamp));
            }
        });
    }
    (data, pixels)
}

fn folder(
    files: &mut Files,
    dir: &Path,
    path: &str,
    canvas: bool,
    data: &mut Images,
    pixels: &mut Images,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten().map(|e| e.path()) {
        let Some(name) = entry.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if entry.is_dir() {
            if name == "_Canvas" {
                folder(files, &entry, path, true, data, pixels);
            } else {
                folder(
                    files,
                    &entry,
                    &format!("{path}/{name}"),
                    canvas,
                    data,
                    pixels,
                );
            }
        } else if name.to_lowercase().ends_with(".wz") {
            let out: &mut Images = if canvas { pixels } else { data };
            file(files, &entry, path, &mut |path, at, stamp| {
                out.insert(path, (at, stamp));
            });
        }
    }
}

/// 파일 하나의 이미지를 모두 `add(가상 경로, 자리, 견줄 값)` 에 넘긴다.
fn file(files: &mut Files, path: &Path, prefix: &str, add: &mut impl FnMut(String, Spot, Stamp)) {
    let Some(archive) = files.archive(path) else {
        return;
    };
    let Ok(tree) = archive.read_tree() else {
        files.unread.push(path.display().to_string());
        return;
    };
    let blocks = async_io::dir_block_map(&tree);
    let mut waiting = vec![(String::new(), &tree.root)];
    while let Some((dir, block)) = waiting.pop() {
        for entry in &block.entries {
            let Some(name) = entry.name.as_deref() else {
                continue;
            };
            let at = format!("{dir}/{name}");
            if entry.node_type == nt::DIRECTORY {
                if let Some(block) = blocks.get(&at).and_then(|i| tree.blocks.get(*i)) {
                    waiting.push((at, block));
                }
            } else if name.ends_with(".img") {
                let offset = entry.offset.unwrap_or(entry.file_pos);
                let file = path.to_path_buf();
                let stamp = (entry.data_len, entry.cs32);
                let name = name.to_owned();
                add(format!("{prefix}{at}"), Spot { file, offset, name }, stamp);
            }
        }
    }
}

/// 바뀐 대상 한 줄.
#[derive(Clone)]
pub struct Row {
    pub change: Change,
    /// 이름. 없어진 것은 이전 이름표에서 찾는다.
    pub subject: Subject,
}

enum News {
    /// 이 종류를 견주기 시작했다.
    Reading(&'static Kind),
    Found(Vec<Row>, Vec<String>),
    Done,
}

/// 대상 하나에서 바뀐 것.
#[derive(Default)]
pub struct Details {
    pub loading: bool,
    pub items: Vec<DiffItem>,
    pub unread: Vec<String>,
}

/// 패치 읽기: 이전 폴더, 바뀐 것의 목록, 대상마다 바뀐 값. 읽는 일은 뒤 스레드가 한다.
#[derive(Default)]
pub struct Patch {
    /// 이전 버전의 자료실. 이름과 그림을 여기서 읽는다.
    pub old: Library,
    /// 견준 두 폴더.
    asked: Option<(PathBuf, PathBuf)>,
    rx: Option<Receiver<News>>,
    /// 지금 견주는 종류. 다 견줬으면 없다.
    pub reading: Option<&'static Kind>,
    pub rows: Vec<Row>,
    pub unread: Vec<String>,
    details: HashMap<Key, Details>,
    details_rx: Vec<Receiver<(Key, Details)>>,
}

impl Patch {
    /// 견줄 두 폴더를 맞춘다. 바뀌면 처음부터 다시 견준다. 하던 일은 결과를 보낼 곳이 없어져 멈춘다.
    pub fn compare(&mut self, ctx: &egui::Context, ops: &AppOps, new: &Path) {
        let Some(old) = self.old.root().map(Path::to_path_buf) else {
            return;
        };
        let asked = (old, new.to_path_buf());
        if self.asked.as_ref() == Some(&asked) {
            return;
        }
        let (tx, rx) = crossbeam_channel::unbounded();
        self.rx = Some(rx);
        self.rows.clear();
        self.unread.clear();
        self.details.clear();
        self.details_rx.clear();
        self.reading = KINDS.first();
        self.asked = Some(asked.clone());
        let (ops, ctx) = (ops.clone(), ctx.clone());
        std::thread::spawn(move || {
            let (old, new) = asked;
            let send = |news| {
                let sent = tx.send(news).is_ok();
                ctx.request_repaint();
                sent
            };
            for kind in KINDS {
                if !send(News::Reading(kind)) {
                    return;
                }
                let (found, unread) = changes(kind, &old, &new);
                let rows = found.into_iter().map(|change| {
                    let root = if change.mark == Mark::Removed {
                        &old
                    } else {
                        &new
                    };
                    let named = library::by_id(&ops, root, kind.id, change.id);
                    let mut subject = named.unwrap_or_else(|| library::nameless(kind, change.id));
                    subject.at = Some(change.path.clone());
                    Row { change, subject }
                });
                if !send(News::Found(rows.collect(), unread)) {
                    return;
                }
            }
            send(News::Done);
        });
    }

    /// 폴더를 다시 고른 것처럼 처음부터 견준다.
    pub fn again(&mut self) {
        self.asked = None;
    }

    /// 뒤 스레드가 보낸 것을 받는다. 매 프레임 부른다.
    pub fn poll(&mut self, ctx: &egui::Context) {
        self.old.poll(ctx);
        while let Some(Ok(news)) = self.rx.as_ref().map(Receiver::try_recv) {
            match news {
                News::Reading(kind) => self.reading = Some(kind),
                News::Found(rows, unread) => {
                    self.rows.extend(rows);
                    self.unread.extend(unread);
                }
                News::Done => {
                    self.reading = None;
                    self.rx = None;
                }
            }
        }
        let details = &mut self.details;
        self.details_rx.retain(|rx| match rx.try_recv() {
            Ok((key, found)) => {
                details.insert(key, found);
                false
            }
            Err(err) => err == crossbeam_channel::TryRecvError::Empty,
        });
    }

    pub fn find(&self, key: Key) -> Option<&Row> {
        self.rows.iter().find(|row| row.change.key() == key)
    }

    /// 대상에서 바뀐 값. 처음 부를 때 읽기 시작한다.
    pub fn details(&mut self, ctx: &egui::Context, key: Key) -> Option<&Details> {
        if !self.details.contains_key(&key) {
            let change = self.find(key)?.change.clone();
            let (tx, rx) = crossbeam_channel::bounded(1);
            self.details_rx.push(rx);
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let (items, unread) = details(&change);
                let found = Details {
                    loading: false,
                    items,
                    unread,
                };
                let _ = tx.send((key, found));
                ctx.request_repaint();
            });
            let loading = Details {
                loading: true,
                ..Details::default()
            };
            self.details.insert(key, loading);
        }
        self.details.get(&key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use corpus_builder::demo::Edition;

    fn roots() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        corpus_builder::demo::write_data_root(&old, Edition::Old).unwrap();
        corpus_builder::demo::write_data_root(&new, Edition::New).unwrap();
        (dir, old, new)
    }

    fn all(old: &Path, new: &Path) -> Vec<Change> {
        let kinds = crate::kinds::KINDS.iter();
        kinds
            .flat_map(|kind| {
                let (found, unread) = changes(kind, old, new);
                assert_eq!(unread, [""; 0]);
                found
            })
            .collect()
    }

    #[test]
    fn two_versions_give_the_changed_things_by_kind() {
        let (_dir, old, new) = roots();
        let found = all(&old, &new);
        let of = |kind: &str| -> Vec<(i32, Mark)> {
            let mine = found.iter().filter(|c| c.kind.id == kind);
            mine.map(|c| (c.id, c.mark)).collect()
        };
        assert_eq!(
            of("mob"),
            [
                (100_100, Mark::Changed),
                (100_101, Mark::Redrawn),
                (100_102, Mark::Added)
            ]
        );
        assert_eq!(of("skill"), [(1_001_005, Mark::Changed)]);
        assert_eq!(of("item"), [(2_000_000, Mark::Changed)]);
        assert_eq!(of("npc"), []);

        // 거꾸로 견주면 생긴 것이 없어진 것이 된다.
        let back = all(&new, &old);
        let gone = back.iter().find(|c| c.key() == ("mob", 100_102));
        assert_eq!(gone.map(|c| c.mark), Some(Mark::Removed));
        assert!(all(&new, &new).is_empty());
    }

    #[test]
    fn details_name_the_changed_values() {
        let (_dir, old, new) = roots();
        let found = all(&old, &new);
        let skill = found.iter().find(|c| c.key() == ("skill", 1_001_005));
        let (items, _) = details(skill.unwrap());
        let damage = items.iter().find(|i| i.path.ends_with("common/damage"));
        let damage = damage.unwrap_or_else(|| panic!("{items:?}"));
        assert_eq!(damage.old_value.as_deref(), Some("110+5*x"));
        assert_eq!(damage.new_value.as_deref(), Some("120+6*x"));
    }

    /// 읽지 못한 파일은 알리고, 그 안의 것을 없어졌다고 하지 않는다.
    #[test]
    fn unreadable_files_are_named() {
        let (_dir, old, new) = roots();
        let broken = new.join("Npc/Npc_000.wz");
        assert!(broken.is_file());
        std::fs::write(&broken, b"PKG1").unwrap();
        let npc = crate::kinds::find("npc").unwrap();
        let (_, unread) = changes(npc, &old, &new);
        assert_eq!(unread, [broken.display().to_string()]);
    }
}
