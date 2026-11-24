//! Background worker thread for asynchronous WZ loading, decoding, and dumping.
//!
//! Separates all file I/O, crypto, decompression, and disk operations from
//! the UI render thread to guarantee 60+ FPS responsiveness.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::thread::{self, JoinHandle};

use crossbeam_channel::{bounded, unbounded, Receiver, Sender};
use wz_core::dumper::{Context as DumpContext, Reporter, Stats};
use wz_core::{DumpOptions, KeyType, NodeId, Structure};

/// Commands sent from the UI to the background worker.
#[derive(Debug)]
pub enum WorkerCommand {
    /// Open an archive file on disk.
    OpenArchive { path: PathBuf, key: Option<KeyType> },
    /// Load properties of an image (.img) if not already extracted.
    LoadImageProperties { img_id: usize },
    /// Decode a canvas property's RGBA pixel buffer.
    LoadCanvasRgba {
        img_id: usize,
        canvas_node: NodeId,
        page: u32,
    },
    /// Read a sound payload for playback in the GUI.
    LoadSoundAsset { img_id: usize, sound_node: NodeId },
    /// Start dumping an archive or subtree to disk.
    StartDump {
        output_dir: PathBuf,
        options: DumpOptions,
        root_node: Option<NodeId>,
    },
    /// Cancel an ongoing dump operation.
    CancelDump,
}

/// Events sent from the background worker to the UI.
#[derive(Debug, Clone)]
pub enum WorkerEvent {
    /// Archive was successfully opened and parsed.
    ArchiveOpened {
        path: PathBuf,
        structure: Arc<RwLock<Structure>>,
        total_images: usize,
        shard_count: usize,
    },
    /// Archive failed to open.
    ArchiveOpenFailed { path: PathBuf, error: String },
    /// An image's properties were extracted.
    ImagePropertiesLoaded {
        img_id: usize,
        success: bool,
        error: Option<String>,
    },
    /// A canvas was successfully decoded into raw 8-bit RGBA pixels.
    CanvasLoaded {
        img_id: usize,
        canvas_node: NodeId,
        page: u32,
        width: u32,
        height: u32,
        format: String,
        origin: Option<(i32, i32)>,
        rgba: Vec<u8>,
    },
    /// A canvas failed to decode.
    CanvasLoadFailed {
        img_id: usize,
        canvas_node: NodeId,
        page: u32,
        error: String,
    },
    /// A sound payload was read for playback.
    SoundAssetLoaded {
        img_id: usize,
        sound_node: NodeId,
        name: String,
        bytes: Vec<u8>,
        extension: String,
    },
    /// A sound payload could not be read.
    SoundAssetLoadFailed {
        img_id: usize,
        sound_node: NodeId,
        error: String,
    },
    /// Real-time progress update during dump.
    DumpProgress {
        current: usize,
        total: usize,
        current_file: String,
    },
    /// Dump completed.
    DumpFinished {
        success: bool,
        stats: Option<Arc<Stats>>,
        error: Option<String>,
    },
}

/// Handle to communicate with the background worker.
pub struct WorkerHandle {
    cmd_tx: Sender<WorkerCommand>,
    event_rx: Receiver<WorkerEvent>,
    dump_context: Arc<RwLock<Option<DumpContext>>>,
    _thread: Option<JoinHandle<()>>,
}

impl WorkerHandle {
    /// Spawn a new background worker thread.
    pub fn spawn() -> Self {
        let (cmd_tx, cmd_rx) = unbounded::<WorkerCommand>();
        let (event_tx, event_rx) = bounded::<WorkerEvent>(512);
        let dump_context: Arc<RwLock<Option<DumpContext>>> = Arc::new(RwLock::new(None));
        let dump_context_clone = Arc::clone(&dump_context);

        let thread = thread::Builder::new()
            .name("wz-gui-worker".into())
            .spawn(move || {
                worker_loop(cmd_rx, event_tx, dump_context_clone);
            })
            .expect("failed to spawn wz-gui worker thread");

        Self {
            cmd_tx,
            event_rx,
            dump_context,
            _thread: Some(thread),
        }
    }

    /// Send a command to the worker.
    pub fn send(&self, cmd: WorkerCommand) {
        if matches!(cmd, WorkerCommand::CancelDump) {
            if let Ok(guard) = self.dump_context.read() {
                if let Some(ref ctx) = *guard {
                    ctx.cancel();
                }
            }
        }
        let _ = self.cmd_tx.send(cmd);
    }

    /// Try to receive a pending event without blocking.
    pub fn try_recv(&self) -> Option<WorkerEvent> {
        self.event_rx.try_recv().ok()
    }

    /// Drain all pending events from the worker queue.
    pub fn drain_events(&self) -> Vec<WorkerEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.event_rx.try_recv() {
            events.push(event);
        }
        events
    }
}

impl Default for WorkerHandle {
    fn default() -> Self {
        Self::spawn()
    }
}

struct WorkerDumpReporter {
    event_tx: Sender<WorkerEvent>,
    current_count: AtomicUsize,
    total_images: usize,
}

impl Reporter for WorkerDumpReporter {
    fn status(&self, message: &str) {
        let curr = self.current_count.fetch_add(1, Ordering::Relaxed);
        let _ = self.event_tx.send(WorkerEvent::DumpProgress {
            current: curr.min(self.total_images),
            total: self.total_images,
            current_file: message.to_string(),
        });
    }

    fn error(&self, message: &str) {
        let _ = self.event_tx.send(WorkerEvent::DumpProgress {
            current: self.current_count.load(Ordering::Relaxed),
            total: self.total_images,
            current_file: format!("ERROR: {message}"),
        });
    }

    fn warn(&self, message: &str) {
        let _ = self.event_tx.send(WorkerEvent::DumpProgress {
            current: self.current_count.load(Ordering::Relaxed),
            total: self.total_images,
            current_file: format!("WARN: {message}"),
        });
    }
}

/// Internal loop running in the background worker thread.
fn worker_loop(
    cmd_rx: Receiver<WorkerCommand>,
    event_tx: Sender<WorkerEvent>,
    active_dump_context: Arc<RwLock<Option<DumpContext>>>,
) {
    let mut current_structure: Option<Arc<RwLock<Structure>>> = None;

    while let Ok(cmd) = cmd_rx.recv() {
        match cmd {
            WorkerCommand::OpenArchive { path, key } => match Structure::load(&path) {
                Ok(mut st) => {
                    if let Some(k) = key {
                        st.key = k;
                    }
                    let shards = st.files.len().saturating_sub(1);
                    let total_imgs = st.image_count;
                    let arc_st = Arc::new(RwLock::new(st));
                    current_structure = Some(Arc::clone(&arc_st));
                    let _ = event_tx.send(WorkerEvent::ArchiveOpened {
                        path,
                        structure: arc_st,
                        total_images: total_imgs,
                        shard_count: shards,
                    });
                }
                Err(e) => {
                    let _ = event_tx.send(WorkerEvent::ArchiveOpenFailed {
                        path,
                        error: e.to_string(),
                    });
                }
            },
            WorkerCommand::LoadImageProperties { img_id } => {
                if let Some(ref st_lock) = current_structure {
                    let res = {
                        let mut st = st_lock
                            .write()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        st.extract_image(img_id)
                    };
                    match res {
                        Ok(()) => {
                            let _ = event_tx.send(WorkerEvent::ImagePropertiesLoaded {
                                img_id,
                                success: true,
                                error: None,
                            });
                        }
                        Err(e) => {
                            let _ = event_tx.send(WorkerEvent::ImagePropertiesLoaded {
                                img_id,
                                success: false,
                                error: Some(e.to_string()),
                            });
                        }
                    }
                }
            }
            WorkerCommand::LoadCanvasRgba {
                img_id,
                canvas_node,
                page,
            } => {
                if let Some(ref st_lock) = current_structure {
                    let res = {
                        let mut st = st_lock
                            .write()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        let fmt = st.canvas_format_name(canvas_node);
                        let origin = st.canvas_origin(canvas_node);
                        st.canvas_rgba8(img_id, canvas_node, page)
                            .map(|(w, h, rgba)| (w, h, fmt, origin, rgba))
                    };
                    match res {
                        Ok((w, h, fmt, origin, rgba)) => {
                            let _ = event_tx.send(WorkerEvent::CanvasLoaded {
                                img_id,
                                canvas_node,
                                page,
                                width: w,
                                height: h,
                                format: fmt,
                                origin,
                                rgba,
                            });
                        }
                        Err(e) => {
                            let _ = event_tx.send(WorkerEvent::CanvasLoadFailed {
                                img_id,
                                canvas_node,
                                page,
                                error: e.to_string(),
                            });
                        }
                    }
                }
            }
            WorkerCommand::LoadSoundAsset { img_id, sound_node } => {
                if let Some(ref st_lock) = current_structure {
                    let res = {
                        let st = st_lock
                            .read()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        let name = st.tree.get(sound_node).text.clone();
                        st.sound_bytes(img_id, sound_node)
                            .map(|(bytes, ext)| (name, bytes, ext))
                    };
                    match res {
                        Ok((name, bytes, extension)) => {
                            let _ = event_tx.send(WorkerEvent::SoundAssetLoaded {
                                img_id,
                                sound_node,
                                name,
                                bytes,
                                extension: extension.to_string(),
                            });
                        }
                        Err(e) => {
                            let _ = event_tx.send(WorkerEvent::SoundAssetLoadFailed {
                                img_id,
                                sound_node,
                                error: e.to_string(),
                            });
                        }
                    }
                }
            }
            WorkerCommand::StartDump {
                output_dir,
                mut options,
                root_node: _,
            } => {
                if let Some(ref st_lock) = current_structure {
                    let total_imgs = {
                        let st = st_lock
                            .read()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        st.image_count
                    };

                    let reporter = Arc::new(WorkerDumpReporter {
                        event_tx: event_tx.clone(),
                        current_count: AtomicUsize::new(0),
                        total_images: total_imgs,
                    });
                    let ctx = DumpContext::new(reporter);

                    // Register active context for cancellation
                    if let Ok(mut guard) = active_dump_context.write() {
                        *guard = Some(ctx.clone());
                    }

                    options.output_root = output_dir;
                    let dump_result = {
                        let mut st = st_lock
                            .write()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        let mut dumper = options.into_dumper(&mut st);
                        dumper.dump_all()
                    };

                    // Clear active context
                    if let Ok(mut guard) = active_dump_context.write() {
                        *guard = None;
                    }

                    match dump_result {
                        Ok(()) => {
                            let _ = event_tx.send(WorkerEvent::DumpFinished {
                                success: true,
                                stats: None,
                                error: None,
                            });
                        }
                        Err(e) => {
                            let _ = event_tx.send(WorkerEvent::DumpFinished {
                                success: false,
                                stats: None,
                                error: Some(e.to_string()),
                            });
                        }
                    }
                }
            }
            WorkerCommand::CancelDump => {
                if let Ok(guard) = active_dump_context.read() {
                    if let Some(ref ctx) = *guard {
                        ctx.cancel();
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_handles_non_existent_archive_gracefully() {
        let worker = WorkerHandle::spawn();
        worker.send(WorkerCommand::OpenArchive {
            path: PathBuf::from("does_not_exist.wz"),
            key: None,
        });

        let start = std::time::Instant::now();
        let mut got_event = false;
        while start.elapsed().as_millis() < 1000 {
            if let Some(event) = worker.try_recv() {
                match event {
                    WorkerEvent::ArchiveOpenFailed { path, error } => {
                        assert_eq!(path, PathBuf::from("does_not_exist.wz"));
                        assert!(!error.is_empty());
                        got_event = true;
                        break;
                    }
                    other => panic!("unexpected event: {other:?}"),
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(got_event, "worker timed out without sending event");
    }

    #[test]
    fn worker_handles_command_drain_and_cancel() {
        let worker = WorkerHandle::spawn();
        worker.send(WorkerCommand::CancelDump);
        let events = worker.drain_events();
        // No events expected for cancel when idle
        assert!(events.is_empty());
    }
}
