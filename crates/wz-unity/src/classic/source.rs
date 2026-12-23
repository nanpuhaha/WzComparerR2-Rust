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
    /// 원본처럼 `Length` 초를 밀리초로 반올림(보이기용).
    pub duration_ms: i32,
    /// AudioClip 의 `Length` 초 원값(비교용).
    pub length: f32,
    pub resource_offset: u64,
    pub resource_size: u64,
}

fn sound_clip_of(name: &str, clip: &AudioClipInfo) -> SoundClip {
    SoundClip {
        name: name.to_string(),
        channels: clip.channels,
        frequency: clip.frequency,
        duration_ms: (f64::from(clip.length) * 1000.0).round() as i32,
        length: clip.length,
        resource_offset: clip.resource_offset,
        resource_size: clip.resource_size,
    }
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
/// 오브젝트 위치(번들, 노드, 오프셋) → 텍스처 머리의 풀 수 있는 크기, 또는 풀 수 없는 까닭.
pub(crate) type TextureSizes =
    std::collections::HashMap<(usize, usize, u64), std::result::Result<(i32, i32), String>>;

pub struct ClassicSource {
    pub(crate) catalog: Catalog,
    pub(crate) bundles: Vec<UnityFsBundle>,
    trees: Mutex<SmallLru<Arc<WzjsNode>>>,
    pub(crate) images: Mutex<SmallLru<Arc<RgbaImage>>>,
    /// 텍스처 머리에서 읽은 풀 수 있는 크기(또는 풀 수 없는 까닭). 열쇠는 오브젝트 위치(#180).
    pub(crate) texture_sizes: Mutex<TextureSizes>,
    /// 펼친 프리팹 트리(원본은 노드를 펼칠 때 `Populate`).
    pub(crate) prefabs: Mutex<SmallLru<Arc<super::prefab::PrefabNode>>>,
}

impl std::fmt::Debug for ClassicSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClassicSource")
            .field("root", &self.catalog.root_path)
            .field("bundles", &self.bundles.len())
            .field("entries", &self.catalog.entries.len())
            .finish_non_exhaustive()
    }
}

impl ClassicSource {
    /// 원본 `Open`: 폴더(클라이언트 루트·`_Data`·번들 폴더 어느 것이든)를 열어 카탈로그를 만든다.
    pub fn open(root: &Path) -> Result<Self> {
        Self::open_with(root, &|| false)
    }

    /// [`Self::open`] 을 하되 번들 사이마다 `cancelled` 를 본다([`Catalog::build_with`]).
    pub fn open_with(root: &Path, cancelled: &dyn Fn() -> bool) -> Result<Self> {
        let dir = Catalog::resolve_bundle_directory(root)?;
        let (catalog, bundles) = Catalog::build_with(&dir, cancelled)?;
        Ok(Self::from_parts(catalog, bundles))
    }

    pub fn from_parts(catalog: Catalog, bundles: Vec<UnityFsBundle>) -> Self {
        Self {
            catalog,
            bundles,
            trees: Mutex::new(SmallLru::new()),
            images: Mutex::new(SmallLru::new()),
            texture_sizes: Mutex::new(std::collections::HashMap::new()),
            prefabs: Mutex::new(SmallLru::new()),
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
            .map(|(name, loc)| Ok(sound_clip_of(name, &self.audio_clip(loc)?)))
            .collect::<Result<Vec<_>>>()
            .map(Some)
    }

    /// 묶음 `key` 의 조각 `clip` 하나만 읽는다(다른 조각이 깨져 있어도 된다).
    pub fn sound_clip(&self, key: &str, clip: &str) -> Result<Option<SoundClip>> {
        let Some(loc) = self.clip_location(key, clip) else {
            return Ok(None);
        };
        Ok(Some(sound_clip_of(clip, &self.audio_clip(&loc)?)))
    }

    fn clip_location(&self, key: &str, clip: &str) -> Option<EntryLocation> {
        self.catalog
            .sound
            .group(key)
            .and_then(|g| g.clips.get(clip))
            .copied()
    }

    /// 묶음 설명(MonoBehaviour WZJS)이 있으면 그 트리.
    pub fn sound_metadata(&self, key: &str) -> Result<Option<WzjsNode>> {
        let Some(loc) = self.catalog.sound.group(key).and_then(|g| g.metadata) else {
            return Ok(None);
        };
        wzjs::parse(&self.mono_payload(&loc, key)?).map(Some)
    }

    /// 원본 `CreateSound` 의 `DataProvider`: 묶음 `key` 의 조각 `clip` 을 Ogg Vorbis 로.
    /// 소리는 AudioClip 이 가리키는 `.resource` 노드의 FSB5 다.
    pub fn sound_ogg(&self, key: &str, clip: &str) -> Result<Vec<u8>> {
        self.sound_clip_ogg(key, clip).map(|(_, ogg)| ogg)
    }

    /// [`Self::sound_ogg`] 와 같되 그 조각의 정보도 함께(AudioClip 은 한 번만 읽는다).
    pub fn sound_clip_ogg(&self, key: &str, clip: &str) -> Result<(SoundClip, Vec<u8>)> {
        let loc = self
            .clip_location(key, clip)
            .ok_or_else(|| unity_err!("소리 조각이 없다: {key}/{clip}"))?;
        let info = self.audio_clip(&loc)?;
        let bundle = &self.bundles[loc.bundle_index];
        let node = bundle
            .find_node(&info.resource_node)
            .ok_or_else(|| unity_err!("오디오 자원을 찾지 못했다: {}", info.resource_node))?;
        // 크기 상한은 `read_node_range` 가 노드 경계와 함께 본다.
        let size = usize::try_from(info.resource_size)
            .ok()
            .filter(|&s| s > 0)
            .ok_or_else(|| unity_err!("오디오 자원 크기가 이상하다: {}", info.resource_size))?;
        let fsb = bundle.read_node_range(node, info.resource_offset, size)?;
        let ogg = crate::audio::fsb5_to_ogg(&fsb)?;
        Ok((sound_clip_of(clip, &info), ogg))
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
        // 원본 `WzjsNodeBuilder` 가 열쇠 밖에 만드는 폴더(`_Prefab`·`_SpriteSheet`·`_SpriteSet`).
        dirs.extend(self.asset_dirs(dir));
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

    fn sample_source(tag: &str) -> (ClassicSource, std::path::PathBuf) {
        sample_source_with(tag, false)
    }

    fn sample_source_with(tag: &str, text_sheet: bool) -> (ClassicSource, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("wz-unity-src-{tag}-{}", std::process::id()));
        crate::sample::write_classic_dir_with(&dir, text_sheet).unwrap();
        (ClassicSource::open(&dir).unwrap(), dir)
    }

    #[test]
    fn open_with_stops_between_bundles_when_cancelled() {
        let (_, dir) = sample_source("cancel");
        let calls = std::cell::Cell::new(0);
        // 첫 확인은 통과하고 그 뒤(번들을 열기 전)에 취소된다.
        let err = ClassicSource::open_with(&dir, &|| {
            calls.set(calls.get() + 1);
            calls.get() > 1
        })
        .unwrap_err();
        assert_eq!(err.message(), super::super::catalog::CANCELLED);
        assert!(ClassicSource::open_with(&dir, &|| false).is_ok());
        std::fs::remove_dir_all(&dir).ok();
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
            [
                // 원본 `WzjsNodeBuilder` 의 `<분류>/_SpriteSheet` 폴더.
                ListEntry::Directory("_SpriteSheet".into()),
                ListEntry::Image {
                    name: "00002000.img".into(),
                    class_id: 114
                }
            ]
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
        assert_eq!(
            clips.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
            ["Field/Wind", "GoPicnic"]
        );
        assert_eq!(
            (clips[0].channels, clips[0].frequency, clips[0].duration_ms),
            (1, 22050, 500)
        );
        assert_eq!(clips[1].resource_offset, 16);
        assert!(src.sound_clips("Sound/None.img").unwrap().is_none());
        let ogg = src.sound_ogg("Sound/Bgm00.img", "GoPicnic").unwrap();
        assert_eq!(&ogg[..4], b"OggS");
        assert!(src.sound_ogg("Sound/Bgm00.img", "Nope").is_err());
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
    fn one_clip_exports_even_when_a_sibling_is_broken() {
        let dir = std::env::temp_dir().join(format!("wz-unity-broken-{}", std::process::id()));
        crate::sample::write_sample(
            &dir,
            &crate::sample::SampleSpec {
                broken_clip: true,
                ..Default::default()
            },
        )
        .unwrap();
        let src = ClassicSource::open(&dir).unwrap();
        assert!(
            src.sound_clips("Sound/Bgm00.img").is_err(),
            "묶음 전체는 깨진 조각에서 멈춘다"
        );
        let (clip, ogg) = src.sound_clip_ogg("Sound/Bgm00.img", "GoPicnic").unwrap();
        assert_eq!((clip.channels, clip.frequency), (2, 44100));
        assert_eq!(&ogg[..4], b"OggS");
        let wind = src
            .sound_clip("Sound/Bgm00.img", "Field/Wind")
            .unwrap()
            .unwrap();
        assert_eq!(
            (wind.channels, wind.frequency, wind.duration_ms),
            (1, 22050, 500)
        );
        assert!(src.sound_clip_ogg("Sound/Bgm00.img", "Broken").is_err());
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

    /// `image_size` 는 그림을 풀어 잰 크기와 같다(#180): 시트(WZSS·TextAsset 색인, 지역판 둘,
    /// 맵·몬스터·UI 시트), 스프라이트셋, 그림 없는 마디.
    #[test]
    fn image_sizes_match_the_decoded_pictures() {
        use crate::sample::{write_sample, SampleSpec};
        let specs = [
            SampleSpec::default(),
            SampleSpec {
                text_sheet: true,
                ..SampleSpec::default()
            },
            SampleSpec {
                extra_region: Some("JP"),
                ..SampleSpec::default()
            },
            SampleSpec {
                minimap: true,
                sprite_set: true,
                ..SampleSpec::default()
            },
            SampleSpec {
                npc_sheets: Some(crate::sample::NpcTexture::default()),
                ..SampleSpec::default()
            },
            SampleSpec {
                npc_sheets: Some(crate::sample::NpcTexture {
                    format: 99,
                    truncated: false,
                }),
                ..SampleSpec::default()
            },
        ];
        let mut checked = 0;
        for (i, spec) in specs.iter().enumerate() {
            let dir =
                std::env::temp_dir().join(format!("wz-unity-size-{i}-{}", std::process::id()));
            write_sample(&dir, spec).unwrap();
            let decoded = ClassicSource::open(&dir).unwrap();
            // 크기는 따로 연 원본에서 재 그림 캐시를 쓰지 않게 한다.
            let sized = ClassicSource::open(&dir).unwrap();
            let mut paths = Vec::new();
            for key in decoded.catalog().entries.keys() {
                let Ok(tree) = decoded.tree(key) else {
                    continue;
                };
                fn walk(node: &WzjsNode, path: String, out: &mut Vec<String>) {
                    for child in &node.children {
                        let here = format!("{path}/{}", child.name);
                        out.push(here.clone());
                        walk(child, here, out);
                    }
                }
                paths.push(key.clone());
                walk(&tree, key.clone(), &mut paths);
            }
            for key in decoded.catalog().image.set_assets.keys() {
                paths.push(key.clone());
                paths.push(format!("{key}/0"));
                paths.push(format!("{key}/nope"));
            }
            for path in &paths {
                let mut regions = vec![None];
                regions.extend(decoded.image_regions(path).into_iter().map(Some));
                regions.push(Some("CN".to_string()));
                for region in regions {
                    let want = decoded
                        .image(path, region.as_deref())
                        .map(|i| i.map(|i| (i.width, i.height)));
                    let got = sized.image_size(path, region.as_deref());
                    match (want, got) {
                        (Ok(want), Ok(got)) => assert_eq!(got, want, "{path} {region:?}"),
                        (Err(_), Err(_)) => {}
                        (want, got) => panic!("{path} {region:?}: {want:?} != {got:?}"),
                    }
                    checked += 1;
                }
            }
            if spec.sprite_set {
                assert_eq!(
                    sized.image_size("UI/Basic.img/BtOK", None).unwrap(),
                    Some((1, 2))
                );
            }
            if spec.minimap {
                assert!(paths.iter().any(|p| p.starts_with("Mob/0100100.img/")));
            }
            std::fs::remove_dir_all(&dir).unwrap();
        }
        assert!(checked > 50, "{checked}");
    }

    /// 크기는 지역판마다 그 시트의 프레임 사각형이고(UOL 로만 찾는 프레임 포함), 0·텍스처 밖
    /// 사각형과 풀 수 없는 형식은 `image` 처럼 오류다(#180).
    #[test]
    fn image_sizes_follow_each_region_and_reject_what_image_rejects() {
        use crate::sample::{write_sample, NpcTexture, SampleSpec};
        let open = |tag: &str, npc: NpcTexture| {
            let dir =
                std::env::temp_dir().join(format!("wz-unity-npc-{tag}-{}", std::process::id()));
            write_sample(
                &dir,
                &SampleSpec {
                    npc_sheets: Some(npc),
                    ..SampleSpec::default()
                },
            )
            .unwrap();
            (ClassicSource::open(&dir).unwrap(), dir)
        };
        let (src, dir) = open("ok", NpcTexture::default());
        let size = |path: &str, region: Option<&str>| src.image_size(path, region);
        let stand = "Npc/9000000.img/stand/0";
        assert_eq!(size(stand, Some("KR")).unwrap(), Some((1, 2)));
        assert_eq!(size(stand, Some("jp")).unwrap(), Some((2, 1)));
        // 지역판을 주지 않으면 원본 우선순위(… JP, KR)로 JP.
        assert_eq!(size(stand, None).unwrap(), Some((2, 1)));
        // 열쇠가 없는 `move/0` 은 KR 의 UOL 링크로만 찾는다.
        assert_eq!(
            size("Npc/9000000.img/move/0", Some("KR")).unwrap(),
            Some((2, 2))
        );
        assert_eq!(size("Npc/9000000.img/move/0", Some("JP")).unwrap(), None);
        for bad in ["Npc/9000000.img/zero/0", "Npc/9000000.img/wide/0"] {
            assert!(size(bad, Some("KR")).is_err(), "{bad}");
            assert!(src.image(bad, Some("KR")).is_err(), "{bad}");
        }
        // 풀어 둔 그림이 있으면 그 크기를 쓴다.
        let decoded = src.image(stand, Some("KR")).unwrap().unwrap();
        assert_eq!((decoded.width, decoded.height), (1, 2));
        assert_eq!(size(stand, Some("kr")).unwrap(), Some((1, 2)));
        std::fs::remove_dir_all(&dir).unwrap();

        // 형식을 풀 수 없으면 둘 다 오류.
        let (src, dir) = open(
            "format",
            NpcTexture {
                format: 99,
                truncated: false,
            },
        );
        assert!(src.image(stand, Some("KR")).is_err());
        assert!(src.image_size(stand, Some("KR")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();

        // 픽셀만 모자라면(머리는 정상) 그림은 풀지 못하지만 크기는 안다: 픽셀을 풀지 않는다.
        let (src, dir) = open(
            "truncated",
            NpcTexture {
                format: crate::texture::FORMAT_RGBA32,
                truncated: true,
            },
        );
        assert!(src.image(stand, Some("KR")).is_err());
        assert_eq!(src.image_size(stand, Some("KR")).unwrap(), Some((1, 2)));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 아틀라스에 든 셋 스프라이트(`atlas_rect`)는 그 사각형 크기이고, 텍스처 밖이면 둘 다 오류다.
    #[test]
    fn set_sprite_sizes_use_the_atlas_rect() {
        use crate::objects::RectF;
        use crate::sample::{write_sample, SampleSpec};
        let dir = std::env::temp_dir().join(format!("wz-unity-set-{}", std::process::id()));
        write_sample(
            &dir,
            &SampleSpec {
                sprite_set: true,
                ..SampleSpec::default()
            },
        )
        .unwrap();
        let src = ClassicSource::open(&dir).unwrap();
        let entry = src.catalog().image.set_assets["UI/Basic.img/BtOK"]["0"].clone();
        let with_rect = |x: f32, width: f32| super::super::image_index::SetSpriteEntry {
            atlas_rect: Some(RectF {
                x,
                y: 0.0,
                width,
                height: 1.0,
            }),
            ..entry.clone()
        };
        let inside = with_rect(1.0, 1.0);
        let image = src.render_set_sprite(&inside).unwrap();
        assert_eq!((image.width, image.height), (1, 1));
        assert_eq!(src.set_sprite_size(&inside).unwrap(), (1, 1));
        let outside = with_rect(1.0, 2.0);
        assert!(src.render_set_sprite(&outside).is_err());
        assert!(src.set_sprite_size(&outside).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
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
