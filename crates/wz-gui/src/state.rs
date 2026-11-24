//! State management for the WZ Explorer GUI.
//!
//! Fully decoupled from rendering to allow complete headless unit testing.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use wz_core::node::Value;
use wz_core::{DumpOptions, Format, KeyType, NodeId, Structure};

use crate::worker::{WorkerCommand, WorkerEvent, WorkerHandle};

/// Information about a selected canvas property for preview.
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasPreviewInfo {
    pub img_id: usize,
    pub canvas_node: NodeId,
    pub page: u32,
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub origin: Option<(i32, i32)>,
    pub rgba: Option<Vec<u8>>,
}

/// Metadata for a selected sound node in the archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundPreviewInfo {
    pub img_id: usize,
    pub node: NodeId,
    pub name: String,
    pub sound_type: String,
    pub duration_ms: u32,
    pub sample_rate: u32,
    pub channels: u16,
    pub data_len: u32,
}

/// A sound payload that finished loading in the background worker and is
/// ready for the audio player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedSoundAsset {
    pub node: NodeId,
    pub name: String,
    pub bytes: Vec<u8>,
    pub extension: String,
}

/// Helper to maintain a bounded, deduplicated list of recent archive file paths.
pub fn push_recent_file(recent: &mut Vec<PathBuf>, path: PathBuf, max_entries: usize) {
    if let Some(pos) = recent.iter().position(|p| p == &path) {
        recent.remove(pos);
    }
    recent.insert(0, path);
    recent.truncate(max_entries);
}

/// Status of the active dump operation.
#[derive(Debug, Clone, Default)]
pub struct DumpState {
    pub is_dumping: bool,
    pub progress_current: usize,
    pub progress_total: usize,
    pub current_file: String,
    pub output_dir: Option<PathBuf>,
    pub format: Format,
    pub only_assets: bool,
    pub skip_canvas: bool,
    pub skip_sound: bool,
    pub ignore_errors: bool,
    pub filter: String,
    pub last_result: Option<String>,
}

/// Core application state decoupled from the egui context.
pub struct ExplorerState {
    pub worker: WorkerHandle,
    pub archive_path: Option<PathBuf>,
    pub structure: Option<Arc<RwLock<Structure>>>,
    pub total_images: usize,
    pub shard_count: usize,
    pub is_loading_archive: bool,
    pub status_message: String,

    pub selected_node: Option<NodeId>,
    pub selected_image_id: Option<usize>,
    pub selected_path: String,
    pub active_canvas: Option<CanvasPreviewInfo>,

    pub expanded_nodes: HashSet<NodeId>,
    pub pending_image_loads: HashSet<usize>,

    /// The selected node, when it is a `Sound` property.
    pub sound: Option<SoundPreviewInfo>,
    /// A sound payload delivered by the worker, waiting for the app to
    /// hand it to the audio player.
    pub loaded_sound: Option<LoadedSoundAsset>,
    /// Most recent archives opened, newest first, bounded to 8 entries.
    pub recent_files: Vec<PathBuf>,

    pub dump: DumpState,

    /// NPC / Quest dialogue interaction session state.
    pub dialogue_session: wz_model::DialogueSession,
    /// Player simulation context for testing dialogue branch conditions.
    pub player_context: wz_model::PlayerContext,
}

impl Default for ExplorerState {
    fn default() -> Self {
        Self::new(WorkerHandle::spawn())
    }
}

impl ExplorerState {
    /// Create a new explorer state with a specific worker handle.
    pub fn new(worker: WorkerHandle) -> Self {
        Self {
            worker,
            archive_path: None,
            structure: None,
            total_images: 0,
            shard_count: 0,
            is_loading_archive: false,
            status_message: "Ready. Open a .wz archive to begin.".to_string(),
            selected_node: None,
            selected_image_id: None,
            selected_path: String::new(),
            active_canvas: None,
            expanded_nodes: HashSet::new(),
            pending_image_loads: HashSet::new(),
            sound: None,
            loaded_sound: None,
            recent_files: Vec::new(),
            dump: DumpState::default(),
            dialogue_session: wz_model::DialogueSession::new(),
            player_context: wz_model::PlayerContext::new(10, 100),
        }
    }

    /// Open an archive by sending a command to the worker.
    pub fn open_archive(&mut self, path: PathBuf, key: Option<KeyType>) {
        self.is_loading_archive = true;
        self.status_message = format!("Opening archive: {}", path.display());
        self.structure = None;
        self.selected_node = None;
        self.selected_image_id = None;
        self.selected_path.clear();
        self.active_canvas = None;
        self.sound = None;
        self.loaded_sound = None;
        self.expanded_nodes.clear();
        self.pending_image_loads.clear();

        self.worker.send(WorkerCommand::OpenArchive { path, key });
    }

    /// Attempt to automatically open the platform default MapleStory `Data` path if it exists.
    pub fn open_default_maple_path(&mut self) -> bool {
        if let Some(path) = wz_core::existing_default_maple_path() {
            self.open_archive(path, None);
            true
        } else {
            self.status_message =
                "Ready. Default MapleStory Data path not found. Open a .wz archive or folder to begin."
                    .to_string();
            false
        }
    }

    /// Request extraction of an image's properties if not already loaded.
    pub fn request_image_load(&mut self, img_id: usize) {
        if self.pending_image_loads.contains(&img_id) {
            return;
        }

        // Check if already extracted
        if let Some(ref st_lock) = self.structure {
            if let Ok(st) = st_lock.read() {
                if let Some(meta) = st.images().nth(img_id) {
                    if meta.1.extracted {
                        return;
                    }
                }
            }
        }

        self.pending_image_loads.insert(img_id);
        self.worker
            .send(WorkerCommand::LoadImageProperties { img_id });
    }

    /// Select a node in the hierarchy.
    pub fn select_node(&mut self, node_id: NodeId) {
        self.selected_node = Some(node_id);

        if let Some(ref st_lock) = self.structure {
            if let Ok(st) = st_lock.read() {
                let data = st.tree.get(node_id);
                self.selected_path = st.tree.slash_path(node_id);

                // If this is or belongs to an image node, resolve image id
                let img_id = st.tree.image_of(node_id);
                self.selected_image_id = img_id;

                // If node is a Canvas property or UOL link, inspect canvas info
                let is_canvas = matches!(data.value, Some(Value::Canvas(_)));
                let is_uol = matches!(data.value, Some(Value::Uol(_)));
                let is_sound = matches!(data.value, Some(Value::Sound(_)));
                if is_sound {
                    self.active_canvas = None;
                    if let Some(iid) = img_id {
                        if let Some(Value::Sound(ref info)) = data.value {
                            let sound_type = match info.sound_type() {
                                wz_core::sound::SoundType::Mp3 => "MP3",
                                wz_core::sound::SoundType::Pcm => "PCM WAV",
                                wz_core::sound::SoundType::Binary => "Binary",
                                wz_core::sound::SoundType::Unknown => "Unknown",
                            }
                            .to_string();
                            self.sound = Some(SoundPreviewInfo {
                                img_id: iid,
                                node: node_id,
                                name: data.text.clone(),
                                sound_type,
                                duration_ms: info.ms,
                                sample_rate: info.frequency(),
                                channels: info.channels(),
                                data_len: info.data_len,
                            });
                            self.worker.send(WorkerCommand::LoadSoundAsset {
                                img_id: iid,
                                sound_node: node_id,
                            });
                        }
                    }
                } else {
                    self.sound = None;
                }
                if is_canvas || is_uol {
                    if let Some(iid) = img_id {
                        let (w, h, fmt) = match data.value {
                            Some(Value::Canvas(ref info)) => (
                                info.width as u32,
                                info.height as u32,
                                format!("{:?}", info.format),
                            ),
                            _ => (0, 0, "Resolving...".to_string()),
                        };
                        self.active_canvas = Some(CanvasPreviewInfo {
                            img_id: iid,
                            canvas_node: node_id,
                            page: 0,
                            width: w,
                            height: h,
                            format: fmt,
                            origin: None,
                            rgba: None,
                        });
                        self.worker.send(WorkerCommand::LoadCanvasRgba {
                            img_id: iid,
                            canvas_node: node_id,
                            page: 0,
                        });
                    }
                }
            }
        }
    }

    /// Start a background dump of the current archive or selection.
    pub fn start_dump(&mut self, output_dir: PathBuf) {
        if self.structure.is_none() {
            return;
        }

        self.dump.is_dumping = true;
        self.dump.output_dir = Some(output_dir.clone());
        self.dump.progress_current = 0;
        self.dump.progress_total = self.total_images;
        self.dump.current_file = "Preparing dump...".to_string();
        self.dump.last_result = None;

        let options = DumpOptions {
            format: self.dump.format,
            only_assets: self.dump.only_assets,
            skip_canvas: self.dump.skip_canvas,
            skip_sound: self.dump.skip_sound,
            ignore_errors: self.dump.ignore_errors,
            filter: if self.dump.filter.trim().is_empty() {
                None
            } else {
                Some(self.dump.filter.trim().to_string())
            },
            ..Default::default()
        };

        self.worker.send(WorkerCommand::StartDump {
            output_dir,
            options,
            root_node: self.selected_node,
        });
    }

    /// Cancel the active dump operation.
    pub fn cancel_dump(&mut self) {
        if self.dump.is_dumping {
            self.worker.send(WorkerCommand::CancelDump);
            self.dump.current_file = "Cancelling...".to_string();
        }
    }

    /// Process all pending events from the worker queue.
    pub fn process_events(&mut self) {
        let events = self.worker.drain_events();
        for event in events {
            self.handle_event(event);
        }
    }

    /// Handle a single worker event.
    pub fn handle_event(&mut self, event: WorkerEvent) {
        match event {
            WorkerEvent::ArchiveOpened {
                path,
                structure,
                total_images,
                shard_count,
            } => {
                self.is_loading_archive = false;
                self.archive_path = Some(path.clone());
                self.total_images = total_images;
                self.shard_count = shard_count;
                self.status_message = format!(
                    "Opened: {} ({} images, {} shards)",
                    path.file_name().and_then(|f| f.to_str()).unwrap_or(""),
                    total_images,
                    shard_count
                );
                push_recent_file(&mut self.recent_files, path.clone(), 8);
                // Auto-expand root
                if let Ok(st) = structure.read() {
                    self.expanded_nodes.insert(st.root);
                }
                self.structure = Some(structure);
            }
            WorkerEvent::ArchiveOpenFailed { path, error } => {
                self.is_loading_archive = false;
                self.status_message = format!("Failed to open {}: {}", path.display(), error);
            }
            WorkerEvent::ImagePropertiesLoaded {
                img_id,
                success,
                error,
            } => {
                self.pending_image_loads.remove(&img_id);
                if !success {
                    if let Some(err) = error {
                        self.status_message = format!("Failed to parse image {img_id}: {err}");
                    }
                }
            }
            WorkerEvent::CanvasLoaded {
                img_id,
                canvas_node,
                page,
                width,
                height,
                format,
                origin,
                rgba,
            } => {
                if let Some(ref mut active) = self.active_canvas {
                    if active.img_id == img_id
                        && active.canvas_node == canvas_node
                        && active.page == page
                    {
                        active.width = width;
                        active.height = height;
                        active.format = format;
                        if origin.is_some() {
                            active.origin = origin;
                        }
                        active.rgba = Some(rgba);
                    }
                }
            }
            WorkerEvent::CanvasLoadFailed {
                img_id,
                canvas_node,
                page,
                error,
            } => {
                if let Some(ref active) = self.active_canvas {
                    if active.img_id == img_id
                        && active.canvas_node == canvas_node
                        && active.page == page
                    {
                        self.active_canvas = None;
                    }
                }
                self.status_message = format!("Failed to decode canvas: {error}");
            }
            WorkerEvent::SoundAssetLoaded {
                img_id: _,
                sound_node,
                name,
                bytes,
                extension,
            } => {
                self.loaded_sound = Some(LoadedSoundAsset {
                    node: sound_node,
                    name,
                    bytes,
                    extension,
                });
            }
            WorkerEvent::SoundAssetLoadFailed {
                img_id,
                sound_node: _,
                error,
            } => {
                self.status_message = format!("Failed to load audio for image {img_id}: {error}");
            }
            WorkerEvent::DumpProgress {
                current,
                total,
                current_file,
            } => {
                self.dump.progress_current = current;
                self.dump.progress_total = total;
                self.dump.current_file = current_file;
            }
            WorkerEvent::DumpFinished {
                success,
                stats,
                error,
            } => {
                self.dump.is_dumping = false;
                if success {
                    if let Some(s) = stats {
                        let msg = format!(
                            "Dump finished! Images: {}, Assets: {}, Errors: {}",
                            s.images_dumped, s.assets_written, s.errors
                        );
                        self.dump.last_result = Some(msg.clone());
                        self.status_message = msg;
                    } else {
                        self.dump.last_result = Some("Dump finished successfully.".to_string());
                        self.status_message = "Dump finished successfully.".to_string();
                    }
                } else {
                    let msg = format!(
                        "Dump failed: {}",
                        error.unwrap_or_else(|| "unknown error".into())
                    );
                    self.dump.last_result = Some(msg.clone());
                    self.status_message = msg;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_initializes_with_clean_defaults() {
        let state = ExplorerState::default();
        assert!(state.structure.is_none());
        assert_eq!(state.total_images, 0);
        assert!(!state.is_loading_archive);
        assert!(state.selected_node.is_none());
        assert!(!state.dump.is_dumping);
    }

    #[test]
    fn state_open_default_maple_path_handles_missing_path() {
        let mut state = ExplorerState::default();
        std::env::set_var("MAPLE_DATA_PATH", "/does/not/exist/maple/data");
        let opened = state.open_default_maple_path();
        assert!(!opened);
        assert!(state.status_message.contains("not found"));
        std::env::remove_var("MAPLE_DATA_PATH");
    }

    #[test]
    fn state_event_handling_updates_archive_and_selection() {
        let mut state = ExplorerState::default();
        state.handle_event(WorkerEvent::ArchiveOpenFailed {
            path: PathBuf::from("fail.wz"),
            error: "corrupted header".into(),
        });
        assert!(!state.is_loading_archive);
        assert!(state.status_message.contains("corrupted header"));

        state.handle_event(WorkerEvent::DumpProgress {
            current: 5,
            total: 20,
            current_file: "000.img".into(),
        });
        assert_eq!(state.dump.progress_current, 5);
        assert_eq!(state.dump.progress_total, 20);
        assert_eq!(state.dump.current_file, "000.img");

        state.handle_event(WorkerEvent::DumpFinished {
            success: true,
            stats: None,
            error: None,
        });
        assert!(!state.dump.is_dumping);
        assert_eq!(
            state.dump.last_result.as_deref(),
            Some("Dump finished successfully.")
        );
    }
}
