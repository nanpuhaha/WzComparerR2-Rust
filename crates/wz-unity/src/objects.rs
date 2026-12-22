//! 원본 `UnityObjectParsers`: 번들 안 오브젝트(Texture2D·Sprite·TextAsset·AudioClip 등)를 읽는다.
//!
//! 형식은 Unity 2022 의 직렬화 순서를 원본과 같은 자리에서 읽는다(타입 트리를 쓰지 않는다).

use std::collections::HashMap;

use crate::error::{unity_err, Result};
use crate::reader::ByteReader;

/// 원본 `UnityClassIds`.
pub mod class_id {
    pub const GAME_OBJECT: i32 = 1;
    pub const TEXTURE_2D: i32 = 28;
    pub const TEXT_ASSET: i32 = 49;
    pub const AUDIO_CLIP: i32 = 83;
    pub const MONO_BEHAVIOUR: i32 = 114;
    pub const MONO_SCRIPT: i32 = 115;
    pub const ASSET_BUNDLE: i32 = 142;
    pub const SPRITE: i32 = 213;
    pub const SPRITE_ATLAS: i32 = 687_078_895;
}

/// 다른 오브젝트를 가리키는 포인터. `file_id` 0 은 같은 파일, 그 밖은 외부 참조 표 번호 + 1.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct PPtr {
    pub file_id: i32,
    pub path_id: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextAsset {
    pub name: String,
    pub script: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudioClipInfo {
    pub name: String,
    pub channels: i32,
    pub frequency: i32,
    /// 초.
    pub length: f32,
    /// `m_Source` 의 마지막 조각(번들 안 `.resource` 노드 이름).
    pub resource_node: String,
    pub resource_offset: u64,
    pub resource_size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonoScript {
    pub name: String,
    pub class_name: String,
    pub namespace: String,
    pub assembly_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerEntry {
    pub path: String,
    pub preload_index: i32,
    pub preload_size: i32,
    pub asset: PPtr,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetBundleInfo {
    pub name: String,
    pub container: Vec<ContainerEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Texture2DInfo {
    pub name: String,
    pub width: i32,
    pub height: i32,
    pub complete_image_size: u32,
    pub mips_stripped: i32,
    pub texture_format: i32,
    pub mip_count: i32,
    pub texture_dimension: i32,
    /// 오브젝트 안에 바로 든 픽셀 크기. 0 이면 `.resS` 스트림을 본다.
    pub image_data_size: u32,
    /// 오브젝트 바이트 안 픽셀 시작 위치.
    pub image_data_offset: usize,
    pub stream_offset: u64,
    pub stream_size: u32,
    pub stream_path: String,
}

impl Texture2DInfo {
    pub fn is_empty(&self) -> bool {
        self.width == 0 && self.height == 0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpriteInfo {
    pub name: Option<String>,
    pub rect: RectF,
    pub texture: PPtr,
    pub pivot_x: f32,
    pub pivot_y: f32,
    /// 아틀라스에 들어 있으면 그 아틀라스.
    pub atlas: PPtr,
    /// 아틀라스의 렌더 데이터를 찾는 열쇠(24바이트, 원본은 Base64 문자열).
    pub render_data_key: [u8; 24],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonoBehaviourInfo {
    pub game_object: PPtr,
    pub enabled: bool,
    pub script: PPtr,
    pub name: String,
    /// 스크립트별 필드가 시작하는 위치.
    pub header_length: usize,
}

fn pptr(r: &mut ByteReader<'_>) -> Result<PPtr> {
    Ok(PPtr {
        file_id: r.i32()?,
        path_id: r.i64()?,
    })
}

fn key24(r: &mut ByteReader<'_>) -> Result<[u8; 24]> {
    let mut key = [0u8; 24];
    key.copy_from_slice(r.take(24)?);
    Ok(key)
}

pub fn parse_text_asset(data: &[u8], little_endian: bool) -> Result<TextAsset> {
    let mut r = ByteReader::new(data, little_endian);
    let name = r.aligned_string()?;
    let len = r.u32()? as usize;
    if len > r.remaining() {
        return Err(unity_err!(
            "TextAsset {name} m_Script 길이가 이상하다: {len}"
        ));
    }
    Ok(TextAsset {
        script: r.take(len)?.to_vec(),
        name,
    })
}

pub fn parse_audio_clip(data: &[u8], little_endian: bool) -> Result<AudioClipInfo> {
    let mut r = ByteReader::new(data, little_endian);
    let name = r.aligned_string()?;
    r.i32()?; // m_LoadType
    let channels = r.i32()?;
    let frequency = r.i32()?;
    r.i32()?; // m_BitsPerSample
    let length = r.f32()?;
    r.bool()?; // m_IsTrackerFormat
    r.align4()?;
    r.i32()?; // m_SubsoundIndex
    r.bool()?; // m_PreloadAudioData
    r.bool()?; // m_LoadInBackground
    r.bool()?; // m_Legacy3D
    r.align4()?;
    let source = r.aligned_string()?;
    let resource_offset = r.u64()?;
    let resource_size = r.u64()?;
    if !(1..=8).contains(&channels) || frequency <= 0 {
        return Err(unity_err!(
            "AudioClip {name} 값이 이상하다: channels={channels} frequency={frequency}"
        ));
    }
    let resource_node = source.rsplit('/').next().unwrap_or_default().to_string();
    if resource_node.is_empty() {
        return Err(unity_err!("AudioClip {name} m_Source 가 비었다"));
    }
    Ok(AudioClipInfo {
        name,
        channels,
        frequency,
        length,
        resource_node,
        resource_offset,
        resource_size,
    })
}

pub fn parse_mono_script(data: &[u8], little_endian: bool) -> Result<MonoScript> {
    let mut r = ByteReader::new(data, little_endian);
    let name = r.aligned_string()?;
    r.i32()?; // m_ExecutionOrder
    r.skip(16)?; // m_PropertiesHash
    Ok(MonoScript {
        name,
        class_name: r.aligned_string()?,
        namespace: r.aligned_string()?,
        assembly_name: r.aligned_string()?,
    })
}

pub fn parse_asset_bundle(data: &[u8], little_endian: bool) -> Result<AssetBundleInfo> {
    let mut r = ByteReader::new(data, little_endian);
    let name = r.aligned_string()?;
    let preload = r.i32()?;
    if !(0..=1_000_000).contains(&preload) || preload as usize > r.remaining() / 12 {
        return Err(unity_err!("m_PreloadTable 개수가 이상하다: {preload}"));
    }
    for _ in 0..preload {
        pptr(&mut r)?;
    }
    let count = r.i32()?;
    if !(0..=1_000_000).contains(&count) || count as usize > r.remaining() / 24 {
        return Err(unity_err!("m_Container 개수가 이상하다: {count}"));
    }
    let mut container = Vec::with_capacity(count as usize);
    for _ in 0..count {
        container.push(ContainerEntry {
            path: r.aligned_string()?,
            preload_index: r.i32()?,
            preload_size: r.i32()?,
            asset: pptr(&mut r)?,
        });
    }
    Ok(AssetBundleInfo { name, container })
}

pub fn parse_texture_2d(data: &[u8], little_endian: bool) -> Result<Texture2DInfo> {
    let mut r = ByteReader::new(data, little_endian);
    let name = r.aligned_string()?;
    r.bool()?; // m_IsAlphaChannelOptional
    r.align4()?;
    let width = r.i32()?;
    let height = r.i32()?;
    if width < 0 || height < 0 || (width == 0) != (height == 0) || width > 32768 || height > 32768 {
        return Err(unity_err!(
            "Texture2D {name} 크기가 이상하다: {width}x{height}"
        ));
    }
    let complete_image_size = r.u32()?;
    let mips_stripped = r.i32()?;
    let texture_format = r.i32()?;
    let mip_count = r.i32()?;
    r.bool()?; // m_IsReadable
    r.bool()?; // m_IsPreProcessed
    r.bool()?; // m_IgnoreMipmapLimit
    r.align4()?;
    r.aligned_string()?; // m_MipmapLimitGroupName
    r.bool()?; // m_StreamingMipmaps
    r.align4()?;
    r.i32()?; // m_StreamingMipmapsPriority
    r.i32()?; // m_ImageCount
    let texture_dimension = r.i32()?;
    // GLTextureSettings
    for _ in 0..2 {
        r.i32()?; // m_FilterMode, m_Aniso
    }
    r.f32()?; // m_MipBias
    for _ in 0..5 {
        r.i32()?; // m_WrapU·V·W, m_LightmapFormat, m_ColorSpace
    }
    r.byte_vector()?; // m_PlatformBlob
    let image_data_size = r.u32()?;
    let image_data_offset = r.position();
    if image_data_size as usize > r.remaining() {
        return Err(unity_err!(
            "Texture2D {name} 픽셀 길이가 이상하다: {image_data_size}(남은 {})",
            r.remaining()
        ));
    }
    r.skip(image_data_size as usize)?;
    r.align4()?;
    let stream_offset = r.u64()?;
    let stream_size = r.u32()?;
    let stream_path = r.aligned_string()?;
    if width == 0
        && (complete_image_size != 0
            || image_data_size != 0
            || stream_size != 0
            || !stream_path.is_empty())
    {
        return Err(unity_err!("빈 Texture2D 에 픽셀이 있다: {name}"));
    }
    Ok(Texture2DInfo {
        name,
        width,
        height,
        complete_image_size,
        mips_stripped,
        texture_format,
        mip_count,
        texture_dimension,
        image_data_size,
        image_data_offset,
        stream_offset,
        stream_size,
        stream_path,
    })
}

pub fn parse_sprite(data: &[u8], little_endian: bool) -> Result<SpriteInfo> {
    let mut r = ByteReader::new(data, little_endian);
    let name = r.aligned_string()?;
    let rect = RectF {
        x: r.f32()?,
        y: r.f32()?,
        width: r.f32()?,
        height: r.f32()?,
    };
    r.skip(8)?; // m_Offset
    r.skip(16)?; // m_Border
    r.skip(4)?;
    let pivot_x = r.f32()?;
    let pivot_y = r.f32()?;
    r.skip(4)?; // m_PixelsToUnits·m_Pivot·m_Extrude 나머지
    r.u8()?; // m_IsPolygon
    r.align4()?;
    let render_data_key = key24(&mut r)?;
    let tags = r.i32()?;
    if !(0..=4096).contains(&tags) {
        return Err(unity_err!(
            "Sprite {name} m_AtlasTags 개수가 이상하다: {tags}"
        ));
    }
    for _ in 0..tags {
        r.aligned_string()?;
    }
    let atlas = pptr(&mut r)?;
    let texture = pptr(&mut r)?; // m_RD.texture
    Ok(SpriteInfo {
        name: Some(name),
        rect,
        texture,
        pivot_x,
        pivot_y,
        atlas,
        render_data_key,
    })
}

/// 아틀라스의 렌더 데이터: 열쇠 → (텍스처, 사각형). 회전·알파 텍스처가 있는 것은 뺀다(원본과 같다).
pub fn parse_sprite_atlas(
    data: &[u8],
    little_endian: bool,
) -> Result<HashMap<[u8; 24], SpriteInfo>> {
    let mut r = ByteReader::new(data, little_endian);
    r.aligned_string()?; // m_Name
    let sprites = r.i32()?;
    if sprites < 0 || sprites as usize > r.remaining() / 12 {
        return Err(unity_err!("SpriteAtlas 스프라이트 개수가 이상하다"));
    }
    r.skip(sprites as usize * 12)?;
    let names = r.i32()?;
    if names < 0 || names as usize > r.remaining() / 4 {
        return Err(unity_err!("SpriteAtlas 이름 개수가 이상하다"));
    }
    for _ in 0..names {
        r.aligned_string()?;
    }
    let count = r.i32()?;
    if count < 0 || count as usize > r.remaining() / 108 {
        return Err(unity_err!("SpriteAtlas 렌더 데이터 개수가 이상하다"));
    }
    let mut entries = HashMap::with_capacity(count as usize);
    for _ in 0..count {
        let key = key24(&mut r)?;
        let texture = pptr(&mut r)?;
        let alpha = pptr(&mut r)?;
        let rect = RectF {
            x: r.f32()?,
            y: r.f32()?,
            width: r.f32()?,
            height: r.f32()?,
        };
        r.skip(36)?; // textureRectOffset, atlasRectOffset, uvTransform, downscaleMultiplier
        let settings = r.u32()?;
        if r.i32()? != 0 {
            return Err(unity_err!("SpriteAtlas 보조 텍스처 배치는 지원하지 않는다"));
        }
        let rotation = (settings >> 2) & 0xF;
        if texture.path_id != 0 && alpha.path_id == 0 && rotation == 0 {
            entries.insert(
                key,
                SpriteInfo {
                    name: None,
                    rect,
                    texture,
                    pivot_x: 0.0,
                    pivot_y: 0.0,
                    atlas: PPtr::default(),
                    render_data_key: key,
                },
            );
        }
    }
    Ok(entries)
}

pub fn parse_mono_behaviour(data: &[u8], little_endian: bool) -> Result<MonoBehaviourInfo> {
    let mut r = ByteReader::new(data, little_endian);
    let game_object = pptr(&mut r)?;
    let enabled = r.bool()?;
    r.align4()?;
    let script = pptr(&mut r)?;
    let name = r.aligned_string()?;
    Ok(MonoBehaviourInfo {
        game_object,
        enabled,
        script,
        name,
        header_length: r.position(),
    })
}

#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod testing {
    //! 시험용 오브젝트 바이트(리틀 엔디언).

    #[derive(Default)]
    pub struct W(pub Vec<u8>);

    impl W {
        pub fn i32(&mut self, v: i32) -> &mut Self {
            self.0.extend_from_slice(&v.to_le_bytes());
            self
        }
        pub fn u32(&mut self, v: u32) -> &mut Self {
            self.0.extend_from_slice(&v.to_le_bytes());
            self
        }
        pub fn u64(&mut self, v: u64) -> &mut Self {
            self.0.extend_from_slice(&v.to_le_bytes());
            self
        }
        pub fn i64(&mut self, v: i64) -> &mut Self {
            self.0.extend_from_slice(&v.to_le_bytes());
            self
        }
        pub fn f32(&mut self, v: f32) -> &mut Self {
            self.0.extend_from_slice(&v.to_le_bytes());
            self
        }
        pub fn u8(&mut self, v: u8) -> &mut Self {
            self.0.push(v);
            self
        }
        pub fn bytes(&mut self, v: &[u8]) -> &mut Self {
            self.0.extend_from_slice(v);
            self
        }
        pub fn align(&mut self) -> &mut Self {
            while !self.0.len().is_multiple_of(4) {
                self.0.push(0);
            }
            self
        }
        pub fn string(&mut self, s: &str) -> &mut Self {
            self.u32(s.len() as u32).bytes(s.as_bytes()).align()
        }
        pub fn pptr(&mut self, file: i32, path: i64) -> &mut Self {
            self.i32(file).i64(path)
        }
    }

    /// Texture2D 오브젝트. `inline` 이 있으면 안에 넣고, 없으면 `stream` 을 가리킨다.
    pub fn texture(
        name: &str,
        w: i32,
        h: i32,
        format: i32,
        inline: Option<&[u8]>,
        stream: Option<(u64, u32, &str)>,
    ) -> Vec<u8> {
        let mut t = W::default();
        t.string(name).u8(0).align().i32(w).i32(h);
        t.u32(inline.map_or(0, |d| d.len() as u32))
            .i32(0)
            .i32(format)
            .i32(1);
        t.u8(0)
            .u8(0)
            .u8(0)
            .align()
            .string("")
            .u8(0)
            .align()
            .i32(0)
            .i32(1)
            .i32(2);
        t.i32(0)
            .i32(1)
            .f32(0.0)
            .i32(0)
            .i32(0)
            .i32(0)
            .i32(0)
            .i32(0)
            .u32(0);
        let data = inline.unwrap_or(&[]);
        t.u32(data.len() as u32).bytes(data).align();
        let (off, size, path) = stream.unwrap_or((0, 0, ""));
        t.u64(off).u32(size).string(path);
        t.0
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{texture, W};
    use super::*;

    #[test]
    fn text_asset_and_mono_script() {
        let mut w = W::default();
        w.string("ItemData").u32(5).bytes(b"hello");
        let t = parse_text_asset(&w.0, true).unwrap();
        assert_eq!(
            (t.name.as_str(), t.script.as_slice()),
            ("ItemData", &b"hello"[..])
        );
        let mut bad = W::default();
        bad.string("x").u32(99).bytes(b"ab");
        assert!(parse_text_asset(&bad.0, true).is_err());

        let mut m = W::default();
        m.string("Wzjs")
            .i32(0)
            .bytes(&[0; 16])
            .string("WzjsAsset")
            .string("Ns")
            .string("Asm.dll");
        let s = parse_mono_script(&m.0, true).unwrap();
        assert_eq!(s.class_name, "WzjsAsset");
        assert_eq!(s.assembly_name, "Asm.dll");
    }

    #[test]
    fn audio_clip_points_at_its_resource() {
        let mut w = W::default();
        w.string("bgm")
            .i32(1)
            .i32(2)
            .i32(44100)
            .i32(16)
            .f32(3.5)
            .u8(0)
            .align();
        w.i32(0)
            .u8(1)
            .u8(0)
            .u8(0)
            .align()
            .string("archive:/CAB-1/CAB-1.resource")
            .u64(32)
            .u64(100);
        let a = parse_audio_clip(&w.0, true).unwrap();
        assert_eq!((a.channels, a.frequency, a.length), (2, 44100, 3.5));
        assert_eq!(a.resource_node, "CAB-1.resource");
        assert_eq!((a.resource_offset, a.resource_size), (32, 100));
        let mut bad = W::default();
        bad.string("bgm")
            .i32(1)
            .i32(0)
            .i32(44100)
            .i32(16)
            .f32(3.5)
            .u8(0)
            .align();
        bad.i32(0)
            .u8(1)
            .u8(0)
            .u8(0)
            .align()
            .string("x")
            .u64(0)
            .u64(0);
        assert!(parse_audio_clip(&bad.0, true).is_err());
    }

    #[test]
    fn asset_bundle_container() {
        let mut w = W::default();
        w.string("bundle")
            .i32(1)
            .pptr(0, 5)
            .i32(1)
            .string("assets/a.png")
            .i32(0)
            .i32(1)
            .pptr(0, 5);
        let b = parse_asset_bundle(&w.0, true).unwrap();
        assert_eq!(b.container[0].path, "assets/a.png");
        assert_eq!(
            b.container[0].asset,
            PPtr {
                file_id: 0,
                path_id: 5
            }
        );
    }

    #[test]
    fn texture_inline_and_streamed() {
        let px = [1u8, 2, 3, 4];
        let data = texture("t", 1, 1, 4, Some(&px), None);
        let t = parse_texture_2d(&data, true).unwrap();
        assert_eq!(
            (t.width, t.height, t.texture_format, t.image_data_size),
            (1, 1, 4, 4)
        );
        assert_eq!(&data[t.image_data_offset..t.image_data_offset + 4], &px);
        let data = texture(
            "s",
            2,
            2,
            4,
            None,
            Some((64, 16, "archive:/CAB-1/CAB-1.resS")),
        );
        let s = parse_texture_2d(&data, true).unwrap();
        assert_eq!((s.stream_offset, s.stream_size), (64, 16));
        assert_eq!(s.stream_path, "archive:/CAB-1/CAB-1.resS");
        assert!(parse_texture_2d(&texture("e", 0, 0, 4, Some(&px), None), true).is_err());
        assert!(parse_texture_2d(&texture("e", 0, 3, 4, None, None), true).is_err());
        assert!(parse_texture_2d(&texture("e", 0, 0, 4, None, None), true)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn sprite_and_atlas_share_render_keys() {
        let key = [9u8; 24];
        let mut s = W::default();
        s.string("icon")
            .f32(1.0)
            .f32(2.0)
            .f32(3.0)
            .f32(4.0)
            .bytes(&[0; 28])
            .f32(0.5)
            .f32(0.25);
        s.bytes(&[0; 4])
            .u8(0)
            .align()
            .bytes(&key)
            .i32(1)
            .string("tag")
            .pptr(1, 77)
            .pptr(0, 12);
        let sprite = parse_sprite(&s.0, true).unwrap();
        assert_eq!(
            sprite.rect,
            RectF {
                x: 1.0,
                y: 2.0,
                width: 3.0,
                height: 4.0
            }
        );
        assert_eq!((sprite.pivot_x, sprite.pivot_y), (0.5, 0.25));
        assert_eq!(
            sprite.atlas,
            PPtr {
                file_id: 1,
                path_id: 77
            }
        );
        assert_eq!(
            sprite.texture,
            PPtr {
                file_id: 0,
                path_id: 12
            }
        );

        let mut a = W::default();
        a.string("atlas")
            .i32(1)
            .bytes(&[0; 12])
            .i32(1)
            .string("icon")
            .i32(2);
        // 쓰는 항목
        a.bytes(&key)
            .pptr(0, 30)
            .pptr(0, 0)
            .f32(5.0)
            .f32(6.0)
            .f32(7.0)
            .f32(8.0)
            .bytes(&[0; 36])
            .u32(0)
            .i32(0);
        // 회전된 항목은 뺀다
        a.bytes(&[1; 24])
            .pptr(0, 31)
            .pptr(0, 0)
            .f32(0.0)
            .f32(0.0)
            .f32(1.0)
            .f32(1.0)
            .bytes(&[0; 36])
            .u32(1 << 2)
            .i32(0);
        let entries = parse_sprite_atlas(&a.0, true).unwrap();
        assert_eq!(entries.len(), 1);
        let e = &entries[&key];
        assert_eq!(e.texture.path_id, 30);
        assert_eq!(e.rect.width, 7.0);
    }

    #[test]
    fn mono_behaviour_header() {
        let mut w = W::default();
        w.pptr(0, 1)
            .u8(1)
            .align()
            .pptr(0, 2)
            .string("Asset")
            .i32(42);
        let m = parse_mono_behaviour(&w.0, true).unwrap();
        assert!(m.enabled);
        assert_eq!(m.name, "Asset");
        assert_eq!(m.header_length, w.0.len() - 4);
    }
}
