//! # wz-render
//!
//! High-performance, cross-platform 2D sprite rendering and animation engine for MapleStory WZ files.
//!
//! Powered by [`wgpu`] for portable GPU rendering (Metal, Vulkan, DX12, WebGPU) and
//! [`cosmic-text`] for OS-independent multi-line text shaping and layout.
//!
//! ## Architecture
//! - [`pipeline`]: WGPU context initialization (headless and windowed) and WGSL sprite pipelines.
//! - [`batch`]: Batched 2D quad geometry generation with automatic index buffering and draw-call merging.
//! - [`atlas`]: Dynamic 2D shelf-based texture atlas packing for WZ canvas bitmaps.
//! - [`origin`]: WZ Canvas coordinate alignment (origin anchor offset, flip_x, flip_y).
//! - [`text`]: Integrated `cosmic-text` multi-line layout and glyph cache rasterization.
//! - [`animation`]: Frame-delay sequencing, loop modes (Loop, Once, PingPong), and playback controller.
//! - [`headless`]: Offscreen GPU render targets, pixel buffer readback, and PNG export.
//! - [`avatar_renderer`]: Modular character assembly combining body anchors and `ZMap` layer ordering.

pub mod animation;
pub mod atlas;
pub mod avatar_renderer;
pub mod batch;
pub mod camera;
pub mod error;
pub mod export;
pub mod headless;
pub mod origin;
pub mod pipeline;
pub mod spine;
pub mod text;
pub mod vertex;

pub use animation::{AnimationClip, AnimationController, AnimationFrame, LoopMode};
pub use atlas::{AtlasRegion, TextureAtlas};
pub use avatar_renderer::{AvatarFrameAssembler, AvatarPart, ResolvedPart};
pub use batch::SpriteBatch;
pub use camera::{Camera2D, CameraUniform};
pub use error::{RenderError, Result};
pub use export::{
    ExportFormat, ExportFrame, ExportOptions, ExportOutput, GifEncoder, GifFrame, MediaExporter,
    Mp4Encoder, Mp4Frame, SpritesheetData, SpritesheetInputFrame, SpritesheetPacker,
    SpritesheetResult, WebpEncoder, WebpFrame,
};
pub use headless::OffscreenTarget;
pub use origin::{compute_aligned_bounds, generate_quad_vertices, Origin, QuadBounds};
pub use pipeline::{SpritePipeline, WgpuContext};
pub use spine::{
    AnimationData, AnimationState, Attachment, BlendMode, Bone, BoneData, MeshAttachment,
    MeshVertices, PhysicsConstraint, PhysicsConstraintData, RegionAttachment, Skeleton,
    SkeletonData, Slot, SlotData, SpineAtlas, SpineAtlasPage, SpineAtlasRegion, SpineRenderer,
    SpineWzAsset,
};
pub use text::{CachedGlyph, TextMetrics, TextOptions, TextRenderer};
pub use vertex::SpriteVertex;
