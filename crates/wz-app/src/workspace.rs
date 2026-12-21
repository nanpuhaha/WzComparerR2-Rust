//! 가상 경로 — 데이터 루트(또는 WZ 파일 하나)를 `Character/Weapon/01302000.img/info/icon` 같은
//! 경로 하나로 다룬다.
//!
//! # 데이터 루트 배치
//!
//! * 예전 배치: `Data/Character.wz` 파일 하나가 `Character` 디렉터리다.
//! * 분할 팩 배치: `Data/Character/Character_000.wz`, `Character_001.wz` … 이
//!   `Character` 디렉터리의 내용을 나눠 갖고, 하위 폴더(`Data/Character/Weapon/Weapon_000.wz`)가
//!   하위 디렉터리다.
//!
//! 두 배치가 섞여 있어도 같은 이름은 하나의 디렉터리로 합친다. 경로 대소문자는 구분한다
//! (원본 `Wz_Node.FindNodeByPath` 와 같다).
//!
//! 디렉터리 트리만 읽고, 이미지는 경로가 그 안으로 들어갈 때 그 이미지 하나만 파싱한다.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wz_core::dirtree::{node_type, DirBlock, DirTree};
use wz_core::image::{ImageValue, Node};
use wz_core::WzArchive;

use crate::{AppError, Engine, OpContext};

/// 노드 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    /// 디렉터리(폴더·WZ 디렉터리 블록).
    Directory,
    /// `.img` 이미지. 들어가면 속성 노드가 나온다.
    Image,
    /// 이미지 안의 속성 노드.
    Property,
}

/// 해석된 위치.
#[derive(Debug, Clone)]
pub(crate) enum Located {
    Dir(VDir),
    /// 이미지 루트(아직 파싱 전).
    Image(ImageRef),
    /// 이미지 안 노드. `node` 는 그 노드의 사본이다.
    Node {
        image: ImageRef,
        node: Node,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct ImageRef {
    pub archive: Arc<WzArchive>,
    pub offset: u64,
}

/// 여러 출처를 합친 디렉터리.
#[derive(Debug, Clone, Default)]
pub(crate) struct VDir {
    /// 이 디렉터리에 대응하는 실제 폴더.
    fs_dir: Option<PathBuf>,
    /// 실제 폴더의 가상 이름. 자기 분할 팩(`<이름>_NNN.wz`)을 알아보는 데 쓴다. 루트는 없다.
    own_name: Option<String>,
    /// 이 디렉터리 내용을 가진 WZ 디렉터리 블록들.
    parts: Vec<(Arc<WzArchive>, Arc<ADir>)>,
}

/// WZ 디렉터리 블록을 이름 트리로 펼친 것.
#[derive(Debug, Default)]
pub(crate) struct ADir {
    entries: Vec<AEntry>,
}

#[derive(Debug)]
struct AEntry {
    name: String,
    kind: AKind,
}

#[derive(Debug)]
enum AKind {
    Dir(Arc<ADir>),
    Image { offset: Option<u64> },
}

/// 목록의 한 줄.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Child {
    /// 이름.
    pub name: String,
    /// 종류.
    pub kind: NodeKind,
    /// 속성 노드의 값 타입(`Int`, `Canvas` …). 디렉터리·이미지는 없다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_type: Option<String>,
    /// 속성 노드의 자식 수. 디렉터리·이미지는 펼치기 전이라 없다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub children: Option<usize>,
}

/// 데이터 루트 또는 WZ 파일 하나.
#[derive(Debug, Clone)]
pub struct Workspace {
    root: PathBuf,
}

impl Workspace {
    /// 경로를 연다. 폴더면 데이터 루트, 파일이면 그 WZ 파일 하나가 루트다.
    ///
    /// # Errors
    ///
    /// 경로가 없으면 [`crate::ErrorCode::NotFound`].
    pub fn open(root: &Path) -> Result<Self, AppError> {
        let root = std::fs::canonicalize(root).map_err(|err| match err.kind() {
            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => {
                AppError::not_found(format!("데이터 루트가 없다: {}", root.display()))
            }
            _ => AppError::internal(format!("{}: {err}", root.display())),
        })?;
        Ok(Self { root })
    }

    /// 루트 경로(절대).
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn resolve(
        &self,
        engine: &Engine,
        path: &str,
        cx: &OpContext,
    ) -> Result<Located, AppError> {
        let segments = split_path(path)?;
        let mut cur = Located::Dir(self.root_dir(engine)?);
        for (index, segment) in segments.iter().enumerate() {
            cx.check_cancelled()?;
            cur = child(engine, &cur, segment)?.ok_or_else(|| {
                AppError::not_found(format!(
                    "경로가 없다: {} (`{}` 에서 멈춤)",
                    segments.join("/"),
                    segments[..=index].join("/")
                ))
            })?;
        }
        Ok(cur)
    }

    fn root_dir(&self, engine: &Engine) -> Result<VDir, AppError> {
        if self.root.is_file() {
            let archive = engine.archive(&self.root, 0)?;
            let tree = archive.read_tree().map_err(AppError::from)?;
            Ok(VDir {
                fs_dir: None,
                own_name: None,
                parts: vec![(archive, Arc::new(build_adir(&tree)))],
            })
        } else {
            vdir_from_fs(engine, &self.root, None)
        }
    }
}

/// `a/b//c/` → `["a","b","c"]`. `..` 와 `.` 는 받지 않는다(가상 경로에는 상위 이동이 없다).
pub(crate) fn split_path(path: &str) -> Result<Vec<&str>, AppError> {
    let segments: Vec<&str> = path.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    if let Some(bad) = segments.iter().find(|s| **s == ".." || **s == ".") {
        return Err(AppError::invalid_input(format!(
            "가상 경로에 `{bad}` 를 쓸 수 없다: {path}"
        )));
    }
    Ok(segments)
}

/// 위치의 자식 목록.
pub(crate) fn children(at: &Located) -> Result<Vec<Child>, AppError> {
    Ok(match at {
        Located::Dir(dir) => dir_children(dir)?
            .into_iter()
            .map(|(name, kind)| Child {
                name,
                kind,
                value_type: None,
                children: None,
            })
            .collect(),
        Located::Image(image) => node_children(&parse(image)?).map(property_child).collect(),
        Located::Node { node, .. } => node_children(node).map(property_child).collect(),
    })
}

fn property_child(node: &Node) -> Child {
    Child {
        name: node.name.to_string(),
        kind: NodeKind::Property,
        value_type: Some(value_type(node).to_owned()),
        children: Some(node_children(node).count()),
    }
}

pub(crate) fn value_type(node: &Node) -> &'static str {
    node.value
        .as_ref()
        .map_or("Property", ImageValue::type_name)
}

/// 이미지 노드의 자식. 중첩 `Property` 는 `value` 안에 자식을 갖는다.
pub(crate) fn node_children(node: &Node) -> impl Iterator<Item = &Node> {
    let inner = match &node.value {
        Some(ImageValue::Property(inner)) => inner.children.as_slice(),
        _ => &[],
    };
    inner.iter().chain(node.children.iter())
}

pub(crate) fn parse(image: &ImageRef) -> Result<Node, AppError> {
    image
        .archive
        .parse_image_at(image.offset)
        .map_err(AppError::from)
}

pub(crate) fn child(
    engine: &Engine,
    at: &Located,
    name: &str,
) -> Result<Option<Located>, AppError> {
    match at {
        Located::Dir(dir) => dir_child(engine, dir, name),
        Located::Image(image) => {
            let root = parse(image)?;
            let found = node_children(&root)
                .find(|n| &*n.name == name)
                .map(|node| Located::Node {
                    image: image.clone(),
                    node: node.clone(),
                });
            Ok(found)
        }
        Located::Node { image, node } => {
            Ok(node_children(node)
                .find(|n| &*n.name == name)
                .map(|node| Located::Node {
                    image: image.clone(),
                    node: node.clone(),
                }))
        }
    }
}

/// 디렉터리의 자식 이름과 종류. 실제 폴더 → 예전 배치 `.wz` → WZ 블록 순서이고 같은 이름의
/// 디렉터리는 한 번만 나온다.
fn dir_children(dir: &VDir) -> Result<Vec<(String, NodeKind)>, AppError> {
    let mut out: Vec<(String, NodeKind)> = Vec::new();
    let mut push = |name: String, kind: NodeKind| {
        if kind == NodeKind::Directory
            && out
                .iter()
                .any(|(n, k)| *k == NodeKind::Directory && *n == name)
        {
            return;
        }
        out.push((name, kind));
    };
    if let Some(fs_dir) = &dir.fs_dir {
        let listing = fs_listing(fs_dir, dir.own_name.as_deref())?;
        for sub in listing.dirs {
            push(sub, NodeKind::Directory);
        }
        for stem in listing.legacy_wz.keys() {
            push(stem.clone(), NodeKind::Directory);
        }
    }
    for (_, adir) in &dir.parts {
        for entry in &adir.entries {
            let kind = match entry.kind {
                AKind::Dir(_) => NodeKind::Directory,
                AKind::Image { .. } => NodeKind::Image,
            };
            push(entry.name.clone(), kind);
        }
    }
    Ok(out)
}

fn dir_child(engine: &Engine, dir: &VDir, name: &str) -> Result<Option<Located>, AppError> {
    // 이미지가 먼저다: 같은 이름의 디렉터리와 이미지는 실제로 함께 나오지 않는다.
    for (archive, adir) in &dir.parts {
        for entry in &adir.entries {
            if entry.name != name {
                continue;
            }
            if let AKind::Image { offset } = entry.kind {
                let offset = offset.ok_or_else(|| {
                    AppError::new(
                        crate::ErrorCode::CorruptData,
                        format!("이미지 `{name}` 의 오프셋을 풀지 못했다"),
                    )
                })?;
                return Ok(Some(Located::Image(ImageRef {
                    archive: Arc::clone(archive),
                    offset,
                })));
            }
        }
    }

    let mut merged = VDir::default();
    let mut found = false;
    if let Some(fs_dir) = &dir.fs_dir {
        let sub = fs_dir.join(name);
        if sub.is_dir() {
            merged = vdir_from_fs(engine, &sub, Some(name))?;
            found = true;
        }
        if let Some(files) = fs_listing(fs_dir, dir.own_name.as_deref())?
            .legacy_wz
            .remove(name)
        {
            for file in files {
                merged.parts.push(open_part(engine, &file)?);
            }
            found = true;
        }
    }
    for (archive, adir) in &dir.parts {
        for entry in &adir.entries {
            if entry.name != name {
                continue;
            }
            if let AKind::Dir(sub) = &entry.kind {
                merged.parts.push((Arc::clone(archive), Arc::clone(sub)));
                found = true;
            }
        }
    }
    Ok(found.then_some(Located::Dir(merged)))
}

struct FsListing {
    /// 하위 폴더 이름(정렬).
    dirs: Vec<String>,
    /// 이 폴더 자신의 분할 팩(`<이름>.wz`, `<이름>_NNN.wz`).
    own_packs: Vec<PathBuf>,
    /// 예전 배치: `<줄기>.wz` → `줄기` 디렉터리.
    legacy_wz: std::collections::BTreeMap<String, Vec<PathBuf>>,
}

fn fs_listing(dir: &Path, own_name: Option<&str>) -> Result<FsListing, AppError> {
    let read = std::fs::read_dir(dir)
        .map_err(|err| AppError::internal(format!("{}: {err}", dir.display())))?;
    let mut dirs = Vec::new();
    let mut own_packs = Vec::new();
    let mut legacy_wz: std::collections::BTreeMap<String, Vec<PathBuf>> =
        std::collections::BTreeMap::new();
    for entry in read.flatten() {
        let path = entry.path();
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if file_name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            dirs.push(file_name.to_owned());
            continue;
        }
        let Some(stem) = file_name.strip_suffix(".wz") else {
            continue;
        };
        if own_name.is_some_and(|own| is_own_pack(stem, own)) {
            own_packs.push(path);
        } else {
            legacy_wz.entry(stem.to_owned()).or_default().push(path);
        }
    }
    dirs.sort();
    own_packs.sort();
    Ok(FsListing {
        dirs,
        own_packs,
        legacy_wz,
    })
}

/// `Character` 폴더의 `Character.wz`, `Character_000.wz` …
fn is_own_pack(stem: &str, own: &str) -> bool {
    stem == own
        || stem
            .strip_prefix(own)
            .and_then(|rest| rest.strip_prefix('_'))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn vdir_from_fs(engine: &Engine, dir: &Path, own_name: Option<&str>) -> Result<VDir, AppError> {
    let listing = fs_listing(dir, own_name)?;
    let mut parts = Vec::new();
    for pack in &listing.own_packs {
        parts.push(open_part(engine, pack)?);
    }
    Ok(VDir {
        fs_dir: Some(dir.to_path_buf()),
        own_name: own_name.map(str::to_owned),
        parts,
    })
}

fn open_part(engine: &Engine, file: &Path) -> Result<(Arc<WzArchive>, Arc<ADir>), AppError> {
    let archive = engine.archive(file, 0)?;
    let tree = archive.read_tree().map_err(AppError::from)?;
    Ok((archive, Arc::new(build_adir(&tree))))
}

/// `DirTree` 의 평탄 블록 목록을 이름 트리로. 하위 블록은 `DIRECTORY` 엔트리의 깊이 우선
/// 순서로 소비된다(`wz-db::Arena::from_archive` 와 같은 규칙).
fn build_adir(tree: &DirTree) -> ADir {
    let mut cursor = 0usize;
    build_block(&tree.root, &tree.blocks, &mut cursor, 0)
}

fn build_block(block: &DirBlock, blocks: &[DirBlock], cursor: &mut usize, depth: usize) -> ADir {
    let mut entries = Vec::with_capacity(block.entries.len());
    for raw in &block.entries {
        let Some(name) = raw.name.as_deref() else {
            // 이름이 참조로만 있는 엔트리(PKG1 `IMAGE_NAMED_BY_REF`)는 경로로 가리킬 수 없다.
            continue;
        };
        let kind = if raw.node_type == node_type::DIRECTORY {
            let sub = match blocks.get(*cursor) {
                Some(sub) if depth < 64 => {
                    *cursor += 1;
                    build_block(sub, blocks, cursor, depth + 1)
                }
                _ => ADir::default(),
            };
            AKind::Dir(Arc::new(sub))
        } else {
            AKind::Image { offset: raw.offset }
        };
        entries.push(AEntry {
            name: name.to_owned(),
            kind,
        });
    }
    ADir { entries }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_path_rejects_parent_segments() {
        assert_eq!(split_path("/a//b\\c/").unwrap(), ["a", "b", "c"]);
        assert!(split_path("a/../b").is_err());
        assert!(split_path("./a").is_err());
        assert!(split_path("").unwrap().is_empty());
    }

    #[test]
    fn own_pack_names() {
        assert!(is_own_pack("Character", "Character"));
        assert!(is_own_pack("Character_000", "Character"));
        assert!(!is_own_pack("Character_", "Character"));
        assert!(!is_own_pack("Character_x1", "Character"));
        assert!(!is_own_pack("Weapon_000", "Character"));
    }
}
