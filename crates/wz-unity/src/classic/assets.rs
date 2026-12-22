//! 원본 `WzjsNodeBuilder` 가 카탈로그 열쇠 밖에 더 만드는 마디(#170).
//!
//! * `_Prefab/<경로>.prefab`: 프리팹 이미지. 펼치면 GameObject 계층([`super::prefab`]).
//! * `_Prefab/_Texture2D/<번들> [<노드>]/<이름> [<PathID>]`: 프리팹이 든 SerializedFile 의 Texture2D.
//! * `<분류>/_SpriteSheet/<나머지>`·`_SpriteSheet/<열쇠>`: 시트 아틀라스(지역판별 페이지).
//! * `<분류>/_SpriteSet/<나머지>`: 스프라이트셋이 쓰는 텍스처 페이지.
//!
//! 이 마디들은 [`ClassicSource::asset_children`] 으로 펼치고 그림은 [`ClassicSource::asset_canvas`]
//! 로 얻는다.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::prefab::{PrefabNode, PrefabNodeKind, PrefabReader};
use super::source::{lock, ClassicSource};
use super::EntryLocation;
use crate::error::{unity_err, Result};
use crate::texture::RgbaImage;

/// 원본 `WzjsNodeBuilder` 의 이름들.
pub const PREFAB_NODE: &str = "_Prefab";
pub const TEXTURE_NODE: &str = "_Texture2D";
pub const SPRITE_SHEET_NODE: &str = "_SpriteSheet";
pub const SPRITE_SET_NODE: &str = "_SpriteSet";

const PREFAB_CACHE_CAPACITY: usize = 16;

/// 펼친 마디 하나.
#[derive(Debug, Clone, PartialEq)]
pub struct AssetChild {
    pub name: String,
    pub kind: AssetKind,
    /// 원본 `UnityPrefabNodeInfo.Fields`. 정보 마디가 아니면 비어 있다.
    pub fields: Vec<String>,
    /// 자식 수. 펼쳐 봐야 아는 폴더·프리팹은 `None`.
    pub children: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetKind {
    /// 이름만 있는 폴더.
    Folder,
    /// 프리팹 이미지(`.prefab`).
    Prefab,
    /// GameObject·컴포넌트 설명(값은 형식 이름).
    Info(String),
    /// 그림.
    Canvas,
}

/// 경로가 가리키는 그림의 출처.
#[derive(Debug, Clone, PartialEq)]
enum CanvasSource {
    Texture(EntryLocation),
    Sprite {
        sprite: EntryLocation,
        texture: EntryLocation,
    },
    /// 시트 열쇠의 아틀라스(지역판, 페이지).
    Sheet {
        key: String,
    },
    /// 스프라이트셋 텍스처 페이지들.
    SetPages(Vec<EntryLocation>),
}

/// 열쇠 밖 마디 경로인지(`_Prefab/…`, `_SpriteSheet/…`, `<분류>/_SpriteSheet/…`, `<분류>/_SpriteSet/…`).
#[must_use]
pub fn is_asset_path(path: &str) -> bool {
    let mut segments = path.trim_matches('/').split('/');
    let first = segments.next().unwrap_or("");
    if first == PREFAB_NODE || first == SPRITE_SHEET_NODE {
        return true;
    }
    matches!(segments.next(), Some(SPRITE_SHEET_NODE | SPRITE_SET_NODE))
}

impl ClassicSource {
    /// 원본 `UnityPrefab.Populate`: `_Prefab` 뒤 열쇠(예: `UI/UIMiniMap.prefab`)의 GameObject 트리.
    /// 반환하는 마디의 자식이 프리팹 이미지의 자식이다.
    pub fn prefab(&self, key: &str) -> Result<Arc<PrefabNode>> {
        if let Some(t) = lock(&self.prefabs).get(key) {
            return Ok(t);
        }
        let entry = self
            .catalog
            .prefabs
            .get(key)
            .ok_or_else(|| unity_err!("프리팹이 없다: {key}"))?;
        let read = |loc: &EntryLocation| self.read_entry(loc);
        let reader = PrefabReader { entry, read: &read };
        let name = key.rsplit('/').next().unwrap_or(key);
        let mut root = PrefabNode {
            name: name.to_string(),
            kind: PrefabNodeKind::Folder,
            fields: Vec::new(),
            children: Vec::new(),
        };
        root.children = reader.populate()?;
        let root = Arc::new(root);
        lock(&self.prefabs).insert(
            key,
            root.clone(),
            |_| 0,
            (PREFAB_CACHE_CAPACITY, usize::MAX),
        );
        Ok(root)
    }

    /// 원본 `AppendImageAssets`: 파일 이름(`<번들> [<노드>]`) → `(이름 [PathID], 위치)`.
    pub fn prefab_textures(&self) -> BTreeMap<String, Vec<(String, EntryLocation)>> {
        let mut out: BTreeMap<String, Vec<(String, EntryLocation)>> = BTreeMap::new();
        let mut seen: BTreeSet<(usize, usize)> = BTreeSet::new();
        let read = |loc: &EntryLocation| self.read_entry(loc);
        for entry in self.catalog.prefabs.values() {
            if !seen.insert((entry.bundle_index, entry.node_index)) {
                continue;
            }
            let reader = PrefabReader { entry, read: &read };
            let textures = reader.textures();
            if textures.is_empty() {
                continue;
            }
            let bundle = self
                .catalog
                .bundles
                .get(entry.bundle_index)
                .map_or("?", |b| b.name.as_str());
            out.entry(format!("{bundle} [{}]", entry.node_index))
                .or_default()
                .extend(textures);
        }
        out
    }

    /// 열쇠 밖 마디가 있는 맨 위 폴더 이름(목록에 덧붙인다). `dir` 은 `list` 와 같은 논리 폴더.
    pub(crate) fn asset_dirs(&self, dir: &str) -> Vec<String> {
        let mut out = Vec::new();
        if dir.is_empty() {
            if !self.catalog.prefabs.is_empty() {
                out.push(PREFAB_NODE.to_string());
            }
            if self.sheet_keys(None).next().is_some() {
                out.push(SPRITE_SHEET_NODE.to_string());
            }
        } else if !dir.contains('/') {
            if self.sheet_keys(Some(dir)).next().is_some() {
                out.push(SPRITE_SHEET_NODE.to_string());
            }
            if !self.set_keys(dir).is_empty() {
                out.push(SPRITE_SET_NODE.to_string());
            }
        }
        out
    }

    /// 아틀라스가 있는 시트 열쇠. `category` 가 `None` 이면 분류 없는(`/` 없는) 열쇠.
    fn sheet_keys<'a>(&'a self, category: Option<&'a str>) -> impl Iterator<Item = &'a String> {
        self.catalog
            .image
            .sheets_by_path
            .iter()
            .filter(|(_, variants)| {
                variants
                    .values()
                    .any(|v| v.index_location.is_some() && !v.atlas_pages.is_empty())
            })
            .map(|(k, _)| k)
            .filter(move |k| match category {
                None => !k.contains('/'),
                // 원본: 분류 노드가 `Wzjs_File` 이 아니면 건너뛴다.
                Some(c) => {
                    k.strip_prefix(c)
                        .is_some_and(|rest| rest.starts_with('/') && rest.len() > 1)
                        && self.is_file_category(c)
                }
            })
    }

    /// 원본에서 `Wzjs_File` 이 붙는 분류(카탈로그 열쇠·소리 묶음이 그 아래에 있는 맨 위 폴더).
    fn is_file_category(&self, category: &str) -> bool {
        let lead = format!("{category}/");
        self.catalog.entries.keys().any(|k| k.starts_with(&lead))
            || self.catalog.sound.keys().any(|k| k.starts_with(&lead))
    }

    /// `category/_SpriteSet` 아래 경로 → 셋 열쇠. 원본처럼 첫 조각이 분류가 아니면(예:
    /// `TW/UI/…`) 둘째 조각을 분류로 보고 첫 조각을 그 아래 폴더로 둔다(`UI/_SpriteSet/TW/…`).
    fn set_keys(&self, category: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for (key, sprites) in &self.catalog.image.set_assets {
            if sprites.is_empty() {
                continue;
            }
            let parts: Vec<&str> = key.split('/').collect();
            let index = usize::from(!self.is_file_category(parts[0]));
            if parts.len() <= index + 1
                || parts[index] != category
                || !self.is_file_category(category)
            {
                continue;
            }
            let mut rel: Vec<&str> = Vec::new();
            if index == 1 {
                rel.push(parts[0]);
            }
            rel.extend(&parts[index + 1..]);
            out.push((rel.join("/"), key.clone()));
        }
        out
    }

    /// 열쇠 밖 마디(`_Prefab`·`_SpriteSheet`·`_SpriteSet` 아래)의 자식. 그런 경로가 아니면 `None`.
    ///
    /// # Errors
    ///
    /// 경로가 없거나 프리팹을 읽지 못하면 오류.
    pub fn asset_children(&self, path: &str) -> Result<Option<Vec<AssetChild>>> {
        let path = path.trim_matches('/');
        let segments: Vec<&str> = path.split('/').collect();
        if segments.first() == Some(&PREFAB_NODE) {
            return self.prefab_children(&segments[1..]).map(Some);
        }
        let (category, rest) = match segments
            .iter()
            .position(|s| *s == SPRITE_SHEET_NODE || *s == SPRITE_SET_NODE)
        {
            Some(0) => (None, &segments[..]),
            Some(1) => (Some(segments[0]), &segments[1..]),
            _ => return Ok(None),
        };
        let folder = rest[0];
        let prefix = rest[1..].join("/");
        let relative: Vec<String> = if folder == SPRITE_SHEET_NODE {
            let under = |k: &str| -> Option<String> {
                let k = match category {
                    Some(c) => k.strip_prefix(c)?.strip_prefix('/')?,
                    None => k,
                };
                Some(k.to_string())
            };
            self.sheet_keys(category).filter_map(|k| under(k)).collect()
        } else {
            let Some(category) = category else {
                return Ok(None);
            };
            self.set_keys(category)
                .into_iter()
                .map(|(rel, _)| rel)
                .collect()
        };
        let children = folder_listing(&relative, &prefix);
        if children.is_empty() {
            return Err(unity_err!("Unity 경로가 없다: {path}"));
        }
        Ok(Some(children))
    }

    fn prefab_children(&self, rest: &[&str]) -> Result<Vec<AssetChild>> {
        if rest.first() == Some(&TEXTURE_NODE) {
            let textures = self.prefab_textures();
            return match rest.get(1) {
                None => Ok(textures
                    .iter()
                    .map(|(file, list)| folder(file, Some(list.len())))
                    .collect()),
                Some(file) if rest.len() == 2 => textures
                    .get(*file)
                    .map(|list| list.iter().map(|(name, _)| canvas(name, 0)).collect())
                    .ok_or_else(|| unity_err!("프리팹 텍스처 파일이 없다: {file}")),
                Some(_) => Err(unity_err!(
                    "텍스처 아래에는 마디가 없다: {}",
                    rest.join("/")
                )),
            };
        }
        let joined = rest.join("/");
        if let Some((key, inner)) = self.split_prefab(&joined) {
            let tree = self.prefab(&key)?;
            let node = tree
                .find(&inner)
                .ok_or_else(|| unity_err!("프리팹 마디가 없다: {key}/{inner}"))?;
            return Ok(node.children.iter().map(prefab_child).collect());
        }
        let keys: Vec<String> = self.catalog.prefabs.keys().cloned().collect();
        let mut children: Vec<AssetChild> = folder_listing(&keys, &joined)
            .into_iter()
            .map(|mut c| {
                if c.kind == AssetKind::Canvas {
                    c.kind = AssetKind::Prefab;
                    c.children = None;
                }
                c
            })
            .collect();
        if rest.is_empty() && !self.prefab_textures().is_empty() {
            children.insert(0, folder(TEXTURE_NODE, None));
        }
        if children.is_empty() {
            return Err(unity_err!("프리팹 경로가 없다: _Prefab/{joined}"));
        }
        Ok(children)
    }

    /// `_Prefab` 뒤 경로를 (프리팹 열쇠, 안 경로)로.
    fn split_prefab(&self, path: &str) -> Option<(String, String)> {
        self.catalog.prefabs.keys().find_map(|key| {
            if path == key {
                return Some((key.clone(), String::new()));
            }
            path.strip_prefix(key.as_str())
                .and_then(|r| r.strip_prefix('/'))
                .map(|inner| (key.clone(), inner.to_string()))
        })
    }

    fn canvas_source(&self, path: &str) -> Result<CanvasSource> {
        let path = path.trim_matches('/');
        let segments: Vec<&str> = path.split('/').collect();
        if segments.first() == Some(&PREFAB_NODE) {
            if segments.get(1) == Some(&TEXTURE_NODE) && segments.len() == 4 {
                return self
                    .prefab_textures()
                    .get(segments[2])
                    .and_then(|list| list.iter().find(|(n, _)| n == segments[3]))
                    .map(|(_, loc)| CanvasSource::Texture(*loc))
                    .ok_or_else(|| unity_err!("프리팹 텍스처가 없다: {path}"));
            }
            let joined = segments[1..].join("/");
            let (key, inner) = self
                .split_prefab(&joined)
                .ok_or_else(|| unity_err!("프리팹 경로가 없다: {path}"))?;
            let tree = self.prefab(&key)?;
            return match tree.find(&inner).map(|n| &n.kind) {
                Some(PrefabNodeKind::Texture(loc)) => Ok(CanvasSource::Texture(*loc)),
                Some(PrefabNodeKind::Sprite { sprite, texture }) => Ok(CanvasSource::Sprite {
                    sprite: *sprite,
                    texture: *texture,
                }),
                _ => Err(unity_err!("그림 마디가 아니다: {path}")),
            };
        }
        match segments
            .iter()
            .position(|s| *s == SPRITE_SHEET_NODE || *s == SPRITE_SET_NODE)
        {
            Some(i @ (0 | 1)) if segments.len() > i + 1 => {
                let rest = segments[i + 1..].join("/");
                if segments[i] == SPRITE_SHEET_NODE {
                    let key = if i == 0 {
                        rest
                    } else {
                        format!("{}/{rest}", segments[0])
                    };
                    if self.catalog.image.sheets_by_path.contains_key(&key) {
                        return Ok(CanvasSource::Sheet { key });
                    }
                } else if let Some(sprites) = (i == 1)
                    .then(|| self.set_keys(segments[0]))
                    .and_then(|keys| keys.into_iter().find(|(rel, _)| *rel == rest))
                    .and_then(|(_, key)| self.catalog.image.set_assets.get(&key))
                {
                    let mut by_name: Vec<(&String, EntryLocation)> = sprites
                        .iter()
                        .map(|(n, s)| (n, s.texture_location))
                        .collect();
                    by_name.sort_by(|a, b| a.0.cmp(b.0));
                    let mut pages: Vec<EntryLocation> = Vec::new();
                    for (_, loc) in by_name {
                        if !pages.contains(&loc) {
                            pages.push(loc);
                        }
                    }
                    return Ok(CanvasSource::SetPages(pages));
                }
                Err(unity_err!("그림이 없다: {path}"))
            }
            _ => Err(unity_err!("열쇠 밖 그림 경로가 아니다: {path}")),
        }
    }

    /// 그림 마디의 페이지 이름(시트는 `지역/페이지`, 셋은 페이지 번호). 한 장이면 빈 목록.
    ///
    /// # Errors
    ///
    /// 그림 마디가 아니면 오류.
    pub fn asset_canvas_pages(&self, path: &str) -> Result<Vec<String>> {
        Ok(match self.canvas_source(path)? {
            CanvasSource::Texture(_) | CanvasSource::Sprite { .. } => Vec::new(),
            CanvasSource::Sheet { key } => {
                let mut regions: Vec<&String> = self
                    .catalog
                    .image
                    .sheets_by_path
                    .get(&key)
                    .map(|v| v.keys().collect())
                    .unwrap_or_default();
                // 원본 `UnityCanvas.PreferredRegions` 순서(첫 페이지가 기본 그림).
                regions.sort_by(|a, b| {
                    super::region_priority(a)
                        .cmp(&super::region_priority(b))
                        .then_with(|| a.cmp(b))
                });
                let mut out = Vec::new();
                for region in regions {
                    for (index, _) in self.sheet_pages(&key, region).iter().enumerate() {
                        out.push(format!("{}/{index}", shown_region(region)));
                    }
                }
                out
            }
            CanvasSource::SetPages(pages) => (0..pages.len()).map(|i| i.to_string()).collect(),
        })
    }

    /// 열쇠 밖 그림 마디의 픽셀. 여러 장이면 `page`(없으면 첫 장). 빈 텍스처면 `None`.
    ///
    /// # Errors
    ///
    /// 그림 마디가 아니거나 풀지 못하면 오류.
    pub fn asset_canvas(&self, path: &str, page: Option<&str>) -> Result<Option<RgbaImage>> {
        match self.canvas_source(path)? {
            CanvasSource::Texture(loc) => self.render_atlas_page(&loc),
            CanvasSource::Sprite { sprite, texture } => self
                .render_set_sprite(&super::image_index::SetSpriteEntry {
                    sprite_location: sprite,
                    texture_location: texture,
                    origin: None,
                    delay: 0,
                    atlas_rect: None,
                })
                .map(Some),
            CanvasSource::Sheet { key } => {
                let pages = self.asset_canvas_pages(path)?;
                let pick = page.map_or_else(
                    || pages.first().cloned(),
                    |p| pages.iter().find(|x| *x == p).cloned(),
                );
                let Some(pick) = pick else {
                    return Err(unity_err!(
                        "시트 페이지가 없다: {path} {}",
                        page.unwrap_or("")
                    ));
                };
                let (region, number) = pick
                    .split_once('/')
                    .ok_or_else(|| unity_err!("시트 페이지 이름이 잘못됐다: {pick}"))?;
                let region = region.to_uppercase();
                let number: usize = number
                    .parse()
                    .map_err(|_| unity_err!("시트 페이지 번호가 잘못됐다: {pick}"))?;
                match self.sheet_pages(&key, &region).get(number) {
                    Some(loc) => self.render_atlas_page(loc),
                    None => Ok(None),
                }
            }
            CanvasSource::SetPages(pages) => {
                let index = match page {
                    None => 0,
                    Some(p) => p
                        .parse::<usize>()
                        .map_err(|_| unity_err!("셋 페이지 번호가 잘못됐다: {p}"))?,
                };
                let loc = pages
                    .get(index)
                    .ok_or_else(|| unity_err!("셋 페이지가 없다: {path} {index}"))?;
                self.render_atlas_page(loc)
            }
        }
    }
}

impl ClassicSource {
    /// 시트 열쇠·지역(대문자)의 아틀라스 페이지(번호 순).
    fn sheet_pages(&self, key: &str, region: &str) -> Vec<EntryLocation> {
        self.catalog
            .image
            .sheets_by_path
            .get(key)
            .and_then(|v| v.get(region))
            .map(|e| e.atlas_pages.iter().map(|(_, loc)| *loc).collect())
            .unwrap_or_default()
    }
}

/// 원본 `WzjsNodeBuilder`: 색인의 `COMMON` 은 `Common` 으로 보인다.
fn shown_region(region: &str) -> &str {
    if region == "COMMON" {
        "Common"
    } else {
        region
    }
}

fn folder(name: &str, children: Option<usize>) -> AssetChild {
    AssetChild {
        name: name.to_string(),
        kind: AssetKind::Folder,
        fields: Vec::new(),
        children,
    }
}

fn canvas(name: &str, children: usize) -> AssetChild {
    AssetChild {
        name: name.to_string(),
        kind: AssetKind::Canvas,
        fields: Vec::new(),
        children: Some(children),
    }
}

fn prefab_child(node: &PrefabNode) -> AssetChild {
    AssetChild {
        name: node.name.clone(),
        kind: match &node.kind {
            PrefabNodeKind::Info(t) => AssetKind::Info(t.clone()),
            PrefabNodeKind::Folder => AssetKind::Folder,
            PrefabNodeKind::Texture(_) | PrefabNodeKind::Sprite { .. } => AssetKind::Canvas,
        },
        fields: node.fields.clone(),
        children: Some(node.children.len()),
    }
}

/// `/` 로 나뉜 열쇠들 중 `prefix` 바로 아래. 더 내려가면 폴더, 끝이면 그림(부르는 쪽이 바꿀 수 있다).
/// 폴더가 먼저, 그다음 이름 순(`ClassicSource::list` 와 같다).
fn folder_listing(keys: &[String], prefix: &str) -> Vec<AssetChild> {
    let lead = if prefix.is_empty() {
        String::new()
    } else {
        format!("{prefix}/")
    };
    let mut dirs = BTreeSet::new();
    let mut leaves = BTreeSet::new();
    for key in keys {
        let Some(rest) = key.strip_prefix(lead.as_str()) else {
            continue;
        };
        match rest.split_once('/') {
            Some((d, _)) if !d.is_empty() => {
                dirs.insert(d.to_string());
            }
            None if !rest.is_empty() => {
                leaves.insert(rest.to_string());
            }
            _ => {}
        }
    }
    dirs.into_iter()
        .map(|d| folder(&d, None))
        .chain(leaves.into_iter().map(|l| canvas(&l, 0)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::{write_sample, SampleSpec};

    fn open(tag: &str) -> (ClassicSource, std::path::PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("wz-unity-assets-{tag}-{}", std::process::id()));
        write_sample(
            &dir,
            &SampleSpec {
                prefab: true,
                ..SampleSpec::default()
            },
        )
        .unwrap();
        (ClassicSource::open(&dir).unwrap(), dir)
    }

    fn names(children: &[AssetChild]) -> Vec<(&str, &AssetKind)> {
        children
            .iter()
            .map(|c| (c.name.as_str(), &c.kind))
            .collect()
    }

    #[test]
    fn prefab_tree_follows_the_original_builder() {
        let (src, dir) = open("prefab");
        assert!(src
            .list("")
            .contains(&super::super::source::ListEntry::Directory(
                PREFAB_NODE.into()
            )));
        let top = src.asset_children("_Prefab").unwrap().unwrap();
        assert_eq!(
            names(&top),
            [
                ("_Texture2D", &AssetKind::Folder),
                ("UI", &AssetKind::Folder)
            ]
        );
        let ui = src.asset_children("_Prefab/UI").unwrap().unwrap();
        assert_eq!(names(&ui), [("UIMiniMap.prefab", &AssetKind::Prefab)]);

        let root = src
            .asset_children("_Prefab/UI/UIMiniMap.prefab")
            .unwrap()
            .unwrap();
        assert_eq!(
            names(&root),
            [("UIMiniMap", &AssetKind::Info("GameObject".into()))]
        );
        assert_eq!(
            root[0].fields,
            [
                "Type: GameObject",
                "Class ID: 1",
                "File ID: 0",
                "Path ID: 20",
                "Name: UIMiniMap",
                "Layer: 5",
                "Components: 3",
            ]
        );
        let base = "_Prefab/UI/UIMiniMap.prefab/UIMiniMap";
        let go = src.asset_children(base).unwrap().unwrap();
        assert_eq!(
            names(&go),
            [
                ("_Components", &AssetKind::Folder),
                ("_Children", &AssetKind::Folder)
            ]
        );
        let comps = src
            .asset_children(&format!("{base}/_Components"))
            .unwrap()
            .unwrap();
        assert_eq!(
            names(&comps),
            [
                ("0", &AssetKind::Info("RectTransform".into())),
                ("1", &AssetKind::Info("MonoBehaviour".into())),
                ("2", &AssetKind::Info("Unresolved reference".into())),
            ]
        );
        assert!(comps[0]
            .fields
            .contains(&"Local position: 3, 2, 0".to_string()));
        assert!(comps[1].fields.contains(&"Name: Icons".to_string()));
        assert!(comps[1].fields.contains(&"Script: 0/99".to_string()));
        // 같은 Sprite 를 두 번 가리켜도 한 번만 붙는다.
        let mono = src
            .asset_children(&format!("{base}/_Components/1"))
            .unwrap()
            .unwrap();
        assert_eq!(names(&mono), [("mark", &AssetKind::Canvas)]);
        let mark = src
            .asset_children(&format!("{base}/_Components/1/mark"))
            .unwrap()
            .unwrap();
        assert_eq!(names(&mark), [("p0", &AssetKind::Canvas)]);
        let sprite = src
            .asset_canvas(&format!("{base}/_Components/1/mark"), None)
            .unwrap()
            .unwrap();
        assert_eq!((sprite.width, sprite.height), (1, 2));

        let kids = src
            .asset_children(&format!("{base}/_Children"))
            .unwrap()
            .unwrap();
        assert_eq!(
            names(&kids),
            [("Frame", &AssetKind::Info("GameObject".into()))]
        );

        let files = src.asset_children("_Prefab/_Texture2D").unwrap().unwrap();
        assert_eq!(names(&files), [("spritesheet_kr [0]", &AssetKind::Folder)]);
        let textures = src
            .asset_children("_Prefab/_Texture2D/spritesheet_kr [0]")
            .unwrap()
            .unwrap();
        assert_eq!(names(&textures), [("p0 [4]", &AssetKind::Canvas)]);
        let page = src
            .asset_canvas("_Prefab/_Texture2D/spritesheet_kr [0]/p0 [4]", None)
            .unwrap()
            .unwrap();
        assert_eq!((page.width, page.height), (2, 2));

        assert!(is_asset_path("_Prefab/UI") && is_asset_path("Character/_SpriteSheet/a"));
        assert!(!is_asset_path("Character/00002000.img/stand"));
        assert!(src.asset_children("_Prefab/Nope").is_err());
        assert!(src.asset_children(&format!("{base}/nope")).is_err());
        assert_eq!(src.asset_children("Character").unwrap(), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sprite_sheet_folder_shows_atlas_pages() {
        let (src, dir) = open("sheet");
        assert!(src
            .list("Character")
            .contains(&super::super::source::ListEntry::Directory(
                SPRITE_SHEET_NODE.into()
            )));
        let sheets = src
            .asset_children("Character/_SpriteSheet")
            .unwrap()
            .unwrap();
        assert_eq!(names(&sheets), [("00002000.img", &AssetKind::Canvas)]);
        let path = "Character/_SpriteSheet/00002000.img";
        assert_eq!(src.asset_canvas_pages(path).unwrap(), ["KR/0"]);
        let page = src.asset_canvas(path, None).unwrap().unwrap();
        assert_eq!((page.width, page.height), (2, 2));
        assert!(src.asset_canvas(path, Some("JP/0")).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn atlas_pages_follow_region_priority() {
        let dir = std::env::temp_dir().join(format!("wz-unity-assets-prio-{}", std::process::id()));
        write_sample(
            &dir,
            &SampleSpec {
                sheet_region: "CN",
                extra_region: Some("COMMON"),
                ..SampleSpec::default()
            },
        )
        .unwrap();
        let src = ClassicSource::open(&dir).unwrap();
        // 이름 순이면 CN 이 먼저지만 원본 우선순위는 Common 이 먼저다.
        assert_eq!(
            src.asset_canvas_pages("Character/_SpriteSheet/00002000.img")
                .unwrap(),
            ["Common/0", "CN/0"]
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn region_prefixed_sets_go_under_their_category() {
        use super::super::image_index::SetSpriteEntry;
        use super::super::Catalog;
        let loc = |n| EntryLocation {
            bundle_index: 0,
            node_index: 0,
            absolute_offset: n,
            byte_size: 1,
            class_id: 213,
        };
        let sprite = |n| SetSpriteEntry {
            sprite_location: loc(n),
            texture_location: loc(n),
            origin: None,
            delay: 0,
            atlas_rect: None,
        };
        let mut catalog = Catalog::default();
        catalog.entries.insert("UI/Basic.img".into(), loc(9));
        for key in ["UI/Basic.img/BtOK", "TW/UI/Login.img/Title", "TW/Etc/x"] {
            catalog.image.set_assets.insert(
                key.into(),
                [("0".to_string(), sprite(1))].into_iter().collect(),
            );
        }
        let src = ClassicSource::from_parts(catalog, Vec::new());
        assert_eq!(src.list("TW"), []);
        assert!(src
            .list("UI")
            .contains(&super::super::source::ListEntry::Directory(
                SPRITE_SET_NODE.into()
            )));
        let sets = src.asset_children("UI/_SpriteSet").unwrap().unwrap();
        assert_eq!(
            names(&sets),
            [
                ("Basic.img", &AssetKind::Folder),
                ("TW", &AssetKind::Folder)
            ]
        );
        let tw = src
            .asset_children("UI/_SpriteSet/TW/Login.img")
            .unwrap()
            .unwrap();
        assert_eq!(names(&tw), [("Title", &AssetKind::Canvas)]);
        // `Etc` 는 분류(Wzjs_File)가 아니어서 원본처럼 빠진다.
        assert!(src.asset_children("Etc/_SpriteSet").is_err());
        assert_eq!(
            src.canvas_source("UI/_SpriteSet/TW/Login.img/Title")
                .unwrap(),
            CanvasSource::SetPages(vec![loc(1)])
        );
    }
}
