//! `WzComparerR2.Common/Animation` 의 **비-GPU 데이터 모델**.
//!
//! 원본 `Frame`/`FrameAnimationData`/`MultiFrameAnimationData` 는
//! `Microsoft.Xna.Framework.Graphics` 의 `Texture2D`/`GraphicsDevice` 에 묶여
//! 있다. 이 모듈은 `loadTexture=false` 경로, 즉 **노드 파싱과 기하**만 옮긴다.
//!
//! # 원본과의 차이
//!
//! | 항목 | 원본 | 여기 |
//! |---|---|---|
//! | 프레임 사각형 | `Texture` 가 없으면 `Rectangle.Empty` | PNG 디스크립터 크기를 쓴다 (GPU 경로와 동일) |
//! | `blend` | `Frame.CreateFromNode` 는 읽지 않는다 (`MapRender.LoadFrame` 만 읽음) | 필드는 유지하되 기본 `false`. `read_blend` 옵션으로 켤 수 있다 |
//! | UOL 순환 | 무한 루프 | 방문 집합으로 끊는다 (원본 결함 방어) |
//!
//! `pages` 는 [`PngRef::pages`] 에 그대로 보존한다. 픽셀 디코딩은 범위 밖이다.

use std::collections::HashSet;

use wz_core::image::{ImageValue, Node as WzNode, PngRef, Vec2};

use crate::arena::Arena;
use crate::node::{NodeId, NodeValue};
use crate::resolve::handle_uol;

/// `Frame.Rectangle` 대응 사각형.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FrameRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl FrameRect {
    pub const EMPTY: Self = Self {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
    };

    pub fn right(self) -> i32 {
        self.x + self.width
    }

    pub fn bottom(self) -> i32 {
        self.y + self.height
    }

    /// `System.Drawing.Rectangle.Union`.
    pub fn union(self, other: Self) -> Self {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let right = self.right().max(other.right());
        let bottom = self.bottom().max(other.bottom());
        Self {
            x,
            y,
            width: right - x,
            height: bottom - y,
        }
    }
}

/// 단일 애니메이션 프레임 (`Animation.Frame` 의 비-GPU 부분).
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// 링크가 해석된 최종 PNG 디스크립터.
    pub png: Option<PngRef>,
    /// 원본 `Frame.Page`. `Frame.CreateFromNode` 는 설정하지 않는다.
    pub page: i32,
    pub origin: Vec2,
    pub z: i32,
    /// 항상 `> 0` (`0` 이면 120으로 대체).
    pub delay: i32,
    pub a0: i32,
    pub a1: i32,
    pub blend: bool,
    pub lt: Vec2,
    pub rb: Vec2,
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            png: None,
            page: 0,
            origin: Vec2::default(),
            z: 0,
            delay: 0,
            a0: 255,
            a1: 255,
            blend: false,
            lt: Vec2::default(),
            rb: Vec2::default(),
        }
    }
}

impl Frame {
    pub fn new(png: Option<PngRef>) -> Self {
        Self {
            png,
            ..Self::default()
        }
    }

    /// `Frame.Rectangle`. 텍스처 대신 PNG 디스크립터 크기를 쓴다.
    pub fn rectangle(&self) -> FrameRect {
        match &self.png {
            Some(png) => FrameRect {
                x: -self.origin.x,
                y: -self.origin.y,
                width: png.width,
                height: png.height,
            },
            None => FrameRect::EMPTY,
        }
    }
}

/// `FrameAnimationCreatingOptions` (사용되는 플래그만).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FrameAnimationOptions {
    /// 자식 이름 `0`, `1`, ... 대신 **모든 자식**을 프레임으로 본다.
    pub scan_all_children_frames: bool,
    /// `MapRender.LoadFrame` 처럼 `blend` 를 읽는다.
    ///
    /// 원본 `Common/Animation/Frame.cs` 는 이 값을 읽지 않으므로 기본은 `false`.
    pub read_blend: bool,
}

/// `FrameAnimationData`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrameAnimationData {
    pub frames: Vec<Frame>,
}

impl FrameAnimationData {
    /// `FrameAnimationData.GetBound` — 모든 프레임 사각형의 합집합.
    pub fn get_bound(&self) -> FrameRect {
        let mut bound: Option<FrameRect> = None;
        for frame in &self.frames {
            let rect = frame.rectangle();
            bound = Some(match bound {
                Some(b) => b.union(rect),
                None => rect,
            });
        }
        bound.unwrap_or(FrameRect::EMPTY)
    }

    /// `FrameAnimationData.CreateFromNode`.
    ///
    /// `find` 는 `source`/`_outlink` 의 전역 경로 조회다. 원본에서
    /// `PluginManager.FindWz` 에 해당하며, `None` 이면 `_inlink` 만 해석된다.
    pub fn create_from_node(
        arena: &Arena,
        node: NodeId,
        options: FrameAnimationOptions,
        find: Option<&dyn FindNodeFunction>,
    ) -> Option<Self> {
        let mut anime = Self::default();
        if options.scan_all_children_frames {
            for &frame_node in arena.children(node) {
                if let Some(frame) = Frame::create_from_node(arena, frame_node, options, find) {
                    anime.frames.push(frame);
                }
            }
        } else {
            for i in 0_i32.. {
                let Some(frame_node) = arena.find_child(node, &i.to_string()) else {
                    break;
                };
                if arena.value(frame_node).is_none() {
                    break;
                }
                let Some(frame) = Frame::create_from_node(arena, frame_node, options, find) else {
                    break;
                };
                anime.frames.push(frame);
            }
        }
        (!anime.frames.is_empty()).then_some(anime)
    }

    /// `FrameAnimationData.CreateFromPngNode`.
    pub fn create_from_png_node(
        arena: &Arena,
        node: NodeId,
        options: FrameAnimationOptions,
        find: Option<&dyn FindNodeFunction>,
    ) -> Option<Self> {
        arena.value(node)?;
        let frame = Frame::create_from_node(arena, node, options, find)?;
        Some(Self {
            frames: vec![frame],
        })
    }
}

impl Frame {
    /// `Frame.CreateFromNode` 의 비-GPU 경로.
    ///
    /// `loadTexture` 는 원본 시그니처와의 대응만 남긴다 — 여기서는 항상
    /// 디스크립터만 만든다.
    pub fn create_from_node(
        arena: &Arena,
        node: NodeId,
        options: FrameAnimationOptions,
        find: Option<&dyn FindNodeFunction>,
    ) -> Option<Self> {
        let node = resolve_uol_chain(arena, node)?;
        let NodeValue::Canvas(own_png) = arena.value(node)? else {
            return None;
        };

        let linked = linked_source_node(arena, node, find);
        let png = linked
            .and_then(|id| match arena.value(id)? {
                NodeValue::Canvas(png) => Some(png.clone()),
                _ => None,
            })
            .unwrap_or_else(|| own_png.clone());

        let mut frame = Self::new(Some(png));
        let read_blend = options.read_blend;

        for_each_property(arena, node, |name, value| match name {
            "origin" => {
                if let Some(v) = value.as_vec2() {
                    frame.origin = v;
                }
            }
            "lt" => {
                if let Some(v) = value.as_vec2() {
                    frame.lt = v;
                }
            }
            "rb" => {
                if let Some(v) = value.as_vec2() {
                    frame.rb = v;
                }
            }
            "delay" => frame.delay = value.as_i32(0).abs(),
            "z" => frame.z = value.as_i32(0),
            "a0" => frame.a0 = value.as_i32(0),
            "a1" => frame.a1 = value.as_i32(0),
            "blend" if read_blend => frame.blend = value.as_i32(0) != 0,
            _ => {}
        });

        if frame.delay == 0 {
            frame.delay = 120;
        }
        Some(frame)
    }
}

/// 전역 경로 조회 (`GlobalFindNodeFunction`).
pub trait FindNodeFunction {
    fn find_node(&self, path: &str) -> Option<NodeId>;
}

impl<F> FindNodeFunction for F
where
    F: Fn(&str) -> Option<NodeId>,
{
    fn find_node(&self, path: &str) -> Option<NodeId> {
        self(path)
    }
}

/// arena 하나를 `FindNodeFunction` 으로 감싼다.
///
/// `FindNodeByPath(extractImage: true)` 처럼 매 세그먼트 뒤에 `.img` 경계를
/// 내려간다.
#[derive(Clone, Copy)]
pub struct ArenaFind<'a> {
    pub arena: &'a Arena,
    pub root: NodeId,
}

impl ArenaFind<'_> {
    pub fn find(&self, path: &str) -> Option<NodeId> {
        find_path_descending(self.arena, self.root, path)
    }
}

impl FindNodeFunction for ArenaFind<'_> {
    fn find_node(&self, path: &str) -> Option<NodeId> {
        self.find(path)
    }
}

/// `/` 구분 경로를 따라가며 각 단계에서 `.img` 를 내려간다.
pub fn find_path_descending(arena: &Arena, root: NodeId, path: &str) -> Option<NodeId> {
    let mut cur = root;
    for seg in path.split(['/', '\\']) {
        if seg.is_empty() {
            continue;
        }
        cur = arena.find_child(cur, seg)?;
        cur = arena.descend_image(cur);
    }
    Some(cur)
}

/// `_inlink` — 현재 이미지 **안에서** 경로를 찾는다.
///
/// 원본은 `path.Split('/')` 결과를 그대로 `FindNodeByPath` 에 넘기므로 빈
/// 세그먼트를 건너뛰지 않는다. 전역 경로 조회(`find_path_descending`)와 다르다.
pub fn find_in_image(arena: &Arena, node: NodeId, path: &str) -> Option<NodeId> {
    let mut root = node;
    while !arena.is_image_root(root) {
        root = arena.parent(root)?;
    }
    let mut cur = root;
    for seg in path.split('/') {
        cur = arena.find_child(cur, seg)?;
        cur = arena.descend_image(cur);
    }
    Some(cur)
}

/// `Wz_NodeExtension2.GetLinkedSourceNode`.
fn linked_source_node(
    arena: &Arena,
    node: NodeId,
    find: Option<&dyn FindNodeFunction>,
) -> Option<NodeId> {
    if let Some(path) = property_value(arena, node, "source").and_then(|v| v.as_string()) {
        if !path.is_empty() {
            return find?.find_node(&path);
        }
    }
    if let Some(path) = property_value(arena, node, "_inlink").and_then(|v| v.as_string()) {
        if !path.is_empty() {
            return find_in_image(arena, node, &path);
        }
    }
    if let Some(path) = property_value(arena, node, "_outlink").and_then(|v| v.as_string()) {
        if !path.is_empty() {
            return find?.find_node(&path);
        }
    }
    Some(node)
}

/// UOL 체인을 끝까지 푼다. 원본은 순환 시 멈추지 않는다.
fn resolve_uol_chain(arena: &Arena, node: NodeId) -> Option<NodeId> {
    let mut cur = node;
    let mut seen = HashSet::new();
    while matches!(arena.value(cur), Some(NodeValue::Uol(_))) {
        if !seen.insert(cur) {
            return None;
        }
        cur = handle_uol(arena, cur)?;
    }
    Some(cur)
}

/// Canvas mini property 와 실제 자식을 **원본 순서**(mini 먼저)로 방문한다.
fn for_each_property(arena: &Arena, node: NodeId, mut f: impl FnMut(&str, PropValue<'_>)) {
    if let Some(NodeValue::Canvas(png)) = arena.value(node) {
        if let Some(sub) = &png.sub_property {
            for ch in &sub.children {
                if let Some(value) = &ch.value {
                    f(ch.name.as_ref(), PropValue::Mini(value));
                }
            }
        }
    }
    for &child in arena.children(node) {
        if let Some(value) = arena.value(child) {
            f(arena.name(child).unwrap_or(""), PropValue::Arena(value));
        }
    }
}

/// `Wz_Node.Nodes[name]` — 마지막 매치.
fn property_value<'a>(arena: &'a Arena, node: NodeId, name: &str) -> Option<PropValue<'a>> {
    // 실제 자식이 mini property 보다 뒤에 오므로 역순으로 먼저 본다.
    for &child in arena.children(node).iter().rev() {
        if arena.name(child) == Some(name) {
            if let Some(value) = arena.value(child) {
                return Some(PropValue::Arena(value));
            }
        }
    }
    if let Some(NodeValue::Canvas(png)) = arena.value(node) {
        if let Some(sub) = &png.sub_property {
            for ch in sub.children.iter().rev() {
                if ch.name.as_ref() == name {
                    if let Some(value) = &ch.value {
                        return Some(PropValue::Mini(value));
                    }
                }
            }
        }
    }
    None
}

/// arena 값과 Canvas mini property 값을 함께 다루기 위한 얇은 래퍼.
#[derive(Clone, Copy)]
enum PropValue<'a> {
    Arena(&'a NodeValue),
    Mini(&'a ImageValue),
}

impl PropValue<'_> {
    fn as_i32(self, default: i32) -> i32 {
        match self {
            Self::Arena(value) => node_value_i32(value).unwrap_or(default),
            Self::Mini(value) => image_value_i32(value).unwrap_or(default),
        }
    }

    fn as_vec2(self) -> Option<Vec2> {
        match self {
            Self::Arena(NodeValue::Vector(v)) => Some(*v),
            Self::Mini(ImageValue::Vector(v)) => Some(*v),
            _ => None,
        }
    }

    fn as_string(self) -> Option<String> {
        match self {
            Self::Arena(NodeValue::Str(s) | NodeValue::Uol(s)) => Some(s.to_string()),
            Self::Mini(ImageValue::Str(s) | ImageValue::Uol(s)) => Some(s.to_string()),
            Self::Arena(value) => crate::query::node_value_to_string(Some(value)),
            Self::Mini(ImageValue::Int(v)) => Some(v.to_string()),
            Self::Mini(ImageValue::Short(v)) => Some(v.to_string()),
            Self::Mini(ImageValue::Long(v)) => Some(v.to_string()),
            Self::Mini(ImageValue::Uint(v)) => Some(v.to_string()),
            Self::Mini(ImageValue::Bool(v)) => Some(v.to_string()),
            _ => None,
        }
    }
}

fn node_value_i32(value: &NodeValue) -> Option<i32> {
    Some(match value {
        NodeValue::Short(v) => i32::from(*v),
        NodeValue::Int(v) => *v,
        NodeValue::Long(v) => i32::try_from(*v).ok()?,
        NodeValue::Uint(v) => *v as i32,
        NodeValue::Float(v) => round_to_i32(f64::from(*v))?,
        NodeValue::Double(v) => round_to_i32(*v)?,
        NodeValue::Bool(v) => i32::from(*v),
        NodeValue::Str(s) | NodeValue::Uol(s) => s.trim().parse().ok()?,
        _ => return None,
    })
}

fn image_value_i32(value: &ImageValue) -> Option<i32> {
    Some(match value {
        ImageValue::Short(v) => i32::from(*v),
        ImageValue::Int(v) => *v,
        ImageValue::Long(v) => i32::try_from(*v).ok()?,
        ImageValue::Uint(v) => *v as i32,
        ImageValue::Float(v) => round_to_i32(f64::from(*v))?,
        ImageValue::Double(v) => round_to_i32(*v)?,
        ImageValue::Bool(v) => i32::from(*v),
        ImageValue::Str(s) | ImageValue::Uol(s) => s.trim().parse().ok()?,
        _ => return None,
    })
}

/// `Convert.ToInt32(double)` — 은행가 반올림.
fn round_to_i32(value: f64) -> Option<i32> {
    let rounded = value.round_ties_even();
    (rounded.is_finite() && rounded >= f64::from(i32::MIN) && rounded <= f64::from(i32::MAX))
        .then_some(rounded as i32)
}

/// `MultiFrameAnimationData`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MultiFrameAnimationData {
    /// 삽입 순서를 보존한다 (`Dictionary.Keys` 순서).
    frames: Vec<(String, Vec<Frame>)>,
}

impl MultiFrameAnimationData {
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.frames.iter().map(|(name, _)| name.as_str())
    }

    pub fn get(&self, name: &str) -> Option<&[Frame]> {
        self.frames
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, frames)| frames.as_slice())
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// `GetBound(aniName)` — 이름이 없으면 빈 사각형.
    pub fn get_bound(&self, animation: &str) -> FrameRect {
        let Some(frames) = self.get(animation) else {
            return FrameRect::EMPTY;
        };
        let mut bound: Option<FrameRect> = None;
        for frame in frames {
            let rect = frame.rectangle();
            bound = Some(match bound {
                Some(b) => b.union(rect),
                None => rect,
            });
        }
        bound.unwrap_or(FrameRect::EMPTY)
    }

    /// `MultiFrameAnimationData.CreateFromNode`.
    ///
    /// 원본은 `loadTexture` 인자가 없어 항상 텍스처를 만든다. Rust 쪽은
    /// 디스크립터만 다루므로 `loadTexture=false` 와 동일하다.
    pub fn create_from_node(
        arena: &Arena,
        node: NodeId,
        options: FrameAnimationOptions,
        find: Option<&dyn FindNodeFunction>,
    ) -> Option<Self> {
        let mut anime = Self::default();
        for i in 0_i32.. {
            let Some(frame_node) = arena.find_child(node, &i.to_string()) else {
                break;
            };
            let frame_node = resolve_uol_chain(arena, frame_node)?;

            let delay = property_value(arena, frame_node, "delay")
                .map(|v| v.as_i32(120).abs())
                .unwrap_or(120);
            let mut count = 0usize;

            for &child in arena.children(frame_node) {
                let Some(mut frame) = Frame::create_from_node(arena, child, options, find) else {
                    continue;
                };
                frame.delay = delay;
                let name = arena.name(child).unwrap_or("").to_string();
                if !anime.frames.iter().any(|(key, _)| key == &name) {
                    if i != 0 {
                        return None;
                    }
                    anime.frames.push((name.clone(), Vec::new()));
                }
                anime
                    .frames
                    .iter_mut()
                    .find(|(key, _)| key == &name)
                    .expect("방금 확인한 키")
                    .1
                    .push(frame);
                count += 1;
            }

            if anime.frames.len() != count {
                return None;
            }
        }
        (!anime.frames.is_empty()).then_some(anime)
    }

    /// `MultiFrameAnimationData.CreateListFromNode`.
    pub fn create_list_from_node(
        arena: &Arena,
        node: NodeId,
        _find: Option<&dyn FindNodeFunction>,
    ) -> Option<Vec<String>> {
        let mut names: Vec<String> = Vec::new();
        for i in 0_i32.. {
            let Some(frame_node) = arena.find_child(node, &i.to_string()) else {
                break;
            };
            let frame_node = resolve_uol_chain(arena, frame_node)?;
            for &child in arena.children(frame_node) {
                let name = arena.name(child).unwrap_or("");
                if !names.iter().any(|n| n == name)
                    && matches!(arena.value(child), Some(NodeValue::Canvas(_)))
                {
                    if i != 0 {
                        return None;
                    }
                    names.push(name.to_string());
                }
            }
        }
        Some(names)
    }
}

/// `FrameAnimator` 의 타임라인 상태 (텍스처 제외).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameAnimatorState {
    pub length: i32,
    pub time_offset: i32,
    pub index: usize,
    pub progress: f32,
}

impl FrameAnimatorState {
    /// `FrameAnimator.Update` — 경과 시간을 누적하고 프레임을 고른다.
    pub fn update(&mut self, timeline: &[i32], elapsed_ms: i32) {
        if self.length <= 0 {
            self.time_offset = 0;
        } else {
            self.time_offset += elapsed_ms;
            self.time_offset %= self.length;
        }
        let (index, progress) =
            crate::common_controls::get_process_from_timeline(timeline, self.time_offset)
                .unwrap_or((0, 0.0));
        self.index = index;
        self.progress = progress;
    }

    /// `FrameAnimator.Reset`.
    pub fn reset(&mut self, timeline: &[i32]) {
        self.time_offset = 0;
        let (index, progress) =
            crate::common_controls::get_process_from_timeline(timeline, 0).unwrap_or((0, 0.0));
        self.index = index;
        self.progress = progress;
    }

    /// `FrameAnimator.GetKeyFrames` — `(길이, a0 != a1)`.
    pub fn key_frames(frames: &[Frame]) -> Vec<(i32, bool)> {
        frames.iter().map(|f| (f.delay, f.a0 != f.a1)).collect()
    }
}

/// `FrameAnimator` 구성 — 타임라인/길이/초기 프레임.
pub fn frame_animator(frames: &[Frame]) -> (Vec<i32>, FrameAnimatorState) {
    let delays: Vec<i32> = frames.iter().map(|f| f.delay).collect();
    let timeline = crate::common_controls::create_timeline(&delays);
    let length = *timeline.last().unwrap_or(&0);
    let mut state = FrameAnimatorState {
        length,
        time_offset: 0,
        index: 0,
        progress: 0.0,
    };
    state.reset(&timeline);
    (timeline, state)
}

/// `MultiFrameAnimator` — 여러 애니메이션 이름을 전환하며 재생하는 순수 상태 머신.
///
/// 원본 `WzComparerR2.Animation/MultiFrameAnimator.cs` 대응.
#[derive(Debug, Clone)]
pub struct MultiFrameAnimator {
    pub data: MultiFrameAnimationData,
    pub animations: Vec<String>,
    pub selected_index: isize,
    pub time_offset: i32,
    pub length: i32,
    pub timeline: Vec<i32>,
    pub current_frame: Option<Frame>,
}

impl MultiFrameAnimator {
    pub fn new(data: MultiFrameAnimationData) -> Self {
        let animations: Vec<String> = data.keys().map(|s| s.to_string()).collect();
        let selected_index = if animations.is_empty() { -1 } else { 0 };
        let mut me = Self {
            data,
            animations,
            selected_index,
            time_offset: 0,
            length: 0,
            timeline: vec![0],
            current_frame: None,
        };
        me.rebuild_timeline();
        me.update_frame();
        me
    }

    pub fn selected_animation_name(&self) -> Option<&str> {
        if self.selected_index >= 0 {
            self.animations
                .get(self.selected_index as usize)
                .map(|s| s.as_str())
        } else {
            None
        }
    }

    pub fn select_index(&mut self, idx: isize) {
        self.selected_index = if idx >= 0 && (idx as usize) < self.animations.len() {
            idx
        } else {
            -1
        };
        self.time_offset = 0;
        self.rebuild_timeline();
        self.update_frame();
    }

    pub fn select_name(&mut self, name: Option<&str>) {
        let idx = name
            .and_then(|n| self.animations.iter().position(|a| a == n))
            .map(|i| i as isize)
            .unwrap_or(-1);
        self.select_index(idx);
    }

    fn rebuild_timeline(&mut self) {
        let delays: Vec<i32> = self
            .selected_animation_name()
            .and_then(|n| self.data.get(n))
            .map(|frames| frames.iter().map(|f| f.delay).collect())
            .unwrap_or_default();
        self.timeline = crate::common_controls::create_timeline(&delays);
        self.length = *self.timeline.last().unwrap_or(&0);
    }

    pub fn update(&mut self, elapsed_ms: i32) {
        if self.length <= 0 {
            self.time_offset = 0;
        } else {
            self.time_offset = (self.time_offset + elapsed_ms) % self.length;
        }
        self.update_frame();
    }

    pub fn reset(&mut self) {
        self.time_offset = 0;
        self.update_frame();
    }

    pub fn measure(&self) -> FrameRect {
        self.current_frame
            .as_ref()
            .map(|f| f.rectangle())
            .unwrap_or(FrameRect::EMPTY)
    }

    fn update_frame(&mut self) {
        let Some(name) = self.selected_animation_name().map(|s| s.to_string()) else {
            self.current_frame = None;
            return;
        };
        let Some(frames) = self.data.get(&name) else {
            self.current_frame = None;
            return;
        };
        if frames.is_empty() {
            self.current_frame = None;
            return;
        }
        let (idx, progress) =
            crate::common_controls::get_process_from_timeline(&self.timeline, self.time_offset)
                .unwrap_or((0, 0.0));
        let f = &frames[idx.min(frames.len() - 1)];
        let mut out = f.clone();
        out.a0 = ((f.a0 as f32) + ((f.a1 - f.a0) as f32) * progress) as i32;
        self.current_frame = Some(out);
    }
}

/// `Frame.LT`/`RB` 를 풀 노드 크기로 본 히트박스 (`lt`~`rb`).
pub fn frame_hitbox(frame: &Frame) -> FrameRect {
    let width = -frame.lt.x + frame.rb.x;
    let height = -frame.lt.y + frame.rb.y;
    FrameRect {
        x: frame.lt.x,
        y: frame.lt.y,
        width,
        height,
    }
}

/// `WzNode` 를 arena 에 넣는 편의 함수 (합성 fixture 용).
pub fn arena_from_nodes(nodes: &[WzNode]) -> (Arena, NodeId) {
    let mut arena = Arena::with_root("");
    let root = arena.root();
    for node in nodes {
        arena.ingest(root, node);
    }
    (arena, root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn node(name: &str, value: Option<ImageValue>) -> WzNode {
        WzNode {
            name: Arc::from(name),
            value,
            children: Vec::new(),
        }
    }

    fn png(w: i32, h: i32) -> ImageValue {
        ImageValue::Png(PngRef {
            width: w,
            height: h,
            format: 1,
            scale: 0,
            pages: 0,
            unknown1: 0,
            data_len: 0,
            offset: 0,
            sub_property: None,
        })
    }

    fn canvas(name: &str, w: i32, h: i32, props: Vec<WzNode>) -> WzNode {
        let mut n = node(name, Some(png(w, h)));
        n.children = props;
        n
    }

    #[test]
    fn rect_union_matches_system_drawing() {
        let a = FrameRect {
            x: -5,
            y: -10,
            width: 8,
            height: 12,
        };
        let b = FrameRect {
            x: 0,
            y: -3,
            width: 20,
            height: 4,
        };
        assert_eq!(
            a.union(b),
            FrameRect {
                x: -5,
                y: -10,
                width: 25,
                height: 12
            }
        );
        assert_eq!(FrameRect::EMPTY.union(a), a);
    }

    #[test]
    fn frame_reads_properties_and_default_delay() {
        let mut frame_node = canvas(
            "0",
            10,
            20,
            vec![
                node("origin", Some(ImageValue::Vector(Vec2 { x: 3, y: 4 }))),
                node("z", Some(ImageValue::Str(Arc::from("body")))),
                node("delay", Some(ImageValue::Int(-50))),
                node("a0", Some(ImageValue::Int(100))),
                node("lt", Some(ImageValue::Vector(Vec2 { x: -1, y: -2 }))),
                node("rb", Some(ImageValue::Vector(Vec2 { x: 9, y: 8 }))),
            ],
        );
        // `z` 는 문자열이라 정수 변환 실패 -> 0.
        frame_node.name = Arc::from("frame");
        let (arena, root) = arena_from_nodes(&[frame_node]);
        let frame = Frame::create_from_node(
            &arena,
            arena.find_child(root, "frame").unwrap(),
            FrameAnimationOptions::default(),
            None,
        )
        .unwrap();
        assert_eq!(frame.delay, 50);
        assert_eq!(frame.origin, Vec2 { x: 3, y: 4 });
        assert_eq!(frame.z, 0);
        assert_eq!(frame.a0, 100);
        assert_eq!(frame.a1, 255);
        assert_eq!(
            frame.rectangle(),
            FrameRect {
                x: -3,
                y: -4,
                width: 10,
                height: 20
            }
        );
        assert_eq!(
            frame_hitbox(&frame),
            FrameRect {
                x: -1,
                y: -2,
                width: 10,
                height: 10
            }
        );
    }

    #[test]
    fn missing_delay_becomes_120() {
        let f = canvas("f", 1, 1, vec![]);
        let (arena, root) = arena_from_nodes(&[f]);
        let frame = Frame::create_from_node(
            &arena,
            arena.find_child(root, "f").unwrap(),
            FrameAnimationOptions::default(),
            None,
        )
        .unwrap();
        assert_eq!(frame.delay, 120);
        assert_eq!((frame.a0, frame.a1), (255, 255));
    }

    #[test]
    fn animation_ordinal_stops_at_missing_or_non_frame() {
        let frames = vec![
            canvas("0", 4, 5, vec![]),
            canvas("1", 6, 7, vec![]),
            node("2", None),
        ];
        let mut root_node = node("root", None);
        root_node.children = frames;
        let (arena, root) = arena_from_nodes(&[root_node]);
        let anime = FrameAnimationData::create_from_node(
            &arena,
            arena.find_child(root, "root").unwrap(),
            FrameAnimationOptions::default(),
            None,
        )
        .unwrap();
        assert_eq!(anime.frames.len(), 2);
        assert_eq!(
            anime.get_bound(),
            FrameRect {
                x: 0,
                y: 0,
                width: 6,
                height: 7
            }
        );
    }

    fn canvas_with_link(name: &str, w: i32, h: i32, link_name: &str, link: &str) -> WzNode {
        let sub = WzNode {
            name: Arc::from("sub"),
            value: None,
            children: vec![node(link_name, Some(ImageValue::Str(Arc::from(link))))],
        };
        node(
            name,
            Some(ImageValue::Png(PngRef {
                width: w,
                height: h,
                format: 1,
                scale: 0,
                pages: 0,
                unknown1: 0,
                data_len: 0,
                offset: 0,
                sub_property: Some(Arc::new(sub)),
            })),
        )
    }

    #[test]
    fn inlink_resolves_inside_same_image() {
        let mut image = node("imgroot", None);
        image.children = vec![
            canvas_with_link("frame", 10, 10, "_inlink", "target"),
            canvas("target", 20, 30, vec![]),
        ];
        let mut arena = Arena::with_root("");
        let root = arena.root();
        let image_root = arena.ingest_image(root, &image);
        let frame_node = arena.find_child(image_root, "frame").unwrap();
        let frame =
            Frame::create_from_node(&arena, frame_node, FrameAnimationOptions::default(), None)
                .unwrap();
        assert_eq!(frame.png.as_ref().unwrap().width, 20);
        assert_eq!(frame.png.as_ref().unwrap().height, 30);
    }

    #[test]
    fn source_and_outlink_use_global_find() {
        for link_name in ["source", "_outlink"] {
            let mut image = node("imgroot", None);
            image.children = vec![canvas_with_link("frame", 10, 10, link_name, "Other/target")];
            let mut arena = Arena::with_root("");
            let root = arena.root();
            let image_root = arena.ingest_image(root, &image);

            let mut other = node("Other", None);
            other.children = vec![canvas("target", 44, 55, vec![])];
            arena.ingest(root, &other);
            let target = arena
                .find_child(root, "Other")
                .and_then(|other| arena.find_child(other, "target"))
                .unwrap();

            let find = |path: &str| (path == "Other/target").then_some(target);
            let frame_node = arena.find_child(image_root, "frame").unwrap();
            let frame = Frame::create_from_node(
                &arena,
                frame_node,
                FrameAnimationOptions::default(),
                Some(&find),
            )
            .unwrap();
            assert_eq!(frame.png.as_ref().unwrap().width, 44, "{link_name}");
            assert_eq!(frame.png.as_ref().unwrap().height, 55, "{link_name}");
        }
    }

    #[test]
    fn multi_frame_groups_names_and_applies_delay() {
        let mut anime = node("anime", None);
        anime.children = vec![
            {
                let mut idx = node("0", None);
                idx.children = vec![
                    canvas("walk", 4, 5, vec![]),
                    node("delay", Some(ImageValue::Int(70))),
                ];
                idx
            },
            {
                let mut idx = node("1", None);
                idx.children = vec![
                    canvas("walk", 6, 7, vec![]),
                    node("delay", Some(ImageValue::Int(30))),
                ];
                idx
            },
        ];
        let (arena, root) = arena_from_nodes(&[anime]);
        let node = arena.find_child(root, "anime").unwrap();
        let data = MultiFrameAnimationData::create_from_node(
            &arena,
            node,
            FrameAnimationOptions::default(),
            None,
        )
        .unwrap();
        assert_eq!(data.keys().collect::<Vec<_>>(), vec!["walk"]);
        assert_eq!(data.get("walk").unwrap().len(), 2);
        assert_eq!(data.get("walk").unwrap()[0].delay, 70);
        assert_eq!(data.get("walk").unwrap()[1].delay, 30);
        assert_eq!(
            data.get_bound("walk"),
            FrameRect {
                x: 0,
                y: 0,
                width: 6,
                height: 7
            }
        );
        // `CreateListFromNode` 는 직접 Canvas 이름만.
        assert_eq!(
            MultiFrameAnimationData::create_list_from_node(&arena, node, None),
            Some(vec!["walk".to_string()])
        );
    }

    #[test]
    fn multi_frame_rejects_new_name_after_first_index() {
        let mut anime = node("anime", None);
        anime.children = vec![
            {
                let mut idx = node("0", None);
                idx.children = vec![canvas("walk", 4, 5, vec![])];
                idx
            },
            {
                let mut idx = node("1", None);
                idx.children = vec![canvas("walk", 4, 5, vec![]), canvas("run", 8, 9, vec![])];
                idx
            },
        ];
        let (arena, root) = arena_from_nodes(&[anime]);
        let node = arena.find_child(root, "anime").unwrap();
        assert_eq!(
            MultiFrameAnimationData::create_from_node(
                &arena,
                node,
                FrameAnimationOptions::default(),
                None
            ),
            None
        );
    }

    #[test]
    fn scan_all_and_png_node_modes() {
        let mut root_node = node("root", None);
        root_node.children = vec![canvas("body", 3, 4, vec![]), canvas("arm", 5, 6, vec![])];
        let (arena, root) = arena_from_nodes(&[root_node]);
        let node = arena.find_child(root, "root").unwrap();

        // 기본 ordinal 모드는 `0`,`1`,... 이 없어 None.
        assert_eq!(
            FrameAnimationData::create_from_node(
                &arena,
                node,
                FrameAnimationOptions::default(),
                None
            ),
            None
        );
        let anime = FrameAnimationData::create_from_node(
            &arena,
            node,
            FrameAnimationOptions {
                scan_all_children_frames: true,
                read_blend: false,
            },
            None,
        )
        .unwrap();
        assert_eq!(anime.frames.len(), 2);
        assert_eq!(
            anime.get_bound(),
            FrameRect {
                x: 0,
                y: 0,
                width: 5,
                height: 6
            }
        );

        // `CreateFromPngNode` 는 노드 하나를 단일 프레임으로.
        let body = arena.find_child(root, "root").unwrap();
        let body = arena.find_child(body, "body").unwrap();
        let single = FrameAnimationData::create_from_png_node(
            &arena,
            body,
            FrameAnimationOptions::default(),
            None,
        )
        .unwrap();
        assert_eq!(single.frames.len(), 1);
        assert_eq!(single.frames[0].rectangle().width, 3);
    }

    #[test]
    fn animator_timeline_wraps() {
        let frames: Vec<Frame> = (0..3)
            .map(|_| Frame {
                delay: 100,
                ..Frame::default()
            })
            .collect();
        let (timeline, mut state) = frame_animator(&frames);
        assert_eq!(timeline, vec![0, 100, 200, 300]);
        assert_eq!(state.length, 300);
        state.update(&timeline, 150);
        assert_eq!((state.time_offset, state.index), (150, 1));
        state.update(&timeline, 250);
        assert_eq!((state.time_offset, state.index), (100, 1));
    }
}
