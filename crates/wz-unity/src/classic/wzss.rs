//! 원본 `Images/WzssIndex`: 옛 스프라이트시트 색인(WZSS). 노드 경로의 MD5 열쇠로 프레임을 찾는다.
//!
//! 머리 u32 20개(0..80) 뒤에 경로 문자열(길이 [19])·페이지 GUID 들, 그 뒤 `"WZSS"` 가 온다.
//! 위치는 모두 `WZSS` 기준: [0] 페이지 수(페이지 표는 +8), [2..5) UOL 문자열 풀, [7]·[8] 사각형,
//! [9]·[10] 프레임(20바이트, 셋째 i32 페이지·넷째 사각형), [11]·[12] 링크(16바이트),
//! [13..16) 노드 열쇠 풀.

use md5::{Digest, Md5};

use crate::error::{unity_err, Result};
use crate::spritesheet::{WzssRect, WzssSprite};
use crate::texture::{crop_rgba, flip_vertical, RgbaImage};

const MAX_RECTS: u32 = 1_000_000;
const MAX_FRAMES: u32 = 1_000_000;
const MAX_LINKS: u32 = 1_000_000;
const MAX_STRINGS: u32 = 1_000_000;

/// UOL 링크: UOL 문자열과 그것이 가리키는 프레임(없으면 빈 그림).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WzssUolLink {
    pub uol: String,
    pub frame_index: Option<usize>,
}

/// 풀어 둔 아틀라스 페이지(행은 Unity 순서, 아래가 먼저).
#[derive(Debug, Clone)]
pub struct AtlasPage {
    pub index: i32,
    pub width: i32,
    pub height: i32,
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WzssIndex {
    pub path: String,
    pub rects: Vec<WzssRect>,
    pub uol_links: Vec<WzssUolLink>,
    node_keys: Vec<String>,
    /// (페이지 번호, 사각형 번호).
    frames: Vec<(usize, usize)>,
    /// (열쇠 칸, 프레임). 프레임이 없으면 빈 그림.
    alias_frames: Vec<(i32, Option<usize>)>,
    page_map: Vec<i32>,
}

/// 원본 `ComputeNodeKey`: 전체 경로 UTF-8 의 MD5 를 .NET `Guid` 바이트 순서로 32자 16진수.
pub fn compute_node_key(full_path: &str) -> String {
    let d = Md5::digest(full_path.as_bytes());
    // Guid(byte[]) 는 앞 4·2·2 바이트를 리틀 엔디언 정수로 읽는다.
    let order = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];
    order.iter().map(|&i| format!("{:02x}", d[i])).collect()
}

fn i32_at(data: &[u8], at: usize) -> Result<i32> {
    data.get(at..at + 4)
        .map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| unity_err!("WZSS 데이터가 잘렸다"))
}

impl WzssIndex {
    pub fn parse(payload: &[u8]) -> Result<Self> {
        if payload.len() < 80 {
            return Err(unity_err!("WZSS 데이터가 너무 짧다"));
        }
        let h = |i: usize| -> u32 {
            u32::from_le_bytes([
                payload[i * 4],
                payload[i * 4 + 1],
                payload[i * 4 + 2],
                payload[i * 4 + 3],
            ])
        };
        // 마법 문자열 앞에는 경로와 페이지마다 44바이트 GUID 가 있어 1KB 를 넘을 수 있다.
        let scan =
            (128u64 + u64::from(h(19)) + u64::from(h(0)) * 64).min(payload.len() as u64) as usize;
        let magic = payload[..scan]
            .windows(4)
            .position(|w| w == b"WZSS")
            .ok_or_else(|| unity_err!("WZSS 마법 문자열이 없다"))?;
        let at = |off: u32| magic as u64 + u64::from(off);

        let rect_count = h(7);
        if rect_count > MAX_RECTS {
            return Err(unity_err!("WZSS 사각형 수가 이상하다: {rect_count}"));
        }
        let rect_start = at(h(8));
        if rect_start + u64::from(rect_count) * 16 > payload.len() as u64 {
            return Err(unity_err!("WZSS 사각형 영역이 범위를 벗어났다"));
        }
        let rects = (0..rect_count as usize)
            .map(|i| {
                let p = rect_start as usize + i * 16;
                Ok(WzssRect {
                    x: i32_at(payload, p)?,
                    y: i32_at(payload, p + 4)?,
                    width: i32_at(payload, p + 8)?,
                    height: i32_at(payload, p + 12)?,
                })
            })
            .collect::<Result<Vec<_>>>()?;

        // 페이지 표
        let pages = h(0);
        if pages == 0 || pages > 4096 {
            return Err(unity_err!("WZSS 아틀라스 페이지 수가 이상하다: {pages}"));
        }
        let page_start = magic as u64 + 8;
        if page_start + u64::from(pages) * 4 > payload.len() as u64 {
            return Err(unity_err!("WZSS 페이지 표가 범위를 벗어났다"));
        }
        let page_map = (0..pages as usize)
            .map(|i| {
                let page = i32_at(payload, page_start as usize + i * 4)?;
                if page < 0 || page as u32 >= pages {
                    return Err(unity_err!(
                        "WZSS 페이지 표 항목이 범위를 벗어났다: {page}/{pages}"
                    ));
                }
                Ok(page)
            })
            .collect::<Result<Vec<_>>>()?;

        // 프레임
        let frame_count = h(9);
        if frame_count > MAX_FRAMES {
            return Err(unity_err!("WZSS 프레임 수가 이상하다: {frame_count}"));
        }
        let frame_start = at(h(10));
        if frame_start + u64::from(frame_count) * 20 > payload.len() as u64 {
            return Err(unity_err!("WZSS 프레임 영역이 범위를 벗어났다"));
        }
        let frames = (0..frame_count as usize)
            .map(|i| {
                let p = frame_start as usize + i * 20;
                let page = i32_at(payload, p + 8)?;
                let rect = i32_at(payload, p + 12)?;
                if rect < 0 || rect as usize >= rects.len() {
                    return Err(unity_err!(
                        "WZSS 프레임의 사각형 번호가 범위를 벗어났다: {rect}"
                    ));
                }
                if page < 0 || page as usize >= page_map.len() {
                    return Err(unity_err!(
                        "WZSS 프레임의 페이지 번호가 범위를 벗어났다: {page}"
                    ));
                }
                Ok((page as usize, rect as usize))
            })
            .collect::<Result<Vec<_>>>()?;

        // UOL 링크
        let strings = read_string_pool(payload, magic, h(2), h(3), h(4))?;
        let link_count = h(11);
        if link_count > MAX_LINKS {
            return Err(unity_err!("WZSS 링크 수가 이상하다: {link_count}"));
        }
        let link_start = at(h(12));
        if link_start + u64::from(link_count) * 16 > payload.len() as u64 {
            return Err(unity_err!("WZSS 링크 영역이 범위를 벗어났다"));
        }
        let mut uol_links = Vec::new();
        let mut alias_frames = Vec::with_capacity(link_count as usize);
        for i in 0..link_count as usize {
            let p = link_start as usize + i * 16;
            let slot = i32_at(payload, p)?;
            let string_index = i32_at(payload, p + 4)?;
            let frame_index = i32_at(payload, p + 12)?;
            // 프레임 수 자체는 빈 그림 표시다.
            if frame_index < 0 || frame_index as usize > frames.len() {
                return Err(unity_err!(
                    "WZSS 링크 프레임 번호가 범위를 벗어났다: {frame_index}"
                ));
            }
            let frame = ((frame_index as usize) < frames.len()).then_some(frame_index as usize);
            if slot >= 0 {
                alias_frames.push((slot, frame));
            }
            // −1 은 같은 그림 중복 제거 기록이다.
            if string_index < 0 {
                continue;
            }
            let uol = strings.get(string_index as usize).ok_or_else(|| {
                unity_err!("WZSS 링크 문자열 번호가 범위를 벗어났다: {string_index}")
            })?;
            uol_links.push(WzssUolLink {
                uol: uol.clone(),
                frame_index: frame,
            });
        }
        let node_keys = read_string_pool(payload, magic, h(13), h(14), h(15))?;
        let path_end = 80 + h(19) as usize;
        let path = payload
            .get(80..path_end)
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .unwrap_or_default();
        Ok(Self {
            path,
            rects,
            uol_links,
            node_keys,
            frames,
            alias_frames,
            page_map,
        })
    }

    fn find_slot(&self, key: &str) -> Option<usize> {
        self.node_keys
            .binary_search_by(|k| k.as_str().cmp(key))
            .ok()
            .or_else(|| self.node_keys.iter().position(|k| k == key))
    }

    /// 이미지 안 경로의 프레임 번호.
    pub fn frame_for_node(&self, inner_path: &str) -> Option<usize> {
        let slot = self.find_slot(&compute_node_key(&format!("{}/{inner_path}", self.path)))?;
        if slot < self.frames.len() {
            return Some(slot);
        }
        self.alias_frames
            .iter()
            .find(|(s, _)| *s as usize == slot)
            .and_then(|(_, f)| *f)
    }

    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    pub fn sprite(&self, frame: usize) -> Option<WzssSprite> {
        let (page, rect) = *self.frames.get(frame)?;
        Some(WzssSprite {
            page: *self.page_map.get(page)?,
            rect: *self.rects.get(rect)?,
        })
    }
}

/// 원본 `CutSprite`: 페이지에서 잘라 위아래를 뒤집는다.
pub fn cut_sprite(atlas: &[AtlasPage], sprite: WzssSprite) -> Result<RgbaImage> {
    let page = atlas
        .iter()
        .find(|p| p.index == sprite.page)
        .ok_or_else(|| {
            unity_err!(
                "아틀라스에 {} 페이지가 없다({} 페이지)",
                sprite.page,
                atlas.len()
            )
        })?;
    let r = sprite.rect;
    let mut cropped = crop_rgba(
        page.width,
        page.height,
        &page.rgba,
        r.x,
        r.y,
        r.width,
        r.height,
    )?;
    flip_vertical(&mut cropped, r.width, r.height)?;
    RgbaImage::new(r.width as u32, r.height as u32, cropped)
}

fn read_string_pool(
    payload: &[u8],
    magic: usize,
    count: u32,
    blob: u32,
    table: u32,
) -> Result<Vec<String>> {
    if count > MAX_STRINGS {
        return Err(unity_err!("WZSS 문자열 수가 이상하다: {count}"));
    }
    let table_start = magic as u64 + u64::from(table);
    if table_start + (u64::from(count) + 1) * 4 > payload.len() as u64 {
        return Err(unity_err!("WZSS 문자열 표가 범위를 벗어났다"));
    }
    let blob_start = magic as u64 + u64::from(blob);
    let offs = (0..=count as usize)
        .map(|i| i32_at(payload, table_start as usize + i * 4).map(|v| u64::from(v as u32)))
        .collect::<Result<Vec<_>>>()?;
    offs.windows(2)
        .map(|w| {
            if w[0] > w[1] {
                return Err(unity_err!("WZSS 문자열 표 위치가 거꾸로다"));
            }
            let (s, e) = (blob_start + w[0], blob_start + w[1]);
            if e > payload.len() as u64 {
                return Err(unity_err!("WZSS 문자열 본문이 범위를 벗어났다"));
            }
            Ok(String::from_utf8_lossy(&payload[s as usize..e as usize]).into_owned())
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod testing {
    //! 시험용 WZSS 만들기.

    use super::compute_node_key;
    use crate::spritesheet::WzssRect;

    fn pool(strings: &[String]) -> (Vec<u8>, Vec<u8>) {
        let mut blob = Vec::new();
        let mut table = vec![0u32];
        for s in strings {
            blob.extend_from_slice(s.as_bytes());
            table.push(blob.len() as u32);
        }
        (blob, table.iter().flat_map(|v| v.to_le_bytes()).collect())
    }

    /// 페이지 1개, `nodes` 의 경로마다 프레임 하나(같은 순서의 사각형). `links` 는
    /// (UOL, 프레임) 이고 열쇠 칸은 없다.
    pub fn build(
        path: &str,
        nodes: &[(&str, WzssRect)],
        links: &[(&str, Option<usize>)],
    ) -> Vec<u8> {
        // 노드 열쇠는 정렬해야 이진 탐색이 된다. 프레임 순서도 열쇠 순서를 따른다.
        let mut keyed: Vec<(String, WzssRect)> = nodes
            .iter()
            .map(|(n, r)| (compute_node_key(&format!("{path}/{n}")), *r))
            .collect();
        keyed.sort_by(|a, b| a.0.cmp(&b.0));
        let keys: Vec<String> = keyed.iter().map(|k| k.0.clone()).collect();
        let uols: Vec<String> = links.iter().map(|l| l.0.to_string()).collect();
        let mut head = [0u32; 20];
        head[19] = path.len() as u32;
        let mut pre = Vec::new();
        pre.extend_from_slice(path.as_bytes());
        let magic = 80 + pre.len();
        // WZSS 뒤 본문(위치는 magic 기준)
        let mut body = b"WZSS".to_vec();
        body.extend_from_slice(&[0; 4]);
        head[0] = 1;
        body.extend_from_slice(&0i32.to_le_bytes()); // 페이지 표
        head[7] = keyed.len() as u32;
        head[8] = body.len() as u32;
        for (_, r) in &keyed {
            for v in [r.x, r.y, r.width, r.height] {
                body.extend_from_slice(&v.to_le_bytes());
            }
        }
        head[9] = keyed.len() as u32;
        head[10] = body.len() as u32;
        for i in 0..keyed.len() {
            for v in [0i32, 0, 0, i as i32, 0] {
                body.extend_from_slice(&v.to_le_bytes());
            }
        }
        head[11] = links.len() as u32;
        head[12] = body.len() as u32;
        for (i, (_, frame)) in links.iter().enumerate() {
            let f = frame.unwrap_or(keyed.len()) as i32;
            for v in [-1i32, i as i32, 0, f] {
                body.extend_from_slice(&v.to_le_bytes());
            }
        }
        for (strings, slots) in [(&uols, [2usize, 3, 4]), (&keys, [13, 14, 15])] {
            let (blob, table) = pool(strings);
            head[slots[0]] = strings.len() as u32;
            head[slots[1]] = body.len() as u32;
            body.extend_from_slice(&blob);
            head[slots[2]] = body.len() as u32;
            body.extend_from_slice(&table);
        }
        let mut out: Vec<u8> = head.iter().flat_map(|v| v.to_le_bytes()).collect();
        out.extend_from_slice(&pre);
        assert_eq!(out.len(), magic);
        out.extend_from_slice(&body);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::testing::build;
    use super::*;

    #[test]
    fn node_keys_use_guid_byte_order() {
        // .NET: new Guid(MD5("abc")).ToString("N")
        assert_eq!(compute_node_key("abc"), "98500190d23cb04fd6963f7d28e17f72");
    }

    #[test]
    fn frames_are_found_by_node_path() {
        let r = |x| WzssRect {
            x,
            y: 0,
            width: 2,
            height: 2,
        };
        let data = build(
            "Character/00002000.img",
            &[("stand1/0/body", r(0)), ("stand1/0/arm", r(2))],
            &[("../0/arm", Some(1)), ("../x", None)],
        );
        let wzss = WzssIndex::parse(&data).unwrap();
        assert_eq!(wzss.path, "Character/00002000.img");
        let body = wzss.frame_for_node("stand1/0/body").unwrap();
        let arm = wzss.frame_for_node("stand1/0/arm").unwrap();
        assert_ne!(body, arm);
        assert_eq!(wzss.sprite(body).unwrap().rect.x, 0);
        assert_eq!(wzss.sprite(arm).unwrap().rect.x, 2);
        assert_eq!(wzss.frame_for_node("nope"), None);
        assert_eq!(
            wzss.uol_links[0],
            WzssUolLink {
                uol: "../0/arm".into(),
                frame_index: Some(1)
            }
        );
        assert_eq!(wzss.uol_links[1].frame_index, None);
    }

    #[test]
    fn cut_flips_the_crop() {
        // 4x2 페이지, 행 0(아래) 빨강 1..4, 행 1(위) 10..40
        let rgba: Vec<u8> = [1, 2, 3, 4, 10, 20, 30, 40]
            .into_iter()
            .flat_map(|v| [v, 0, 0, 255])
            .collect();
        let page = AtlasPage {
            index: 0,
            width: 4,
            height: 2,
            rgba,
        };
        let s = WzssSprite {
            page: 0,
            rect: WzssRect {
                x: 1,
                y: 0,
                width: 2,
                height: 2,
            },
        };
        let img = cut_sprite(std::slice::from_ref(&page), s).unwrap();
        let reds: Vec<u8> = img.rgba.chunks(4).map(|p| p[0]).collect();
        assert_eq!(reds, [20, 30, 2, 3]);
        assert!(cut_sprite(&[page], WzssSprite { page: 1, ..s }).is_err());
    }

    #[test]
    fn rejects_missing_magic_and_bad_tables() {
        assert!(WzssIndex::parse(&[0; 79]).is_err());
        assert!(WzssIndex::parse(&[0; 200])
            .unwrap_err()
            .message()
            .contains("마법"));
        let good = build(
            "p",
            &[(
                "a",
                WzssRect {
                    x: 0,
                    y: 0,
                    width: 1,
                    height: 1,
                },
            )],
            &[],
        );
        let mut bad = good.clone();
        bad[0..4].copy_from_slice(&0u32.to_le_bytes()); // 페이지 0
        assert!(WzssIndex::parse(&bad).is_err());
    }
}
