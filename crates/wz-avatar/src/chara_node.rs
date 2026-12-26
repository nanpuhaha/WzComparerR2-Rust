//! CharaSim 노드 파싱 공용 헬퍼.
//!
//! `GearLevelInfo` / `GearSealedInfo` / `Addition` / `Morph` 가 공유하는
//! `Wz_Node.GetValue<int>` · `Convert.ToString` · UOL 해석 ·
//! `BitmapOrigin.CreateFromNode`(픽셀 없는 버전) 을 모은 곳이다.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use wz_core::dirtree::{node_type, DirTree};
use wz_core::image::{ImageValue, Node, PngRef};
use wz_core::WzArchive;

/// `node.object_children()` 에서 이름으로 첫 자식을 찾는다.
pub fn child<'a>(node: &'a Node, name: &str) -> Option<&'a Node> {
    node.object_children()
        .iter()
        .find(|c| c.name.as_ref() == name)
}

/// Canvas 의 mini property 까지 포함해 이름으로 자식을 찾는다.
///
/// Rust 파서는 Canvas 바로 앞의 mini property(`origin`/`_outlink`/`delay` 등)를
/// [`PngRef::sub_property`] 에 담는다. C# `Wz_Png` 는 이 값을 노드 자식처럼
/// 노출하므로 `source`/`_inlink`/`_outlink` 해석에도 함께 봐야 한다.
pub fn frame_child<'a>(node: &'a Node, name: &str) -> Option<&'a Node> {
    if let Some(found) = child(node, name) {
        return Some(found);
    }
    match &node.value {
        Some(ImageValue::Png(png)) => png.sub_property.as_deref().and_then(|sub| child(sub, name)),
        _ => None,
    }
}

/// `Wz_Node.GetValue<int>(defaultValue)`.
///
/// 원본은 `IConvertible.ToType(typeof(int))` 를 쓰므로 float/double 은
/// **banker's rounding** 으로 반올림하고, 변환 실패는 `defaultValue` 다.
pub fn get_value_i32(node: Option<&Node>, default_value: i32) -> i32 {
    let Some(node) = node else {
        return default_value;
    };
    let Some(value) = &node.value else {
        return default_value;
    };
    match value {
        ImageValue::Int(v) => *v,
        ImageValue::Short(v) => i32::from(*v),
        // `uint` 는 원본이 `(int)uint` 로 unchecked 캐스트한다.
        ImageValue::Uint(v) => *v as i32,
        ImageValue::Long(v) => i32::try_from(*v).unwrap_or(default_value),
        ImageValue::Float(v) => round_to_i32(f64::from(*v)).unwrap_or(default_value),
        ImageValue::Double(v) => round_to_i32(*v).unwrap_or(default_value),
        ImageValue::Str(s) | ImageValue::Uol(s) => s.trim().parse::<i32>().unwrap_or(default_value),
        _ => default_value,
    }
}

/// `Convert.ToInt32(double)` — 0.5 는 짝수로 (banker's rounding), 범위 밖은 실패.
fn round_to_i32(value: f64) -> Option<i32> {
    let rounded = value.round_ties_even();
    if rounded.is_finite() && rounded >= f64::from(i32::MIN) && rounded <= f64::from(i32::MAX) {
        Some(rounded as i32)
    } else {
        None
    }
}

/// `Convert.ToInt64(node.Value)` — 원본 `Item.Props`/`Specs` 의 `long` 변환.
///
/// `Int32` 와 같은 규칙이되 범위만 `i64` 다. `Short`/`Uint`/`Long`/문자열
/// 숫자를 받고, 실수는 banker's rounding, 그 외 타입은 `default_value`.
pub fn get_value_i64(node: Option<&Node>, default_value: i64) -> i64 {
    let Some(node) = node else {
        return default_value;
    };
    let Some(value) = &node.value else {
        // C# `Convert.ToInt64(null)` 은 0 이다.
        return 0;
    };
    match value {
        ImageValue::Int(v) => i64::from(*v),
        ImageValue::Short(v) => i64::from(*v),
        ImageValue::Uint(v) => i64::from(*v),
        ImageValue::Long(v) => *v,
        ImageValue::Float(v) => round_to_i64(f64::from(*v)).unwrap_or(default_value),
        ImageValue::Double(v) => round_to_i64(*v).unwrap_or(default_value),
        ImageValue::Str(s) | ImageValue::Uol(s) => s.trim().parse::<i64>().unwrap_or(default_value),
        _ => default_value,
    }
}

fn round_to_i64(value: f64) -> Option<i64> {
    let rounded = value.round_ties_even();
    if rounded.is_finite() && rounded >= i64::MIN as f64 && rounded <= i64::MAX as f64 {
        Some(rounded as i64)
    } else {
        None
    }
}

/// `Convert.ToSingle(node.Value)` — 지원하지 않는 값 타입은 `None`.
///
/// `null`/`Wz_Property` 는 0, 문자열은 불변 culture 숫자 파싱(실패 시 `None`).
pub fn get_value_f32(node: Option<&Node>, default_value: f32) -> Option<f32> {
    let node = node?;
    Some(match &node.value {
        None | Some(ImageValue::Null) | Some(ImageValue::Property(_)) => 0.0,
        Some(ImageValue::Int(v)) => *v as f32,
        Some(ImageValue::Short(v)) => f32::from(*v),
        Some(ImageValue::Uint(v)) => *v as f32,
        Some(ImageValue::Long(v)) => *v as f32,
        Some(ImageValue::Float(v)) => *v,
        Some(ImageValue::Double(v)) => *v as f32,
        Some(ImageValue::Str(s)) | Some(ImageValue::Uol(s)) => {
            s.trim().parse::<f32>().unwrap_or(default_value)
        }
        _ => return None,
    })
}

/// `Convert.ToString(node.Value)` — 원본이 예외 없이 문자열을 얻는 경로.
///
/// C# `Convert.ToString((object)null)` 은 빈 문자열이고, 지원하지 않는 값
/// 타입은 `ToString()` 을 부른다. Rust 트리에는 `Wz_Vector` 등 `ToString`
/// 대응이 없으므로 그 경우만 빈 문자열로 접는다 (실데이터 해당 없음).
pub fn convert_to_string(node: &Node) -> String {
    node_text(node).unwrap_or_default()
}

/// `Convert.ToString(node.Value)` — 노드 값의 문자열 표현.
///
/// 원본은 `IConvertible.ToString(null)` 을 쓴다. 정수/실수/문자열만 실제
/// 데이터에서 쓰이므로 그 셋만 재현하고 나머지는 `None`.
pub fn node_text(node: &Node) -> Option<String> {
    match &node.value {
        None => Some(String::new()),
        Some(ImageValue::Int(v)) => Some(v.to_string()),
        Some(ImageValue::Short(v)) => Some(v.to_string()),
        Some(ImageValue::Long(v)) => Some(v.to_string()),
        Some(ImageValue::Uint(v)) => Some(v.to_string()),
        Some(ImageValue::Float(v)) => Some(format_float(f64::from(*v))),
        Some(ImageValue::Double(v)) => Some(format_float(*v)),
        Some(ImageValue::Str(s)) => Some(s.to_string()),
        _ => None,
    }
}

fn format_float(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// `Wz_Node.GetValue<string>()` — 값이 없으면 `None`.
pub fn get_value_string(node: Option<&Node>) -> Option<String> {
    let node = node?;
    match &node.value {
        None => None,
        _ => node_text(node),
    }
}

/// `/`·`\\` 구분 UOL 경로를 `base`(UOL 노드의 **부모** 경로) 기준으로 푼다.
///
/// `..` 이 이미지 루트를 넘어가면 `None` 이다. 원본 `Wz_Uol.HandleUol` 은
/// 이미지 경계를 넘어 다른 WZ 이미지로 이동하지만, 트리 노드에는 부모/형제
/// 이미지 정보가 없으므로 여기서는 지원하지 않는다 (실데이터 해당 없음).
pub fn resolve_uol<'a>(root: &'a Node, base: &[String], target: &str) -> Option<&'a Node> {
    resolve_uol_path(root, base, target).map(|(node, _)| node)
}

/// [`resolve_uol`] 과 같지만 해석된 노드의 **경로**도 돌려준다.
///
/// `Item` 처럼 아이콘 UOL 의 기준 경로가 `info` 노드의 **해석된** 위치에
/// 달려 있는 경우에 필요하다 (`info` 자체가 UOL 이면 그 경로가 달라진다).
pub fn resolve_uol_path<'a>(
    root: &'a Node,
    base: &[String],
    target: &str,
) -> Option<(&'a Node, Vec<String>)> {
    let mut stack: Vec<&str> = base.iter().map(String::as_str).collect();
    for part in target.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                stack.pop()?;
            }
            other => stack.push(other),
        }
    }
    let mut cur = root;
    for part in &stack {
        cur = child(cur, part)?;
    }
    Some((cur, stack.into_iter().map(str::to_string).collect()))
}

/// UOL 체인을 끝까지 따라간 노드와 그 경로. 순환은 `None`.
pub fn resolve_node_path<'a>(
    root: &'a Node,
    base: &[String],
    node: &'a Node,
) -> Option<(&'a Node, Vec<String>)> {
    let mut cur = node;
    let mut path = base.to_vec();
    let mut seen: HashSet<*const Node> = HashSet::new();
    while let Some(ImageValue::Uol(target)) = &cur.value {
        if !seen.insert(cur as *const Node) {
            return None;
        }
        let (next, next_path) = resolve_uol_path(root, &path, target)?;
        cur = next;
        path = next_path;
    }
    Some((cur, path))
}

/// UOL 체인을 끝까지 따라간 노드. 순환은 `None`.
pub fn resolve_node<'a>(root: &'a Node, base: &[String], node: &'a Node) -> Option<&'a Node> {
    resolve_node_path(root, base, node).map(|(node, _)| node)
}

/// `BitmapOrigin.CreateFromNode` 의 macOS 검증 가능 부분.
///
/// 원본은 `Bitmap`(GDI 픽셀)을 만들지만, 여기서는 UOL/`_inlink`/`_outlink`
/// 해석 후 **PNG 디스크립터**와 `origin` 만 담는다.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BitmapOriginRef {
    pub png: Option<PngRef>,
    pub origin: (i32, i32),
}

/// `BitmapOrigin.CreateFromNode` 의 `findNode` 의존 부분.
///
/// 원본은 `source`/`_outlink` 에 적힌 임의 WZ 경로를 `GlobalFindNodeFunction`
/// 으로 찾는다. macOS 에서 GDI 픽셀을 만들 수 없으므로 여기서는 그 노드의
/// [`PngRef`] 만 돌려준다. `origin` 은 원본과 같이 **원래 노드**에서 읽는다.
pub trait WzLookup {
    /// `findNode(path)` 노드의 PNG 디스크립터.
    ///
    /// `path` 는 `Npc/_Canvas/0002000.img/stand/0` 같은 WZ 전체 경로다.
    fn find_png(&self, path: &str) -> Option<PngRef>;

    /// `findNode(path)` 가 WZ 이미지 루트를 가리키면 그 이미지 트리.
    ///
    /// `Mob.CreateFromNode` 의 `info/link` 처럼 다른 이미지의 액션 노드를
    /// 찾아야 하는 경우에만 쓴다. 기본 구현은 지원하지 않음이다.
    fn find_image(&self, path: &str) -> Option<Node> {
        let _ = path;
        None
    }

    /// `findNode(path)` — 임의 WZ 경로의 노드 사본.
    ///
    /// `Map.CreateFromNode`(`Etc/MapObjectInfo.img/<id>`,
    /// `Npc/<id>.img/info`) 와 `Quest.CreateFromNode`
    /// (`Quest/Check.img/<id>/0`) 가 이미지 **안쪽** 노드를 요구한다.
    /// 기본 구현은 지원하지 않음이다.
    fn find_node(&self, path: &str) -> Option<Node> {
        let _ = path;
        None
    }
}

/// `BitmapOrigin.CreateFromNode` 의 픽셀 없는 버전.
///
/// `base` 는 **`node` 의 부모 경로**다 (`Wz_Uol.HandleUol` 이 부모에서 시작).
pub fn bitmap_origin(root: &Node, base: &[String], node: &Node) -> BitmapOriginRef {
    bitmap_origin_with(root, base, node, None)
}

/// [`bitmap_origin`] + `findNode`(`source`/`_outlink`) 해석.
pub fn bitmap_origin_with(
    root: &Node,
    base: &[String],
    node: &Node,
    lookup: Option<&dyn WzLookup>,
) -> BitmapOriginRef {
    let Some(resolved) = resolve_node(root, base, node) else {
        return BitmapOriginRef::default();
    };

    // `GetLinkedSourceNode` — `source` → `_inlink` → `_outlink` → 자기 자신.
    // png 는 링크 노드에서, origin 은 `node`(UOL 해석 후)에서 읽는다.
    let mut png = match &resolved.value {
        Some(ImageValue::Png(png)) => Some(png.clone()),
        _ => None,
    };

    // 원본은 링크 해석 실패 시 `(Wz_Png)node.Value` 로 돌아간다.
    if let Some(source) = frame_child(resolved, "source").and_then(node_text) {
        if !source.is_empty() {
            if let Some(found) = lookup.and_then(|lookup| lookup.find_png(&source)) {
                png = Some(found);
            }
        }
    } else if let Some(inlink) = frame_child(resolved, "_inlink").and_then(node_text) {
        if !inlink.is_empty() {
            let mut cur = Some(root);
            for part in inlink.split('/') {
                cur = cur.and_then(|n| child(n, part));
            }
            if let Some(found) = cur.and_then(|n| match &n.value {
                Some(ImageValue::Png(png)) => Some(png.clone()),
                _ => None,
            }) {
                png = Some(found);
            }
        }
    } else if let Some(outlink) = frame_child(resolved, "_outlink").and_then(node_text) {
        if !outlink.is_empty() {
            if let Some(found) = lookup.and_then(|lookup| lookup.find_png(&outlink)) {
                png = Some(found);
            }
        }
    }

    // Canvas 의 mini property 는 Rust 파서에서 `PngRef.sub_property` 에 담긴다.
    // 원본은 이를 캔버스 노드의 자식처럼 읽으므로 둘 다 본다.
    let origin = frame_child(resolved, "origin")
        .and_then(|n| match &n.value {
            Some(ImageValue::Vector(v)) => Some((v.x, v.y)),
            _ => None,
        })
        .unwrap_or((0, 0));
    BitmapOriginRef { png, origin }
}

/// 데이터 루트에서 임의 WZ 경로를 찾는 [`WzLookup`] 구현.
///
/// `Npc` 처럼 프레임이 `_outlink` 로 다른 분할 WZ 를 가리키는 클라이언트에서
/// 필요하다. 데이터 루트의 `Packs/*.ms` 도 본다. 이미지 이름 → (WZ 파일, 오프셋) 인덱스는 그룹 디렉터리 단위로
/// 한 번만 만들고, 이미지 본문은 매번 mmap 위에서 파싱한다.
type ImageIndex = HashMap<String, (PathBuf, u64)>;
type GroupIndex = HashMap<String, ImageIndex>;
type ImageKey = (PathBuf, u64);

/// 파싱된 이미지 LRU 캐시 크기.
///
/// `Etc/MapObjectInfo.img` 는 482KB 를 매번 다시 파싱하면 50ms 가 걸린다.
/// 맵 1만 7천 개를 훑으면 그것만 15분이다. 최근 사용 순으로 64장만
/// 유지하면 MapObjectInfo 처럼 연속으로 쓰이는 큰 이미지는 항상 적중하고,
/// 한 번만 쓰는 이미지는 밀려나도 비용이 작다.
const IMAGE_CACHE_CAPACITY: usize = 64;

struct CachedImage {
    node: std::sync::Arc<Node>,
    used: u64,
}

pub struct DataRootLookup {
    root: PathBuf,
    indexes: RefCell<GroupIndex>,
    /// WZ 파일 → 열린 아카이브. `open` 자체가 3ms 라 재사용한다.
    archives: RefCell<HashMap<PathBuf, std::rc::Rc<WzArchive>>>,
    images: RefCell<HashMap<ImageKey, CachedImage>>,
    clock: std::cell::Cell<u64>,
    /// `Packs` 의 팩과 그 디렉터리 트리. 처음 인덱스를 만들 때 한 번 연다.
    packs: std::cell::OnceCell<Vec<(PathBuf, DirTree)>>,
}

impl DataRootLookup {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().to_path_buf(),
            indexes: RefCell::new(HashMap::new()),
            archives: RefCell::new(HashMap::new()),
            images: RefCell::new(HashMap::new()),
            clock: std::cell::Cell::new(0),
            packs: std::cell::OnceCell::new(),
        }
    }

    /// 읽지 못한 팩은 읽지 못한 WZ 파일처럼 건너뛴다.
    fn packs(&self) -> &[(PathBuf, DirTree)] {
        self.packs.get_or_init(|| {
            let files = wz_core::packs::files(&self.root).unwrap_or_default();
            let opened = wz_core::packs::open_all(&files);
            let mut archives = self.archives.borrow_mut();
            files
                .into_iter()
                .zip(opened)
                .filter_map(|(file, opened)| {
                    let (archive, tree) = opened.ok()?;
                    archives.insert(file.clone(), std::rc::Rc::new(archive));
                    Some((file, tree))
                })
                .collect()
        })
    }

    fn archive(&self, path: &Path) -> Option<std::rc::Rc<WzArchive>> {
        if let Some(archive) = self.archives.borrow().get(path) {
            return Some(archive.clone());
        }
        let archive = std::rc::Rc::new(WzArchive::open(path).ok()?);
        self.archives
            .borrow_mut()
            .insert(path.to_path_buf(), archive.clone());
        Some(archive)
    }

    /// `(file, offset)` 의 이미지를 LRU 캐시에서 가져오거나 파싱한다.
    fn image_at(&self, file: &Path, offset: u64, name: &str) -> Option<std::sync::Arc<Node>> {
        let key = (file.to_path_buf(), offset);
        let now = self.clock.get() + 1;
        self.clock.set(now);
        if let Some(cached) = self.images.borrow_mut().get_mut(&key) {
            cached.used = now;
            return Some(cached.node.clone());
        }

        let archive = self.archive(file)?;
        let mut image = archive.parse_image_at(offset).ok()?;
        image.name = std::sync::Arc::from(name);
        let node = std::sync::Arc::new(image);

        let mut images = self.images.borrow_mut();
        if images.len() >= IMAGE_CACHE_CAPACITY {
            if let Some(oldest) = images
                .iter()
                .min_by_key(|(_, cached)| cached.used)
                .map(|(key, _)| key.clone())
            {
                images.remove(&oldest);
            }
        }
        images.insert(
            key,
            CachedImage {
                node: node.clone(),
                used: now,
            },
        );
        Some(node)
    }

    fn index(&self, group: &str) -> std::cell::Ref<'_, ImageIndex> {
        if !self.indexes.borrow().contains_key(group) {
            let dir = if group.is_empty() {
                self.root.clone()
            } else {
                self.root.join(group)
            };
            let mut index = HashMap::new();
            collect_wz_files(&dir, &mut |path| {
                let Ok(archive) = WzArchive::open(path) else {
                    return;
                };
                let Ok(tree) = archive.read_tree() else {
                    return;
                };
                for entry in &tree.root.entries {
                    let (Some(name), Some(offset)) = (entry.name.as_deref(), entry.offset) else {
                        continue;
                    };
                    index
                        .entry(name.to_string())
                        .or_insert_with(|| (path.to_path_buf(), offset));
                }
            });
            // 하위 폴더(`Mob/_Canvas`)에도 같은 이름의 이미지가 있으므로, 이 경로에 있는 팩의 것이 이긴다.
            for (file, tree) in self.packs() {
                for entry in tree
                    .find_dir(group)
                    .into_iter()
                    .flat_map(|dir| &dir.entries)
                {
                    if entry.node_type == node_type::DIRECTORY {
                        continue;
                    }
                    if let (Some(name), Some(offset)) = (entry.name.as_deref(), entry.offset) {
                        index.insert(name.to_string(), (file.clone(), offset));
                    }
                }
            }
            self.indexes.borrow_mut().insert(group.to_string(), index);
        }
        std::cell::Ref::map(self.indexes.borrow(), |indexes| {
            indexes.get(group).expect("방금 삽입한 인덱스")
        })
    }

    /// 경로를 `(그룹, 이미지 이름, 이미지 내부 경로)` 로 나눈다.
    fn split_path(path: &str) -> Option<(String, String, Vec<String>)> {
        let parts: Vec<String> = path
            .replace('\\', "/")
            .split('/')
            .filter(|part| !part.is_empty())
            .map(str::to_string)
            .collect();
        let image_index = parts.iter().position(|part| part.ends_with(".img"))?;
        let group = parts[..image_index].join("/");
        let image = parts[image_index].clone();
        let rest = parts[image_index + 1..].to_vec();
        Some((group, image, rest))
    }

    fn load_node(&self, path: &str) -> Option<(Node, Vec<String>, Option<Node>)> {
        let (group, image_name, rest) = Self::split_path(path)?;
        let index = self.index(&group);
        let (file, offset) = index.get(&image_name)?.clone();
        drop(index);
        let image = self.image_at(&file, offset, &image_name)?;
        let image_root = if rest.is_empty() {
            Some((*image).clone())
        } else {
            None
        };
        let mut node: &Node = &image;
        for part in &rest {
            node = child(node, part)?;
        }
        if rest.is_empty() {
            return Some(((*image).clone(), Vec::new(), image_root));
        }
        Some((node.clone(), rest[..rest.len() - 1].to_vec(), image_root))
    }

    fn png_of(&self, image: &Node, base: &[String], node: &Node, depth: usize) -> Option<PngRef> {
        if depth > 8 {
            return None;
        }
        let resolved = resolve_node(image, base, node)?;
        if let Some(ImageValue::Uol(target)) = &resolved.value {
            if let Some(target) = target.strip_prefix('/') {
                return self.find_png_depth(target, depth + 1);
            }
        }
        if let Some(source) = frame_child(resolved, "source").and_then(node_text) {
            if !source.is_empty() {
                return self.find_png_depth(&source, depth + 1);
            }
        } else if let Some(inlink) = frame_child(resolved, "_inlink").and_then(node_text) {
            if !inlink.is_empty() {
                let mut cur = Some(image);
                for part in inlink.split('/') {
                    cur = cur.and_then(|n| child(n, part));
                }
                let linked = cur?;
                return self.png_of(image, &[], linked, depth + 1);
            }
        } else if let Some(outlink) = frame_child(resolved, "_outlink").and_then(node_text) {
            if !outlink.is_empty() {
                return self.find_png_depth(&outlink, depth + 1);
            }
        }
        match &resolved.value {
            Some(ImageValue::Png(png)) => Some(png.clone()),
            _ => None,
        }
    }

    fn find_png_depth(&self, path: &str, depth: usize) -> Option<PngRef> {
        if depth > 8 {
            return None;
        }
        let (group, image_name, rest) = Self::split_path(path)?;
        if rest.is_empty() {
            return None;
        }
        let index = self.index(&group);
        let (file, offset) = index.get(&image_name)?.clone();
        drop(index);
        let image = self.image_at(&file, offset, &image_name)?;
        let mut node: &Node = &image;
        for part in &rest {
            node = child(node, part)?;
        }
        let base = rest[..rest.len() - 1].to_vec();
        self.png_of(&image, &base, node, depth + 1)
    }
}

impl WzLookup for DataRootLookup {
    fn find_png(&self, path: &str) -> Option<PngRef> {
        self.find_png_depth(path, 0)
    }

    fn find_image(&self, path: &str) -> Option<Node> {
        let (_, _, rest) = Self::split_path(path)?;
        if !rest.is_empty() {
            return None;
        }
        self.load_node(path).map(|(_, _, image)| image)?
    }

    fn find_node(&self, path: &str) -> Option<Node> {
        self.load_node(path).map(|(node, _, _)| node)
    }
}

fn collect_wz_files(dir: &Path, visit: &mut impl FnMut(&Path)) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            if path.file_name().and_then(|n| n.to_str()) == Some("_Canvas")
                || !path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with('.'))
            {
                collect_wz_files(&path, visit);
            }
        } else if path.extension().and_then(|e| e.to_str()) == Some("wz") {
            visit(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::image::Vec2;

    fn leaf(name: &str, value: ImageValue) -> Node {
        let mut node = Node::new(name);
        node.value = Some(value);
        node
    }

    fn parent(name: &str, children: Vec<Node>) -> Node {
        let mut node = Node::new(name);
        node.children = children;
        node
    }

    #[test]
    fn get_value_rounds_float_like_convert_to_int32() {
        assert_eq!(
            get_value_i32(Some(&leaf("a", ImageValue::Float(10.4))), 0),
            10
        );
        assert_eq!(
            get_value_i32(Some(&leaf("a", ImageValue::Float(10.5))), 0),
            10
        );
        assert_eq!(
            get_value_i32(Some(&leaf("a", ImageValue::Float(11.5))), 0),
            12
        );
        assert_eq!(
            get_value_i32(Some(&leaf("a", ImageValue::Uint(u32::MAX))), 0),
            -1
        );
        assert_eq!(
            get_value_i32(Some(&leaf("a", ImageValue::Str(" 7 ".into()))), 0),
            7
        );
        assert_eq!(get_value_i32(None, 3), 3);
    }

    #[test]
    fn bitmap_origin_resolves_relative_uol_and_origin() {
        let icon = leaf(
            "icon",
            ImageValue::Png(PngRef {
                width: 32,
                height: 24,
                format: 1,
                scale: 0,
                pages: 0,
                unknown1: 0,
                data_len: 1,
                offset: 0,
                sub_property: Some(std::sync::Arc::new(parent(
                    "",
                    vec![leaf("origin", ImageValue::Vector(Vec2 { x: -5, y: 3 }))],
                ))),
            }),
        );
        let root = parent(
            "9101000.img",
            vec![parent("source", vec![icon]), parent("other", vec![])],
        );
        let uol = leaf("icon", ImageValue::Uol("../source/icon".into()));
        let origin = bitmap_origin(&root, &["other".to_string()], &uol);
        let png = origin.png.expect("UOL 이 아이콘을 풀어야 한다");
        assert_eq!((png.width, png.height), (32, 24));
        assert_eq!(origin.origin, (-5, 3));
    }
}
