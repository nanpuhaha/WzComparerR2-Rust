//! 원본 `UnityTexture`·`UnityRgbaImage`: 텍스처 픽셀을 RGBA8 로 풀고 자르고 뒤집는다.
//!
//! PNG 로 싸는 일은 이 크레이트가 하지 않는다(쓰는 쪽이 `wz-image` 로 싼다).

use crate::bundle::UnityFsBundle;
use crate::error::{unity_err, Result};
use crate::objects::Texture2DInfo;

pub const FORMAT_ALPHA8: i32 = 1;
pub const FORMAT_RGB24: i32 = 3;
pub const FORMAT_RGBA32: i32 = 4;
pub const FORMAT_ARGB32: i32 = 5;
pub const FORMAT_DXT5: i32 = 12;
pub const FORMAT_BGRA32: i32 = 14;

const MAX_DIMENSION: i32 = 32768;
const MAX_DECODED_BYTES: u64 = 512 * 1024 * 1024;

/// RGBA8 그림(위에서 아래로).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl RgbaImage {
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Result<Self> {
        if width == 0
            || height == 0
            || rgba.len() as u64 != u64::from(width) * u64::from(height) * 4
        {
            return Err(unity_err!(
                "RGBA 그림 길이가 맞지 않는다: {width}x{height}, {} 바이트",
                rgba.len()
            ));
        }
        Ok(Self {
            width,
            height,
            rgba,
        })
    }
}

fn pixel_count(width: i32, height: i32) -> Result<usize> {
    if width <= 0 || height <= 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(unity_err!("텍스처 크기가 이상하다: {width}x{height}"));
    }
    let pixels = width as u64 * height as u64;
    if pixels * 4 > MAX_DECODED_BYTES {
        return Err(unity_err!(
            "텍스처를 풀면 한도를 넘는다: {} > {MAX_DECODED_BYTES}",
            pixels * 4
        ));
    }
    Ok(pixels as usize)
}

fn require(data: &[u8], needed: usize, label: &str) -> Result<()> {
    if data.len() < needed {
        return Err(unity_err!(
            "{label} 길이가 모자라다: {} < {needed}",
            data.len()
        ));
    }
    Ok(())
}

/// [`decode_pixels`] 가 이 형식·크기를 풀 수 있는지(픽셀은 보지 않는다). 크기 한도와 지원 형식만
/// 본다. 데이터가 모자라거나 깨진 것은 풀어야 안다.
pub fn check_decodable(format: i32, width: i32, height: i32) -> Result<()> {
    pixel_count(width, height)?;
    match format {
        FORMAT_RGBA32 | FORMAT_RGB24 | FORMAT_ARGB32 | FORMAT_BGRA32 | FORMAT_ALPHA8
        | FORMAT_DXT5 => Ok(()),
        other => Err(unity_err!("지원하지 않는 TextureFormat: {other}")),
    }
}

/// 형식별 픽셀을 RGBA8 로 푼다. 행 순서는 원본 그대로(Unity 는 아래에서 위).
pub fn decode_pixels(format: i32, width: i32, height: i32, data: &[u8]) -> Result<Vec<u8>> {
    let pixels = pixel_count(width, height)?;
    match format {
        FORMAT_RGBA32 => {
            require(data, pixels * 4, "RGBA32")?;
            Ok(data[..pixels * 4].to_vec())
        }
        FORMAT_RGB24 => {
            require(data, pixels * 3, "RGB24")?;
            Ok(data[..pixels * 3]
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect())
        }
        FORMAT_ARGB32 => {
            require(data, pixels * 4, "ARGB32")?;
            Ok(data[..pixels * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[1], p[2], p[3], p[0]])
                .collect())
        }
        FORMAT_BGRA32 => {
            require(data, pixels * 4, "BGRA32")?;
            Ok(data[..pixels * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[2], p[1], p[0], p[3]])
                .collect())
        }
        FORMAT_ALPHA8 => {
            require(data, pixels, "Alpha8")?;
            Ok(data[..pixels]
                .iter()
                .flat_map(|&a| [255, 255, 255, a])
                .collect())
        }
        FORMAT_DXT5 => decode_dxt5(width as usize, height as usize, data, pixels),
        other => Err(unity_err!("지원하지 않는 TextureFormat: {other}")),
    }
}

fn expand565(c: u16) -> [u8; 3] {
    let r = ((c >> 11) & 0x1F) as u8;
    let g = ((c >> 5) & 0x3F) as u8;
    let b = (c & 0x1F) as u8;
    [
        (r << 3) | (r >> 2),
        (g << 2) | (g >> 4),
        (b << 3) | (b >> 2),
    ]
}

fn decode_dxt5(width: usize, height: usize, data: &[u8], pixels: usize) -> Result<Vec<u8>> {
    let bw = width.div_ceil(4);
    let bh = height.div_ceil(4);
    require(data, bw * bh * 16, "DXT5")?;
    let mut out = vec![0u8; pixels * 4];
    for (i, block) in data.as_chunks::<16>().0.iter().take(bw * bh).enumerate() {
        let (bx, by) = (i % bw, i / bw);
        let (a0, a1) = (block[0] as u32, block[1] as u32);
        let mut alphas = [0u8; 8];
        alphas[0] = a0 as u8;
        alphas[1] = a1 as u8;
        if a0 > a1 {
            for k in 1..=6u32 {
                alphas[k as usize + 1] = (((7 - k) * a0 + k * a1) / 7) as u8;
            }
        } else {
            for k in 1..=4u32 {
                alphas[k as usize + 1] = (((5 - k) * a0 + k * a1) / 5) as u8;
            }
            alphas[6] = 0;
            alphas[7] = 255;
        }
        let alpha_bits = block[2..8]
            .iter()
            .enumerate()
            .fold(0u64, |acc, (k, &b)| acc | (u64::from(b) << (8 * k)));
        let c0 = expand565(u16::from_le_bytes([block[8], block[9]]));
        let c1 = expand565(u16::from_le_bytes([block[10], block[11]]));
        let mix =
            |a: u8, b: u8, wa: u16, wb: u16| ((wa * u16::from(a) + wb * u16::from(b)) / 3) as u8;
        // 원본은 c0 > c1 을 보지 않고 항상 네 색 모드로 푼다(DXT5 규약).
        let colors = [
            c0,
            c1,
            [
                mix(c0[0], c1[0], 2, 1),
                mix(c0[1], c1[1], 2, 1),
                mix(c0[2], c1[2], 2, 1),
            ],
            [
                mix(c0[0], c1[0], 1, 2),
                mix(c0[1], c1[1], 1, 2),
                mix(c0[2], c1[2], 1, 2),
            ],
        ];
        let color_bits = u32::from_le_bytes([block[12], block[13], block[14], block[15]]);
        for py in 0..4 {
            let y = by * 4 + py;
            if y >= height {
                continue;
            }
            for px in 0..4 {
                let x = bx * 4 + px;
                if x >= width {
                    continue;
                }
                let p = py * 4 + px;
                let a = alphas[((alpha_bits >> (3 * p)) & 7) as usize];
                let c = colors[((color_bits >> (2 * p)) & 3) as usize];
                let at = (y * width + x) * 4;
                out[at..at + 4].copy_from_slice(&[c[0], c[1], c[2], a]);
            }
        }
    }
    Ok(out)
}

/// 텍스처의 픽셀을 오브젝트 안이나 `.resS` 노드에서 꺼내 RGBA8 로 푼다. 빈 텍스처는 빈 배열.
pub fn fetch_pixels(
    bundle: &UnityFsBundle,
    texture: &Texture2DInfo,
    object_data: &[u8],
) -> Result<Vec<u8>> {
    if texture.is_empty() {
        return Ok(Vec::new());
    }
    let raw;
    let data: &[u8] = if texture.image_data_size > 0 {
        let end = texture.image_data_offset + texture.image_data_size as usize;
        if end > object_data.len() {
            return Err(unity_err!(
                "안에 든 픽셀 범위가 넘친다: {}..{end}(오브젝트 {} 바이트)",
                texture.image_data_offset,
                object_data.len()
            ));
        }
        &object_data[texture.image_data_offset..end]
    } else {
        if texture.stream_path.is_empty() {
            return Err(unity_err!(
                "Texture2D {} 에 픽셀이 없다(안에도 없고 스트림 경로도 없다)",
                texture.name
            ));
        }
        let resource = texture.stream_path.rsplit('/').next().unwrap_or_default();
        let node = bundle
            .find_node(resource)
            .ok_or_else(|| unity_err!(".resS 노드를 찾지 못했다: {resource}"))?;
        raw = bundle.read_node_range(node, texture.stream_offset, texture.stream_size as usize)?;
        &raw
    };
    decode_pixels(texture.texture_format, texture.width, texture.height, data)
}

/// [`fetch_pixels`] 뒤 위아래를 뒤집는다(Unity 는 아래 행이 먼저다).
pub fn fetch_pixels_flipped(
    bundle: &UnityFsBundle,
    texture: &Texture2DInfo,
    object_data: &[u8],
) -> Result<Vec<u8>> {
    let mut rgba = fetch_pixels(bundle, texture, object_data)?;
    if !rgba.is_empty() {
        flip_vertical(&mut rgba, texture.width, texture.height)?;
    }
    Ok(rgba)
}

pub fn flip_vertical(rgba: &mut [u8], width: i32, height: i32) -> Result<()> {
    let pixels = pixel_count(width, height)?;
    if rgba.len() != pixels * 4 {
        return Err(unity_err!(
            "뒤집기 길이가 맞지 않는다: {} != {}",
            rgba.len(),
            pixels * 4
        ));
    }
    let stride = width as usize * 4;
    let h = height as usize;
    for y in 0..h / 2 {
        let (top, bottom) = rgba.split_at_mut((h - 1 - y) * stride);
        top[y * stride..(y + 1) * stride].swap_with_slice(&mut bottom[..stride]);
    }
    Ok(())
}

/// RGBA8 그림에서 사각형을 잘라 낸다.
pub fn crop_rgba(
    image_width: i32,
    image_height: i32,
    rgba: &[u8],
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> Result<Vec<u8>> {
    let pixels = pixel_count(image_width, image_height)?;
    if rgba.len() != pixels * 4 {
        return Err(unity_err!(
            "자를 그림 길이가 맞지 않는다: {} != {}",
            rgba.len(),
            pixels * 4
        ));
    }
    if width <= 0
        || height <= 0
        || x < 0
        || y < 0
        || x > image_width - width
        || y > image_height - height
    {
        return Err(unity_err!(
            "자르기 범위가 넘친다: ({x},{y},{width}x{height}), 그림 {image_width}x{image_height}"
        ));
    }
    let out_pixels = pixel_count(width, height)?;
    let row = width as usize * 4;
    let mut out = Vec::with_capacity(out_pixels * 4);
    for r in 0..height as usize {
        let src = ((y as usize + r) * image_width as usize + x as usize) * 4;
        out.extend_from_slice(&rgba[src..src + row]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::testing::{build, NodeSpec};
    use crate::objects::{parse_texture_2d, testing::texture};
    use crate::stream::MemoryStream;

    #[test]
    fn simple_formats_become_rgba() {
        assert_eq!(
            decode_pixels(FORMAT_RGB24, 1, 1, &[1, 2, 3]).unwrap(),
            [1, 2, 3, 255]
        );
        assert_eq!(
            decode_pixels(FORMAT_ARGB32, 1, 1, &[9, 1, 2, 3]).unwrap(),
            [1, 2, 3, 9]
        );
        assert_eq!(
            decode_pixels(FORMAT_BGRA32, 1, 1, &[3, 2, 1, 9]).unwrap(),
            [1, 2, 3, 9]
        );
        assert_eq!(
            decode_pixels(FORMAT_ALPHA8, 1, 1, &[7]).unwrap(),
            [255, 255, 255, 7]
        );
        assert_eq!(
            decode_pixels(FORMAT_RGBA32, 1, 1, &[1, 2, 3, 4, 5]).unwrap(),
            [1, 2, 3, 4]
        );
        assert!(decode_pixels(FORMAT_RGBA32, 1, 2, &[1, 2, 3, 4]).is_err());
        assert!(decode_pixels(99, 1, 1, &[0; 4]).is_err());
        assert!(decode_pixels(FORMAT_RGBA32, 0, 1, &[]).is_err());
    }

    #[test]
    fn dxt5_blocks_decode_with_partial_edges() {
        // 3x2 그림, 블록 하나. 알파: a0=255,a1=0 → 코드 0·1. 색: c0 빨강, c1 파랑.
        let mut block = vec![255u8, 0];
        // 알파 코드: (0,0)=1(=0), 나머지 0(=255)
        block.extend_from_slice(&[1, 0, 0, 0, 0, 0]);
        block.extend_from_slice(&0xF800u16.to_le_bytes());
        block.extend_from_slice(&0x001Fu16.to_le_bytes());
        // 색 코드: (1,0)=1 파랑, (2,0)=2 (2빨강+1파랑)/3, 나머지 0
        let codes: u32 = (1 << 2) | (2 << 4);
        block.extend_from_slice(&codes.to_le_bytes());
        let out = decode_pixels(FORMAT_DXT5, 3, 2, &block).unwrap();
        assert_eq!(out.len(), 3 * 2 * 4);
        assert_eq!(out[0..4], [255, 0, 0, 0]);
        assert_eq!(out[4..8], [0, 0, 255, 255]);
        assert_eq!(out[8..12], [170, 0, 85, 255]);
        assert_eq!(out[12..16], [255, 0, 0, 255]);
        assert!(decode_pixels(FORMAT_DXT5, 5, 1, &block).is_err());
    }

    #[test]
    fn crop_and_flip() {
        // 2x2: 행 0 = [1,2], 행 1 = [3,4] (픽셀마다 빨강값)
        let px = |v: u8| [v, 0, 0, 255];
        let mut img: Vec<u8> = [1, 2, 3, 4].into_iter().flat_map(px).collect();
        assert_eq!(
            crop_rgba(2, 2, &img, 1, 0, 1, 2).unwrap(),
            [px(2), px(4)].concat()
        );
        assert!(crop_rgba(2, 2, &img, 1, 0, 2, 1).is_err());
        flip_vertical(&mut img, 2, 2).unwrap();
        assert_eq!(
            img,
            [3, 4, 1, 2].into_iter().flat_map(px).collect::<Vec<_>>()
        );
        assert!(RgbaImage::new(2, 2, img.clone()).is_ok());
        assert!(RgbaImage::new(2, 3, img).is_err());
    }

    #[test]
    fn fetch_reads_inline_or_streamed_pixels() {
        let resource: Vec<u8> = (0..32).collect();
        let bytes = build(
            &[
                NodeSpec {
                    name: "CAB-1",
                    flags: 4,
                    data: &[0; 8],
                },
                NodeSpec {
                    name: "CAB-1.resS",
                    flags: 0,
                    data: &resource,
                },
            ],
            16,
            true,
            false,
        );
        let bundle = UnityFsBundle::from_stream(Box::new(MemoryStream::new(bytes))).unwrap();
        // 스트림: 1x2 RGBA32, 위치 8부터 8바이트. 뒤집으면 행이 바뀐다.
        let obj = texture(
            "s",
            1,
            2,
            FORMAT_RGBA32,
            None,
            Some((8, 8, "archive:/CAB-1/CAB-1.resS")),
        );
        let info = parse_texture_2d(&obj, true).unwrap();
        assert_eq!(fetch_pixels(&bundle, &info, &obj).unwrap(), resource[8..16]);
        let flipped = fetch_pixels_flipped(&bundle, &info, &obj).unwrap();
        assert_eq!(flipped, [&resource[12..16], &resource[8..12]].concat());
        // 안에 든 픽셀
        let obj = texture("i", 1, 1, FORMAT_RGB24, Some(&[5, 6, 7]), None);
        let info = parse_texture_2d(&obj, true).unwrap();
        assert_eq!(fetch_pixels(&bundle, &info, &obj).unwrap(), [5, 6, 7, 255]);
        // 없는 노드
        let obj = texture(
            "x",
            1,
            1,
            FORMAT_RGBA32,
            None,
            Some((0, 4, "archive:/X/missing.resS")),
        );
        let info = parse_texture_2d(&obj, true).unwrap();
        assert!(fetch_pixels(&bundle, &info, &obj)
            .unwrap_err()
            .message()
            .contains("missing.resS"));
        // 빈 텍스처
        let obj = texture("e", 0, 0, FORMAT_RGBA32, None, None);
        let info = parse_texture_2d(&obj, true).unwrap();
        assert!(fetch_pixels(&bundle, &info, &obj).unwrap().is_empty());
    }
}
