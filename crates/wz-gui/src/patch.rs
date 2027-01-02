//! 두 버전의 데이터 폴더를 견줘 바뀐 대상을 종류별로 찾는다.
//!
//! 먼저 이미지마다 길이와 체크섬(디렉터리에 적힌 값)만 견주므로 이미지를 모두 읽지 않는다. 팩(`.ms`,
//! `.mn`)의 체크섬은 내용이 아니라 자리와 열쇠로 만든 값이라, 같으면 팩의 바이트까지 견준다. 스킬이나
//! 아이템처럼 한 이미지에 여럿이 든 것은 바뀐 이미지를 읽어 대상별로 나눈다. 픽셀은 `_Canvas` 에 따로
//! 있으므로, 값은 그대로인데 그림만 바뀐 것도 찾는다.
//!
//! 그림은 이름이 같은 이미지끼리 잇는다. 다른 이미지의 그림을 `_outlink` 로 빌려 쓰는 대상은, 빌려준 쪽의
//! 그림만 바뀌면 나오지 않는다. 그것까지 알려면 바뀌지 않은 이미지도 모두 읽어야 한다(#264).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crossbeam_channel::Receiver;
use wz_core::dirtree::{node_type as nt, DirTree};
use wz_core::image::Node;
use wz_core::WzArchive;
use wz_diff::{DiffEngine, DiffItem, DiffType, PngByteSources, PngComparison};

use crate::app_ops::AppOps;
use crate::async_io;
use crate::kinds::{Kind, KINDS};
use crate::library::{self, is_own, Key, Library, Subject};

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

/// 이미지가 같은지 먼저 견주는 값.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    len: i32,
    sum: i32,
    /// 체크섬이 내용에서 나온 것인지. 팩의 것은 아니다.
    of_content: bool,
}

/// 이미지들: 가상 경로 → (자리, 견줄 값).
type Images = BTreeMap<String, (Spot, Stamp)>;

/// 폴더 하나에서 한 종류가 든 이미지들.
#[derive(Default)]
struct Side {
    /// 값이 든 이미지.
    data: Images,
    /// `_Canvas` 의 이미지. 경로에서 `_Canvas` 는 뺐다.
    pixels: Images,
    /// 읽지 못해 무엇이 있는지 모르는 자리. (가상 경로, `_Canvas` 인지)
    blind: Vec<(String, bool)>,
}

impl Side {
    /// 이 폴더에 `image` 가 없는 까닭이 읽지 못해서일 수 있는지.
    fn may_hide(&self, image: &str, canvas: bool) -> bool {
        let mut blind = self.blind.iter();
        blind.any(|(at, only_canvas)| (canvas || !only_canvas) && under(image, at))
    }

    fn add(&mut self, area: &str, path: &str, image: (Spot, Stamp)) {
        let (path, canvas) = split_canvas(path);
        if under(&path, area) {
            let images = if canvas {
                &mut self.pixels
            } else {
                &mut self.data
            };
            images.insert(path, image);
        }
    }

    fn hide(&mut self, path: &str) {
        self.blind.push(split_canvas(path));
    }
}

/// 가상 경로 `path` 가 `dir` 이거나 그 안인지.
fn under(path: &str, dir: &str) -> bool {
    dir.is_empty() || (path.strip_prefix(dir)).is_some_and(|r| r.is_empty() || r.starts_with('/'))
}

/// 경로에서 `_Canvas` 를 뺀 것과, 있었는지.
fn split_canvas(path: &str) -> (String, bool) {
    let parts: Vec<&str> = path.split('/').filter(|part| *part != "_Canvas").collect();
    let plain = parts.join("/");
    let canvas = plain.len() != path.len();
    (plain, canvas)
}

/// 바뀐 대상 하나.
#[derive(Clone)]
pub struct Change {
    pub kind: &'static Kind,
    pub id: i32,
    pub mark: Mark,
    /// 대상 마디의 가상 경로. 없어진 것이면 이전 폴더에서의 경로다.
    pub path: String,
    /// 이전 폴더에서의 가상 경로.
    pub was: String,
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

/// 팩 하나와 그 안의 이미지 목록(읽지 못했으면 없다).
type Pack = (PathBuf, Option<Arc<DirTree>>);

/// 폴더 둘을 견주는 동안 읽은 것과 읽지 못한 것.
#[derive(Default)]
pub struct Files {
    open: HashMap<PathBuf, Option<Arc<WzArchive>>>,
    /// 데이터 폴더마다 `Packs` 의 팩들. 종류마다 다시 읽지 않는다.
    packs: HashMap<PathBuf, Vec<Pack>>,
    /// 바이트가 같은지 견준 팩의 짝.
    twins: HashMap<(PathBuf, PathBuf), bool>,
    unread: Vec<String>,
    /// 켜지면 하던 일을 그만둔다.
    stop: Arc<AtomicBool>,
}

impl Files {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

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

    /// 이전과 지금의 이미지(없는 쪽은 `None`). 한쪽이라도 읽지 못했으면 생겼는지 바뀌었는지 알 수 없으므로
    /// 아무것도 주지 않는다. 읽지 못한 것은 [`Self::unread`] 에 남는다.
    fn both(&mut self, pair: &Pair) -> Option<(Option<Image>, Option<Image>)> {
        let (old, new) = (self.image(pair.old.as_ref()), self.image(pair.new.as_ref()));
        let read = old.is_some() == pair.old.is_some() && new.is_some() == pair.new.is_some();
        read.then_some((old, new))
    }

    /// 데이터 폴더의 팩들. 앱과 같은 순서이고, 같은 이미지가 여럿이면 뒤의 것이 이긴다.
    fn packs(&mut self, root: &Path) -> Vec<Pack> {
        if let Some(packs) = self.packs.get(root) {
            return packs.clone();
        }
        let packs = match wz_core::packs::files(root) {
            Ok(files) => {
                let stop = || self.stopped();
                let trees = wz_core::packs::read_trees(&files, &stop).unwrap_or_default();
                let trees = trees.into_iter().map(|tree| tree.ok().map(Arc::new));
                files.into_iter().zip(trees).collect()
            }
            Err(_) => vec![(root.join("Packs"), None)],
        };
        self.packs.insert(root.to_path_buf(), packs.clone());
        packs
    }

    /// 두 이미지의 내용이 같은지. 체크섬은 바이트의 합이라 값 둘이 서로 바뀌어도 같으므로, 값이 든
    /// 이미지는 바이트까지 본다. 그림만 든 `_Canvas` 는 크고 압축돼 있어 체크섬을 믿는다.
    fn same(&mut self, old: &(Spot, Stamp), new: &(Spot, Stamp), canvas: bool) -> bool {
        if old.1 != new.1 {
            return false;
        }
        if canvas && old.1.of_content {
            return true;
        }
        let pair = (old.0.file.clone(), new.0.file.clone());
        let twins = *(self.twins.entry(pair)).or_insert_with(|| {
            old.0.offset == new.0.offset && same_bytes(&old.0.file, &new.0.file)
        });
        twins
            || match (self.bytes(old), self.bytes(new)) {
                (Some(old), Some(new)) => old == new,
                // 읽지 못하면 뒤에서 이미지를 읽다가 알린다.
                _ => false,
            }
    }

    /// 이미지의 풀린 바이트.
    fn bytes(&mut self, (spot, stamp): &(Spot, Stamp)) -> Option<Vec<u8>> {
        let archive = self.archive(&spot.file)?;
        let mut bytes = vec![0; usize::try_from(stamp.len).ok()?];
        archive.source().read_at(spot.offset, &mut bytes).ok()?;
        Some(bytes)
    }
}

/// 두 파일의 바이트가 모두 같은지. 읽지 못하면 다른 것으로 본다.
fn same_bytes(old: &Path, new: &Path) -> bool {
    let compare = || -> std::io::Result<bool> {
        let (mut a, mut b) = (std::fs::File::open(old)?, std::fs::File::open(new)?);
        if a.metadata()?.len() != b.metadata()?.len() {
            return Ok(false);
        }
        let (mut left, mut right) = (vec![0; 1 << 20], vec![0; 1 << 20]);
        loop {
            let n = a.read(&mut left)?;
            if n == 0 {
                return Ok(true);
            }
            b.read_exact(&mut right[..n])?;
            if left[..n] != right[..n] {
                return Ok(false);
            }
        }
    };
    compare().unwrap_or(false)
}

/// 한 종류에서 바뀐 대상(ID 순서)과 읽지 못한 파일·이미지.
pub fn changes(
    files: &mut Files,
    kind: &'static Kind,
    old: &Path,
    new: &Path,
) -> (Vec<Change>, Vec<String>) {
    let olds = images(old, kind.area, files);
    let news = images(new, kind.area, files);
    let names: BTreeSet<&String> = [&olds, &news]
        .iter()
        .flat_map(|side| side.data.keys().chain(side.pixels.keys()))
        .collect();
    let mut out = Vec::new();
    for image in names {
        if files.stopped() {
            break;
        }
        let mut pair = |canvas: bool| {
            let of = |side: &Side| {
                let images = if canvas { &side.pixels } else { &side.data };
                images.get(image).cloned()
            };
            let (a, b) = (of(&olds), of(&news));
            let same = match (&a, &b) {
                (Some(a), Some(b)) => files.same(a, b, canvas),
                (None, None) => true,
                // 한쪽에만 있는데 다른 쪽을 다 읽지 못했으면, 생겼는지 없어졌는지 알 수 없다.
                (None, Some(_)) => olds.may_hide(image, canvas),
                (Some(_), None) => news.may_hide(image, canvas),
            };
            let (old, new) = (a.map(|(at, _)| at), b.map(|(at, _)| at));
            let unknown = same && old.is_some() != new.is_some();
            (Pair { old, new, same }, unknown)
        };
        let ((data, unknown), (pixels, _)) = (pair(false), pair(true));
        let pairs = [data, pixels];
        if unknown || pairs.iter().all(|pair| pair.same) {
            continue;
        }
        let whole = (kind.image_id)(image.rsplit('/').next().unwrap_or(image));
        let inside = kind.inside.filter(|_| whole.is_none());
        if whole.is_none() && inside.is_none() {
            continue;
        }
        for (name, mark) in members(files, inside, &pairs) {
            let Some(id) = whole.or_else(|| name.parse().ok()) else {
                continue;
            };
            let inner = [inside.unwrap_or(""), name.as_str()].join("/");
            let inner = inner.trim_matches('/').to_owned();
            let path = [image.as_str(), inner.as_str()].join("/");
            let path = path.trim_end_matches('/').to_owned();
            out.push(Change {
                kind,
                id,
                mark,
                was: path.clone(),
                path,
                inner,
                pairs: pairs.clone(),
            });
        }
    }
    out.sort_by_key(|change: &Change| change.id);
    let out = settle_moved(files, out);
    files.open.clear();
    let mut unread = std::mem::take(&mut files.unread);
    unread.sort();
    unread.dedup();
    (out, unread)
}

/// 같은 번호가 한 이미지에서 없어지고 다른 이미지에 생겼으면 자리를 옮긴 것이다. 내용이 같으면 바뀐
/// 것이 아니다. 번호마다 하나만 남긴다.
fn settle_moved(files: &mut Files, sorted: Vec<Change>) -> Vec<Change> {
    let mut out: Vec<Change> = Vec::new();
    for group in sorted.chunk_by(|a, b| a.id == b.id) {
        let of = |mark| group.iter().find(|change| change.mark == mark);
        let (Some(from), Some(to)) = (of(Mark::Removed), of(Mark::Added)) else {
            out.extend(group.first().cloned());
            continue;
        };
        let mut moved = to.clone();
        moved.was.clone_from(&from.path);
        for (pair, before) in moved.pairs.iter_mut().zip(&from.pairs) {
            // 값만 옮기고 그림은 제자리에 둔 것이면, 그 그림은 옮기기 전 자리의 짝에 있다.
            pair.old = before.old.clone().or(pair.old.take());
            pair.new = pair.new.take().or(before.new.clone());
            pair.same = false;
        }
        let [data, pixels] = &moved.pairs;
        let values = differences(files, data, &moved.inner);
        let redrawn = !differences(files, pixels, &moved.inner).is_empty();
        moved.mark = match values.iter().any(is_value) {
            true => Mark::Changed,
            false if redrawn || !values.is_empty() => Mark::Redrawn,
            false => continue,
        };
        out.push(moved);
    }
    out
}

/// 이미지에서 바뀐 대상의 이름과 바뀐 모양. 이미지 하나가 대상 하나면(`inside` 가 없으면) 이름이 비어 있다.
///
/// 견줄 값이 달라도(파일 형식이 바뀌면 모두 다르다) 내용이 같으면 바뀐 것이 아니므로 마디를 견준다.
fn members(files: &mut Files, inside: Option<&str>, pairs: &[Pair; 2]) -> Vec<(String, Mark)> {
    let [data, pixels] = pairs;
    let Some((old, new)) = files.both(data) else {
        return Vec::new();
    };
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
    let Some((old, new)) = files.both(pair) else {
        return Vec::new();
    };
    compare(old.as_ref(), new.as_ref(), inner)
}

/// 두 이미지의 `inner` 마디를 견준다.
fn compare(old: Option<&Image>, new: Option<&Image>, inner: &str) -> Vec<DiffItem> {
    DiffEngine::diff_core_nodes_with_sources(
        old.and_then(|image| image.at(inner)),
        new.and_then(|image| image.at(inner)),
        "",
        PngComparison::Pixel,
        PngByteSources::new(
            old.map(|image| image.archive.source()),
            new.map(|image| image.archive.source()),
        ),
    )
}

/// 그림이 어디에 있는지 적어 둔 값. 그림이 바뀌면 함께 바뀐다.
const PICTURE_REFS: [&str; 3] = ["_hash", "_outlink", "_inlink"];

/// 값이 바뀐 차이인지(그림이나 소리가 아니라). 생기거나 없어진 그림은 값으로 센다.
pub fn is_value(item: &DiffItem) -> bool {
    let name = item.path.rsplit('/').next().unwrap_or_default();
    let value = item.diff_type != DiffType::Changed || !item.media;
    value && !PICTURE_REFS.contains(&name)
}

/// 데이터 폴더 `root` 에서 `area` 안의 이미지들. 파일 배치와 겹칠 때의 순서는 앱의 가상 경로와 같다.
fn images(root: &Path, area: &str, files: &mut Files) -> Side {
    let mut side = Side::default();
    let base = area.split('/').next().unwrap_or(area);
    let mut walk = Walk {
        files,
        side: &mut side,
        area,
    };
    walk.folder(&root.join(base), base, &mut Vec::new());
    // 한 파일짜리 옛 배치(`Mob.wz`).
    let old = root.join(format!("{base}.wz"));
    if old.is_file() {
        walk.file(&old, base, base);
    }
    for (pack, tree) in files.packs(root) {
        // 팩의 이름은 안에 든 것과 다를 수 있으므로 안의 경로로 고른다.
        let Some(tree) = tree else {
            // 읽지 못한 팩은 이름으로만 무엇이 들었는지 안다.
            files.unread.push(pack.display().to_string());
            let at = wz_core::packs::folder_of(&pack).unwrap_or_default();
            if under(area, at) {
                side.hide(at);
            }
            continue;
        };
        entries(&pack, &tree, "", false, &mut |path, image| {
            side.add(area, path, image);
        });
    }
    side
}

/// 폴더에서 한 종류의 이미지를 모은다.
struct Walk<'a> {
    files: &'a mut Files,
    side: &'a mut Side,
    area: &'a str,
}

impl Walk<'_> {
    /// `path` 는 `dir` 의 가상 경로, `parents` 는 지나온 실제 폴더(링크로 되돌아오지 않게).
    fn folder(&mut self, dir: &Path, path: &str, parents: &mut Vec<PathBuf>) {
        let real = match std::fs::canonicalize(dir) {
            Ok(real) => real,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => return self.unread(dir, path),
        };
        if parents.contains(&real) {
            return;
        }
        let entries: std::io::Result<Vec<PathBuf>> =
            std::fs::read_dir(dir).and_then(|dir| dir.map(|e| e.map(|e| e.path())).collect());
        let Ok(mut entries) = entries else {
            return self.unread(dir, path);
        };
        let own = path.rsplit('/').next().unwrap_or(path);
        // 이름이 같으면 뒤에 읽은 것이 이긴다. 앱이 데이터 폴더를 읽는 순서(wz-app `dir_child`)와 같다:
        // 하위 폴더, `Mob/Other.wz`, `Mob/Mob_000.wz`, 단독 이미지.
        entries.sort_by_cached_key(|entry| {
            let stem = entry.file_stem().and_then(|stem| stem.to_str());
            let rank = match () {
                () if entry.is_dir() => 0,
                () if is_image(entry) => 3,
                () if stem.is_some_and(|stem| is_own(stem, own)) => 2,
                () => 1,
            };
            (rank, entry.clone())
        });
        parents.push(real);
        for entry in entries {
            let Some(name) = entry.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with('.') {
                // 앱도 읽지 않는 숨은 파일과 폴더.
            } else if entry.is_dir() {
                let path = format!("{path}/{name}");
                // 이 종류로 가는 길이거나 그 안인 폴더만 본다.
                let plain = split_canvas(&path).0;
                if under(&plain, self.area) || under(self.area, &plain) {
                    self.folder(&entry, &path, parents);
                }
            } else if is_image(&entry) {
                self.file(&entry, path, &format!("{path}/{name}"));
            } else if let Some(stem) = name.strip_suffix(".wz") {
                // `Mob/Mob_000.wz` 는 `Mob` 의 내용이고, `Mob/Other.wz` 는 `Mob/Other` 의 내용이다.
                if is_own(stem, own) {
                    self.file(&entry, path, path);
                } else {
                    let path = format!("{path}/{stem}");
                    self.file(&entry, &path, &path);
                }
            }
        }
        parents.pop();
    }

    /// 파일 하나의 내용을 `path` 에 둔다. 읽지 못하면 `holds` 에 무엇이 있는지 모르는 것이다.
    fn file(&mut self, file: &Path, path: &str, holds: &str) {
        let Some(archive) = self.files.archive(file) else {
            return self.side.hide(holds);
        };
        let Ok(tree) = archive.read_tree() else {
            return self.unread(file, holds);
        };
        let (side, area) = (&mut *self.side, self.area);
        // 단독 이미지에는 체크섬이 없다.
        let of_content = !archive.is_standalone_img();
        entries(file, &tree, path, of_content, &mut |path, image| {
            side.add(area, path, image);
        });
    }

    fn unread(&mut self, at: &Path, path: &str) {
        self.files.unread.push(at.display().to_string());
        self.side.hide(path);
    }
}

/// 단독 이미지 파일(`.img`)인지.
fn is_image(file: &Path) -> bool {
    let extension = file.extension();
    extension.is_some_and(|ext| ext.eq_ignore_ascii_case("img")) && !file.is_dir()
}

/// 파일 하나의 이미지를 모두 `add(가상 경로, 이미지)` 에 넘긴다.
fn entries(
    file: &Path,
    tree: &DirTree,
    prefix: &str,
    of_content: bool,
    add: &mut impl FnMut(&str, (Spot, Stamp)),
) {
    let blocks = async_io::dir_block_map(tree);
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
                let spot = Spot {
                    file: file.to_path_buf(),
                    offset: entry.offset.unwrap_or(entry.file_pos),
                    name: name.to_owned(),
                };
                let stamp = Stamp {
                    len: entry.data_len,
                    sum: entry.cs32,
                    of_content,
                };
                add(
                    format!("{prefix}{at}").trim_start_matches('/'),
                    (spot, stamp),
                );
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
    /// 끝까지 견주지 못하고 멈췄다.
    pub broken: bool,
    details: HashMap<Key, Details>,
    details_rx: Vec<(Key, Receiver<Details>)>,
    /// 견주는 스레드를 멈추는 손잡이.
    stop: Arc<AtomicBool>,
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
        self.stop.store(true, Ordering::Relaxed);
        self.stop = Arc::default();
        let mut files = Files {
            stop: Arc::clone(&self.stop),
            ..Files::default()
        };
        let (tx, rx) = crossbeam_channel::unbounded();
        self.rx = Some(rx);
        self.rows.clear();
        self.unread.clear();
        self.details.clear();
        self.details_rx.clear();
        self.broken = false;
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
                let (found, unread) = changes(&mut files, kind, &old, &new);
                let rows = found.into_iter().filter_map(|change| {
                    let root = if change.mark == Mark::Removed {
                        &old
                    } else {
                        &new
                    };
                    let named = library::by_id(&ops, root, kind.id, change.id);
                    if !kind.shows(change.id, named.is_some()) {
                        return None;
                    }
                    let mut subject = named.unwrap_or_else(|| library::nameless(kind, change.id));
                    subject.at = Some(change.path.clone());
                    Some(Row { change, subject })
                });
                if !send(News::Found(rows.collect(), unread)) {
                    return;
                }
            }
            send(News::Done);
        });
    }

    /// 견준 폴더가 지금의 두 폴더가 아니면 잊는다. 앞 폴더에서 바뀐 것을 지금 폴더의 것에 표시하지
    /// 않게 한다.
    pub fn settle(&mut self, new: Option<&Path>) {
        let now = self.old.root().zip(new);
        let asked = self.asked.as_ref();
        if asked.is_some_and(|(old, new)| now != Some((old, new))) {
            self.stop.store(true, Ordering::Relaxed);
            self.asked = None;
            self.rx = None;
            self.reading = None;
            self.rows.clear();
            self.unread.clear();
            self.details.clear();
            self.details_rx.clear();
            self.broken = false;
        }
    }

    /// 폴더를 다시 고른 것처럼 처음부터 견준다. 읽어 둔 그림과 값도 다시 읽는다.
    pub fn again(&mut self, now: &mut Library) {
        self.asked = None;
        self.old.refresh();
        now.refresh();
    }

    /// 뒤 스레드가 보낸 것을 받는다. 매 프레임 부른다.
    pub fn poll(&mut self, ctx: &egui::Context) {
        self.old.poll(ctx);
        while let Some(news) = self.rx.as_ref().map(Receiver::try_recv) {
            let news = match news {
                Ok(news) => news,
                Err(crossbeam_channel::TryRecvError::Empty) => break,
                Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    self.broken = true;
                    News::Done
                }
            };
            match news {
                News::Reading(kind) => self.reading = Some(kind),
                News::Found(rows, unread) => {
                    self.rows.extend(rows);
                    // 팩 하나를 읽지 못하면 여러 종류가 알린다.
                    for file in unread {
                        if !self.unread.contains(&file) {
                            self.unread.push(file);
                        }
                    }
                }
                News::Done => {
                    self.reading = None;
                    self.rx = None;
                }
            }
        }
        let details = &mut self.details;
        self.details_rx.retain(|(key, rx)| {
            let found = match rx.try_recv() {
                Ok(found) => found,
                Err(crossbeam_channel::TryRecvError::Empty) => return true,
                // 읽던 스레드가 죽었다. 계속 읽는 것처럼 보이지 않게 한다.
                Err(crossbeam_channel::TryRecvError::Disconnected) => Details {
                    unread: vec!["값을 읽다가 멈췄어요.".to_owned()],
                    ..Details::default()
                },
            };
            details.insert(*key, found);
            false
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
            self.details_rx.push((key, rx));
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let (items, unread) = details(&change);
                let found = Details {
                    loading: false,
                    items,
                    unread,
                };
                let _ = tx.send(found);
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
                let (found, unread) = changes(&mut Files::default(), kind, old, new);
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
        assert!(of("map").contains(&(100_000_200, Mark::Added)));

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
        let broken = new.join("Npc").join("Npc_000.wz");
        assert!(broken.is_file());
        std::fs::write(&broken, b"PKG1").unwrap();
        let npc = crate::kinds::find("npc").unwrap();
        let (found, unread) = changes(&mut Files::default(), npc, &old, &new);
        assert_eq!(unread, [broken.display().to_string()]);
        assert!(found.is_empty(), "{:?}", found.len());
    }

    /// 레벨과 아이콘이 든 몬스터 이미지.
    fn mob_image(level: i32, color: u8) -> Vec<u8> {
        use corpus_builder::WzBuilder;
        let mut b = WzBuilder::new();
        let marker = b.root_property_begin();
        let info = b.property_begin("info");
        b.value_int("level", level);
        b.property_end(info, 1);
        b.canvas_plain("icon", 2, 2, 2, 0, 1, &[color; 16]);
        b.root_property_end(marker, 2);
        b.into_vec()
    }

    /// 이미지 하나(`Mob/0100100.img`)를 든 `Packs/Anything.ms` 만 있는 데이터 폴더.
    fn packed(root: &Path, level: i32, color: u8) {
        let body = mob_image(level, color);
        let pack = corpus_builder::ms_v2_pack("Anything.ms", &[("Mob/0100100.img", &body)]);
        std::fs::create_dir_all(root.join("Packs")).unwrap();
        std::fs::write(root.join("Packs/Anything.ms"), pack).unwrap();
    }

    /// 팩은 이름이 안에 든 것과 달라도 읽고, 길이와 체크섬이 그대로여도 바뀐 내용을 찾는다.
    #[test]
    fn packs_are_compared_by_their_contents() {
        let dir = tempfile::tempdir().unwrap();
        let root = |name: &str, level, color| {
            let root = dir.path().join(name);
            packed(&root, level, color);
            root
        };
        let old = root("old", 1000, 10);
        let mob = crate::kinds::find("mob").unwrap();
        let marks = |new: &Path| -> Vec<(i32, Mark)> {
            let (found, unread) = changes(&mut Files::default(), mob, &old, new);
            assert_eq!(unread, [""; 0]);
            found.iter().map(|c| (c.id, c.mark)).collect()
        };
        assert_eq!(marks(&root("same", 1000, 10)), []);
        assert_eq!(marks(&root("value", 2000, 10)), [(100_100, Mark::Changed)]);
        assert_eq!(marks(&root("color", 1000, 20)), [(100_100, Mark::Redrawn)]);
    }

    /// 단독 이미지(`Mob/0100100.img`)도 견주고, 같은 이름이 파일 안에 있으면 단독 이미지가 이긴다.
    #[test]
    fn standalone_images_are_compared() {
        let dir = tempfile::tempdir().unwrap();
        let single = |root: &Path, level, color| {
            std::fs::create_dir_all(root.join("Mob")).unwrap();
            let image = mob_image(level, color);
            std::fs::write(root.join("Mob/0100100.img"), image).unwrap();
        };
        let mob = crate::kinds::find("mob").unwrap();
        let marks = |old: &Path, new: &Path| -> Vec<(i32, Mark)> {
            let (found, unread) = changes(&mut Files::default(), mob, old, new);
            assert_eq!(unread, [""; 0]);
            found.iter().map(|c| (c.id, c.mark)).collect()
        };
        let pack = dir.path().join("pack");
        packed(&pack, 1000, 10);
        let root = |name: &str, level, color| {
            let root = dir.path().join(name);
            single(&root, level, color);
            root
        };
        let same = root("same", 1000, 10);
        // 앱이 읽지 않는 숨은 폴더의 것은 견주지 않는다.
        std::fs::create_dir(same.join("Mob/.backup")).unwrap();
        std::fs::write(same.join("Mob/.backup/0100200.img"), mob_image(1, 1)).unwrap();
        assert_eq!(marks(&pack, &same), [], "팩에서 꺼낸 것은 바뀐 것이 아니다");
        let value = root("value", 2000, 10);
        assert_eq!(marks(&pack, &value), [(100_100, Mark::Changed)]);
        assert_eq!(marks(&same, &value), [(100_100, Mark::Changed)]);
        let color = root("color", 1000, 20);
        assert_eq!(marks(&same, &color), [(100_100, Mark::Redrawn)]);

        let (_dir, old, _) = roots();
        let over = dir.path().join("over");
        corpus_builder::demo::write_data_root(&over, corpus_builder::demo::Edition::Old).unwrap();
        single(&over, 2000, 10);
        assert_eq!(marks(&old, &over), [(100_100, Mark::Changed)]);
    }

    /// 같은 이미지가 여러 곳에 있으면 앱이 여는 것과 같은 것을 견준다.
    #[test]
    fn the_same_image_wins_as_when_it_is_opened() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (sub, name) = (root.join("Mob/Zeta"), "0100100.img");
        std::fs::create_dir_all(&sub).unwrap();
        let single = |level| corpus_builder::pkg1_with_images(&[(name, &mob_image(level, 0))]);
        let inside =
            |level| corpus_builder::pkg1_with_folder("Zeta", &[(name, &mob_image(level, 0))]);
        let path = "Mob/Zeta/0100100.img";
        // 뒤에 놓은 것이 앞의 것을 이긴다.
        let steps: [(PathBuf, Vec<u8>); 4] = [
            (sub.join("Zeta_000.wz"), single(1)),
            (sub.join(name), mob_image(2, 0)),
            (root.join("Mob/Zeta.wz"), single(3)),
            (root.join("Mob/Mob_000.wz"), inside(4)),
        ];
        for (level, (file, bytes)) in (1..).zip(steps) {
            std::fs::write(&file, bytes).unwrap();
            let engine = wz_app::Engine::default();
            let opened =
                wz_app::ops::read_image(&engine, root, path, &AppOps::context()).expect(path);
            let mut files = Files::default();
            let side = images(root, "Mob", &mut files);
            let read = files.image(side.data.get(path).map(|(spot, _)| spot));
            let of = |root: &Node| {
                let info = all_children(root).find(|c| &*c.name == "info")?;
                all_children(info).next()?.value.clone()
            };
            let want = Some(wz_core::image::ImageValue::Int(level));
            assert_eq!(of(&opened), want, "{}", file.display());
            assert_eq!(of(&read.expect(path).root), want, "{}", file.display());
        }
    }

    /// 개수만 적히는 값은 글자가 같아도 값이고, 크기가 바뀐 그림은 글자가 달라도 그림이다.
    #[test]
    fn values_are_told_from_pictures_by_their_type() {
        let item = |media, old: &str, new: &str| DiffItem {
            path: "area".into(),
            diff_type: DiffType::Changed,
            description: String::new(),
            old_value: Some(old.into()),
            new_value: Some(new.into()),
            media,
        };
        assert!(is_value(&item(false, "convex:4", "convex:4")));
        assert!(!is_value(&item(true, "10x10@2", "12x10@2")));
    }

    /// 다른 폴더로 옮긴 것은 없어지고 생긴 것이 아니다. 내용이 같으면 바뀐 것도 아니다.
    #[test]
    fn moved_things_are_compared_with_themselves() {
        let mob = crate::kinds::find("mob").unwrap();
        let (values, pictures) = corpus_builder::outlink_mob_pkg1();
        let dir = tempfile::tempdir().unwrap();
        // 그림이 제자리에 남았을 때와, 그림 이미지가 따로 없을 때.
        for pictures in [Some(pictures), None] {
            let put = |root: &str, folder: &str| {
                let mob = dir.path().join(root).join("Mob");
                let _ = std::fs::remove_dir_all(&mob);
                let name = folder.rsplit('/').next().unwrap();
                let home = mob.parent().unwrap().join(folder);
                std::fs::create_dir_all(&home).unwrap();
                std::fs::write(home.join(format!("{name}_000.wz")), &values).unwrap();
                if let Some(pictures) = &pictures {
                    std::fs::create_dir_all(mob.join("_Canvas")).unwrap();
                    std::fs::write(mob.join("_Canvas/_Canvas_000.wz"), pictures).unwrap();
                }
                dir.path().join(root)
            };
            let (old, new) = (put("old", "Mob"), put("new", "Mob/Moved"));
            for (a, b) in [(&old, &new), (&new, &old)] {
                let (found, _) = changes(&mut Files::default(), mob, a, b);
                let found: Vec<_> = found.iter().map(|c| (c.id, c.mark)).collect();
                assert_eq!(found, []);
            }
        }
    }

    /// 몸통과 머리, 안드로이드의 이미지는 장비가 아니다. 머리 모양은 이름표에서 장비에 든다.
    #[test]
    fn only_gear_images_are_gear() {
        let dir = tempfile::tempdir().unwrap();
        let root = |name: &str, level| {
            let root = dir.path().join(name);
            for image in [
                "00002000.img",
                "00012000.img",
                "Android/0001.img",
                "Hair/00030000.img",
                "Weapon/01302000.img",
            ] {
                let file = root.join("Character").join(image);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, mob_image(level, 0)).unwrap();
            }
            root
        };
        let (old, new) = (root("old", 1), root("new", 2));
        let mut patch = Patch::default();
        let (ctx, ops) = (egui::Context::default(), AppOps::default());
        patch.old.set_root(&ops, Some(old));
        patch.compare(&ctx, &ops, &new);
        let start = std::time::Instant::now();
        while patch.reading.is_some() && start.elapsed().as_secs() < 60 {
            patch.poll(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!patch.broken);
        let rows: Vec<_> = (patch.rows.iter())
            .map(|row| (row.change.key(), row.change.mark))
            .collect();
        let gear = |id| (("eqp", id), Mark::Changed);
        assert_eq!(rows, [gear(30_000), gear(1_302_000)]);
        // 도감은 이름표에 있는 피부를 장비로 찾아 주므로, 그런 것은 바뀌면 여기에도 나온다.
        let eqp = crate::kinds::find("eqp").unwrap();
        assert!(eqp.shows(12_000, true) && !eqp.shows(12_000, false));
    }

    /// 견주는 스레드가 죽으면 계속 견주는 것처럼 보이지 않는다.
    #[test]
    fn a_dead_comparison_is_told() {
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut patch = Patch {
            rx: Some(rx),
            reading: KINDS.first(),
            ..Patch::default()
        };
        patch.poll(&egui::Context::default());
        assert!(patch.reading.is_some() && !patch.broken);
        drop(tx);
        let (tx, rx) = crossbeam_channel::bounded(1);
        drop(tx);
        patch.details_rx.push((("mob", 1), rx));
        patch.poll(&egui::Context::default());
        assert!(patch.reading.is_none() && patch.broken);
        let details = &patch.details[&("mob", 1)];
        assert!(!details.loading && !details.unread.is_empty());
    }

    /// 그림 이미지를 읽지 못하면 그림이 바뀌었다고 하지 않고 알리기만 한다.
    #[test]
    fn unreadable_pictures_are_not_a_change() {
        let dir = tempfile::tempdir().unwrap();
        let root = |name: &str, picture: &[u8]| {
            let root = dir.path().join(name);
            std::fs::create_dir_all(root.join("Mob/_Canvas")).unwrap();
            std::fs::write(root.join("Mob/0100100.img"), mob_image(1, 0)).unwrap();
            let pictures = corpus_builder::pkg1_with_images(&[("0100100.img", picture)]);
            std::fs::write(root.join("Mob/_Canvas/_Canvas_000.wz"), pictures).unwrap();
            root
        };
        let (old, new) = (root("old", &mob_image(1, 0)), root("new", &[0xff; 64]));
        let mob = crate::kinds::find("mob").unwrap();
        let (found, unread) = changes(&mut Files::default(), mob, &old, &new);
        assert_eq!((found.len(), unread.len()), (0, 1), "{unread:?}");
    }

    /// 값 둘이 서로 바뀌면 길이도 체크섬도 그대로다.
    #[test]
    fn swapped_values_are_a_change() {
        let dir = tempfile::tempdir().unwrap();
        let root = |name: &str, hp, mp| {
            let mut b = corpus_builder::WzBuilder::new();
            let marker = b.root_property_begin();
            let info = b.property_begin("info");
            b.value_int("maxHP", hp);
            b.value_int("maxMP", mp);
            b.property_end(info, 2);
            b.root_property_end(marker, 1);
            let bodies = [("0100100.img", &*b.into_vec())];
            let root = dir.path().join(name);
            std::fs::create_dir_all(root.join("Mob")).unwrap();
            let wz = corpus_builder::pkg1_with_summed_images(&bodies);
            std::fs::write(root.join("Mob/Mob_000.wz"), wz).unwrap();
            root
        };
        let (old, new) = (root("old", 40, 50), root("new", 50, 40));
        let mob = crate::kinds::find("mob").unwrap();
        let stamp = |root: &Path| {
            let side = images(root, "Mob", &mut Files::default());
            side.data["Mob/0100100.img"].1
        };
        assert_eq!(stamp(&old), stamp(&new));
        let (found, _) = changes(&mut Files::default(), mob, &old, &new);
        let found: Vec<_> = found.iter().map(|c| (c.id, c.mark)).collect();
        assert_eq!(found, [(100_100, Mark::Changed)]);
    }

    /// 폴더 안에서 자기를 가리키는 링크를 끝없이 따라가지 않는다.
    #[cfg(unix)]
    #[test]
    fn links_back_to_a_parent_are_not_followed() {
        let (_dir, old, new) = roots();
        std::os::unix::fs::symlink(new.join("Mob"), new.join("Mob/Loop")).unwrap();
        assert!(all(&old, &new).iter().any(|c| c.key() == ("mob", 100_102)));
    }
}
