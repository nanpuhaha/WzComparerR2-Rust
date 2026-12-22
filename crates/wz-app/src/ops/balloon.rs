//! `chat_balloon.ring`: 말풍선 반지 합치기(#129).
//!
//! 원본 `MainForm.buttonMergeChatBalloonRing_Click` → `PictureBoxEx.ShowChatBalloonRingOverlay`.
//! 고른 노드의 멀티프레임 애니메이션(`0`, `1`, … 아래에 `nw n ne w c e sw s se` 캔버스, 있으면
//! `head`·`arrow`)을 읽어(`MultiFrameAnimationData.CreateFromNode`), 프레임마다 아홉 조각을 14px
//! 격자 자리에 차례로 겹친 한 애니메이션을 만든다. 원본은 이것을 뷰어 오버레이 층으로 얹고, 여기서는
//! APNG·GIF 나 프레임 PNG 로 돌려준다.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wz_core::image::{ImageValue, Node, Vec2};
use wz_image::ExportFrame;

use super::canvas::CanvasPixels;
use super::spine::{locate, walk};
use crate::workspace::{self, Workspace};
use crate::{
    AppError, Artifact, Cost, Effect, Engine, ErrorCode, Needs, OpContext, OpMeta, Operation,
    Surfaces,
};

/// 원본이 요구하는 아홉 조각.
pub const REQUIRED_PARTS: [&str; 9] = ["nw", "n", "ne", "w", "c", "e", "sw", "s", "se"];

/// UOL 을 따라가는 최대 단계.
const MAX_UOL_HOPS: usize = 16;
/// 합친 프레임 한 변의 최대 픽셀.
pub const MAX_SIDE: u32 = 4096;
/// 합친 프레임의 최대 픽셀 수.
pub const MAX_PIXELS: u64 = 16 * 1024 * 1024;

/// `node`(경로 `path`)가 UOL 이면 따라간다. 단계마다 그 UOL 노드의 부모를 기준으로 푼다.
/// 풀지 못하거나 너무 길면 `None`.
pub(super) fn follow_uol<'n>(
    root: &'n Node,
    node: &'n Node,
    path: Vec<String>,
) -> Option<(&'n Node, Vec<String>)> {
    let (mut node, mut path) = (node, path);
    let mut hops = 0;
    while let Some(ImageValue::Uol(uol)) = &node.value {
        hops += 1;
        if hops > MAX_UOL_HOPS {
            return None;
        }
        path.pop();
        let (resolved, resolved_path) = wz_avatar::chara_node::resolve_uol_path(root, &path, uol)?;
        node = resolved;
        path = resolved_path;
    }
    Some((node, path))
}

/// 원본 `placements`: 그릴 순서대로 `(조각, x, y)`. `head`·`arrow` 가 없으면 `n`·`s` 로 채운다.
#[must_use]
pub fn placements(has_head: bool, has_arrow: bool) -> [(&'static str, i32, i32); 15] {
    [
        ("nw", 0, 0),
        ("n", 0, 0),
        ("n", 28, 0),
        (if has_head { "head" } else { "n" }, 14, 0),
        ("ne", 42, 0),
        ("w", 0, 0),
        ("c", 0, 0),
        ("c", 14, 0),
        ("c", 28, 0),
        ("e", 42, 0),
        ("sw", 0, 14),
        ("s", 0, 14),
        ("s", 28, 14),
        (if has_arrow { "arrow" } else { "s" }, 14, 14),
        ("se", 42, 14),
    ]
}

/// 원본 `MultiFrameAnimationData.CreateFromNode`: 조각 이름 → 프레임들. 번호 프레임 `0`, `1`, …
/// 을 차례로 보며(UOL 은 따라간다), 각 프레임의 캔버스 자식을 조각으로 모은다. 첫 프레임에 없던
/// 조각이 뒤에 나오거나, 어떤 프레임에 조각이 빠지면 `None`(원본도 `null`).
///
/// `decode` 는 캔버스 노드 하나를 프레임으로 푼다(픽셀·origin). delay 는 프레임 노드의 `delay`
/// (없으면 120, 음수는 절댓값)다.
pub fn multi_frames(
    root: &Node,
    target: &Node,
    target_path: &[String],
    decode: &mut dyn FnMut(&Node) -> Result<Option<ExportFrame>, AppError>,
) -> Result<Option<BTreeMap<String, Vec<ExportFrame>>>, AppError> {
    let mut parts: BTreeMap<String, Vec<ExportFrame>> = BTreeMap::new();
    for index in 0.. {
        let Some(frame) = workspace::named_child(target, &index.to_string()) else {
            break;
        };
        let mut frame_path = target_path.to_vec();
        frame_path.push(index.to_string());
        let Some((frame, frame_path)) = follow_uol(root, frame, frame_path) else {
            return Ok(None);
        };
        let delay = match wz_image::node_property(frame, "delay") {
            Some(ImageValue::Int(v)) => v.unsigned_abs(),
            Some(ImageValue::Short(v)) => u32::from(v.unsigned_abs()),
            Some(ImageValue::Long(v)) => u32::try_from(v.unsigned_abs()).unwrap_or(u32::MAX),
            _ => 120,
        };
        let mut count = 0;
        for child in frame.object_children() {
            // 조각이 UOL 이어도 따라간다(원본 `Frame.CreateFromNode`). 이름은 원래 자식의 것.
            let mut part_path = frame_path.clone();
            part_path.push(child.name.to_string());
            let Some((canvas, _)) = follow_uol(root, child, part_path) else {
                continue;
            };
            if !matches!(canvas.value, Some(ImageValue::Png(_))) {
                continue;
            }
            let Some(mut decoded) = decode(canvas)? else {
                continue;
            };
            decoded.delay_ms = delay;
            let name = child.name.to_string();
            if !parts.contains_key(&name) && index != 0 {
                return Ok(None);
            }
            parts.entry(name).or_default().push(decoded);
            count += 1;
        }
        if parts.len() != count {
            return Ok(None);
        }
    }
    Ok((!parts.is_empty()).then_some(parts))
}

/// 왜 합치지 못했는지.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeError {
    /// 아홉 조각 중 하나가 없거나 비었다.
    MissingParts,
    /// 그릴 조각끼리 프레임 수가 다르다.
    FrameCountMismatch,
    /// 조각의 origin 이 너무 떨어져 합친 그림이 한도([`MAX_SIDE`]·[`MAX_PIXELS`])를 넘는다.
    TooLarge,
}

/// 원본 `ShowChatBalloonRingOverlay`: 프레임마다 조각을 자리에 겹친다. 각 조각은 origin 에서
/// 자리만큼 뺀 곳에 놓이고(`origin - (x, y)`), 뒤의 조각이 위에 그려진다. 결과 프레임의 delay 는
/// `nw` 조각의 것이다.
///
/// # Errors
///
/// 조각이 모자라거나 프레임 수가 다르면 [`MergeError`].
pub fn merge_ring(
    parts: &BTreeMap<String, Vec<ExportFrame>>,
) -> Result<Vec<ExportFrame>, MergeError> {
    if REQUIRED_PARTS
        .iter()
        .any(|key| parts.get(*key).is_none_or(Vec::is_empty))
    {
        return Err(MergeError::MissingParts);
    }
    let layout = placements(parts.contains_key("head"), parts.contains_key("arrow"));
    let count = parts["nw"].len();
    if layout.iter().any(|(key, _, _)| parts[*key].len() != count) {
        return Err(MergeError::FrameCountMismatch);
    }
    (0..count)
        .map(|index| {
            let placed: Vec<(&ExportFrame, i64, i64)> = layout
                .iter()
                .map(|(key, x, y)| {
                    let frame = &parts[*key][index];
                    // origin 이 (ox - x, oy - y) 이면 왼쪽 위는 (x - ox, y - oy).
                    (
                        frame,
                        i64::from(*x) - i64::from(frame.origin.x),
                        i64::from(*y) - i64::from(frame.origin.y),
                    )
                })
                .collect();
            overlay(&placed, parts["nw"][index].delay_ms)
        })
        .collect()
}

/// 왼쪽 위 좌표가 주어진 그림들을 한 장에 차례로 겹친다(straight alpha, source-over).
fn overlay(placed: &[(&ExportFrame, i64, i64)], delay_ms: u32) -> Result<ExportFrame, MergeError> {
    let left = placed.iter().map(|(_, l, _)| *l).min().unwrap_or(0);
    let top = placed.iter().map(|(_, _, t)| *t).min().unwrap_or(0);
    let right = placed
        .iter()
        .map(|(f, l, _)| l + i64::from(f.width))
        .max()
        .unwrap_or(1);
    let bottom = placed
        .iter()
        .map(|(f, _, t)| t + i64::from(f.height))
        .max()
        .unwrap_or(1);
    // 멀리 떨어진 origin 으로 큰 버퍼를 만들지 않는다(map.render 처럼 한도를 둔다).
    let width = u32::try_from((right - left).max(1)).map_err(|_| MergeError::TooLarge)?;
    let height = u32::try_from((bottom - top).max(1)).map_err(|_| MergeError::TooLarge)?;
    if width > MAX_SIDE || height > MAX_SIDE || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(MergeError::TooLarge);
    }
    let origin_x = i32::try_from(-left).map_err(|_| MergeError::TooLarge)?;
    let origin_y = i32::try_from(-top).map_err(|_| MergeError::TooLarge)?;
    let mut rgba = vec![0u8; width as usize * height as usize * 4];
    for (frame, l, t) in placed {
        let dx = (l - left) as usize;
        let dy = (t - top) as usize;
        for y in 0..frame.height as usize {
            for x in 0..frame.width as usize {
                let src = (y * frame.width as usize + x) * 4;
                let px = [
                    frame.rgba[src],
                    frame.rgba[src + 1],
                    frame.rgba[src + 2],
                    frame.rgba[src + 3],
                ];
                let dst = ((dy + y) * width as usize + dx + x) * 4;
                wz_image::blend_over(&mut rgba[dst..dst + 4], px, 255);
            }
        }
    }
    Ok(ExportFrame {
        width,
        height,
        rgba,
        origin: Vec2 {
            x: origin_x,
            y: origin_y,
        },
        delay_ms,
    })
}

/// 모든 프레임을 한 캔버스로 맞출 때(origin 기준 합집합)도 한도 안인지 본다. 프레임마다는 작아도
/// origin 이 프레임끼리 크게 움직이면 합친 캔버스가 터무니없이 커질 수 있다.
///
/// # Errors
///
/// 한도를 넘으면 [`MergeError::TooLarge`].
pub fn check_canvas(frames: &[ExportFrame]) -> Result<(), MergeError> {
    let left = frames
        .iter()
        .map(|f| -i64::from(f.origin.x))
        .min()
        .unwrap_or(0);
    let top = frames
        .iter()
        .map(|f| -i64::from(f.origin.y))
        .min()
        .unwrap_or(0);
    let right = frames
        .iter()
        .map(|f| -i64::from(f.origin.x) + i64::from(f.width))
        .max()
        .unwrap_or(1);
    let bottom = frames
        .iter()
        .map(|f| -i64::from(f.origin.y) + i64::from(f.height))
        .max()
        .unwrap_or(1);
    let (width, height) = ((right - left).max(1), (bottom - top).max(1));
    if width > i64::from(MAX_SIDE)
        || height > i64::from(MAX_SIDE)
        || u64::try_from(width * height).map_or(true, |n| n > MAX_PIXELS)
    {
        return Err(MergeError::TooLarge);
    }
    Ok(())
}

/// `chat_balloon.ring`·`wz chat-balloon-ring` 이 함께 쓰는 합치기. 결과는 프레임마다 origin 이
/// 있는 그림이다(한 캔버스로 맞추기는 [`wz_image::compose_anim_frames`]).
///
/// # Errors
///
/// 경로가 이미지 안 노드가 아니거나, 멀티프레임을 읽지 못하거나(원본 "말풍선 반지 멀티프레임을
/// 불러올 수 없습니다"), 아홉 조각이 모두 있지 않거나 프레임 수가 맞지 않으면, 또는 취소되면
/// [`AppError`].
pub fn chat_balloon_ring(
    engine: &Engine,
    root: &Path,
    path: &str,
    cx: &OpContext,
) -> Result<Vec<ExportFrame>, AppError> {
    let ws = Workspace::open(root)?;
    ws.require_wz("말풍선")?;
    let located = locate(engine, &ws, path, cx)?;
    let (target, target_path) = walk(&located.root, &located.inner)
        .ok_or_else(|| AppError::not_found(format!("노드를 찾지 못했다: {path}")))?;
    let pixels = CanvasPixels::with_root(
        engine,
        Arc::clone(&located.image.archive),
        &located.root,
        Some(ws.root()),
        cx,
    );
    let mut cancelled = None;
    let mut decode = |canvas: &Node| -> Result<Option<ExportFrame>, AppError> {
        let frames = wz_image::collect_anim_frames_with(canvas, &mut |node, png| match pixels
            .decode(node, png)
        {
            Ok(decoded) => Some(decoded),
            Err(err) => {
                if err.code == ErrorCode::Cancelled {
                    cancelled.get_or_insert(err);
                }
                None
            }
        });
        Ok(frames.into_iter().next())
    };
    let parts = multi_frames(&located.root, target, &target_path, &mut decode)?;
    if let Some(err) = cancelled {
        return Err(err);
    }
    let parts = parts.ok_or_else(|| {
        AppError::invalid_input(format!(
            "말풍선 반지 멀티프레임을 불러올 수 없습니다: {path}"
        ))
    })?;
    cx.check_cancelled()?;
    merge_ring(&parts)
        .and_then(|frames| check_canvas(&frames).map(|()| frames))
        .map_err(|err| {
        AppError::invalid_input(match err {
            MergeError::MissingParts => format!(
                "필수 멀티프레임(nw, n, ne, w, c, e, sw, s, se)이 모두 있어야 합니다: {path}"
            ),
            MergeError::FrameCountMismatch => {
                format!("조각마다 프레임 수가 같아야 합니다: {path}")
            }
            MergeError::TooLarge => format!(
                "조각이 너무 떨어져 있어 합친 그림이 {MAX_SIDE}px·{MAX_PIXELS}픽셀 한도를 넘습니다: {path}"
            ),
        })
    })
}

/// 프레임을 한 캔버스로 맞춰 APNG(`gif` 가 거짓) 또는 GIF 로. 무한 반복.
///
/// # Errors
///
/// 프레임이 없거나 인코더가 실패하면 그 문장.
pub fn encode_frames(frames: &[ExportFrame], gif: bool) -> Result<(u32, u32, Vec<u8>), String> {
    if frames.is_empty() {
        return Err("프레임이 없다".into());
    }
    check_canvas(frames)
        .map_err(|_| format!("합친 캔버스가 {MAX_SIDE}px·{MAX_PIXELS}픽셀 한도를 넘는다"))?;
    let (width, height, composed) = wz_image::compose_anim_frames(frames);
    let anim: Vec<wz_image::AnimFrame<'_>> = composed
        .iter()
        .zip(frames)
        .map(|(rgba, frame)| wz_image::AnimFrame {
            width,
            height,
            rgba,
            delay_ms: frame.delay_ms,
        })
        .collect();
    let bytes = if gif {
        wz_image::encode_gif_rgba8(width, height, &anim, 0)
    } else {
        wz_image::encode_apng_rgba8(width, height, &anim, 0)
    }?;
    Ok((width, height, bytes))
}

/// `chat_balloon.ring` 입력.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChatBalloonRingInput {
    /// 데이터 루트 폴더나 WZ 파일.
    pub root: String,
    /// 번호 프레임 아래 `nw`…`se` 조각을 가진 노드의 가상 경로.
    pub path: String,
    /// `apng`(기본) 또는 `gif`.
    #[serde(default)]
    pub format: Option<String>,
}

/// `chat_balloon.ring` 출력.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ChatBalloonRingOutput {
    /// 정규화된 경로.
    pub path: String,
    /// 프레임 수.
    pub frames: usize,
    /// 캔버스 크기(모든 프레임을 덮는다).
    pub width: u32,
    pub height: u32,
    /// 프레임별 delay(ms).
    pub delays_ms: Vec<u32>,
    /// 합친 애니메이션(APNG 또는 GIF).
    pub animation: Artifact,
}

/// `chat_balloon.ring`: 말풍선 반지 아홉 조각을 한 애니메이션으로.
#[derive(Debug)]
pub struct ChatBalloonRing;

impl Operation for ChatBalloonRing {
    const NAME: &'static str = "chat_balloon.ring";
    type Input = ChatBalloonRingInput;
    type Output = ChatBalloonRingOutput;

    fn meta() -> OpMeta {
        OpMeta {
            summary: "말풍선 반지의 nw…se 멀티프레임을 원본 자리대로 겹친 애니메이션(APNG·GIF)",
            effect: Effect::ReadOnly,
            cost: Cost::Seconds,
            surfaces: Surfaces::ALL,
            needs: Needs::default(),
        }
    }

    fn run(
        engine: &Engine,
        input: ChatBalloonRingInput,
        cx: &OpContext,
    ) -> Result<ChatBalloonRingOutput, AppError> {
        let gif = match input.format.as_deref() {
            None | Some("apng") => false,
            Some("gif") => true,
            Some(other) => {
                return Err(AppError::invalid_input(format!(
                    "알 수 없는 형식이다: {other} (apng|gif)"
                )))
            }
        };
        let frames = chat_balloon_ring(engine, Path::new(&input.root), &input.path, cx)?;
        let (width, height, bytes) = encode_frames(&frames, gif).map_err(AppError::internal)?;
        let animation = if gif {
            cx.artifacts().store(&bytes, "image/gif", "gif")?
        } else {
            cx.artifacts().store(&bytes, "image/apng", "png")?
        };
        Ok(ChatBalloonRingOutput {
            path: workspace::split_path(&input.path)?.join("/"),
            frames: frames.len(),
            width,
            height,
            delays_ms: frames.iter().map(|f| f.delay_ms).collect(),
            animation,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, origin: (i32, i32), color: [u8; 4], delay: u32) -> ExportFrame {
        ExportFrame {
            width: w,
            height: h,
            rgba: color.repeat((w * h) as usize),
            origin: Vec2 {
                x: origin.0,
                y: origin.1,
            },
            delay_ms: delay,
        }
    }

    fn ring(frames: usize) -> BTreeMap<String, Vec<ExportFrame>> {
        REQUIRED_PARTS
            .iter()
            .enumerate()
            .map(|(i, key)| {
                let color = [i as u8 * 20, 0, 0, 255];
                (
                    (*key).to_string(),
                    (0..frames)
                        .map(|f| solid(14, 14, (0, 0), color, 100 + f as u32))
                        .collect(),
                )
            })
            .collect()
    }

    #[test]
    fn nine_parts_fill_a_56_by_28_grid_in_order() {
        let merged = merge_ring(&ring(2)).unwrap();
        assert_eq!(merged.len(), 2);
        let frame = &merged[0];
        assert_eq!((frame.width, frame.height), (56, 28));
        assert_eq!((frame.origin.x, frame.origin.y), (0, 0));
        assert_eq!(merged[1].delay_ms, 101, "nw 조각의 delay");
        let px = |x: usize, y: usize| frame.rgba[(y * 56 + x) * 4];
        // 원본 자리표는 w·c·e 도 y 0 에 둔다. 조각들이 같은 origin 이면 뒤에 그린 c(80)가 nw·n·w 를,
        // e(100)가 ne 를 덮는다. 아래 줄은 s(140)가 sw 를 덮고 끝은 se(160).
        assert_eq!(px(0, 0), 80);
        assert_eq!(px(14, 0), 80);
        assert_eq!(px(28, 0), 80);
        assert_eq!(px(42, 0), 100);
        assert_eq!(px(0, 14), 140);
        assert_eq!(px(14, 14), 140);
        assert_eq!(px(42, 14), 160);
    }

    #[test]
    fn head_and_arrow_take_the_middle_slots() {
        let mut parts = ring(1);
        parts.insert(
            "head".into(),
            vec![solid(14, 14, (0, 0), [250, 0, 0, 255], 0)],
        );
        parts.insert(
            "arrow".into(),
            vec![solid(14, 6, (0, -14), [251, 0, 0, 255], 0)],
        );
        let frame = &merge_ring(&parts).unwrap()[0];
        // arrow 의 origin (0,-14) 이라 왼쪽 위는 (14, 28): 아래로 늘어난다.
        assert_eq!((frame.width, frame.height), (56, 34));
        let px = |x: usize, y: usize| frame.rgba[(y * 56 + x) * 4];
        // head 는 n 대신 14 자리에 그려지지만 뒤의 c 가 덮는다(원본 순서). arrow 는 보인다.
        assert_eq!(px(14, 0), 80);
        assert_eq!(px(14, 28), 251);
    }

    #[test]
    fn missing_parts_and_uneven_frames_are_refused() {
        let mut parts = ring(1);
        parts.remove("se");
        assert_eq!(merge_ring(&parts).unwrap_err(), MergeError::MissingParts);
        let mut parts = ring(2);
        parts.get_mut("c").unwrap().pop();
        assert_eq!(
            merge_ring(&parts).unwrap_err(),
            MergeError::FrameCountMismatch
        );
    }

    #[test]
    fn far_apart_origins_are_refused_without_allocating() {
        let mut parts = ring(1);
        for (key, frames) in &mut parts {
            let x = if key == "nw" { i32::MIN } else { i32::MAX };
            frames[0] = solid(1, 1, (x, 0), [1, 0, 0, 255], 0);
        }
        assert_eq!(merge_ring(&parts).unwrap_err(), MergeError::TooLarge);
        let mut parts = ring(1);
        parts.get_mut("se").unwrap()[0] = solid(1, 1, (-(MAX_SIDE as i32), 0), [1, 0, 0, 255], 0);
        assert_eq!(merge_ring(&parts).unwrap_err(), MergeError::TooLarge);
    }

    #[test]
    fn frames_that_move_far_apart_are_refused_as_one_canvas() {
        let near = solid(14, 14, (1_000_000_000, 0), [1, 0, 0, 255], 0);
        let far = solid(14, 14, (-1_000_000_000, 0), [1, 0, 0, 255], 0);
        assert_eq!(check_canvas(std::slice::from_ref(&near)), Ok(()));
        assert_eq!(
            check_canvas(&[near.clone(), far.clone()]),
            Err(MergeError::TooLarge)
        );
        assert!(encode_frames(&[near, far], false).is_err());
    }
}
