//! `wz-gui` is a lightweight cross-platform desktop GUI for exploring and dumping MapleStory WZ archives.
//!
//! Powered by pure Rust and `egui` / `eframe`.

pub mod app;
pub mod state;
pub mod viewport;
pub mod worker;

pub use app::WzGuiApp;
pub use state::ExplorerState;
pub use viewport::CanvasViewport;
pub use worker::{WorkerCommand, WorkerEvent, WorkerHandle};
