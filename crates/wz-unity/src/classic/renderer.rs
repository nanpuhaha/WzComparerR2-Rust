//! 원본 `Images/UnityImageRenderer`: WZJS 의 Canvas·UOL 마디 → 그림.
//!
//! 스프라이트시트는 WZSS(옛판) 또는 SpriteSheet `.asset`(새판) 색인 + 아틀라스 페이지
//! Texture2D 로, 스프라이트셋은 스프라이트 목록 MonoBehaviour + Sprite 오브젝트로 된다.
//! 목표 스프라이트가 든 아틀라스 페이지만 푼다. 원본은 PNG 바이트를 돌려주지만 여기서는
//! RGBA 를 돌려주고 PNG 굽기는 부르는 쪽이 한다.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use super::image_index::{SetSpriteEntry, SheetEntry};
use super::source::{lock, ClassicSource, IMAGE_CACHE_BYTES, IMAGE_CACHE_CAPACITY};
use super::wzss::{cut_sprite, AtlasPage, WzssIndex, WzssUolLink};
use super::{region_priority, Catalog, EntryLocation};
use crate::error::{unity_err, Result};
use crate::objects::{class_id, parse_sprite, parse_text_asset, parse_texture_2d, RectF};
use crate::spritesheet::{SpriteSheetAsset, WzssSprite};
use crate::texture::{check_decodable, crop_rgba, fetch_pixels, flip_vertical, RgbaImage};
use crate::wzjs::{WzjsNode, WzjsValue};

impl ClassicSource {
    /// 원본 `GetImage`: canvas·uol 마디의 그림. 그림이 없으면 `None`.
    /// `region` 이 없으면 원본 우선순위(Common·CN·TW·JP·KR)로 고른다.
    pub fn image(&self, path: &str, region: Option<&str>) -> Result<Option<Arc<RgbaImage>>> {
        let cache_key = image_cache_key(path, region);
        if let Some(hit) = lock(&self.images).get(&cache_key) {
            return Ok(Some(hit));
        }
        let Some(image) = self.image_uncached(path, region)? else {
            return Ok(None);
        };
        let image = Arc::new(image);
        if image.rgba.len() <= IMAGE_CACHE_BYTES {
            lock(&self.images).insert(
                &cache_key,
                image.clone(),
                |i| i.rgba.len(),
                (IMAGE_CACHE_CAPACITY, IMAGE_CACHE_BYTES),
            );
        }
        Ok(Some(image))
    }

    fn image_uncached(&self, path: &str, region: Option<&str>) -> Result<Option<RgbaImage>> {
        self.find_image(
            path,
            region,
            |entry, sheet_key, image_key, inner, per_image| {
                self.render_sheet(entry, sheet_key, image_key, inner, per_image)
            },
            |entry| self.render_set_sprite(entry),
        )
    }

    /// 그림 크기(너비, 높이)를 픽셀을 풀지 않고 얻는다(#180). [`Self::image`] 와 같은 시트·셋·지역판·
    /// 프레임을 고르고, 크기는 스프라이트시트 색인(WZSS·SpriteSheet `.asset`)의 프레임 사각형,
    /// 스프라이트셋은 Sprite(아틀라스면 그 사각형)에서 읽는다. 대응을 모르는 이미지 뿌리만 첫 아틀라스
    /// 페이지의 크기다. 그림이 없으면 `None`.
    ///
    /// 오류는 [`Self::image`] 와 같게 맞춘다: 자를 텍스처의 머리(Texture2D)를 읽어 형식을 풀 수 있는지,
    /// 사각형이 0 이 아니고 텍스처 안에 드는지 본다(텍스처 머리는 위치마다 한 번만 읽는다). 다른 점은
    /// 하나다: 픽셀 데이터가 모자라거나 깨진 것은 풀어야 알므로, 그때 `image` 는 오류여도 크기는
    /// 돌려준다. 풀어 둔 그림이 캐시에 있으면 그 크기를 쓴다.
    pub fn image_size(&self, path: &str, region: Option<&str>) -> Result<Option<(u32, u32)>> {
        if let Some(hit) = lock(&self.images).get(&image_cache_key(path, region)) {
            return Ok(Some((hit.width, hit.height)));
        }
        self.find_image(
            path,
            region,
            |entry, sheet_key, image_key, inner, per_image| {
                self.sheet_size(entry, sheet_key, image_key, inner, per_image)
            },
            |entry| self.set_sprite_size(entry),
        )
    }

    /// [`Self::image`]·[`Self::image_size`] 가 함께 쓰는 고르기: 셋 열쇠로 시작하는 경로는 스프라이트셋,
    /// 그 밖은 시트 후보(지역판, 프레임이 없으면 COMMON) 순.
    fn find_image<T>(
        &self,
        path: &str,
        region: Option<&str>,
        sheet: impl Fn(&SheetEntry, &str, &str, &str, bool) -> Result<Option<T>>,
        set: impl Fn(&SetSpriteEntry) -> Result<T>,
    ) -> Result<Option<T>> {
        // 스프라이트셋 소재(TW/UI/…, Common/UI/…)는 entries 에 없어 셋 열쇠 앞부분으로 맞춘다.
        if let Some((set_key, set_inner)) = split_set_asset_prefix(&self.catalog, path) {
            let asset = &self.catalog.image.set_assets[set_key];
            return match pick_set_sprite(asset, set_inner) {
                Some(entry) => set(entry).map(Some),
                None => Ok(None),
            };
        }
        let Some((image_key, inner)) = self.catalog.split_image_prefix(path) else {
            return Ok(None);
        };
        // 그림은 Canvas 와 UOL 만 가진다. 색인을 찾기 전에 WZJS 트리로 먼저 좁힌다.
        if !inner.is_empty() {
            let tree = self.tree(image_key)?;
            if !tree.find(inner).is_some_and(WzjsNode::is_image_capable) {
                return Ok(None);
            }
        }
        for candidate in sheet_candidates(image_key, inner) {
            let Some(entry) = self.sheet(&candidate, region) else {
                continue;
            };
            let per_image = candidate == image_key;
            let mut found = sheet(entry, &candidate, image_key, inner, per_image)?;
            if found.is_none() && !inner.is_empty() {
                if let Some(common) = self.catalog.image.sheets_by_path[&candidate].get("COMMON") {
                    if !std::ptr::eq(entry, common) {
                        found = sheet(common, &candidate, image_key, inner, per_image)?;
                    }
                }
            }
            return Ok(found);
        }
        // 이미지 열쇠가 셋 열쇠인 경로는 맨 앞 셋 갈래에서 이미 끝났다.
        Ok(None)
    }

    /// 원본 `GetImageRegions`: 그 그림이 있는 지역판(우선순위 순).
    pub fn image_regions(&self, path: &str) -> Vec<String> {
        if split_set_asset_prefix(&self.catalog, path).is_some() {
            return Vec::new();
        }
        let Some((image_key, inner)) = self.catalog.split_image_prefix(path) else {
            return Vec::new();
        };
        for candidate in sheet_candidates(image_key, inner) {
            if let Some(variants) = self.catalog.image.sheets_by_path.get(&candidate) {
                if !variants.is_empty() {
                    return sorted_regions(variants.keys());
                }
            }
        }
        Vec::new()
    }

    fn sheet(&self, key: &str, region: Option<&str>) -> Option<&SheetEntry> {
        let variants = self.catalog.image.sheets_by_path.get(key)?;
        let region = match region {
            Some(r) => r.to_uppercase(),
            None => sorted_regions(variants.keys()).into_iter().next()?,
        };
        variants.get(&region)
    }

    /// 원본 `RenderSheet` 의 앞 절반: 색인에서 프레임 스프라이트를 찾는다. 못 찾으면 `None`.
    fn sheet_sprite(
        &self,
        entry: &SheetEntry,
        sheet_key: &str,
        image_key: &str,
        inner: &str,
        per_image: bool,
    ) -> Result<Option<WzssSprite>> {
        let index = entry
            .index_location
            .ok_or_else(|| unity_err!("SpriteSheet 이미지 색인이 없다: {sheet_key}"))?;
        // 원본은 WZSS 색인을 MonoBehaviour 로 읽는다. TextAsset(49)로 담긴 색인도 받는다.
        let payload = if index.class_id == class_id::TEXT_ASSET {
            parse_text_asset(&self.read_entry(&index)?, true)?.script
        } else {
            self.mono_payload(&index, sheet_key)?
        };
        let sprite = if entry.index_is_asset {
            let asset = SpriteSheetAsset::parse(&payload)?;
            if asset.path != sheet_key {
                return Err(unity_err!(
                    "SpriteSheet Asset 경로가 다르다: {} != {sheet_key}",
                    asset.path
                ));
            }
            let found = if inner.is_empty() {
                None
            } else {
                frame_inner_candidates(inner)
                    .iter()
                    .find_map(|c| asset.sprite_for_node(c))
            };
            found.or_else(|| {
                (!per_image && !inner.is_empty())
                    .then(|| asset.first_sprite())
                    .flatten()
            })
        } else {
            let wzss = WzssIndex::parse(&payload)?;
            // 옛 WZSS 는 마디 열쇠로 찾고, 몇몇 UOL 은 거꾸로 풀어야 한다.
            let mut frame = if inner.is_empty() {
                None
            } else {
                frame_inner_candidates(inner)
                    .iter()
                    .find_map(|c| wzss.frame_for_node(c))
            };
            if frame.is_none() {
                if per_image && !inner.is_empty() {
                    let tree = self.tree(image_key)?;
                    frame = infer_frame_from_uol(&tree, inner, &wzss.uol_links);
                } else if !wzss.rects.is_empty() {
                    frame = Some(0);
                }
            }
            frame.and_then(|f| wzss.sprite(f))
        };
        Ok(sprite)
    }

    /// 원본 `RenderSheet`: 프레임 하나를 자른다. 대응을 모르면 이미지 뿌리만 첫 페이지 전체를 낸다.
    fn render_sheet(
        &self,
        entry: &SheetEntry,
        sheet_key: &str,
        image_key: &str,
        inner: &str,
        per_image: bool,
    ) -> Result<Option<RgbaImage>> {
        let sprite = self.sheet_sprite(entry, sheet_key, image_key, inner, per_image)?;
        // 목표 스프라이트가 든 페이지만 푼다(프레임이 없으면 이미지 뿌리만 첫 페이지).
        let wanted = sprite.map(|s| s.page);
        let mut pages = Vec::new();
        for &(page, loc) in &entry.atlas_pages {
            let needed = match wanted {
                Some(w) => page == w,
                None => inner.is_empty() && pages.is_empty(),
            };
            if needed {
                let (width, height, rgba) = self.texture_pixels(&loc)?;
                pages.push(AtlasPage {
                    index: page,
                    width,
                    height,
                    rgba,
                });
            }
        }
        if let Some(sprite) = sprite {
            return cut_sprite(&pages, sprite).map(Some);
        }
        if inner.is_empty() {
            let mut page = pages
                .into_iter()
                .next()
                .ok_or_else(|| unity_err!("스프라이트시트에 아틀라스 페이지가 없다"))?;
            flip_vertical(&mut page.rgba, page.width, page.height)?;
            return RgbaImage::new(page.width as u32, page.height as u32, page.rgba).map(Some);
        }
        Ok(None)
    }

    /// [`Self::render_sheet`] 가 낼 그림의 크기. 프레임은 색인의 사각형, 대응을 모르는 이미지
    /// 뿌리는 첫 페이지 전체다. 자를 페이지의 머리로 형식·경계를 본다(픽셀은 풀지 않는다).
    fn sheet_size(
        &self,
        entry: &SheetEntry,
        sheet_key: &str,
        image_key: &str,
        inner: &str,
        per_image: bool,
    ) -> Result<Option<(u32, u32)>> {
        if let Some(sprite) = self.sheet_sprite(entry, sheet_key, image_key, inner, per_image)? {
            let &(_, loc) = entry
                .atlas_pages
                .iter()
                .find(|&&(page, _)| page == sprite.page)
                .ok_or_else(|| {
                    unity_err!(
                        "아틀라스에 {} 페이지가 없다({} 페이지)",
                        sprite.page,
                        entry.atlas_pages.len()
                    )
                })?;
            let (pw, ph) = self.texture_size(&loc)?;
            let r = sprite.rect;
            return fit_rect(pw, ph, r.x, r.y, r.width, r.height).map(Some);
        }
        if !inner.is_empty() {
            return Ok(None);
        }
        let &(_, loc) = entry
            .atlas_pages
            .first()
            .ok_or_else(|| unity_err!("스프라이트시트에 아틀라스 페이지가 없다"))?;
        let (w, h) = self.texture_size(&loc)?;
        fit_rect(w, h, 0, 0, w, h).map(Some)
    }

    /// [`Self::render_set_sprite`] 가 낼 그림의 크기(Sprite 사각형, 아틀라스면 그 사각형).
    pub(crate) fn set_sprite_size(&self, entry: &SetSpriteEntry) -> Result<(u32, u32)> {
        let sprite = parse_sprite(&self.read_entry(&entry.sprite_location)?, true)?;
        let (tw, th) = self.texture_size(&entry.texture_location)?;
        let (x, y, width, height) = sprite_rect_to_pixels(entry.atlas_rect.unwrap_or(sprite.rect))?;
        fit_rect(tw, th, x, y, width, height)
    }

    /// 텍스처 머리의 크기. 그 형식·크기를 풀 수 없으면 [`Self::texture_pixels`] 처럼 오류다.
    /// 위치마다 한 번만 읽는다.
    fn texture_size(&self, loc: &EntryLocation) -> Result<(i32, i32)> {
        let key = (loc.bundle_index, loc.node_index, loc.absolute_offset);
        if let Some(hit) = lock(&self.texture_sizes).get(&key) {
            return hit.clone().map_err(|e| unity_err!("{e}"));
        }
        let read = || -> Result<(i32, i32)> {
            let texture = parse_texture_2d(&self.read_entry(loc)?, true)?;
            check_decodable(texture.texture_format, texture.width, texture.height)?;
            Ok((texture.width, texture.height))
        };
        let size = read();
        lock(&self.texture_sizes).insert(key, size.as_ref().copied().map_err(ToString::to_string));
        size
    }

    /// 텍스처 하나를 RGBA(Unity 행 순서)로.
    fn texture_pixels(&self, loc: &EntryLocation) -> Result<(i32, i32, Vec<u8>)> {
        let data = self.read_entry(loc)?;
        let texture = parse_texture_2d(&data, true)?;
        let rgba = fetch_pixels(&self.bundles[loc.bundle_index], &texture, &data)?;
        Ok((texture.width, texture.height, rgba))
    }

    /// 원본 `GetSheetAtlasPageCount`.
    pub fn sheet_atlas_page_count(&self, sheet_key: &str) -> usize {
        self.sheet(sheet_key, None)
            .map_or(0, |e| e.atlas_pages.len())
    }

    /// 원본 `GetSheetAtlas`: 아틀라스 페이지 하나 전체.
    pub fn sheet_atlas(&self, sheet_key: &str, page: usize) -> Result<Option<RgbaImage>> {
        match self
            .sheet(sheet_key, None)
            .and_then(|e| e.atlas_pages.get(page))
        {
            Some((_, loc)) => self.render_atlas_page(loc),
            None => Ok(None),
        }
    }

    /// 원본 `RenderAtlasPage`. 빈 텍스처면 `None`.
    pub fn render_atlas_page(&self, loc: &EntryLocation) -> Result<Option<RgbaImage>> {
        let (width, height, mut rgba) = self.texture_pixels(loc)?;
        if rgba.is_empty() {
            return Ok(None);
        }
        flip_vertical(&mut rgba, width, height)?;
        RgbaImage::new(width as u32, height as u32, rgba).map(Some)
    }

    /// 원본 `RenderSetSprite`: 스프라이트 사각형(아틀라스면 그 사각형)으로 자른다.
    pub fn render_set_sprite(&self, entry: &SetSpriteEntry) -> Result<RgbaImage> {
        let sprite = parse_sprite(&self.read_entry(&entry.sprite_location)?, true)?;
        let (tw, th, rgba) = self.texture_pixels(&entry.texture_location)?;
        let (x, y, width, height) = sprite_rect_to_pixels(entry.atlas_rect.unwrap_or(sprite.rect))?;
        let mut cropped = crop_rgba(tw, th, &rgba, x, y, width, height)?;
        flip_vertical(&mut cropped, width, height)?;
        RgbaImage::new(width as u32, height as u32, cropped)
    }
}

fn sorted_regions<'a>(keys: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut regions: Vec<String> = keys.cloned().collect();
    regions.sort_by(|a, b| {
        region_priority(a)
            .cmp(&region_priority(b))
            .then_with(|| a.cmp(b))
    });
    regions
}

/// 원본 `GetSheetCandidates`.
fn sheet_candidates(image_key: &str, inner: &str) -> Vec<String> {
    let mut out = Vec::with_capacity(3);
    if !inner.is_empty() {
        out.push(format!("{image_key}/{inner}"));
        if let Some(slash) = image_key.rfind('/') {
            out.push(format!("{}/{inner}", &image_key[..slash]));
        }
    }
    out.push(image_key.to_string());
    out
}

/// 원본 `GetFrameInnerCandidates`: 그대로, `/0` 붙인 것, `/0` 뗀 것, 그리고 지역 조각을 뺀 것.
fn frame_inner_candidates(inner: &str) -> Vec<String> {
    let mut out = vec![inner.to_string()];
    if inner.is_empty() {
        return out;
    }
    out.push(format!("{inner}/0"));
    if let Some(stripped) = inner.strip_suffix("/0") {
        out.push(stripped.to_string());
    }
    for i in 0..out.len() {
        if let Some(s) = strip_region_segments(&out[i]) {
            if !out.contains(&s) {
                out.push(s);
            }
        }
    }
    out
}

fn strip_region_segments(inner: &str) -> Option<String> {
    let kept: Vec<&str> = inner.split('/').filter(|s| !is_region_segment(s)).collect();
    let changed = kept.len() != inner.split('/').count();
    (changed && !kept.is_empty()).then(|| kept.join("/"))
}

fn is_region_segment(segment: &str) -> bool {
    ["CN", "TW", "KR", "JP", "COMMON"]
        .iter()
        .any(|r| r.eq_ignore_ascii_case(segment))
}

/// 원본 `TrySplitSetAssetPrefix`: 경로 앞에서부터 가장 긴 셋 열쇠.
fn split_set_asset_prefix<'p>(catalog: &Catalog, path: &'p str) -> Option<(&'p str, &'p str)> {
    let mut current = path;
    loop {
        if catalog.image.set_assets.contains_key(current) {
            let rest = &path[current.len()..];
            return Some((current, rest.strip_prefix('/').unwrap_or(rest)));
        }
        current = &current[..current.rfind('/')?];
    }
}

/// 원본 `PickSetSprite`. 원본의 "아무 것이나 첫째"는 사전 순서에 기대므로 여기서는 이름 순 첫째다.
fn pick_set_sprite<'a>(
    asset: &'a HashMap<String, SetSpriteEntry>,
    inner: &str,
) -> Option<&'a SetSpriteEntry> {
    let mut names: Vec<&String> = asset.keys().collect();
    names.sort();
    if inner.is_empty() {
        return asset
            .get("")
            .or_else(|| names.first().and_then(|n| asset.get(*n)));
    }
    if let Some(found) = asset.get(inner) {
        return Some(found);
    }
    let suffix = format!("/{inner}");
    if let Some(n) = names.iter().find(|n| n.ends_with(&suffix)) {
        return asset.get(*n);
    }
    let last = inner.rsplit('/').next().unwrap_or(inner);
    if let Some(found) = asset.get(last) {
        return Some(found);
    }
    names
        .iter()
        .find(|n| n.rsplit('/').next() == Some(last))
        .and_then(|n| asset.get(*n))
}

/// 원본 `TryInferFrameFromUol`: WZSS 의 직접 Canvas 열쇠는 게임 고유 해시라 WZJSON 순서로
/// 맞출 수 없다. 같은 원본 UOL 이 WZSS 에서 늘 한 프레임만 가리키면, 그 UOL 이 WZJSON 에서
/// 가리키는 Canvas 를 풀어 정확한 대응을 얻는다. 후보가 꼭 하나일 때만.
fn infer_frame_from_uol(root: &WzjsNode, target: &str, links: &[WzssUolLink]) -> Option<usize> {
    let mut frames_by_uol: HashMap<&str, BTreeSet<Option<usize>>> = HashMap::new();
    for link in links {
        frames_by_uol
            .entry(link.uol.as_str())
            .or_default()
            .insert(link.frame_index);
    }
    let mut candidates = BTreeSet::new();
    // WZJSON 뿌리는 에셋 자체다. inner 는 뿌리 이름 없이 자식부터 센다.
    for child in &root.children {
        walk_uol(child, "", target, &frames_by_uol, &mut candidates);
    }
    (candidates.len() == 1)
        .then(|| candidates.first().copied())
        .flatten()
}

fn walk_uol(
    node: &WzjsNode,
    path: &str,
    target: &str,
    frames_by_uol: &HashMap<&str, BTreeSet<Option<usize>>>,
    candidates: &mut BTreeSet<usize>,
) {
    let here = if path.is_empty() {
        node.name.clone()
    } else {
        format!("{path}/{}", node.name)
    };
    if let WzjsValue::Uol(uol) = &node.value {
        if resolve_uol_target(&here, uol).as_deref() == Some(target) {
            if let Some(frames) = frames_by_uol.get(uol.as_str()) {
                if frames.len() == 1 {
                    candidates.extend(frames.iter().flatten().copied());
                }
            }
        }
    }
    for child in &node.children {
        walk_uol(child, &here, target, frames_by_uol, candidates);
    }
}

/// 원본 `ResolveUolTarget`: UOL 은 그 속성의 부모 마디 기준이다.
pub fn resolve_uol_target(source: &str, uol: &str) -> Option<String> {
    let mut segments: Vec<&str> = source.split('/').filter(|p| !p.is_empty()).collect();
    segments.pop()?;
    for part in uol.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                segments.pop()?;
            }
            p => segments.push(p),
        }
    }
    Some(segments.join("/"))
}

/// `crop_rgba` 가 받아들이는 사각형인지(0 이 아니고 텍스처 안) 보고 크기를 낸다.
fn fit_rect(tw: i32, th: i32, x: i32, y: i32, width: i32, height: i32) -> Result<(u32, u32)> {
    let inside = width > 0
        && height > 0
        && x >= 0
        && y >= 0
        && i64::from(x) + i64::from(width) <= i64::from(tw)
        && i64::from(y) + i64::from(height) <= i64::from(th);
    if !inside {
        return Err(unity_err!(
            "자를 사각형이 텍스처 밖이다: ({x},{y}) {width}x{height} / {tw}x{th}"
        ));
    }
    Ok((width as u32, height as u32))
}

fn image_cache_key(path: &str, region: Option<&str>) -> String {
    format!("{}\0{path}", region.unwrap_or_default().to_uppercase())
}

/// 원본 `SpriteRectToPixels`: 사각형이 정수 픽셀이어야 한다(0.001 안쪽).
fn sprite_rect_to_pixels(rect: RectF) -> Result<(i32, i32, i32, i32)> {
    Ok((
        exact_pixel(rect.x, "x", true)?,
        exact_pixel(rect.y, "y", true)?,
        exact_pixel(rect.width, "width", false)?,
        exact_pixel(rect.height, "height", false)?,
    ))
}

fn exact_pixel(value: f32, label: &str, allow_zero: bool) -> Result<i32> {
    if !value.is_finite() || value < 0.0 || (!allow_zero && value == 0.0) {
        return Err(unity_err!("스프라이트 사각형 {label} 이 이상하다: {value}"));
    }
    let rounded = value.round();
    if (value - rounded).abs() > 0.001 || rounded > i32::MAX as f32 {
        return Err(unity_err!(
            "스프라이트 사각형 {label} 이 정수 픽셀이 아니다: {value}"
        ));
    }
    Ok(rounded as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uol_targets_are_relative_to_the_parent() {
        assert_eq!(
            resolve_uol_target("a/b/c", "../d/0").as_deref(),
            Some("a/d/0")
        );
        assert_eq!(resolve_uol_target("a/b", "./c").as_deref(), Some("a/c"));
        assert_eq!(resolve_uol_target("a", "../../x"), None);
        assert_eq!(resolve_uol_target("", "x"), None);
    }

    #[test]
    fn frame_candidates_add_zero_and_strip_regions() {
        assert_eq!(
            frame_inner_candidates("KR/icon"),
            ["KR/icon", "KR/icon/0", "icon", "icon/0"]
        );
        assert_eq!(frame_inner_candidates("a/0"), ["a/0", "a/0/0", "a"]);
        assert_eq!(frame_inner_candidates(""), [""]);
        assert_eq!(strip_region_segments("KR"), None);
    }

    #[test]
    fn sheet_candidates_try_inner_then_sibling_then_image() {
        assert_eq!(
            sheet_candidates("UI/UIWindow.img", "Item/0"),
            ["UI/UIWindow.img/Item/0", "UI/Item/0", "UI/UIWindow.img"]
        );
        assert_eq!(sheet_candidates("A.img", ""), ["A.img"]);
    }

    #[test]
    fn sprite_rects_must_be_whole_pixels() {
        let r = |x, y, w, h| RectF {
            x,
            y,
            width: w,
            height: h,
        };
        assert_eq!(
            sprite_rect_to_pixels(r(1.0, 0.0, 2.0005, 3.0)).unwrap(),
            (1, 0, 2, 3)
        );
        assert!(sprite_rect_to_pixels(r(0.5, 0.0, 2.0, 3.0)).is_err());
        assert!(sprite_rect_to_pixels(r(0.0, 0.0, 0.0, 3.0)).is_err());
        assert!(sprite_rect_to_pixels(r(f32::NAN, 0.0, 1.0, 1.0)).is_err());
    }

    #[test]
    fn set_sprites_fall_back_by_suffix_and_last_segment() {
        let loc = |n| EntryLocation {
            bundle_index: 0,
            node_index: 0,
            absolute_offset: n,
            byte_size: 1,
            class_id: 213,
        };
        let e = |n| SetSpriteEntry {
            sprite_location: loc(n),
            texture_location: loc(n),
            origin: None,
            delay: 0,
            atlas_rect: None,
        };
        let asset: HashMap<String, SetSpriteEntry> = [
            ("btOK/normal/0".to_string(), e(1)),
            ("icon".to_string(), e(2)),
            ("z/last".to_string(), e(3)),
        ]
        .into_iter()
        .collect();
        let pick = |i| pick_set_sprite(&asset, i).map(|s| s.sprite_location.absolute_offset);
        assert_eq!(pick("icon"), Some(2));
        assert_eq!(pick("normal/0"), Some(1));
        assert_eq!(pick("x/icon"), Some(2));
        assert_eq!(pick("q/last"), Some(3));
        assert_eq!(pick(""), Some(1), "이름 순 첫째");
        assert_eq!(pick("nope"), None);
    }

    #[test]
    fn uol_inference_needs_a_single_consistent_frame() {
        use crate::wzjs::testing::{build, dir, leaf};
        let tree = crate::wzjs::parse(&build(&dir(
            "root",
            vec![
                dir("stand", vec![leaf("0", WzjsValue::Uol("../walk/0".into()))]),
                dir("alert", vec![leaf("0", WzjsValue::Uol("../walk/1".into()))]),
            ],
        )))
        .unwrap();
        let link = |u: &str, f| WzssUolLink {
            uol: u.into(),
            frame_index: f,
        };
        let links = [
            link("../walk/0", Some(4)),
            link("../walk/1", Some(5)),
            link("../walk/1", Some(6)),
        ];
        assert_eq!(infer_frame_from_uol(&tree, "walk/0", &links), Some(4));
        assert_eq!(
            infer_frame_from_uol(&tree, "walk/1", &links),
            None,
            "두 프레임이면 모른다"
        );
        assert_eq!(infer_frame_from_uol(&tree, "walk/2", &links), None);
    }
}
