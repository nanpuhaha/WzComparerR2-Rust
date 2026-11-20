//! `wz-gui` is a lightweight cross-platform desktop GUI for exploring and dumping MapleStory WZ archives.
//!
//! Includes an interactive WZ archive explorer, high-performance tree diff comparator,
//! and CharaSim avatar simulator with C# parity tooltip inspector.
//!
//! Powered by pure Rust and `egui` / `eframe`.

pub mod app;
pub mod audio;
pub mod charasim_state;
pub mod charasim_view;
pub mod diff_state;
pub mod diff_view;
pub mod inspector_view;
pub mod map_state;
pub mod map_view;
pub mod patcher_state;
pub mod patcher_view;
pub mod spine_view;
pub mod state;
pub mod viewport;
pub mod worker;

pub use app::{setup_system_cjk_fonts, AppMode, WzGuiApp};
pub use audio::AudioPlayer;
pub use charasim_state::{AvatarPreset, CharasimState};
pub use charasim_view::CharasimUi;
pub use diff_state::{DiffState, DiffStatus};
pub use map_state::MapViewerState;
pub use map_view::MapViewerUi;
pub use patcher_state::PatcherState;
pub use spine_view::SpineViewerState;
pub use state::{ExplorerState, SoundPreviewInfo};
pub use viewport::CanvasViewport;
pub use worker::{WorkerCommand, WorkerEvent, WorkerHandle};
