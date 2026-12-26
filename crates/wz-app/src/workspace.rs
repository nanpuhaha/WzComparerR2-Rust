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
//! * 단독 이미지: 폴더 안 `<이름>.img` 파일(이미지 본문만 있는 파일, 원본 `Wz_Structure.LoadImg`)은
//!   그 폴더의 이미지 `<이름>.img` 다. 데이터 루트가 `.img` 파일 하나여도 된다.
//!
//! * 팩: `Data/Packs/*.ms`·`*.mn` 은 엔트리 이름이 루트부터의 전체 경로(`Mob/0100100.img`)라 루트에
//!   합친다. 원본이 `Base.wz` 와 함께 여는 것과 같고, 같은 이미지가 있으면 팩의 것이 이긴다.
//!
//! 배치가 섞여 있어도 같은 이름은 하나의 디렉터리로 합친다. 경로 대소문자는 구분한다
//! (원본 `Wz_Node.FindNodeByPath` 와 같다).
//!
//! 디렉터리 트리만 읽고, 이미지는 경로가 그 안으로 들어갈 때 그 이미지 하나만 파싱한다.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wz_core::dirtree::{node_type, DirBlock, DirTree};
use wz_core::image::{ImageValue, Node};
use wz_core::WzArchive;

use crate::engine::PackFile;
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
    /// Classic World(Unity) 데이터의 논리 경로(#171). 원본 `Wzjs_Structure` 가 `Wz_Node` 트리에
    /// 붙는 것처럼 같은 가상 경로 연산이 쓴다.
    Unity(Box<UnityAt>),
}

/// Unity 데이터 안 위치.
#[derive(Debug, Clone)]
pub(crate) struct UnityAt {
    pub source: Arc<wz_unity::classic::ClassicSource>,
    /// 논리 경로(앞뒤 `/` 없음, 맨 위는 빈 문자열).
    pub path: String,
    /// 부모 목록에서 본 이 마디(맨 위는 `None`).
    pub item: Option<crate::ops::UnityListItem>,
}

impl UnityAt {
    /// 이 마디의 가상 경로 종류.
    pub(crate) fn kind(&self) -> NodeKind {
        match self.item.as_ref().map(|i| i.kind.as_str()) {
            None | Some("dir") => NodeKind::Directory,
            Some("image" | "prefab") => NodeKind::Image,
            Some(_) => NodeKind::Property,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ImageRef {
    pub archive: Arc<WzArchive>,
    pub offset: u64,
}

/// 디렉터리 블록이 든 아카이브.
#[derive(Debug, Clone)]
enum Handle {
    Wz(Arc<WzArchive>),
    /// `Packs` 의 팩. 이미지를 읽을 때 연다. 팩이 많아도 `max_open_archives` 를 넘겨 들고 있지 않는다.
    Pack(Arc<PackFile>),
}

impl Handle {
    fn open(&self, engine: &Engine) -> Result<Arc<WzArchive>, AppError> {
        match self {
            Self::Wz(archive) => Ok(Arc::clone(archive)),
            Self::Pack(file) => engine.pack_archive(file),
        }
    }
}

/// 아카이브 하나의 디렉터리 블록.
type Part = (Handle, Arc<ADir>);

/// 여러 출처를 합친 디렉터리.
#[derive(Debug, Clone, Default)]
pub(crate) struct VDir {
    /// 이 디렉터리에 대응하는 실제 폴더.
    fs_dir: Option<PathBuf>,
    /// 실제 폴더의 가상 이름. 자기 분할 팩(`<이름>_NNN.wz`)을 알아보는 데 쓴다. 루트는 없다.
    own_name: Option<String>,
    /// 이 디렉터리 내용을 가진 WZ 디렉터리 블록들.
    parts: Vec<Part>,
    /// 이 디렉터리 내용을 가진 `Packs` 의 블록들. 같은 이름의 이미지는 이쪽이, 여럿이면 뒤의 것이 덮는다.
    packs: Vec<Part>,
    /// 데이터 루트의 읽지 못한 팩. 루트가 아니면 비어 있다.
    unreadable: Vec<(PathBuf, AppError)>,
}

/// 데이터 루트의 `Packs` 를 읽은 트리들.
#[derive(Debug, Default)]
pub(crate) struct PackSet {
    parts: Vec<Part>,
    unreadable: Vec<(PathBuf, AppError)>,
}

impl PackSet {
    /// `packs` 는 `files` 순서이고, 열쇠를 만들지 못한 팩은 `None` 이다.
    pub(crate) fn open(files: &[PathBuf], packs: impl Iterator<Item = Option<PackFile>>) -> Self {
        let mut set = Self::default();
        let opened = wz_core::packs::open_all(files);
        for ((file, pack), opened) in files.iter().zip(packs).zip(opened) {
            let tree = opened.map_err(AppError::from).and_then(|(_, tree)| {
                let pack = pack.ok_or_else(|| AppError::internal("파일을 확인할 수 없다"))?;
                Ok((pack, tree))
            });
            match tree {
                Ok((pack, tree)) => set
                    .parts
                    .push((Handle::Pack(Arc::new(pack)), Arc::new(build_adir(&tree)))),
                Err(err) => {
                    let message = format!("{}: {}", file.display(), err.message);
                    set.unreadable
                        .push((file.clone(), AppError::new(err.code, message)));
                }
            }
        }
        set
    }

    /// 읽은 팩 수.
    pub(crate) fn len(&self) -> usize {
        self.parts.len()
    }

    /// 루트 바로 아래에 `name` 디렉터리를 가진 팩이 있는가.
    pub(crate) fn has_dir(&self, name: &str) -> bool {
        self.parts.iter().any(|(_, adir)| {
            adir.entries
                .iter()
                .any(|e| e.name == name && matches!(e.kind, AKind::Dir(_)))
        })
    }

    /// [`Self::has_dir`] 이거나, 읽지 못해 트리를 볼 수 없는 팩의 파일 이름이 `name` 폴더의 것인가.
    pub(crate) fn may_have_dir(&self, name: &str) -> bool {
        self.has_dir(name)
            || self
                .unreadable
                .iter()
                .any(|(file, _)| wz_core::packs::folder_of(file) == Some(name))
    }
}

impl VDir {
    /// 대응하는 실제 폴더.
    pub(crate) fn fs_dir(&self) -> Option<&Path> {
        self.fs_dir.as_deref()
    }

    /// 실제 폴더는 떼고 WZ 블록만 남긴 사본. 이미 들어간 폴더를 링크로 다시 만났을 때 그
    /// 폴더는 건너뛰되, 이 디렉터리에만 합쳐진 아카이브 내용은 살린다.
    pub(crate) fn without_fs(&self) -> Self {
        Self {
            fs_dir: None,
            own_name: None,
            parts: self.parts.clone(),
            packs: self.packs.clone(),
            unreadable: self.unreadable.clone(),
        }
    }

    fn all_parts(&self) -> impl DoubleEndedIterator<Item = &Part> {
        self.parts.iter().chain(&self.packs)
    }

    /// 블록 순서의 엔트리. 팩의 이미지가 덮은 이미지는 뺀다. 팩이 아닌 WZ 안의 같은 이름은 모두 남긴다.
    fn entries(&self) -> Vec<(&Handle, &AEntry)> {
        let is_image = |entry: &AEntry| matches!(entry.kind, AKind::Image { .. });
        // 이미지 이름 → 그것을 가진 마지막 팩의 블록 번호.
        let mut winner: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for (index, (_, adir)) in self.all_parts().enumerate().skip(self.parts.len()) {
            for entry in adir.entries.iter().filter(|e| is_image(e)) {
                winner.insert(&entry.name, index);
            }
        }
        self.all_parts()
            .enumerate()
            .flat_map(|(index, (handle, adir))| {
                adir.entries.iter().map(move |entry| (index, handle, entry))
            })
            .filter(|(index, _, entry)| {
                !is_image(entry) || winner.get(entry.name.as_str()).is_none_or(|w| w == index)
            })
            .map(|(_, handle, entry)| (handle, entry))
            .collect()
    }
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

/// 데이터 루트 또는 WZ 파일 하나. Classic World(Unity) 클라이언트 폴더도 된다(#171).
#[derive(Debug, Clone)]
pub struct Workspace {
    root: PathBuf,
    /// 루트가 Unity 번들 폴더로 풀리면 true(WZ 데이터에는 `.bundle` 이 없다).
    unity: bool,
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
        let unity = root.is_dir()
            && !has_wz_files(&root)
            && wz_unity::classic::Catalog::resolve_bundle_directory(&root).is_ok();
        Ok(Self { root, unity })
    }

    /// 루트가 Classic World(Unity) 데이터인지.
    #[must_use]
    pub fn is_unity(&self) -> bool {
        self.unity
    }

    /// WZ 데이터에서만 되는 연산이 Classic World(Unity) 루트를 받으면 경로를 풀기 전에
    /// [`crate::ErrorCode::UnsupportedFormat`] 로 멈춘다(잘못된 경로·없는 경로와 구분한다).
    ///
    /// # Errors
    ///
    /// 루트가 Unity 데이터면.
    pub fn require_wz(&self, op: &str) -> Result<(), AppError> {
        if self.unity {
            return Err(crate::ops::unity_ws::unsupported(
                op,
                &self.root.display().to_string(),
            ));
        }
        Ok(())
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
        if self.unity {
            let source = engine.unity_source_with(&self.root, cx)?;
            return crate::ops::unity_ws::resolve(source, &segments.join("/"))
                .map(|at| Located::Unity(Box::new(at)));
        }
        let root = self.root_dir(engine, cx)?;
        let unreadable: String = root
            .unreadable
            .iter()
            .map(|(_, err)| format!("; 읽지 못한 팩 {}", err.message))
            .collect();
        let mut cur = Located::Dir(root);
        for (index, segment) in segments.iter().enumerate() {
            cx.check_cancelled()?;
            cur = child(engine, &cur, segment, cx)?.ok_or_else(|| {
                AppError::not_found(format!(
                    "경로가 없다: {} (`{}` 에서 멈춤){unreadable}",
                    segments.join("/"),
                    segments[..=index].join("/")
                ))
            })?;
        }
        cx.check_cancelled()?;
        Ok(cur)
    }

    fn root_dir(&self, engine: &Engine, cx: &OpContext) -> Result<VDir, AppError> {
        if self.root.is_file() {
            let part = open_part(engine, &self.root, cx)?;
            Ok(VDir {
                fs_dir: None,
                own_name: None,
                parts: vec![part],
                ..VDir::default()
            })
        } else {
            let mut root = vdir_from_fs(engine, &self.root, None, cx)?;
            let packs = engine.packs(&self.root, cx)?;
            root.packs.clone_from(&packs.parts);
            root.unreadable.clone_from(&packs.unreadable);
            Ok(root)
        }
    }
}

/// 폴더 바로 아래에 `.wz`·`.img` 파일이 있는지(있으면 WZ 데이터 루트로 본다).
/// 이름만 `.wz`·`.img` 인 폴더는 세지 않는다(Unity 폴더 안 `backup.img/` 같은 폴더).
fn has_wz_files(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|rd| {
        rd.flatten().any(|e| {
            let path = e.path();
            path.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("wz") || x.eq_ignore_ascii_case("img"))
                && path.is_file()
        })
    })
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
        Located::Unity(at) => crate::ops::unity_ws::children(at)?,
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

/// 이미지 노드의 자식. 중첩 `Property` 는 `value` 안에, 캔버스·원시 데이터·비디오는 앞에 붙은
/// 메타데이터 속성(`sub_property`) 안에 자식을 갖는다.
pub(crate) fn node_children(node: &Node) -> impl Iterator<Item = &Node> {
    let inner = match &node.value {
        Some(ImageValue::Property(inner)) => inner.children.as_slice(),
        Some(ImageValue::Png(png)) => sub_children(png.sub_property.as_deref()),
        Some(ImageValue::RawData(raw)) => sub_children(raw.sub_property.as_deref()),
        Some(ImageValue::Video(video)) => sub_children(video.sub_property.as_deref()),
        _ => &[],
    };
    inner.iter().chain(node.children.iter())
}

fn sub_children(sub: Option<&Node>) -> &[Node] {
    sub.map_or(&[], |sub| sub.children.as_slice())
}

/// 디렉터리 바로 아래 이미지들(이름 순서는 [`children`] 과 같다).
pub(crate) fn dir_images(
    engine: &Engine,
    at: &Located,
    cx: &OpContext,
) -> Result<Vec<(String, ImageRef)>, AppError> {
    let mut out = Vec::new();
    for c in children(at)? {
        if c.kind != NodeKind::Image {
            continue;
        }
        if let Some(Located::Image(image)) = child(engine, at, &c.name, cx)? {
            out.push((c.name, image));
        }
    }
    Ok(out)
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
    cx: &OpContext,
) -> Result<Option<Located>, AppError> {
    match at {
        Located::Dir(dir) => dir_child(engine, dir, name, cx),
        Located::Image(image) => {
            let root = parse(image)?;
            Ok(named_child(&root, name).map(|node| Located::Node {
                image: image.clone(),
                node: node.clone(),
            }))
        }
        Located::Node { image, node } => Ok(named_child(node, name).map(|node| Located::Node {
            image: image.clone(),
            node: node.clone(),
        })),
        Located::Unity(at) => crate::ops::unity_ws::child(at, name),
    }
}

/// 같은 이름이 여럿이면 마지막 것(`wz-db::Arena::find_child`, `docs/known-bugs.md` 와 같은 규칙).
pub(crate) fn named_child<'a>(node: &'a Node, name: &str) -> Option<&'a Node> {
    node_children(node).filter(|n| &*n.name == name).last()
}

/// [`dir_entries`] 의 한 항목. 이름만 정해졌고 아카이브나 하위 폴더는 [`Self::open`] 때 연다.
pub(crate) struct DirEntry<'a> {
    pub(crate) name: String,
    dir: &'a VDir,
    at: EntryAt<'a>,
}

enum EntryAt<'a> {
    Dir,
    Image(&'a Handle, u64),
    /// 오프셋을 풀지 못한 이미지.
    Unresolved,
}

impl DirEntry<'_> {
    /// 읽을 수 있는 이미지인가. 이미지 상한을 [`Self::open`] 전에 볼 때 쓴다.
    pub(crate) fn is_image(&self) -> bool {
        matches!(self.at, EntryAt::Image(..))
    }

    /// 항목을 연다. 오프셋을 풀지 못한 이미지는 `None` 이다.
    pub(crate) fn open(
        &self,
        engine: &Engine,
        cx: &OpContext,
    ) -> Result<Option<Located>, AppError> {
        match self.at {
            EntryAt::Dir => dir_child(engine, self.dir, &self.name, cx),
            EntryAt::Image(handle, offset) => Ok(Some(Located::Image(ImageRef {
                archive: handle.open(engine)?,
                offset,
            }))),
            EntryAt::Unresolved => Ok(None),
        }
    }
}

/// 디렉터리의 자식을 [`children`] 순서대로 준다. [`child`] 와 달리 같은 이름의 이미지가
/// 여럿이면 엔트리마다 자기 이미지를 준다(`Arena::from_archive` 처럼 하나도 빠뜨리지 않는다).
/// 이미 읽은 트리의 이름만 모으고 아카이브는 열지 않는다. 디렉터리가 아니면 빈 목록.
pub(crate) fn dir_entries(at: &Located) -> Result<Vec<DirEntry<'_>>, AppError> {
    let Located::Dir(dir) = at else {
        return Ok(Vec::new());
    };
    // 이름별로 아직 내주지 않은 이미지 엔트리(블록 순서). `dir_children` 도 같은 순서로 이미지를 넣는다.
    let mut images: std::collections::HashMap<&str, std::collections::VecDeque<EntryAt<'_>>> =
        std::collections::HashMap::new();
    for (handle, entry) in dir.entries() {
        if let AKind::Image { offset } = entry.kind {
            images
                .entry(entry.name.as_str())
                .or_default()
                .push_back(offset.map_or(EntryAt::Unresolved, |at| EntryAt::Image(handle, at)));
        }
    }
    Ok(dir_children(dir)?
        .into_iter()
        .map(|(name, kind)| {
            let at = if kind == NodeKind::Image {
                images
                    .get_mut(name.as_str())
                    .and_then(std::collections::VecDeque::pop_front)
                    .unwrap_or(EntryAt::Unresolved)
            } else {
                EntryAt::Dir
            };
            DirEntry { name, dir, at }
        })
        .collect())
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
    for (_, entry) in dir.entries() {
        let kind = match entry.kind {
            AKind::Dir(_) => NodeKind::Directory,
            AKind::Image { .. } => NodeKind::Image,
        };
        push(entry.name.clone(), kind);
    }
    // 읽지 못한 팩에만 있는 폴더도 목록에 둔다. 빼면 루트를 훑는 연산이 그 폴더를 모르고 지나간다.
    // 들어가면 [`dir_child`] 가 그 팩의 오류를 낸다.
    for (file, _) in &dir.unreadable {
        if let Some(folder) = wz_core::packs::folder_of(file) {
            push(folder.to_owned(), NodeKind::Directory);
        }
    }
    Ok(out)
}

fn dir_child(
    engine: &Engine,
    dir: &VDir,
    name: &str,
    cx: &OpContext,
) -> Result<Option<Located>, AppError> {
    // 읽지 못한 팩의 폴더면 이미지가 조용히 빠지지 않게 알린다. 다른 폴더까지 막지는 않는다.
    if let Some((_, err)) = dir
        .unreadable
        .iter()
        .find(|(file, _)| wz_core::packs::folder_of(file) == Some(name))
    {
        return Err(err.clone());
    }

    // 이미지가 먼저다: 같은 이름의 디렉터리와 이미지는 실제로 함께 나오지 않는다.
    // 같은 이름의 이미지가 여럿이면 마지막 것이다(속성 노드와 같은 규칙).
    for (handle, adir) in dir.all_parts().rev() {
        for entry in adir.entries.iter().rev() {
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
                    archive: handle.open(engine)?,
                    offset,
                })));
            }
        }
    }

    let mut merged = VDir::default();
    let mut found = false;
    // 이름은 사용자 경로나 WZ 엔트리(남이 만든 파일)에서 온다. 실제 폴더 하나를 가리키는
    // 평범한 이름일 때만 파일 시스템에 붙인다 — `..`·절대 경로·구분자로 루트를 벗어나지 않게.
    if let (Some(fs_dir), true) = (&dir.fs_dir, is_plain_component(name)) {
        let listing = fs_listing(fs_dir, dir.own_name.as_deref())?;
        if listing.dirs.iter().any(|d| d == name) {
            merged = vdir_from_fs(engine, &fs_dir.join(name), Some(name), cx)?;
            found = true;
        }
        if let Some(files) = listing.legacy_wz.get(name) {
            for file in files {
                merged.parts.push(open_part(engine, file, cx)?);
            }
            found = true;
        }
    }
    for (from, into) in [
        (&dir.parts, &mut merged.parts),
        (&dir.packs, &mut merged.packs),
    ] {
        for (handle, adir) in from {
            for entry in adir.entries.iter().filter(|e| e.name == name) {
                if let AKind::Dir(sub) = &entry.kind {
                    into.push((handle.clone(), Arc::clone(sub)));
                    found = true;
                }
            }
        }
    }
    Ok(found.then_some(Located::Dir(merged)))
}

/// 경로 구성 요소 하나로만 해석되는 이름인가(`..`·`.`·구분자·드라이브·루트 없음).
pub(crate) fn is_plain_component(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':', '\0'])
        && matches!(
            Path::new(name).components().collect::<Vec<_>>().as_slice(),
            [std::path::Component::Normal(_)]
        )
}

struct FsListing {
    /// 하위 폴더 이름(정렬).
    dirs: Vec<String>,
    /// 이 폴더 자신의 분할 팩(`<이름>.wz`, `<이름>_NNN.wz`).
    own_packs: Vec<PathBuf>,
    /// 예전 배치: `<줄기>.wz` → `줄기` 디렉터리.
    legacy_wz: std::collections::BTreeMap<String, Vec<PathBuf>>,
    /// 단독 이미지 파일(`<이름>.img`, 정렬). 이 폴더의 이미지가 된다.
    images: Vec<PathBuf>,
}

fn fs_listing(dir: &Path, own_name: Option<&str>) -> Result<FsListing, AppError> {
    let io_err =
        |path: &Path, err: std::io::Error| AppError::internal(format!("{}: {err}", path.display()));
    let read = std::fs::read_dir(dir).map_err(|err| io_err(dir, err))?;
    let mut dirs = Vec::new();
    let mut own_packs = Vec::new();
    let mut legacy_wz: std::collections::BTreeMap<String, Vec<PathBuf>> =
        std::collections::BTreeMap::new();
    let mut images = Vec::new();
    for entry in read {
        // 읽지 못한 항목을 건너뛰면 목록이 조용히 빠진다. 오류로 알린다.
        let entry = entry.map_err(|err| io_err(dir, err))?;
        let path = entry.path();
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if file_name.starts_with('.') {
            continue;
        }
        let file_type = entry.file_type().map_err(|err| io_err(&path, err))?;
        let is_dir = if file_type.is_symlink() {
            match std::fs::metadata(&path) {
                Ok(meta) => meta.is_dir(),
                // 가리키는 곳이 없는 링크는 없는 것과 같다.
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                Err(err) => return Err(io_err(&path, err)),
            }
        } else {
            file_type.is_dir()
        };
        if is_dir {
            dirs.push(file_name.to_owned());
            continue;
        }
        if Path::new(file_name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("img"))
        {
            images.push(path);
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
    images.sort();
    Ok(FsListing {
        dirs,
        own_packs,
        legacy_wz,
        images,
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

fn vdir_from_fs(
    engine: &Engine,
    dir: &Path,
    own_name: Option<&str>,
    cx: &OpContext,
) -> Result<VDir, AppError> {
    let listing = fs_listing(dir, own_name)?;
    let mut parts = Vec::new();
    for pack in &listing.own_packs {
        parts.push(open_part(engine, pack, cx)?);
    }
    // 단독 이미지는 분할 팩 다음이다. 같은 이름이면 뒤에 붙은 것(단독 파일)이 이긴다.
    // `.img` 라는 이름만 같은 다른 파일은 폴더 전체를 막지 않게 건너뛴다(취소·입출력 오류는 알린다).
    for image in &listing.images {
        match open_part(engine, image, cx) {
            Ok(part) => parts.push(part),
            Err(err)
                if matches!(
                    err.code,
                    crate::ErrorCode::UnsupportedFormat | crate::ErrorCode::CorruptData
                ) => {}
            Err(err) => return Err(err),
        }
    }
    Ok(VDir {
        fs_dir: Some(dir.to_path_buf()),
        own_name: own_name.map(str::to_owned),
        parts,
        ..VDir::default()
    })
}

/// WZ 파일 하나를 열어 디렉터리 트리를 읽는다. 파일 하나의 트리 읽기는 중간에 멈출 수 없으니
/// 파일마다 앞뒤로 취소를 본다.
fn open_part(engine: &Engine, file: &Path, cx: &OpContext) -> Result<Part, AppError> {
    cx.check_cancelled()?;
    let archive = engine.archive(file, 0)?;
    cx.check_cancelled()?;
    let tree = archive.read_tree().map_err(AppError::from)?;
    cx.check_cancelled()?;
    Ok((Handle::Wz(archive), Arc::new(build_adir(&tree))))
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
    fn only_plain_names_reach_the_file_system() {
        assert!(is_plain_component("Weapon"));
        assert!(is_plain_component("01302000.img"));
        for bad in ["", ".", "..", "a/b", "a\\b", "/etc", "C:", "C:\\x", "a\0b"] {
            assert!(!is_plain_component(bad), "{bad:?}");
        }
    }

    fn leaf(name: &str) -> Node {
        Node {
            name: Arc::from(name),
            value: Some(ImageValue::Int(1)),
            children: Vec::new(),
        }
    }

    #[test]
    fn canvas_metadata_is_reachable_as_children() {
        let meta = Node {
            name: Arc::from(""),
            value: None,
            children: vec![leaf("origin"), leaf("z")],
        };
        let canvas = Node {
            name: Arc::from("icon"),
            value: Some(ImageValue::Png(wz_core::image::PngRef {
                width: 1,
                height: 1,
                format: 1,
                scale: 0,
                pages: 0,
                unknown1: 0,
                data_len: 0,
                offset: 0,
                sub_property: Some(Arc::new(meta)),
            })),
            children: vec![leaf("after")],
        };
        let names: Vec<_> = node_children(&canvas).map(|n| &*n.name).collect();
        assert_eq!(names, ["origin", "z", "after"]);
    }

    #[test]
    fn duplicate_names_resolve_to_the_last_one() {
        let mut first = leaf("dup");
        first.value = Some(ImageValue::Int(1));
        let mut last = leaf("dup");
        last.value = Some(ImageValue::Int(2));
        let parent = Node {
            name: Arc::from("p"),
            value: None,
            children: vec![first, leaf("other"), last],
        };
        assert_eq!(
            named_child(&parent, "dup").and_then(|n| n.value.clone()),
            Some(ImageValue::Int(2))
        );
    }

    #[test]
    fn cancelled_root_load_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(dir.path()).unwrap();
        let cx = OpContext::new(
            Arc::new(std::sync::atomic::AtomicBool::new(true)),
            crate::ArtifactPolicy::new(dir.path().to_path_buf()),
        );
        let err = ws.resolve(&Engine::default(), "", &cx).unwrap_err();
        assert_eq!(err.code, crate::ErrorCode::Cancelled);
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
