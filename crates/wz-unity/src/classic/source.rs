//! 원본 `ClassicWzSource`: 연 Classic World 데이터(카탈로그 + 번들 + 푼 WZJS 트리 캐시).
//!
//! 바깥에 보이는 논리 경로는 `.img` 앞까지가 폴더(색인 열쇠를 나눠 만든다), 색인 열쇠와
//! 맞는 마디가 이미지, 그 뒤는 WZJS 트리를 따라간다(예: `Character/00020116.img/angry/0/face`).
//! 그림은 [`ClassicSource::image`](super::renderer) 가 RGBA 로 돌려주고 PNG 로 굽는 일은
//! 부르는 쪽(wz-app)이 한다. 소리는 AudioClip 메타데이터만 읽는다(FSB5→Ogg 는 #152).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex};

use super::{Catalog, EntryLocation};
use crate::bundle::UnityFsBundle;
use crate::error::{unity_err, Result};
use crate::objects::{
    class_id, parse_audio_clip, parse_mono_behaviour, parse_text_asset, AudioClipInfo, TextAsset,
};
use crate::texture::RgbaImage;
use crate::wzjs::{self, WzjsNode};

/// 원본 `TreeCacheCapacity`.
const TREE_CACHE_CAPACITY: usize = 32;
/// 원본 `ImageCacheCapacity`·`ImageCacheBytes`.
pub(crate) const IMAGE_CACHE_CAPACITY: usize = 64;
pub(crate) const IMAGE_CACHE_BYTES: usize = 64 * 1024 * 1024;

/// 오래 안 쓴 것부터 버리는 작은 캐시(원본은 목록 + 사전).
pub(crate) struct SmallLru<V> {
    order: VecDeque<String>,
    map: BTreeMap<String, V>,
}

impl<V: Clone> SmallLru<V> {
    pub(crate) fn new() -> Self {
        Self {
            order: VecDeque::new(),
            map: BTreeMap::new(),
        }
    }

    pub(crate) fn get(&mut self, key: &str) -> Option<V> {
        let v = self.map.get(key)?.clone();
        self.touch(key);
        Some(v)
    }

    fn touch(&mut self, key: &str) {
        if let Some(i) = self.order.iter().position(|k| k == key) {
            if let Some(k) = self.order.remove(i) {
                self.order.push_back(k);
            }
        }
    }

    /// `weight` 는 넣을 값의 무게, `limit` 는 (개수, 무게 합) 한도.
    pub(crate) fn insert(
        &mut self,
        key: &str,
        value: V,
        weight: impl Fn(&V) -> usize,
        limit: (usize, usize),
    ) {
        if self.map.remove(key).is_some() {
            if let Some(i) = self.order.iter().position(|k| k == key) {
                self.order.remove(i);
            }
        }
        let w = weight(&value);
        let mut total: usize = self.map.values().map(&weight).sum();
        while !self.order.is_empty() && (self.order.len() >= limit.0 || total + w > limit.1) {
            if let Some(evict) = self.order.pop_front() {
                if let Some(v) = self.map.remove(&evict) {
                    total -= weight(&v);
                }
            }
        }
        self.order.push_back(key.to_string());
        self.map.insert(key.to_string(), value);
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.map.len()
    }
}

/// 소리 조각 하나의 메타데이터.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundClip {
    /// 묶음 안 이름(예: `GoPicnic`).
    pub name: String,
    pub channels: i32,
    pub frequency: i32,
    /// 원본처럼 `Length` 초를 밀리초로 반올림.
    pub duration_ms: i32,
    pub resource_size: u64,
}

/// 논리 폴더 목록의 한 줄.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ListEntry {
    Directory(String),
    /// 이미지(WZJS·TextAsset·소리 묶음). `class_id` 는 색인 오브젝트의 클래스(소리만 묶음은 83).
    Image {
        name: String,
        class_id: i32,
    },
}

impl ListEntry {
    pub fn name(&self) -> &str {
        match self {
            ListEntry::Directory(n) | ListEntry::Image { name: n, .. } => n,
        }
    }
}

/// 원본 `ClassicWzSource`.
pub struct ClassicSource {
    pub(crate) catalog: Catalog,
    pub(crate) bundles: Vec<UnityFsBundle>,
    trees: Mutex<SmallLru<Arc<WzjsNode>>>,
    pub(crate) images: Mutex<SmallLru<Arc<RgbaImage>>>,
}

impl ClassicSource {
    /// 원본 `Open`: 폴더(클라이언트 루트·`_Data`·번들 폴더 어느 것이든)를 열어 카탈로그를 만든다.
    pub fn open(root: &Path) -> Result<Self> {
        let dir = Catalog::resolve_bundle_directory(root)?;
        let (catalog, bundles) = Catalog::build(&dir)?;
        Ok(Self::from_parts(catalog, bundles))
    }

    pub fn from_parts(catalog: Catalog, bundles: Vec<UnityFsBundle>) -> Self {
        Self {
            catalog,
            bundles,
            trees: Mutex::new(SmallLru::new()),
            images: Mutex::new(SmallLru::new()),
        }
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    pub fn bundles(&self) -> &[UnityFsBundle] {
        &self.bundles
    }

    /// 원본 `ReadEntry`: 위치가 번들·노드 범위 안인지 확인하고 오브젝트 바이트를 읽는다.
    pub fn read_entry(&self, loc: &EntryLocation) -> Result<Vec<u8>> {
        let bundle = self.bundles.get(loc.bundle_index).ok_or_else(|| {
            unity_err!(
                "번들 번호 {} 가 범위를 벗어났다({} 개)",
                loc.bundle_index,
                self.bundles.len()
            )
        })?;
        let node = bundle.nodes().get(loc.node_index).ok_or_else(|| {
            unity_err!(
                "노드 번호 {} 가 범위를 벗어났다({} 개)",
                loc.node_index,
                bundle.nodes().len()
            )
        })?;
        let end = loc.absolute_offset.checked_add(u64::from(loc.byte_size));
        if end.is_none_or(|e| e > node.size) {
            return Err(unity_err!(
                "오브젝트 범위 {}+{} 가 노드 {} 바이트를 넘는다",
                loc.absolute_offset,
                loc.byte_size,
                node.size
            ));
        }
        bundle.read_node_range(loc.node_index, loc.absolute_offset, loc.byte_size as usize)
    }

    fn location(&self, key: &str) -> Result<EntryLocation> {
        self.catalog
            .entries
            .get(key)
            .copied()
            .ok_or_else(|| unity_err!("경로가 없거나 해석할 수 없다: {key}"))
    }

    /// 원본 `ReadTextAsset`(class 49): JSON 원문.
    pub fn read_text_asset(&self, key: &str) -> Result<TextAsset> {
        let loc = self.location(key)?;
        if loc.class_id != class_id::TEXT_ASSET {
            return Err(unity_err!(
                "{key} 는 TextAsset 이 아니다(class {})",
                loc.class_id
            ));
        }
        parse_text_asset(&self.read_entry(&loc)?, true)
    }

    /// MonoBehaviour 머리를 떼어 낸 본문.
    pub(crate) fn mono_payload(&self, loc: &EntryLocation, what: &str) -> Result<Vec<u8>> {
        let mut data = self.read_entry(loc)?;
        let mono = parse_mono_behaviour(&data, true)?;
        if mono.header_length > data.len() {
            return Err(unity_err!("MonoBehaviour 머리가 범위를 넘는다: {what}"));
        }
        Ok(data.split_off(mono.header_length))
    }

    /// 원본 `GetTree`: 이미지 하나의 WZJS 트리를 풀거나 캐시에서 꺼낸다.
    pub fn tree(&self, image_key: &str) -> Result<Arc<WzjsNode>> {
        if let Some(t) = lock(&self.trees).get(image_key) {
            return Ok(t);
        }
        let tree = Arc::new(self.read_tree(image_key)?);
        lock(&self.trees).insert(
            image_key,
            tree.clone(),
            |_| 0,
            (TREE_CACHE_CAPACITY, usize::MAX),
        );
        Ok(tree)
    }

    fn read_tree(&self, image_key: &str) -> Result<WzjsNode> {
        let loc = self.location(image_key)?;
        if loc.class_id != class_id::MONO_BEHAVIOUR {
            return Err(unity_err!(
                "{image_key} 는 WZJS 가 아니다(class {}), 펼칠 수 없다",
                loc.class_id
            ));
        }
        wzjs::parse(&self.mono_payload(&loc, image_key)?)
    }

    /// 원본 `PopulateSounds` 의 조각 부분: 묶음(예: `Sound/Bgm00.img`)의 조각 메타데이터.
    /// 묶음이 없으면 `None`.
    pub fn sound_clips(&self, key: &str) -> Result<Option<Vec<SoundClip>>> {
        let Some(group) = self.catalog.sound.group(key) else {
            return Ok(None);
        };
        group
            .clips
            .iter()
            .map(|(name, loc)| {
                let clip = self.audio_clip(loc)?;
                Ok(SoundClip {
                    name: name.clone(),
                    channels: clip.channels,
                    frequency: clip.frequency,
                    duration_ms: (f64::from(clip.length) * 1000.0).round() as i32,
                    resource_size: clip.resource_size,
                })
            })
            .collect::<Result<Vec<_>>>()
            .map(Some)
    }

    /// 묶음 설명(MonoBehaviour WZJS)이 있으면 그 트리.
    pub fn sound_metadata(&self, key: &str) -> Result<Option<WzjsNode>> {
        let Some(loc) = self.catalog.sound.group(key).and_then(|g| g.metadata) else {
            return Ok(None);
        };
        wzjs::parse(&self.mono_payload(&loc, key)?).map(Some)
    }

    pub fn audio_clip(&self, loc: &EntryLocation) -> Result<AudioClipInfo> {
        parse_audio_clip(&self.read_entry(loc)?, true)
    }

    /// 논리 폴더 `dir`(빈 문자열이면 맨 위) 아래 한 단계 목록. 이미지 열쇠를 `/` 로 나눠
    /// 폴더를 만든다(원본 `WzjsNodeBuilder`). 폴더가 먼저, 그다음 이름 순.
    pub fn list(&self, dir: &str) -> Vec<ListEntry> {
        let dir = dir.trim_matches('/');
        let prefix = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}/")
        };
        let mut dirs = BTreeSet::new();
        let mut images = BTreeMap::new();
        let mut visit = |key: &str, class: i32| {
            let Some(rest) = key.strip_prefix(prefix.as_str()) else {
                return;
            };
            match rest.split_once('/') {
                Some((d, _)) if !d.is_empty() => {
                    dirs.insert(d.to_string());
                }
                Some(_) => {}
                None if !rest.is_empty() => {
                    images.entry(rest.to_string()).or_insert(class);
                }
                None => {}
            }
        };
        for (key, loc) in &self.catalog.entries {
            visit(key, loc.class_id);
        }
        for key in self.catalog.sound.keys() {
            visit(key, class_id::AUDIO_CLIP);
        }
        dirs.into_iter()
            .map(ListEntry::Directory)
            .chain(
                images
                    .into_iter()
                    .map(|(name, class_id)| ListEntry::Image { name, class_id }),
            )
            .collect()
    }

    /// 이미지 수(원본 `Wzjs_Structure.ImageCount` 의 WZJS·TextAsset·소리 묶음 부분).
    pub fn image_count(&self) -> usize {
        let entries = self
            .catalog
            .entries
            .values()
            .filter(|l| {
                l.class_id == class_id::MONO_BEHAVIOUR || l.class_id == class_id::TEXT_ASSET
            })
            .count();
        let sounds = self
            .catalog
            .sound
            .keys()
            .filter(|k| !self.catalog.entries.contains_key(*k))
            .count();
        entries + sounds
    }
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 번들 하나짜리 시험 폴더: WZJS 이미지 하나, WZSS 시트(2x2 페이지, 프레임 2개), 소리 하나.
    pub(crate) fn sample_source(tag: &str) -> (ClassicSource, std::path::PathBuf) {
        sample_source_with(tag, false)
    }

    /// `text_sheet` 이면 WZSS 색인을 TextAsset(49)로 담는다.
    fn sample_source_with(tag: &str, text_sheet: bool) -> (ClassicSource, std::path::PathBuf) {
        use crate::bundle::testing::{build as bundle, NodeSpec};
        use crate::objects::testing::{texture, W};
        use crate::serialized::testing::{build as serialized, ObjSpec};
        use crate::spritesheet::WzssRect;
        use crate::texture::FORMAT_RGBA32;
        use crate::wzjs::testing::{build as wzjs, dir, leaf};
        use crate::wzjs::WzjsValue;

        fn mono(payload: &[u8]) -> Vec<u8> {
            let mut w = W::default();
            w.pptr(0, 0)
                .u8(1)
                .align()
                .pptr(0, 0)
                .string("x")
                .bytes(payload);
            w.0
        }
        let tree = wzjs(&dir(
            "00002000.img",
            vec![
                dir("stand", vec![leaf("0", WzjsValue::Canvas)]),
                dir("walk", vec![leaf("0", WzjsValue::Canvas)]),
                leaf("info", WzjsValue::Int(7)),
            ],
        ));
        let r = |x, y| WzssRect {
            x,
            y,
            width: 1,
            height: 2,
        };
        let sheet = crate::classic::wzss::testing::build(
            "Character/00002000.img",
            &[("stand/0", r(0, 0)), ("walk/0", r(1, 0))],
            &[],
        );
        // 2x2, 행은 Unity 순서(아래 행 먼저). 왼쪽 열 = 빨강(아래)·초록(위).
        let pixels: Vec<u8> = [
            [255, 0, 0, 255],
            [0, 0, 255, 255],
            [0, 255, 0, 255],
            [255, 255, 255, 255],
        ]
        .concat();
        let mut clip = W::default();
        clip.string("GoPicnic")
            .i32(0)
            .i32(2)
            .i32(44100)
            .i32(16)
            .f32(1.5)
            .u8(0)
            .u8(0)
            .u8(0)
            .align()
            .i32(0)
            .u8(0)
            .u8(0)
            .align()
            .string("archive:/CAB-1/CAB-1.resource")
            .u64(0)
            .u64(10)
            .i32(2);

        let container = [
            ("Assets/WzAssets/Json/Character/00002000.img.wzjson", 2),
            (
                "Assets/WzAssets/SpriteSheet/KR/Character/00002000.img.wzspritesheet",
                3,
            ),
            (
                "Assets/WzAssets/SpriteSheet/KR/Character/00002000.img_0.png",
                4,
            ),
            ("Assets/WzAssets/Sound/KR/Sound/Bgm00.img/GoPicnic.mp3", 5),
            ("Assets/WzAssets/Json/Etc/Data.json", 6),
        ];
        let mut ab = W::default();
        ab.string("data").i32(0).i32(container.len() as i32);
        for (path, id) in container {
            ab.string(path).i32(0).i32(1).pptr(0, id);
        }
        let mut text = W::default();
        text.string("Data").u32(2).bytes(b"{}");
        let file = serialized(
            &[
                ObjSpec {
                    path_id: 1,
                    class_id: 142,
                    data: ab.0,
                },
                ObjSpec {
                    path_id: 2,
                    class_id: 114,
                    data: mono(&tree),
                },
                ObjSpec {
                    path_id: 3,
                    class_id: if text_sheet { 49 } else { 114 },
                    data: if text_sheet {
                        let mut t = W::default();
                        t.string("sheet").u32(sheet.len() as u32).bytes(&sheet);
                        t.0
                    } else {
                        mono(&sheet)
                    },
                },
                ObjSpec {
                    path_id: 4,
                    class_id: 28,
                    data: texture("p0", 2, 2, FORMAT_RGBA32, Some(&pixels), None),
                },
                ObjSpec {
                    path_id: 5,
                    class_id: 83,
                    data: clip.0,
                },
                ObjSpec {
                    path_id: 6,
                    class_id: 49,
                    data: text.0,
                },
            ],
            false,
            &[],
        );
        let bytes = bundle(
            &[NodeSpec {
                name: "CAB-1",
                flags: 4,
                data: &file,
            }],
            256,
            true,
            false,
        );
        let dir = std::env::temp_dir().join(format!("wz-unity-src-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("spritesheet_kr.bundle"), &bytes).unwrap();
        (ClassicSource::open(&dir).unwrap(), dir)
    }

    #[test]
    fn source_lists_reads_trees_text_and_sounds() {
        let (src, dir) = sample_source("list");
        assert_eq!(
            src.list(""),
            [
                ListEntry::Directory("Character".into()),
                ListEntry::Directory("Etc".into()),
                ListEntry::Directory("Sound".into()),
            ]
        );
        assert_eq!(
            src.list("Character"),
            [ListEntry::Image {
                name: "00002000.img".into(),
                class_id: 114
            }]
        );
        assert_eq!(src.image_count(), 3);
        let tree = src.tree("Character/00002000.img").unwrap();
        assert_eq!(
            tree.find("info").unwrap().value,
            crate::wzjs::WzjsValue::Int(7)
        );
        assert!(Arc::ptr_eq(
            &tree,
            &src.tree("Character/00002000.img").unwrap()
        ));
        assert_eq!(src.read_text_asset("Etc/Data").unwrap().script, b"{}");
        assert!(src.read_text_asset("Character/00002000.img").is_err());
        assert!(src.tree("Etc/Data").is_err(), "TextAsset 은 WZJS 가 아니다");
        let clips = src.sound_clips("Sound/Bgm00.img").unwrap().unwrap();
        assert_eq!(clips.len(), 1);
        assert_eq!(
            (clips[0].channels, clips[0].frequency, clips[0].duration_ms),
            (2, 44100, 1500)
        );
        assert!(src.sound_clips("Sound/None.img").unwrap().is_none());
        let bad = EntryLocation {
            bundle_index: 0,
            node_index: 0,
            absolute_offset: u64::MAX - 1,
            byte_size: 8,
            class_id: 0,
        };
        assert!(src.read_entry(&bad).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn source_cuts_frames_from_the_sprite_sheet() {
        let (src, dir) = sample_source("img");
        check_frames(&src);
        std::fs::remove_dir_all(&dir).unwrap();
        let (src, dir) = sample_source_with("img-text", true);
        check_frames(&src);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn check_frames(src: &ClassicSource) {
        let stand = src
            .image("Character/00002000.img/stand/0", None)
            .unwrap()
            .unwrap();
        assert_eq!((stand.width, stand.height), (1, 2));
        // 위아래를 뒤집어 위 행(초록)이 먼저.
        assert_eq!(stand.rgba, [0, 255, 0, 255, 255, 0, 0, 255]);
        let walk = src
            .image("Character/00002000.img/walk/0", Some("kr"))
            .unwrap()
            .unwrap();
        assert_eq!(walk.rgba, [255, 255, 255, 255, 0, 0, 255, 255]);
        assert!(src
            .image("Character/00002000.img/info", None)
            .unwrap()
            .is_none());
        assert!(src
            .image("Character/00002000.img/stand/0", Some("JP"))
            .unwrap()
            .is_none());
        let root = src.image("Character/00002000.img", None).unwrap().unwrap();
        // 원본처럼 이미지 뿌리는 WZSS 첫 프레임.
        assert_eq!((root.width, root.height), (1, 2));
        assert_eq!(src.image_regions("Character/00002000.img/stand/0"), ["KR"]);
        assert_eq!(src.sheet_atlas_page_count("Character/00002000.img"), 1);
        assert_eq!(
            src.sheet_atlas("Character/00002000.img", 0)
                .unwrap()
                .unwrap()
                .width,
            2
        );
        assert!(src
            .sheet_atlas("Character/00002000.img", 1)
            .unwrap()
            .is_none());
        assert!(src.image("Nope/x.img", None).unwrap().is_none());
    }

    #[test]
    fn lru_evicts_oldest_by_count_and_weight() {
        let mut c: SmallLru<usize> = SmallLru::new();
        let w = |v: &usize| *v;
        c.insert("a", 1, w, (2, 100));
        c.insert("b", 1, w, (2, 100));
        assert_eq!(c.get("a"), Some(1)); // a 가 새것이 된다
        c.insert("c", 1, w, (2, 100));
        assert_eq!(c.get("b"), None);
        assert_eq!(c.len(), 2);
        c.insert("d", 99, w, (10, 100));
        assert_eq!(c.get("a"), None, "무게 한도로 오래된 것부터 버린다");
        assert_eq!(c.get("d"), Some(99));
    }
}
