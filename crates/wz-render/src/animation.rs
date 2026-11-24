//! MapleStory WZ animation timeline, frame sequences, and playback controller.

use std::collections::HashMap;

use wz_core::node::{NodeId, Value, Vec2};
use wz_core::tree::Tree;

use crate::atlas::AtlasRegion;
use crate::error::{RenderError, Result};
use crate::origin::Origin;

/// Loop behavior of an animation clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LoopMode {
    /// Repeats indefinitely from the beginning.
    #[default]
    Loop,
    /// Plays once and holds on the final frame.
    Once,
    /// Bounces back and forth (e.g. 0 -> 1 -> 2 -> 1 -> 0).
    PingPong,
}

/// A single frame in an animation sequence.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationFrame {
    pub frame_index: usize,
    /// Frame duration in milliseconds (MapleStory default is 100ms if unspecified).
    pub delay_ms: u32,
    /// Origin coordinate of the frame sprite.
    pub origin: Origin,
    /// Optional Z-map layer name (e.g. "body", "arm", "hairOverHead").
    pub z_layer: Option<String>,
    /// Modular attachment anchor vectors (e.g. "navel", "neck", "hand").
    pub anchors: HashMap<String, Vec2>,
    /// Frame canvas width in pixels.
    pub width: u32,
    /// Frame canvas height in pixels.
    pub height: u32,
    /// Optional atlas allocation region if already packed.
    pub atlas_region: Option<AtlasRegion>,
}

impl AnimationFrame {
    pub const DEFAULT_DELAY_MS: u32 = 100;

    /// Create a new animation frame.
    pub fn new(frame_index: usize, delay_ms: u32, origin: Origin, width: u32, height: u32) -> Self {
        Self {
            frame_index,
            delay_ms: if delay_ms == 0 {
                Self::DEFAULT_DELAY_MS
            } else {
                delay_ms
            },
            origin,
            z_layer: None,
            anchors: HashMap::new(),
            width,
            height,
            atlas_region: None,
        }
    }
}

/// An animation sequence containing ordered frames and playback parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationClip {
    pub name: String,
    pub frames: Vec<AnimationFrame>,
    pub total_duration_ms: u32,
    pub loop_mode: LoopMode,
}

impl AnimationClip {
    /// Create an animation clip from an ordered list of frames.
    pub fn new(
        name: impl Into<String>,
        frames: Vec<AnimationFrame>,
        loop_mode: LoopMode,
    ) -> Result<Self> {
        if frames.is_empty() {
            return Err(RenderError::InvalidAnimation(
                "clip must have at least one frame".into(),
            ));
        }

        let total_duration_ms = frames.iter().map(|f| f.delay_ms).sum();
        Ok(Self {
            name: name.into(),
            frames,
            total_duration_ms,
            loop_mode,
        })
    }

    /// Extract an animation clip from a WZ property node whose children are frame indices ("0", "1", "2"...).
    pub fn from_wz_tree(tree: &Tree, parent_id: NodeId, name: impl Into<String>) -> Result<Self> {
        let parent_node = tree.get(parent_id);
        let mut frame_entries: Vec<(usize, NodeId)> = Vec::new();

        for &child_id in &parent_node.children {
            let child = tree.get(child_id);
            if let Ok(idx) = child.text.parse::<usize>() {
                frame_entries.push((idx, child_id));
            }
        }

        if frame_entries.is_empty() {
            return Err(RenderError::InvalidAnimation(format!(
                "no indexed frames found under parent node {}",
                parent_node.text
            )));
        }

        // Sort numerically
        frame_entries.sort_by_key(|&(idx, _)| idx);

        let mut frames = Vec::with_capacity(frame_entries.len());

        for (frame_idx, frame_node_id) in frame_entries {
            let frame_node = tree.get(frame_node_id);

            // Default canvas dimensions
            let mut width = 0u32;
            let mut height = 0u32;

            if let Some(Value::Canvas(ref info)) = frame_node.value {
                width = info.width.max(0) as u32;
                height = info.height.max(0) as u32;
            }

            let mut delay_ms = AnimationFrame::DEFAULT_DELAY_MS;
            let mut origin = Origin::default();
            let mut z_layer = None;
            let mut anchors = HashMap::new();

            for &child_id in &frame_node.children {
                let prop = tree.get(child_id);
                match prop.text.as_str() {
                    "delay" => match prop.value {
                        Some(Value::Int(v)) if v > 0 => delay_ms = v as u32,
                        Some(Value::Short(v)) if v > 0 => delay_ms = v as u32,
                        Some(Value::Float(v)) if v > 0.0 => delay_ms = v as u32,
                        _ => {}
                    },
                    "origin" => {
                        if let Some(Value::Vector(v)) = prop.value {
                            origin = Origin::new(v.x, v.y);
                        }
                    }
                    "z" => {
                        if let Some(Value::Text(ref s)) = prop.value {
                            z_layer = Some(s.clone());
                        }
                    }
                    "map" => {
                        for &map_child_id in &prop.children {
                            let map_prop = tree.get(map_child_id);
                            if let Some(Value::Vector(v)) = map_prop.value {
                                anchors.insert(map_prop.text.clone(), v);
                            }
                        }
                    }
                    _ => {}
                }
            }

            let mut frame = AnimationFrame::new(frame_idx, delay_ms, origin, width, height);
            frame.z_layer = z_layer;
            frame.anchors = anchors;
            frames.push(frame);
        }

        Self::new(name, frames, LoopMode::Loop)
    }

    /// Number of frames in this clip.
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }
}

/// Controls the playback of an [`AnimationClip`].
pub struct AnimationController {
    pub clip: AnimationClip,
    elapsed_ms: u32,
    current_frame_idx: usize,
    is_playing: bool,
    pingpong_reverse: bool,
}

impl AnimationController {
    /// Create a new controller initialized at frame 0.
    pub fn new(clip: AnimationClip) -> Self {
        Self {
            clip,
            elapsed_ms: 0,
            current_frame_idx: 0,
            is_playing: true,
            pingpong_reverse: false,
        }
    }

    pub fn is_playing(&self) -> bool {
        self.is_playing
    }

    pub fn play(&mut self) {
        self.is_playing = true;
    }

    pub fn pause(&mut self) {
        self.is_playing = false;
    }

    pub fn stop(&mut self) {
        self.is_playing = false;
        self.reset();
    }

    pub fn reset(&mut self) {
        self.elapsed_ms = 0;
        self.current_frame_idx = 0;
        self.pingpong_reverse = false;
    }

    /// Current frame index.
    pub fn current_frame_index(&self) -> usize {
        self.current_frame_idx
    }

    /// Reference to the currently active frame.
    pub fn current_frame(&self) -> &AnimationFrame {
        &self.clip.frames[self.current_frame_idx]
    }

    /// Advance playback time by `delta_ms` and update the active frame.
    pub fn update(&mut self, delta_ms: u32) -> &AnimationFrame {
        if !self.is_playing || self.clip.frames.len() <= 1 {
            return self.current_frame();
        }

        self.elapsed_ms += delta_ms;

        let frame_count = self.clip.frames.len();

        match self.clip.loop_mode {
            LoopMode::Loop => {
                let mut accumulated = 0u32;
                let total = self.clip.total_duration_ms.max(1);
                let normalized_elapsed = self.elapsed_ms % total;

                for (idx, frame) in self.clip.frames.iter().enumerate() {
                    accumulated += frame.delay_ms;
                    if normalized_elapsed < accumulated {
                        self.current_frame_idx = idx;
                        break;
                    }
                }
            }
            LoopMode::Once => {
                let mut accumulated = 0u32;
                for (idx, frame) in self.clip.frames.iter().enumerate() {
                    accumulated += frame.delay_ms;
                    if self.elapsed_ms < accumulated {
                        self.current_frame_idx = idx;
                        return &self.clip.frames[self.current_frame_idx];
                    }
                }
                self.current_frame_idx = frame_count.saturating_sub(1);
                self.is_playing = false;
            }
            LoopMode::PingPong => {
                let mut current_frame_delay = self.clip.frames[self.current_frame_idx].delay_ms;
                while self.elapsed_ms >= current_frame_delay {
                    self.elapsed_ms -= current_frame_delay;
                    if !self.pingpong_reverse {
                        if self.current_frame_idx + 1 >= frame_count {
                            self.pingpong_reverse = true;
                            self.current_frame_idx = self.current_frame_idx.saturating_sub(1);
                        } else {
                            self.current_frame_idx += 1;
                        }
                    } else if self.current_frame_idx == 0 {
                        self.pingpong_reverse = false;
                        if frame_count > 1 {
                            self.current_frame_idx = 1;
                        }
                    } else {
                        self.current_frame_idx -= 1;
                    }
                    current_frame_delay = self.clip.frames[self.current_frame_idx].delay_ms;
                }
            }
        }

        &self.clip.frames[self.current_frame_idx]
    }

    /// Jump directly to a given timestamp within the animation.
    pub fn seek(&mut self, time_ms: u32) {
        self.reset();
        self.update(time_ms);
    }
}
