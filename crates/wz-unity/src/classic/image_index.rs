//! 원본 `Images/UnityImageIndex`: 스프라이트시트·스프라이트셋 번들에서 그림 자리를 모은다.
//!
//! 스프라이트셋 에셋(MonoBehaviour)은 스크립트 스키마 없이 원본과 같은 순서의 모양 추측으로
//! 읽는다: 애니메이션 프레임, 고정 칸 둘, 숫자 글꼴, 끝 0 붙은 배열, 고정 칸 넷, 머리·꼬리 붙은
//! 배열, 맨 포인터 줄, 관리 참조 프레임, 이름 붙은 항목(fileId 있음·없음).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::EntryLocation;
use crate::bundle::UnityFsBundle;
use crate::objects::ContainerEntry;
use crate::objects::{
    class_id, parse_mono_behaviour, parse_sprite, parse_sprite_atlas, PPtr, RectF, SpriteInfo,
};
use crate::reader::ByteReader;
use crate::serialized::{ObjectInfo, SerializedFile};

/// 아틀라스 렌더 데이터: 열쇠 → 프레임.
type AtlasFrames = HashMap<[u8; 24], SpriteInfo>;

const SHEET_PREFIX: &str = "assets/wzassets/spritesheet/";
const SET_PREFIX: &str = "assets/wzassets/spriteset/";

/// 스프라이트시트 하나의 한 지역판.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SheetEntry {
    /// 색인(`.wzspritesheet` WZSS 또는 `.asset` SpriteSheet, 원본은 둘 다 MonoBehaviour 로 읽는다).
    pub index_location: Option<EntryLocation>,
    pub index_is_asset: bool,
    /// 페이지 번호 → 텍스처. 번호 순.
    pub atlas_pages: Vec<(i32, EntryLocation)>,
}

/// 스프라이트셋의 프레임 하나.
#[derive(Debug, Clone, PartialEq)]
pub struct SetSpriteEntry {
    pub sprite_location: EntryLocation,
    pub texture_location: EntryLocation,
    /// pivot 으로 구한 원점.
    pub origin: Option<(i32, i32)>,
    /// 애니메이션 프레임이면 지연(ms), 아니면 0.
    pub delay: i32,
    /// 아틀라스에 든 스프라이트면 텍스처 안 사각형.
    pub atlas_rect: Option<RectF>,
}

#[derive(Debug, Clone, Default)]
pub struct ImageIndex {
    /// 시트 열쇠 → 지역(대문자) → 시트.
    pub sheets_by_path: HashMap<String, HashMap<String, SheetEntry>>,
    /// 셋 열쇠 → 프레임 이름 → 프레임.
    pub set_assets: HashMap<String, HashMap<String, SetSpriteEntry>>,
}

/// 색인을 만드는 동안 다른 직렬화 파일의 오브젝트를 찾는 쪽(카탈로그).
pub trait ExternalResolver {
    /// `source` 의 외부 참조로 가리킨 오브젝트 자리와 그 파일.
    fn resolve_external(
        &mut self,
        source: &SerializedFile,
        pointer: PPtr,
    ) -> Option<(EntryLocation, Arc<SerializedFile>)>;
    fn bundle(&self, index: usize) -> Option<&UnityFsBundle>;
}

/// 한 직렬화 파일(번들 노드) 의 정보.
pub struct NodeContext<'a> {
    pub bundle: &'a UnityFsBundle,
    pub bundle_index: usize,
    pub bundle_stem: &'a str,
    pub node_index: usize,
    pub file: &'a Arc<SerializedFile>,
    pub objects: &'a HashMap<i64, ObjectInfo>,
}

impl NodeContext<'_> {
    pub(crate) fn location_of(&self, path_id: i64) -> Option<EntryLocation> {
        let obj = self.objects.get(&path_id)?;
        Some(EntryLocation {
            bundle_index: self.bundle_index,
            node_index: self.node_index,
            absolute_offset: self.file.data_offset.checked_add(obj.byte_start)?,
            byte_size: obj.byte_size,
            class_id: obj.class_id,
        })
    }

    /// 컨테이너 항목의 위치. 다른 SerializedFile 을 가리키는 항목(file_id≠0)은
    /// path_id 가 이 파일 것이 아니므로 건너뛴다(카탈로그의 JSON·소리와 같게).
    pub(crate) fn container_location(&self, entry: &ContainerEntry) -> Option<EntryLocation> {
        if entry.asset.file_id != 0 {
            return None;
        }
        self.location_of(entry.asset.path_id)
    }
}

fn starts_with_ignore_case(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len() && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

fn strip_suffix_ignore_case<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    (s.len() >= suffix.len()
        && s.as_bytes()[s.len() - suffix.len()..].eq_ignore_ascii_case(suffix.as_bytes()))
    .then(|| &s[..s.len() - suffix.len()])
}

fn read_location(bundle: &UnityFsBundle, loc: &EntryLocation) -> Option<Vec<u8>> {
    bundle
        .read_node_range(loc.node_index, loc.absolute_offset, loc.byte_size as usize)
        .ok()
}

impl ImageIndex {
    /// 원본 `CollectFromContainer`.
    pub fn collect_from_container(
        &mut self,
        cx: &NodeContext<'_>,
        container: &[ContainerEntry],
        resolver: &mut dyn ExternalResolver,
    ) {
        // 초기 베타의 번들 이름은 spritesheetgroup_*/spritesetgroup_* 이라 컨테이너 경로도 본다.
        let has_prefix = |p: &str| {
            container
                .iter()
                .any(|e| starts_with_ignore_case(&e.path, p))
        };
        let is_sheet = cx.bundle_stem.starts_with("spritesheet") || has_prefix(SHEET_PREFIX);
        let is_set = cx.bundle_stem.starts_with("spriteset") || has_prefix(SET_PREFIX);
        if is_sheet {
            self.collect_sheet(cx, container);
        }
        if is_set {
            self.collect_set(cx, container, resolver);
        }
    }

    fn sheet(&mut self, key: &str, locale: &str) -> &mut SheetEntry {
        self.sheets_by_path
            .entry(key.to_string())
            .or_default()
            .entry(locale.to_uppercase())
            .or_default()
    }

    fn collect_sheet(&mut self, cx: &NodeContext<'_>, container: &[ContainerEntry]) {
        for entry in container {
            let Some((locale, rest)) = split_sheet_path(&entry.path) else {
                continue;
            };
            let (key, is_asset) = if let Some(k) = strip_suffix_ignore_case(rest, ".wzspritesheet")
            {
                (k, false)
            } else if let Some(k) = strip_suffix_ignore_case(rest, ".asset") {
                (k, true)
            } else if let Some((key, page)) = split_atlas_page(rest) {
                let Some(loc) = cx.container_location(entry) else {
                    continue;
                };
                let sheet = self.sheet(key, locale);
                if !sheet.atlas_pages.iter().any(|(p, _)| *p == page) {
                    sheet.atlas_pages.push((page, loc));
                    sheet.atlas_pages.sort_by_key(|(p, _)| *p);
                }
                continue;
            } else {
                continue;
            };
            let Some(loc) = cx.container_location(entry) else {
                continue;
            };
            let sheet = self.sheet(key, locale);
            sheet.index_location = Some(loc);
            sheet.index_is_asset = is_asset;
        }
    }

    fn collect_set(
        &mut self,
        cx: &NodeContext<'_>,
        container: &[ContainerEntry],
        resolver: &mut dyn ExternalResolver,
    ) {
        let little = cx.file.is_little_endian;
        // 에셋 열쇠 → (이름 → 스프라이트 포인터), 이름 붙은 덧칸, 프레임 지연.
        let mut asset_map: Vec<(String, Vec<(String, PPtr)>)> = Vec::new();
        let mut name_slots: HashMap<String, HashSet<String>> = HashMap::new();
        let mut frame_delays: HashMap<String, HashMap<String, i32>> = HashMap::new();
        for entry in container {
            let lower = entry.path.to_lowercase();
            if !lower.starts_with(SET_PREFIX) || !lower.ends_with(".asset") {
                continue;
            }
            let key = entry.path[SET_PREFIX.len()..entry.path.len() - ".asset".len()].to_string();
            let Some(loc) = cx.container_location(entry) else {
                continue;
            };
            let Some(data) = read_location(cx.bundle, &loc) else {
                continue;
            };
            let Ok(mono) = parse_mono_behaviour(&data, little) else {
                continue;
            };
            if mono.header_length > data.len() {
                continue;
            }
            let payload = &data[mono.header_length..];
            let mut sprite_class = |p: PPtr| -> Option<i32> {
                if p.file_id == 0 {
                    cx.location_of(p.path_id).map(|l| l.class_id)
                } else {
                    resolver
                        .resolve_external(cx.file, p)
                        .map(|(l, _)| l.class_id)
                }
            };
            let parsed = parse_set_asset_payload(payload, &mut sprite_class);
            let slot = match asset_map.iter().position(|(k, _)| *k == key) {
                Some(i) => i,
                None => {
                    asset_map.push((key.clone(), Vec::new()));
                    asset_map.len() - 1
                }
            };
            for (name, pointer) in parsed.items {
                let sprites = &mut asset_map[slot].1;
                match sprites.iter_mut().find(|(n, _)| *n == name) {
                    Some(existing) => existing.1 = pointer,
                    None => sprites.push((name.clone(), pointer)),
                }
                if parsed
                    .extra_slots
                    .as_ref()
                    .is_some_and(|s| s.contains(&name))
                {
                    name_slots
                        .entry(key.clone())
                        .or_default()
                        .insert(name.clone());
                } else if let Some(slots) = name_slots.get_mut(&key) {
                    slots.remove(&name);
                }
                match parsed.delays.as_ref().and_then(|d| d.get(&name)) {
                    Some(&delay) => {
                        frame_delays
                            .entry(key.clone())
                            .or_default()
                            .insert(name.clone(), delay);
                    }
                    None => {
                        if let Some(d) = frame_delays.get_mut(&key) {
                            d.remove(&name);
                        }
                    }
                }
            }
        }

        let mut atlases: HashMap<(usize, usize, u64), Option<AtlasFrames>> = HashMap::new();
        for (key, items) in asset_map {
            let slots = name_slots.get(&key);
            let mut output: HashMap<String, SetSpriteEntry> = HashMap::new();
            for (item_name, pointer) in &items {
                let (sprite_loc, sprite_file) = if pointer.file_id == 0 {
                    match cx.location_of(pointer.path_id) {
                        Some(l) => (l, cx.file.clone()),
                        None => continue,
                    }
                } else {
                    match resolver.resolve_external(cx.file, *pointer) {
                        Some(found) => found,
                        None => continue,
                    }
                };
                if sprite_loc.class_id != class_id::SPRITE {
                    continue;
                }
                let bundle = if sprite_loc.bundle_index == cx.bundle_index {
                    Some(cx.bundle)
                } else {
                    resolver.bundle(sprite_loc.bundle_index)
                };
                let Some(data) = bundle.and_then(|b| read_location(b, &sprite_loc)) else {
                    continue;
                };
                let Ok(sprite) = parse_sprite(&data, sprite_file.is_little_endian) else {
                    continue;
                };
                let mut texture_loc =
                    resolve_pointer(cx, resolver, &sprite_file, &sprite_loc, sprite.texture)
                        .map(|(l, _)| l);
                let mut atlas_rect = None;
                if sprite.texture.path_id == 0 && sprite.atlas.path_id != 0 {
                    let Some((atlas_loc, atlas_file)) =
                        resolve_pointer(cx, resolver, &sprite_file, &sprite_loc, sprite.atlas)
                    else {
                        continue;
                    };
                    if atlas_loc.class_id != class_id::SPRITE_ATLAS {
                        continue;
                    }
                    let atlas_key = (
                        atlas_loc.bundle_index,
                        atlas_loc.node_index,
                        atlas_loc.absolute_offset,
                    );
                    let frames = atlases.entry(atlas_key).or_insert_with(|| {
                        let bundle = if atlas_loc.bundle_index == cx.bundle_index {
                            Some(cx.bundle)
                        } else {
                            resolver.bundle(atlas_loc.bundle_index)
                        };
                        // 못 읽는 아틀라스는 비워 두고 다른 스프라이트셋은 계속 모은다.
                        bundle
                            .and_then(|b| read_location(b, &atlas_loc))
                            .and_then(|d| parse_sprite_atlas(&d, atlas_file.is_little_endian).ok())
                    });
                    let Some(frame) = frames
                        .as_ref()
                        .and_then(|a| a.get(&sprite.render_data_key))
                        .cloned()
                    else {
                        continue;
                    };
                    texture_loc =
                        resolve_pointer(cx, resolver, &atlas_file, &atlas_loc, frame.texture)
                            .map(|(l, _)| l);
                    atlas_rect = Some(frame.rect);
                }
                let Some(texture_loc) = texture_loc.filter(|l| l.class_id == class_id::TEXTURE_2D)
                else {
                    continue;
                };
                let x = (f64::from(sprite.pivot_x) * f64::from(sprite.rect.width)).round();
                let y = ((1.0 - f64::from(sprite.pivot_y)) * f64::from(sprite.rect.height)).round();
                let in_range = |v: f64| v >= f64::from(i32::MIN) && v <= f64::from(i32::MAX);
                let mut name = item_name.clone();
                if let Some(sprite_name) = sprite.name.as_deref() {
                    if slots.is_some_and(|s| s.contains(&name))
                        && !sprite_name.trim().is_empty()
                        && !sprite_name.contains(['/', '\\'])
                        && !items.iter().any(|(n, _)| n == sprite_name)
                        && !output.contains_key(sprite_name)
                    {
                        name = sprite_name.to_string();
                    }
                }
                output.insert(
                    name,
                    SetSpriteEntry {
                        sprite_location: sprite_loc,
                        texture_location: texture_loc,
                        origin: (in_range(x) && in_range(y)).then_some((x as i32, y as i32)),
                        delay: frame_delays
                            .get(&key)
                            .and_then(|d| d.get(item_name))
                            .copied()
                            .unwrap_or(0),
                        atlas_rect,
                    },
                );
            }
            if !output.is_empty() {
                self.set_assets.insert(key, output);
            }
        }
    }
}

/// 원본 `ResolvePointer`: `file` 기준 포인터를 자리로.
fn resolve_pointer(
    cx: &NodeContext<'_>,
    resolver: &mut dyn ExternalResolver,
    file: &Arc<SerializedFile>,
    location: &EntryLocation,
    pointer: PPtr,
) -> Option<(EntryLocation, Arc<SerializedFile>)> {
    if pointer.path_id == 0 {
        return None;
    }
    if pointer.file_id != 0 {
        return resolver.resolve_external(file, pointer);
    }
    if Arc::ptr_eq(file, cx.file) {
        return cx.location_of(pointer.path_id).map(|l| (l, file.clone()));
    }
    let obj = file.objects.iter().find(|o| o.path_id == pointer.path_id)?;
    Some((
        EntryLocation {
            bundle_index: location.bundle_index,
            node_index: location.node_index,
            absolute_offset: file.data_offset + obj.byte_start,
            byte_size: obj.byte_size,
            class_id: obj.class_id,
        },
        file.clone(),
    ))
}

fn split_sheet_path(path: &str) -> Option<(&str, &str)> {
    if path.len() <= SHEET_PREFIX.len() || !starts_with_ignore_case(path, SHEET_PREFIX) {
        return None;
    }
    let tail = &path[SHEET_PREFIX.len()..];
    let slash = tail.find('/').filter(|&s| s > 0 && s < tail.len() - 1)?;
    Some((&tail[..slash], &tail[slash + 1..]))
}

/// `<열쇠>_<페이지>.png`.
fn split_atlas_page(value: &str) -> Option<(&str, i32)> {
    let base = strip_suffix_ignore_case(value, ".png")?;
    let underscore = base.rfind('_').filter(|&u| u > 0 && u < base.len() - 1)?;
    let page: i32 = base[underscore + 1..].parse().ok().filter(|&p| p >= 0)?;
    Some((&base[..underscore], page))
}

fn i32_at(data: &[u8], at: usize) -> i32 {
    data.get(at..at + 4)
        .map_or(0, |b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn i64_at(data: &[u8], at: usize) -> i64 {
    data.get(at..at + 8).map_or(0, |b| {
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        i64::from_le_bytes(a)
    })
}

fn pptr_at(data: &[u8], at: usize) -> PPtr {
    PPtr {
        file_id: i32_at(data, at),
        path_id: i64_at(data, at + 4),
    }
}

/// 스프라이트셋 에셋을 읽은 결과.
#[derive(Debug, Default, PartialEq)]
pub struct SetPayload {
    pub items: Vec<(String, PPtr)>,
    pub delays: Option<HashMap<String, i32>>,
    pub extra_slots: Option<HashSet<String>>,
}

impl SetPayload {
    fn items(items: Vec<(String, PPtr)>) -> Self {
        Self {
            items,
            ..Self::default()
        }
    }
}

/// 원본 `ParseSetAssetPayload`. `sprite_class` 는 포인터가 가리키는 오브젝트의 클래스.
pub fn parse_set_asset_payload(
    payload: &[u8],
    sprite_class: &mut dyn FnMut(PPtr) -> Option<i32>,
) -> SetPayload {
    let is_sprite = |class: Option<i32>| class == Some(class_id::SPRITE);
    let len = payload.len() as i64;
    // 애니메이션 셋: 설정 8바이트, 프레임 수, (포인터, 지연 f32, 8) × 프레임.
    let frame_count = i32_at(payload, 8);
    if frame_count > 0 && len == 16 + 24 * i64::from(frame_count) {
        let mut frames = Vec::new();
        let mut delays = HashMap::new();
        for i in 0..frame_count as usize {
            let off = 12 + i * 24;
            let pointer = pptr_at(payload, off);
            if pointer.path_id == 0 || !is_sprite(sprite_class(pointer)) {
                break;
            }
            let name = i.to_string();
            let seconds = f32::from_le_bytes([
                payload[off + 12],
                payload[off + 13],
                payload[off + 14],
                payload[off + 15],
            ]);
            let ms = (f64::from(seconds) * 1000.0).round();
            if ms > 0.0 && ms <= f64::from(i32::MAX) {
                delays.insert(name.clone(), ms as i32);
            }
            frames.push((name, pointer));
        }
        if frames.len() == frame_count as usize {
            return SetPayload {
                items: frames,
                delays: Some(delays),
                extra_slots: None,
            };
        }
    }
    // 고정 칸 둘과 표시.
    if payload.len() == 28 && i32_at(payload, 24) == 1 {
        if let Some(slots) = sprite_slots(payload, 0, 2, sprite_class).filter(|s| !s.is_empty()) {
            return SetPayload::items(slots);
        }
    }
    let count = i32_at(payload, 0);
    // 숫자 글꼴: 숫자 수, 숫자 칸, 덧칸.
    let digits = i32_at(payload, 4);
    if (count == 0 || count == 1) && digits > 0 && 8 + 12 * i64::from(digits) <= len {
        if let Some(mut slots) =
            sprite_slots(payload, 8, digits as usize, sprite_class).filter(|s| !s.is_empty())
        {
            let mut extra: Option<HashSet<String>> = None;
            let mut i = digits as usize;
            let mut off = 8 + 12 * digits as usize;
            while off + 12 <= payload.len() {
                let pointer = pptr_at(payload, off);
                if !(pointer.file_id == 0 && pointer.path_id == 0) {
                    if !is_sprite(sprite_class(pointer)) {
                        break;
                    }
                    let name = i.to_string();
                    slots.push((name.clone(), pointer));
                    extra.get_or_insert_with(HashSet::new).insert(name);
                }
                i += 1;
                off += 12;
            }
            return SetPayload {
                items: slots,
                delays: None,
                extra_slots: extra,
            };
        }
    }
    // 개수 배열 끝에 0 이 하나 더 붙은 것.
    if count > 0 && len == 8 + 12 * i64::from(count) && i32_at(payload, payload.len() - 4) == 0 {
        if let Some(slots) =
            sprite_slots(payload, 4, count as usize, sprite_class).filter(|s| !s.is_empty())
        {
            return SetPayload::items(slots);
        }
    }
    if count == 0 {
        // 고정 칸 넷과 0 두 개.
        if payload.len() == 56 && i64_at(payload, 48) == 0 {
            if let Some(slots) = sprite_slots(payload, 0, 4, sprite_class) {
                return SetPayload::items(slots);
            }
        }
        // 0 세 개, 개수 배열, 12바이트 꼬리.
        let slot_count = i32_at(payload, 12);
        if slot_count > 0
            && len == 28 + 12 * i64::from(slot_count)
            && i64_at(payload, 4) == 0
            && i64_at(payload, payload.len() - 12) == 0
            && i32_at(payload, payload.len() - 4) == 1
        {
            if let Some(slots) = sprite_slots(payload, 16, slot_count as usize, sprite_class) {
                return SetPayload::items(slots);
            }
        }
        return SetPayload::items(bare_pptrs(payload));
    }
    if !(0..=100_000).contains(&count) {
        return SetPayload::default();
    }
    if len == 4 + 12 * i64::from(count) {
        if let Some(slots) =
            sprite_slots(payload, 4, count as usize, sprite_class).filter(|s| !s.is_empty())
        {
            return SetPayload::items(slots);
        }
    }
    if let Some(managed) = managed_sprite_frames(payload, count as usize) {
        return SetPayload::items(managed);
    }
    let (with_file, ends_at_boundary) = named_entries(payload, count as usize, true, sprite_class);
    if with_file.len() == count as usize && ends_at_boundary {
        return SetPayload::items(with_file);
    }
    let name_len = i32_at(payload, 4);
    if name_len > 0 && i64::from(name_len) <= len - 8 {
        if with_file.len() == count as usize {
            return SetPayload::items(with_file);
        }
        let (without_file, _) = named_entries(payload, count as usize, false, sprite_class);
        return SetPayload::items(if without_file.len() > with_file.len() {
            without_file
        } else {
            with_file
        });
    }
    let mut out = Vec::new();
    let mut off = 4;
    for i in 0..count as usize {
        if off + 12 > payload.len() {
            break;
        }
        let pointer = pptr_at(payload, off);
        if pointer.file_id != 0 && !is_sprite(sprite_class(pointer)) {
            break;
        }
        out.push((i.to_string(), pointer));
        off += 12;
    }
    SetPayload::items(out)
}

/// 원본 `ParseSpriteSlots`: 빈 칸(0,0)은 건너뛰고, 스프라이트가 아닌 칸이 하나라도 있으면 실패.
fn sprite_slots(
    payload: &[u8],
    mut off: usize,
    count: usize,
    sprite_class: &mut dyn FnMut(PPtr) -> Option<i32>,
) -> Option<Vec<(String, PPtr)>> {
    let mut slots = Vec::with_capacity(count.min(4096));
    for i in 0..count {
        let pointer = pptr_at(payload, off);
        off += 12;
        if pointer.path_id == 0 {
            if pointer.file_id != 0 {
                return None;
            }
            continue;
        }
        if sprite_class(pointer) != Some(class_id::SPRITE) {
            return None;
        }
        slots.push((i.to_string(), pointer));
    }
    Some(slots)
}

fn is_clean_name(name: &str) -> bool {
    !name.chars().any(|c| c.is_control() || c == '\u{FFFD}')
}

/// 원본 `ParseManagedSpriteFrames`: 이름마다 길이와 64비트 관리 참조 번호, 뒤에 참조 표.
fn managed_sprite_frames(payload: &[u8], count: usize) -> Option<Vec<(String, PPtr)>> {
    if payload.len() < 12 || count > (payload.len() - 12) / 12 {
        return None;
    }
    let mut r = ByteReader::new(&payload[4..], true);
    let mut slots = Vec::with_capacity(count);
    for i in 0..count {
        let mut name = r.aligned_string().ok()?;
        if !is_clean_name(&name) {
            return None;
        }
        if name.is_empty() {
            name = i.to_string();
        }
        slots.push((name, r.i64().ok()?));
    }
    if r.i32().ok()? != 2 {
        return None;
    }
    let frame_count = r.i32().ok()?;
    if frame_count < 0 || frame_count as usize > r.remaining() / 32 {
        return None;
    }
    let mut frames: HashMap<i64, PPtr> = HashMap::new();
    for _ in 0..frame_count {
        let id = r.i64().ok()?;
        if id < 0
            || frames.contains_key(&id)
            || r.aligned_string().ok()? != "WzSpriteFrame"
            || r.aligned_string().ok()? != "Msc.Core.WzSprite"
            || r.aligned_string().ok()? != "Assembly-CSharp"
        {
            return None;
        }
        let pointer = PPtr {
            file_id: r.i32().ok()?,
            path_id: r.i64().ok()?,
        };
        if pointer.file_id < 0 {
            return None;
        }
        frames.insert(id, pointer);
    }
    if r.remaining() != 0 {
        return None;
    }
    let mut out = Vec::new();
    for (name, id) in slots {
        if id == -2 {
            continue;
        }
        let pointer = *frames.get(&id)?;
        if pointer.path_id != 0 {
            out.push((name, pointer));
        }
    }
    Some(out)
}

/// 원본 `ParseNamedEntries`: (정렬 이름, [fileId], pathId) × count. 끝까지 읽었는지도 돌려준다.
fn named_entries(
    payload: &[u8],
    count: usize,
    include_file_id: bool,
    sprite_class: &mut dyn FnMut(PPtr) -> Option<i32>,
) -> (Vec<(String, PPtr)>, bool) {
    let mut entries = Vec::new();
    let mut r = ByteReader::new(payload.get(4..).unwrap_or_default(), true);
    for i in 0..count {
        let Ok(mut name) = r.aligned_string() else {
            break;
        };
        // 포인터 바이트도 길이·정렬 검사를 통과할 수 있다.
        if !is_clean_name(&name) {
            break;
        }
        let file_id = if include_file_id {
            match r.i32() {
                Ok(v) => v,
                Err(_) => break,
            }
        } else {
            0
        };
        if file_id < 0 {
            break;
        }
        let Ok(path_id) = r.i64() else { break };
        let pointer = PPtr { file_id, path_id };
        if path_id == 0 || (file_id != 0 && sprite_class(pointer) != Some(class_id::SPRITE)) {
            break;
        }
        if name.is_empty() {
            name = i.to_string();
        }
        entries.push((name, pointer));
    }
    let ends = r.remaining() == 0;
    (entries, ends)
}

/// 원본 `ParseBarePPtrs`: 같은 파일 포인터가 이어지는 동안.
fn bare_pptrs(payload: &[u8]) -> Vec<(String, PPtr)> {
    let mut out = Vec::new();
    let mut off = 0;
    while off + 12 <= payload.len() {
        let pointer = pptr_at(payload, off);
        if pointer.file_id != 0 || pointer.path_id == 0 {
            break;
        }
        out.push((out.len().to_string(), pointer));
        off += 12;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objects::testing::W;

    fn sprites_are(ids: &'static [i64]) -> impl FnMut(PPtr) -> Option<i32> {
        move |p: PPtr| ids.contains(&p.path_id).then_some(class_id::SPRITE)
    }

    #[test]
    fn sheet_paths_and_pages() {
        assert_eq!(
            split_sheet_path("Assets/WzAssets/SpriteSheet/KR/Character/00002000.img.wzspritesheet"),
            Some(("KR", "Character/00002000.img.wzspritesheet"))
        );
        assert_eq!(split_sheet_path("assets/wzassets/spritesheet/KR"), None);
        assert_eq!(
            split_atlas_page("Character/00002000.img_3.png"),
            Some(("Character/00002000.img", 3))
        );
        assert_eq!(split_atlas_page("a_x.png"), None);
        assert_eq!(split_atlas_page("_1.png"), None);
    }

    #[test]
    fn animated_sets_carry_delays() {
        let mut w = W::default();
        w.bytes(&[0; 8]).i32(2);
        w.pptr(0, 10).f32(0.12).bytes(&[0; 8]);
        w.pptr(0, 11).f32(0.0).bytes(&[0; 8]);
        w.i32(0);
        let p = parse_set_asset_payload(&w.0, &mut sprites_are(&[10, 11]));
        assert_eq!(
            p.items.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
            ["0", "1"]
        );
        let d = p.delays.unwrap();
        assert_eq!(d.get("0"), Some(&120));
        assert_eq!(d.get("1"), None);
    }

    #[test]
    fn number_fonts_keep_extra_slots() {
        let mut w = W::default();
        w.i32(0)
            .i32(2)
            .pptr(0, 20)
            .pptr(0, 21)
            .pptr(0, 0)
            .pptr(0, 22);
        let p = parse_set_asset_payload(&w.0, &mut sprites_are(&[20, 21, 22]));
        assert_eq!(
            p.items
                .iter()
                .map(|(n, p)| (n.as_str(), p.path_id))
                .collect::<Vec<_>>(),
            [("0", 20), ("1", 21), ("3", 22)]
        );
        assert_eq!(p.extra_slots.unwrap(), HashSet::from(["3".to_string()]));
    }

    #[test]
    fn counted_and_named_layouts() {
        // 개수 + 포인터 배열
        let mut w = W::default();
        w.i32(2).pptr(0, 30).pptr(0, 31);
        let p = parse_set_asset_payload(&w.0, &mut sprites_are(&[30, 31]));
        assert_eq!(p.items.len(), 2);
        // 이름 붙은 항목(fileId 있음)
        let mut w = W::default();
        w.i32(2)
            .string("stand")
            .pptr(0, 40)
            .string("walk")
            .pptr(0, 41);
        let p = parse_set_asset_payload(&w.0, &mut sprites_are(&[40, 41]));
        assert_eq!(
            p.items.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
            ["stand", "walk"]
        );
        // 맨 포인터 줄
        let mut w = W::default();
        w.i32(0).i64(50).i32(0).i64(51).pptr(1, 9);
        let p = parse_set_asset_payload(&w.0, &mut sprites_are(&[]));
        assert_eq!(
            p.items.iter().map(|(_, p)| p.path_id).collect::<Vec<_>>(),
            [50, 51]
        );
    }

    #[test]
    fn managed_frames() {
        let mut w = W::default();
        w.i32(2)
            .string("a")
            .i64(7)
            .string("skip")
            .i64(-2)
            .i32(2)
            .i32(1);
        w.i64(7)
            .string("WzSpriteFrame")
            .string("Msc.Core.WzSprite")
            .string("Assembly-CSharp")
            .pptr(0, 60);
        let p = parse_set_asset_payload(&w.0, &mut sprites_are(&[]));
        assert_eq!(
            p.items,
            vec![(
                "a".to_string(),
                PPtr {
                    file_id: 0,
                    path_id: 60
                }
            )]
        );
    }
}
