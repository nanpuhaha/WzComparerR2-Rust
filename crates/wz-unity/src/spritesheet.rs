//! 원본 `Images/SpriteSheetAsset`(그리고 `WzssRect`·`WzssSprite`): 스프라이트시트 에셋의
//! 페이지·스프라이트 사각형·노드 경로 별칭 표.

use std::collections::HashMap;

use crate::error::{unity_err, Result};

const MAX_ITEMS: i32 = 1_000_000;
const MAX_STRING: i32 = 1_000_000;

/// 페이지 안 정수 픽셀 사각형.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct WzssRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// 스프라이트 하나: 페이지 번호와 사각형.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct WzssSprite {
    pub page: i32,
    pub rect: WzssRect,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpriteSheetAsset {
    pub path: String,
    sprites: Vec<WzssSprite>,
    /// 노드 경로 → 스프라이트 번호. `None` 은 빈 그림.
    paths: HashMap<String, Option<usize>>,
}

impl SpriteSheetAsset {
    pub fn sprite_for_node(&self, inner_path: &str) -> Option<WzssSprite> {
        let index = (*self.paths.get(inner_path)?)?;
        self.sprites.get(index).copied()
    }

    pub fn first_sprite(&self) -> Option<WzssSprite> {
        self.sprites.first().copied()
    }

    pub fn sprites(&self) -> &[WzssSprite] {
        &self.sprites
    }

    pub fn parse(payload: &[u8]) -> Result<Self> {
        let mut c = Cursor {
            bytes: payload,
            pos: 0,
        };
        let path = c.string()?;
        let pages = c.count()?;
        for _ in 0..pages {
            c.string()?; // 아틀라스 GUID
            c.take(8)?; // 페이지 예약 칸
        }
        let count = c.count()?;
        let mut sprites = Vec::with_capacity(count);
        let mut paths = HashMap::with_capacity(count);
        for i in 0..count {
            let name = c.string()?;
            let page = c.i32()?;
            if page < 0 || page as usize >= pages {
                return Err(unity_err!(
                    "SpriteSheet 에셋 페이지 번호가 범위를 벗어났다: {page}/{pages}"
                ));
            }
            let rect = WzssRect {
                x: c.pixel(true)?,
                y: c.pixel(true)?,
                width: c.pixel(false)?,
                height: c.pixel(false)?,
            };
            c.take(8)?; // pivot, 자르기에는 쓰지 않는다
            sprites.push(WzssSprite { page, rect });
            paths.insert(name, Some(i));
        }
        let aliases = c.count()?;
        for _ in 0..aliases {
            let name = c.string()?;
            let index = c.i32()?;
            // 스프라이트 수와 같은 번호는 빈 그림 표시다(WZSS 관례).
            if index < 0 || index as usize > count {
                return Err(unity_err!(
                    "SpriteSheet 에셋 별칭 번호가 범위를 벗어났다: {index}/{count}"
                ));
            }
            paths.insert(name, (index as usize != count).then_some(index as usize));
        }
        read_aliases_with_pivot(&mut c, count, &mut paths);
        Ok(Self {
            path,
            sprites,
            paths,
        })
    }
}

/// 새 형식은 pivot 을 덮는 별칭 표가 더 붙는다. 모양이 맞을 때만 받아들이고, 아니면 조용히 버린다.
fn read_aliases_with_pivot(
    c: &mut Cursor<'_>,
    count: usize,
    paths: &mut HashMap<String, Option<usize>>,
) {
    if c.remaining() < 4 {
        return;
    }
    let mut aliases = Vec::new();
    let parsed = (|| -> Result<bool> {
        let n = c.count()?;
        if n > c.remaining() / 16 {
            return Ok(false);
        }
        for _ in 0..n {
            let name = c.string()?;
            let index = c.i32()?;
            c.take(8)?; // pivot 덮기
            if name.is_empty() || index < 0 || index as usize >= count {
                return Ok(false);
            }
            aliases.push((name, index as usize));
        }
        Ok(true)
    })();
    if !matches!(parsed, Ok(true)) {
        return;
    }
    let tail_ok = c.remaining() == 0 || (c.remaining() == 4 && c.i32().ok() == Some(0));
    if tail_ok {
        for (name, index) in aliases {
            paths.entry(name).or_insert(Some(index));
        }
    }
}

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn remaining(&self) -> usize {
        self.bytes.len() - self.pos
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if self.remaining() < n {
            return Err(unity_err!("SpriteSheet 에셋 데이터 범위를 벗어났다"));
        }
        let out = &self.bytes[self.pos..self.pos + n];
        self.pos += n;
        Ok(out)
    }

    fn i32(&mut self) -> Result<i32> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn pixel(&mut self, allow_zero: bool) -> Result<i32> {
        let b = self.take(4)?;
        let v = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let rounded = v.round();
        if !v.is_finite()
            || v < 0.0
            || (!allow_zero && v == 0.0)
            || (v - rounded).abs() > 0.001
            || rounded > i32::MAX as f32
        {
            return Err(unity_err!(
                "SpriteSheet 에셋 사각형이 정수 픽셀이 아니다: {v}"
            ));
        }
        Ok(rounded as i32)
    }

    fn count(&mut self) -> Result<usize> {
        let n = self.i32()?;
        if !(0..=MAX_ITEMS).contains(&n) {
            return Err(unity_err!("SpriteSheet 에셋 항목이 너무 많다: {n}"));
        }
        Ok(n as usize)
    }

    fn string(&mut self) -> Result<String> {
        let len = self.i32()?;
        if !(0..=MAX_STRING).contains(&len) {
            return Err(unity_err!("SpriteSheet 에셋 문자열이 너무 길다: {len}"));
        }
        let s = String::from_utf8_lossy(self.take(len as usize)?).into_owned();
        self.take((4 - len as usize % 4) % 4)?;
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objects::testing::W;

    fn sheet(extra: impl FnOnce(&mut W)) -> Vec<u8> {
        let mut w = W::default();
        w.string("Character/00002000.img");
        w.i32(1).string("guid-0").bytes(&[0; 8]);
        w.i32(2);
        w.string("stand1/0/body")
            .i32(0)
            .f32(0.0)
            .f32(4.0)
            .f32(10.0)
            .f32(12.0)
            .bytes(&[0; 8]);
        w.string("stand1/0/arm")
            .i32(0)
            .f32(10.0)
            .f32(0.0)
            .f32(3.0)
            .f32(5.0)
            .bytes(&[0; 8]);
        w.i32(2);
        w.string("stand1/1/body").i32(0);
        w.string("stand1/1/empty").i32(2); // 빈 그림
        extra(&mut w);
        w.0
    }

    #[test]
    fn sprites_and_aliases() {
        let s = SpriteSheetAsset::parse(&sheet(|_| {})).unwrap();
        assert_eq!(s.path, "Character/00002000.img");
        let body = WzssSprite {
            page: 0,
            rect: WzssRect {
                x: 0,
                y: 4,
                width: 10,
                height: 12,
            },
        };
        assert_eq!(s.sprite_for_node("stand1/0/body"), Some(body));
        assert_eq!(s.sprite_for_node("stand1/1/body"), Some(body));
        assert_eq!(s.sprite_for_node("stand1/1/empty"), None);
        assert_eq!(s.sprite_for_node("nope"), None);
        assert_eq!(s.first_sprite(), Some(body));
    }

    #[test]
    fn pivot_aliases_are_taken_only_when_well_formed() {
        let with = sheet(|w| {
            w.i32(1).string("stand1/2/arm").i32(1).bytes(&[0; 8]).i32(0);
        });
        let s = SpriteSheetAsset::parse(&with).unwrap();
        assert_eq!(s.sprite_for_node("stand1/2/arm").unwrap().rect.x, 10);
        // 꼬리에 쓰레기가 있으면 버린다.
        let junk = sheet(|w| {
            w.i32(1)
                .string("stand1/2/arm")
                .i32(1)
                .bytes(&[0; 8])
                .i32(7)
                .i32(7);
        });
        assert_eq!(
            SpriteSheetAsset::parse(&junk)
                .unwrap()
                .sprite_for_node("stand1/2/arm"),
            None
        );
        // 번호가 범위를 넘어도 버린다.
        let bad = sheet(|w| {
            w.i32(1).string("x").i32(9).bytes(&[0; 8]);
        });
        assert_eq!(
            SpriteSheetAsset::parse(&bad).unwrap().sprite_for_node("x"),
            None
        );
    }

    #[test]
    fn rejects_bad_pages_and_pixels() {
        let mut w = W::default();
        w.string("p").i32(1).string("g").bytes(&[0; 8]).i32(1);
        w.string("a")
            .i32(3)
            .f32(0.0)
            .f32(0.0)
            .f32(1.0)
            .f32(1.0)
            .bytes(&[0; 8])
            .i32(0);
        assert!(SpriteSheetAsset::parse(&w.0)
            .unwrap_err()
            .message()
            .contains("페이지"));
        let mut w = W::default();
        w.string("p").i32(1).string("g").bytes(&[0; 8]).i32(1);
        w.string("a")
            .i32(0)
            .f32(0.5)
            .f32(0.0)
            .f32(1.0)
            .f32(1.0)
            .bytes(&[0; 8])
            .i32(0);
        assert!(SpriteSheetAsset::parse(&w.0)
            .unwrap_err()
            .message()
            .contains("정수"));
        let mut w = W::default();
        w.string("p").i32(1).string("g").bytes(&[0; 8]).i32(1);
        w.string("a")
            .i32(0)
            .f32(0.0)
            .f32(0.0)
            .f32(0.0)
            .f32(1.0)
            .bytes(&[0; 8])
            .i32(0);
        assert!(SpriteSheetAsset::parse(&w.0).is_err());
    }
}
