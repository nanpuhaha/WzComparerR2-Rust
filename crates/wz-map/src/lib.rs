//! # wz-map
//!
//! MapleStory Map.wz 2D world simulator, layer compositor, and renderer.
//!
//! Provides pure-Rust, headless, cross-platform parsing and rendering for:
//! - Map.wz properties (info, back, layers 0..7, foothold, portal, ladderRope, life, miniMap)
//! - Parallax background scrolling and tiling
//! - Z-order layer compositing for tiles and objects
//! - Physics foothold, ladder, and portal overlays
//! - BGM audio track resolution from `Sound.wz`
//! - CPU software rasterizer and PNG exporter without GPU or OS windowing dependencies

pub mod asset_loader;
pub mod bgm;
pub mod catalog;
pub mod error;
pub mod gpu_renderer;
pub mod model;
pub mod parser;
pub mod renderer;

pub use asset_loader::{MapAssetLoader, MapSprite};
pub use bgm::{is_same_bgm, load_bgm_audio, load_bgm_track, resolve_bgm_node, MapBgmTrack};
pub use catalog::{MapCatalog, MapSummary};
pub use error::{MapError, Result};
pub use gpu_renderer::MapGpuRenderer;
pub use model::*;
pub use parser::parse_map;
pub use renderer::{MapRenderOptions, MapSoftwareRenderer};
