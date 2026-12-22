//! 애니메이션 내보내기 도구(#106): 잘라내기·크기 조정·배경, 한 시점 캡처, 고정 프레임률 재표본,
//! 팔레트 GIF.
//!
//! 원본 `PictureBoxEx.SaveAsGif` 는 애니메이션을 MonoGame 으로 다시 그리면서
//! `FrmGifClipOptions`(시작·끝 시각, 잘라낼 사각형, 출력 크기)와 배경(`ImageBackgroundType`)을
//! 적용하고, 인코더(`AnimateEncoderFactory`)에 넘긴다. 여기서는 [`crate::ExportFrame`] 목록(원점이
//! 있는 프레임)에 같은 단계를 CPU 로 적용한다. 픽셀은 원본과 같지 않다(ADR-0008).

use std::collections::HashMap;

use crate::export::{AnimFrame, ExportFrame};

/// 원점 기준 사각형(`right`·`bottom` 은 포함하지 않는다).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl AnimRect {
    /// 너비(음수면 0).
    #[must_use]
    pub fn width(&self) -> u32 {
        u32::try_from(i64::from(self.right) - i64::from(self.left)).unwrap_or(0)
    }

    /// 높이(음수면 0).
    #[must_use]
    pub fn height(&self) -> u32 {
        u32::try_from(i64::from(self.bottom) - i64::from(self.top)).unwrap_or(0)
    }
}

/// 배경(원본 `ImageBackgroundType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnimBackground {
    /// 투명.
    #[default]
    Transparent,
    /// 단색(불투명 RGB).
    Color([u8; 3]),
    /// 체크무늬(`MonogameUtils.CreateMosaic`): `block` 픽셀마다 두 색을 번갈아.
    Mosaic {
        color0: [u8; 4],
        color1: [u8; 4],
        block: u32,
    },
}

/// 잘라내기 옵션(원본 `AnimationClipOptions`). 비운 값은 애니메이션 전체다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AnimClip {
    /// 시작 시각(ms).
    pub start_ms: Option<u32>,
    /// 끝 시각(ms, 포함하지 않는다).
    pub stop_ms: Option<u32>,
    /// 잘라낼 사각형(원점 기준).
    pub rect: Option<AnimRect>,
    /// 출력 크기. 사각형과 다르면 늘리거나 줄인다.
    pub output: Option<(u32, u32)>,
    /// 배경.
    pub background: AnimBackground,
}

/// 잘라낸 애니메이션: 같은 크기의 RGBA8 프레임과 지연.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClippedAnim {
    pub width: u32,
    pub height: u32,
    /// (RGBA8, 지연 ms).
    pub frames: Vec<(Vec<u8>, u32)>,
}

impl ClippedAnim {
    /// 인코더에 넘길 프레임.
    #[must_use]
    pub fn anim_frames(&self) -> Vec<AnimFrame<'_>> {
        self.frames
            .iter()
            .map(|(rgba, delay_ms)| AnimFrame {
                width: self.width,
                height: self.height,
                rgba,
                delay_ms: *delay_ms,
            })
            .collect()
    }

    /// 전체 길이(ms).
    #[must_use]
    pub fn duration_ms(&self) -> u64 {
        self.frames.iter().map(|(_, d)| u64::from(*d)).sum()
    }
}

/// 출력 한 변의 상한. 잘못 준 크기로 메모리를 다 쓰지 않게 한다.
pub const MAX_ANIM_SIDE: u32 = 8192;

/// 모든 프레임을 덮는 원점 기준 사각형(원본 `SaveAsGif` 의 `bounds`). 프레임이 없으면 1x1.
#[must_use]
pub fn anim_bounds(frames: &[ExportFrame]) -> AnimRect {
    let mut rect: Option<AnimRect> = None;
    for f in frames {
        if f.width == 0 || f.height == 0 {
            continue;
        }
        let left = f.origin.x.saturating_neg();
        let top = f.origin.y.saturating_neg();
        let r = AnimRect {
            left,
            top,
            right: left.saturating_add(i32::try_from(f.width).unwrap_or(i32::MAX)),
            bottom: top.saturating_add(i32::try_from(f.height).unwrap_or(i32::MAX)),
        };
        rect = Some(match rect {
            None => r,
            Some(u) => AnimRect {
                left: u.left.min(r.left),
                top: u.top.min(r.top),
                right: u.right.max(r.right),
                bottom: u.bottom.max(r.bottom),
            },
        });
    }
    rect.unwrap_or(AnimRect {
        left: 0,
        top: 0,
        right: 1,
        bottom: 1,
    })
}

/// 전체 길이(ms).
#[must_use]
pub fn total_duration_ms(frames: &[ExportFrame]) -> u64 {
    frames.iter().map(|f| u64::from(f.delay_ms)).sum()
}

/// `time_ms` 에 보이는 프레임(원본 `FrmCaptureAniOptions` 의 캡처 시각). 끝을 넘으면 마지막 프레임.
#[must_use]
pub fn frame_at(frames: &[ExportFrame], time_ms: u64) -> Option<usize> {
    let mut t = 0u64;
    for (i, f) in frames.iter().enumerate() {
        t += u64::from(f.delay_ms);
        if time_ms < t {
            return Some(i);
        }
    }
    frames.len().checked_sub(1)
}

/// 프레임 하나를 `rect` 크기 캔버스에 배경과 함께 그린다.
fn render_frame(f: &ExportFrame, rect: AnimRect, background: AnimBackground) -> Vec<u8> {
    let (w, h) = (rect.width() as usize, rect.height() as usize);
    let mut out = vec![0u8; w * h * 4];
    match background {
        AnimBackground::Transparent => {}
        AnimBackground::Color([r, g, b]) => {
            for px in out.as_chunks_mut::<4>().0 {
                *px = [r, g, b, 255];
            }
        }
        AnimBackground::Mosaic {
            color0,
            color1,
            block,
        } => {
            let block = block.max(1) as usize;
            for y in 0..h {
                for x in 0..w {
                    let c = if ((x / block) + (y / block)).is_multiple_of(2) {
                        color0
                    } else {
                        color1
                    };
                    out[(y * w + x) * 4..][..4].copy_from_slice(&c);
                }
            }
        }
    }
    // 프레임의 왼쪽 위(원점 기준)를 출력 좌표로.
    let fx = i64::from(f.origin.x.saturating_neg()) - i64::from(rect.left);
    let fy = i64::from(f.origin.y.saturating_neg()) - i64::from(rect.top);
    let (fw, fh) = (i64::from(f.width), i64::from(f.height));
    let x0 = fx.max(0);
    let y0 = fy.max(0);
    let x1 = (fx + fw).min(w as i64);
    let y1 = (fy + fh).min(h as i64);
    for y in y0..y1 {
        for x in x0..x1 {
            let s = (((y - fy) * fw + (x - fx)) * 4) as usize;
            let d = ((y * w as i64 + x) * 4) as usize;
            let (Some(sp), Some(dp)) = (f.rgba.get(s..s + 4), out.get(d..d + 4)) else {
                continue;
            };
            let blended = over(sp, dp);
            out[d..d + 4].copy_from_slice(&blended);
        }
    }
    out
}

/// straight alpha source-over.
fn over(src: &[u8], dst: &[u8]) -> [u8; 4] {
    let sa = u32::from(src[3]);
    if sa == 255 {
        return [src[0], src[1], src[2], 255];
    }
    if sa == 0 {
        return [dst[0], dst[1], dst[2], dst[3]];
    }
    let da = u32::from(dst[3]);
    let out_a = sa * 255 + da * (255 - sa);
    let mut out = [0u8; 4];
    for c in 0..3 {
        let v = (u32::from(src[c]) * sa * 255 + u32::from(dst[c]) * da * (255 - sa) + out_a / 2)
            / out_a;
        out[c] = v.min(255) as u8;
    }
    out[3] = ((out_a + 127) / 255).min(255) as u8;
    out
}

/// RGBA8 을 쌍선형으로 늘리거나 줄인다(미리 곱한 알파로 섞는다). 원본은 MonoGame 의
/// `LinearClamp` 로 그린다.
#[must_use]
pub fn resize_rgba8(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    if (sw, sh) == (dw, dh) {
        return src.to_vec();
    }
    let (sw_, sh_) = (sw as usize, sh as usize);
    let mut out = vec![0u8; dw as usize * dh as usize * 4];
    let px = |x: usize, y: usize| -> [f32; 4] {
        let i = (y * sw_ + x) * 4;
        let a = f32::from(src[i + 3]) / 255.0;
        [
            f32::from(src[i]) * a,
            f32::from(src[i + 1]) * a,
            f32::from(src[i + 2]) * a,
            a,
        ]
    };
    for dy in 0..dh as usize {
        let fy = ((dy as f32 + 0.5) * sh as f32 / dh as f32 - 0.5).clamp(0.0, (sh_ - 1) as f32);
        let (y0, ty) = (fy.floor() as usize, fy - fy.floor());
        let y1 = (y0 + 1).min(sh_ - 1);
        for dx in 0..dw as usize {
            let fx = ((dx as f32 + 0.5) * sw as f32 / dw as f32 - 0.5).clamp(0.0, (sw_ - 1) as f32);
            let (x0, tx) = (fx.floor() as usize, fx - fx.floor());
            let x1 = (x0 + 1).min(sw_ - 1);
            let (a, b, c, d) = (px(x0, y0), px(x1, y0), px(x0, y1), px(x1, y1));
            let mut v = [0f32; 4];
            for k in 0..4 {
                let top = a[k] + (b[k] - a[k]) * tx;
                let bottom = c[k] + (d[k] - c[k]) * tx;
                v[k] = top + (bottom - top) * ty;
            }
            let o = (dy * dw as usize + dx) * 4;
            let alpha = v[3];
            for k in 0..3 {
                let straight = if alpha > 0.0 { v[k] / alpha } else { 0.0 };
                out[o + k] = straight.round().clamp(0.0, 255.0) as u8;
            }
            out[o + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// 잘라내기·배경·크기 조정을 적용한다(원본 `SaveAsGif` 의 잘라내기 옵션 단계).
///
/// 시각은 프레임 지연을 이어 붙인 시간축이고, `[start, stop)` 에 걸친 프레임만 겹친 길이만큼 남긴다.
///
/// # Errors
///
/// 프레임이 없거나, 사각형·출력 크기가 비었거나 [`MAX_ANIM_SIDE`] 를 넘거나, 시작이 끝보다 늦으면
/// 오류 문자열.
pub fn clip_anim(frames: &[ExportFrame], clip: &AnimClip) -> Result<ClippedAnim, String> {
    if frames.is_empty() {
        return Err("애니메이션 프레임이 없다".into());
    }
    let rect = clip.rect.unwrap_or_else(|| anim_bounds(frames));
    let (rw, rh) = (rect.width(), rect.height());
    let (ow, oh) = clip.output.unwrap_or((rw, rh));
    if rw == 0 || rh == 0 || ow == 0 || oh == 0 {
        return Err(format!(
            "잘라낼 사각형이나 출력 크기가 비었다: 사각형 {rw}x{rh}, 출력 {ow}x{oh}"
        ));
    }
    if rw > MAX_ANIM_SIDE || rh > MAX_ANIM_SIDE || ow > MAX_ANIM_SIDE || oh > MAX_ANIM_SIDE {
        return Err(format!(
            "크기가 너무 크다: 사각형 {rw}x{rh}, 출력 {ow}x{oh} (한 변 {MAX_ANIM_SIDE} 까지)"
        ));
    }
    let total = total_duration_ms(frames);
    let start = u64::from(clip.start_ms.unwrap_or(0));
    let stop = clip.stop_ms.map_or(total, u64::from);
    if stop <= start {
        return Err(format!(
            "끝 시각({stop}ms)이 시작 시각({start}ms)보다 늦어야 한다"
        ));
    }
    let mut out = Vec::new();
    let mut t = 0u64;
    for f in frames {
        let (a, b) = (t, t + u64::from(f.delay_ms));
        t = b;
        let (s, e) = (a.max(start), b.min(stop));
        if e <= s {
            continue;
        }
        let rgba = resize_rgba8(&render_frame(f, rect, clip.background), rw, rh, ow, oh);
        out.push((rgba, u32::try_from(e - s).unwrap_or(u32::MAX)));
    }
    if out.is_empty() {
        return Err(format!(
            "시작 시각({start}ms)이 애니메이션 길이({total}ms)를 넘는다"
        ));
    }
    Ok(ClippedAnim {
        width: ow,
        height: oh,
        frames: out,
    })
}

/// 고정 프레임률 인코더(원본 `IsFixedFrameRate`, FFmpeg)용 재표본: `step_ms` 마다 그 시각에 보이는
/// 프레임을 고른다. 프레임 수는 `ceil(길이 / step)` 이다.
#[must_use]
pub fn resample_fixed(anim: &ClippedAnim, step_ms: u32) -> Vec<&[u8]> {
    let step = u64::from(step_ms.max(1));
    let total = anim.duration_ms().max(1);
    let count = total.div_ceil(step);
    let mut out = Vec::with_capacity(count as usize);
    let mut idx = 0usize;
    let mut end = u64::from(anim.frames.first().map_or(0, |f| f.1));
    for k in 0..count {
        let t = k * step;
        while t >= end && idx + 1 < anim.frames.len() {
            idx += 1;
            end += u64::from(anim.frames[idx].1);
        }
        out.push(anim.frames[idx].0.as_slice());
    }
    out
}

// ── 팔레트 GIF ────────────────────────────────────────────────────────

/// 팔레트 GIF 의 색 수(원본 `IndexGifEncoder` 의 `maxColor = 255`). 인덱스 255 는 투명.
const INDEX_GIF_COLORS: usize = 255;
const TRANSPARENT: u8 = 255;

/// 15비트(채널 5비트) 색 키.
fn key15(r: u8, g: u8, b: u8) -> u16 {
    (u16::from(r >> 3) << 10) | (u16::from(g >> 3) << 5) | u16::from(b >> 3)
}

fn unkey(key: u16) -> [u8; 3] {
    let c = |v: u16| {
        let v = (v & 31) as u8;
        (v << 3) | (v >> 2)
    };
    [c(key >> 10), c(key >> 5), c(key)]
}

/// 중앙값 분할로 고른 팔레트(최대 255색). 색이 적으면 그대로 쓴다.
fn median_cut(hist: &HashMap<u16, u64>) -> Vec<[u8; 3]> {
    let mut colors: Vec<([u8; 3], u64)> = hist.iter().map(|(k, n)| (unkey(*k), *n)).collect();
    colors.sort_unstable();
    if colors.len() <= INDEX_GIF_COLORS {
        return colors.into_iter().map(|(c, _)| c).collect();
    }
    let mut boxes: Vec<Vec<([u8; 3], u64)>> = vec![colors];
    while boxes.len() < INDEX_GIF_COLORS {
        // 가장 넓은 채널 범위를 가진, 둘로 나눌 수 있는 상자.
        let mut best: Option<(usize, usize, u8)> = None;
        for (i, b) in boxes.iter().enumerate() {
            if b.len() < 2 {
                continue;
            }
            for ch in 0..3 {
                let (lo, hi) = b.iter().fold((255u8, 0u8), |(lo, hi), (c, _)| {
                    (lo.min(c[ch]), hi.max(c[ch]))
                });
                let range = hi - lo;
                if best.is_none_or(|(_, _, r)| range > r) {
                    best = Some((i, ch, range));
                }
            }
        }
        let Some((i, ch, _)) = best else { break };
        let mut b = boxes.swap_remove(i);
        b.sort_unstable_by_key(|(c, _)| (c[ch], c[0], c[1], c[2]));
        let total: u64 = b.iter().map(|(_, n)| n).sum();
        let mut acc = 0u64;
        let mut cut = 1;
        for (j, (_, n)) in b.iter().enumerate() {
            acc += n;
            if acc * 2 >= total {
                cut = (j + 1).clamp(1, b.len() - 1);
                break;
            }
        }
        let rest = b.split_off(cut);
        boxes.push(b);
        boxes.push(rest);
    }
    let mut palette: Vec<[u8; 3]> = boxes
        .iter()
        .map(|b| {
            let total: u64 = b.iter().map(|(_, n)| n).sum::<u64>().max(1);
            let mut sum = [0u64; 3];
            for (c, n) in b {
                for k in 0..3 {
                    sum[k] += u64::from(c[k]) * n;
                }
            }
            [0, 1, 2].map(|k| ((sum[k] + total / 2) / total) as u8)
        })
        .collect();
    palette.sort_unstable();
    palette.dedup();
    palette
}

fn nearest(palette: &[[u8; 3]], c: [u8; 3]) -> u8 {
    let mut best = (u32::MAX, 0usize);
    for (i, p) in palette.iter().enumerate() {
        let d: u32 = (0..3)
            .map(|k| {
                let v = i32::from(p[k]) - i32::from(c[k]);
                (v * v) as u32
            })
            .sum();
        if d < best.0 {
            best = (d, i);
        }
    }
    best.1 as u8
}

/// 모든 프레임의 색으로 고른 팔레트(최대 255색 + 투명 1색)로 GIF89a 를 만든다(원본
/// `IndexGifEncoder`: 1비트 알파, 10ms 단위 지연). `loop_count = 0` 은 무한 반복.
///
/// # Errors
///
/// 프레임이 없거나 크기가 GIF 범위를 넘거나 프레임 바이트 수가 맞지 않으면 오류 문자열.
pub fn encode_index_gif_rgba8(
    width: u32,
    height: u32,
    frames: &[AnimFrame<'_>],
    loop_count: u16,
) -> Result<Vec<u8>, String> {
    if frames.is_empty() {
        return Err("cannot encode GIF with 0 frames".into());
    }
    if width == 0 || height == 0 || width > u32::from(u16::MAX) || height > u32::from(u16::MAX) {
        return Err(format!("invalid GIF dimensions {width}x{height}"));
    }
    let expected = width as usize * height as usize * 4;
    for (i, f) in frames.iter().enumerate() {
        if f.width != width || f.height != height || f.rgba.len() != expected {
            return Err(format!(
                "invalid GIF frame {i} ({}x{}, {} bytes)",
                f.width,
                f.height,
                f.rgba.len()
            ));
        }
    }
    let mut hist: HashMap<u16, u64> = HashMap::new();
    for f in frames {
        for px in f.rgba.as_chunks::<4>().0 {
            if px[3] >= 128 {
                *hist.entry(key15(px[0], px[1], px[2])).or_default() += 1;
            }
        }
    }
    let palette = median_cut(&hist);
    let mut lut: HashMap<u16, u8> = HashMap::with_capacity(hist.len());
    for key in hist.keys() {
        lut.insert(*key, nearest(&palette, unkey(*key)));
    }

    let mut out = Vec::new();
    out.extend_from_slice(b"GIF89a");
    out.extend_from_slice(&(width as u16).to_le_bytes());
    out.extend_from_slice(&(height as u16).to_le_bytes());
    out.push(0xF7); // 전역 팔레트 256 항목
    out.push(TRANSPARENT);
    out.push(0);
    for i in 0..256 {
        let c = palette.get(i).copied().unwrap_or([0, 0, 0]);
        out.extend_from_slice(&c);
    }
    out.extend_from_slice(&[0x21, 0xFF, 0x0B]);
    out.extend_from_slice(b"NETSCAPE2.0");
    out.extend_from_slice(&[0x03, 0x01]);
    out.extend_from_slice(&loop_count.to_le_bytes());
    out.push(0x00);

    for f in frames {
        // 원본은 10ms 단위(`FrameDelayStep = 10`, 최소 10).
        let delay_cs = ((f.delay_ms + 5) / 10).clamp(1, u32::from(u16::MAX)) as u16;
        out.extend_from_slice(&[0x21, 0xF9, 0x04, 0x09]);
        out.extend_from_slice(&delay_cs.to_le_bytes());
        out.push(TRANSPARENT);
        out.push(0x00);
        out.push(0x2C);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(width as u16).to_le_bytes());
        out.extend_from_slice(&(height as u16).to_le_bytes());
        out.push(0x00);
        let indices: Vec<u8> = f
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|px| {
                if px[3] < 128 {
                    TRANSPARENT
                } else {
                    lut.get(&key15(px[0], px[1], px[2])).copied().unwrap_or(0)
                }
            })
            .collect();
        let lzw = crate::export::lzw_encode_indices(&indices);
        out.push(8);
        for chunk in lzw.chunks(255) {
            out.push(chunk.len() as u8);
            out.extend_from_slice(chunk);
        }
        out.push(0x00);
    }
    out.push(0x3B);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::image::Vec2;

    fn frame(w: u32, h: u32, ox: i32, oy: i32, rgba: [u8; 4], delay_ms: u32) -> ExportFrame {
        ExportFrame {
            width: w,
            height: h,
            rgba: rgba.repeat((w * h) as usize),
            origin: Vec2 { x: ox, y: oy },
            delay_ms,
        }
    }

    fn px(anim: &ClippedAnim, i: usize, x: u32, y: u32) -> [u8; 4] {
        let o = ((y * anim.width + x) * 4) as usize;
        anim.frames[i].0[o..o + 4].try_into().unwrap()
    }

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    #[test]
    fn bounds_cover_every_frame_around_the_origin() {
        let frames = [frame(4, 2, 1, 2, RED, 100), frame(2, 6, 3, 1, BLUE, 50)];
        assert_eq!(
            anim_bounds(&frames),
            AnimRect {
                left: -3,
                top: -2,
                right: 3,
                bottom: 5
            }
        );
        assert_eq!(total_duration_ms(&frames), 150);
        assert_eq!(frame_at(&frames, 0), Some(0));
        assert_eq!(frame_at(&frames, 99), Some(0));
        assert_eq!(frame_at(&frames, 100), Some(1));
        assert_eq!(frame_at(&frames, 10_000), Some(1));
        assert_eq!(frame_at(&[], 0), None);
    }

    #[test]
    fn clip_cuts_time_and_space_and_paints_the_background() {
        let frames = [
            frame(2, 2, 0, 0, RED, 100),
            frame(2, 2, 0, 0, BLUE, 100),
            frame(2, 2, 0, 0, RED, 100),
        ];
        let clip = AnimClip {
            start_ms: Some(50),
            stop_ms: Some(160),
            rect: Some(AnimRect {
                left: -1,
                top: 0,
                right: 2,
                bottom: 1,
            }),
            output: None,
            background: AnimBackground::Color([0, 255, 0]),
        };
        let anim = clip_anim(&frames, &clip).unwrap();
        assert_eq!((anim.width, anim.height), (3, 1));
        assert_eq!(
            anim.frames.iter().map(|f| f.1).collect::<Vec<_>>(),
            [50, 60]
        );
        // 왼쪽 한 칸은 프레임 밖이라 배경색.
        assert_eq!(px(&anim, 0, 0, 0), [0, 255, 0, 255]);
        assert_eq!(px(&anim, 0, 1, 0), RED);
        assert_eq!(px(&anim, 1, 2, 0), BLUE);

        for bad in [
            AnimClip {
                start_ms: Some(200),
                stop_ms: Some(100),
                ..AnimClip::default()
            },
            AnimClip {
                start_ms: Some(1000),
                ..AnimClip::default()
            },
            AnimClip {
                output: Some((0, 5)),
                ..AnimClip::default()
            },
            AnimClip {
                output: Some((MAX_ANIM_SIDE + 1, 1)),
                ..AnimClip::default()
            },
        ] {
            assert!(clip_anim(&frames, &bad).is_err(), "{bad:?}");
        }
        assert!(clip_anim(&[], &AnimClip::default()).is_err());
    }

    #[test]
    fn mosaic_alternates_blocks_and_resize_scales() {
        let frames = [frame(1, 1, 10, 10, [0, 0, 0, 0], 10)];
        let clip = AnimClip {
            rect: Some(AnimRect {
                left: 0,
                top: 0,
                right: 4,
                bottom: 2,
            }),
            background: AnimBackground::Mosaic {
                color0: [255, 255, 255, 255],
                color1: [0, 0, 0, 255],
                block: 2,
            },
            ..AnimClip::default()
        };
        let anim = clip_anim(&frames, &clip).unwrap();
        assert_eq!(px(&anim, 0, 0, 0), [255, 255, 255, 255]);
        assert_eq!(px(&anim, 0, 2, 1), [0, 0, 0, 255]);

        // 2x 확대: 단색은 그대로, 크기만 바뀐다.
        let anim = clip_anim(
            &[frame(2, 2, 0, 0, RED, 10)],
            &AnimClip {
                output: Some((4, 4)),
                ..AnimClip::default()
            },
        )
        .unwrap();
        assert_eq!((anim.width, anim.height), (4, 4));
        assert!(anim.frames[0].0.chunks(4).all(|p| p == RED));
    }

    #[test]
    fn fixed_rate_resampling_picks_the_visible_frame() {
        let anim = ClippedAnim {
            width: 1,
            height: 1,
            frames: vec![(vec![1, 1, 1, 255], 50), (vec![2, 2, 2, 255], 20)],
        };
        let firsts: Vec<u8> = resample_fixed(&anim, 30).iter().map(|f| f[0]).collect();
        // t = 0, 30 → 0번, 60 → 1번. 길이 70ms 는 30ms 세 장.
        assert_eq!(firsts, [1, 1, 2]);
    }

    /// 테스트용 GIF 해독: 첫 프레임의 인덱스와 전역 팔레트.
    fn decode_first_frame(gif: &[u8]) -> (Vec<[u8; 3]>, Vec<u8>, u16) {
        let palette: Vec<[u8; 3]> = gif[13..13 + 768]
            .chunks(3)
            .map(|c| [c[0], c[1], c[2]])
            .collect();
        let mut i = 13 + 768 + 19; // 넷스케이프 확장
        assert_eq!(&gif[i..i + 3], &[0x21, 0xF9, 0x04]);
        let delay = u16::from_le_bytes([gif[i + 4], gif[i + 5]]);
        i += 8;
        assert_eq!(gif[i], 0x2C);
        i += 10;
        let min = gif[i];
        i += 1;
        let mut data = Vec::new();
        while gif[i] != 0 {
            let n = gif[i] as usize;
            data.extend_from_slice(&gif[i + 1..i + 1 + n]);
            i += 1 + n;
        }
        // LZW 해독.
        let clear = 1u16 << min;
        let eoi = clear + 1;
        let mut size = min + 1;
        let mut dict: Vec<Vec<u8>> = (0..clear).map(|c| vec![c as u8]).collect();
        dict.push(Vec::new());
        dict.push(Vec::new());
        let (mut acc, mut bits, mut pos) = (0u32, 0u8, 0usize);
        let mut prev: Option<Vec<u8>> = None;
        let mut out = Vec::new();
        loop {
            while bits < size {
                acc |= u32::from(data[pos]) << bits;
                pos += 1;
                bits += 8;
            }
            let code = (acc & ((1 << size) - 1)) as u16;
            acc >>= size;
            bits -= size;
            if code == clear {
                dict.truncate(clear as usize + 2);
                size = min + 1;
                prev = None;
                continue;
            }
            if code == eoi {
                break;
            }
            let entry = if (code as usize) < dict.len() {
                dict[code as usize].clone()
            } else {
                let p = prev.clone().unwrap();
                let mut e = p.clone();
                e.push(p[0]);
                e
            };
            out.extend_from_slice(&entry);
            if let Some(p) = prev {
                let mut n = p.clone();
                n.push(entry[0]);
                dict.push(n);
                if dict.len() == (1 << size) && size < 12 {
                    size += 1;
                }
            }
            prev = Some(entry);
        }
        (palette, out, delay)
    }

    #[test]
    fn index_gif_keeps_few_colors_exactly_and_marks_transparency() {
        let rgba: Vec<u8> = [
            [255, 0, 0, 255],
            [0, 128, 255, 255],
            [0, 0, 0, 0],
            [255, 0, 0, 255],
        ]
        .concat();
        let frames = [AnimFrame {
            width: 2,
            height: 2,
            rgba: &rgba,
            delay_ms: 34,
        }];
        let gif = encode_index_gif_rgba8(2, 2, &frames, 0).unwrap();
        assert!(gif.starts_with(b"GIF89a") && gif.ends_with(&[0x3B]));
        let (palette, indices, delay) = decode_first_frame(&gif);
        assert_eq!(delay, 3);
        assert_eq!(indices.len(), 4);
        assert_eq!(indices[2], TRANSPARENT);
        assert_eq!(indices[0], indices[3]);
        // 5비트로 줄인 뒤 다시 늘린 색: 빨강은 정확하고 파랑 계열은 8 단위 안.
        assert_eq!(palette[indices[0] as usize], [255, 0, 0]);
        let blue = palette[indices[1] as usize];
        assert!(
            blue[0] == 0 && blue[1].abs_diff(128) < 8 && blue[2] == 255,
            "{blue:?}"
        );
    }

    #[test]
    fn index_gif_reduces_many_colors_to_255() {
        // 32x32 그라디언트: 1024 색.
        let rgba: Vec<u8> = (0..32u32 * 32)
            .flat_map(|i| [(i % 32 * 8) as u8, (i / 32 * 8) as u8, 128, 255])
            .collect();
        let frames = [AnimFrame {
            width: 32,
            height: 32,
            rgba: &rgba,
            delay_ms: 100,
        }];
        let gif = encode_index_gif_rgba8(32, 32, &frames, 0).unwrap();
        let (palette, indices, _) = decode_first_frame(&gif);
        assert_eq!(indices.len(), 32 * 32);
        assert!(indices.iter().all(|i| *i < 255));
        // 가까운 색으로 옮겨진다(채널마다 32 안).
        for (i, idx) in indices.iter().enumerate() {
            let want = [(i % 32 * 8) as u8, (i / 32 * 8) as u8, 128];
            let got = palette[*idx as usize];
            assert!(
                (0..3).all(|k| got[k].abs_diff(want[k]) <= 32),
                "{i}: {got:?} vs {want:?}"
            );
        }
        assert!(encode_index_gif_rgba8(0, 1, &frames, 0).is_err());
        assert!(encode_index_gif_rgba8(32, 32, &[], 0).is_err());
    }
}
