use rodio::{Decoder, OutputStream, OutputStreamBuilder, Sink, Source};
use std::io::Cursor;
use wz_core::node::NodeId;

/// Playback and device state for native audio preview in `wz-gui`.
pub struct AudioPlayer {
    sink: Option<Sink>,
    stream: Option<OutputStream>,
    pub current_node: Option<NodeId>,
    pub current_name: String,
    pub is_playing: bool,
    pub is_paused: bool,
    pub loop_playback: bool,
    pub volume: f32,
    pub status_text: String,
    pub cached_bytes: Option<Vec<u8>>,
    pub cached_ext: String,
}

impl Default for AudioPlayer {
    fn default() -> Self {
        Self {
            sink: None,
            stream: None,
            current_node: None,
            current_name: String::new(),
            is_playing: false,
            is_paused: false,
            loop_playback: false,
            volume: 0.8,
            status_text: "Ready".to_string(),
            cached_bytes: None,
            cached_ext: String::new(),
        }
    }
}

impl AudioPlayer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Lazily ensure an active audio output stream exists.
    fn ensure_stream(&mut self) -> Result<(), String> {
        if self.stream.is_none() {
            match OutputStreamBuilder::open_default_stream() {
                Ok(stream) => {
                    self.stream = Some(stream);
                }
                Err(e) => {
                    let msg = format!("Audio device unavailable: {e}");
                    self.status_text = msg.clone();
                    return Err(msg);
                }
            }
        }
        Ok(())
    }

    /// Load new audio data for a sound node and prepare for playback.
    pub fn load_sound(
        &mut self,
        node: NodeId,
        name: &str,
        bytes: Vec<u8>,
        ext: &str,
    ) -> Result<(), String> {
        self.stop();
        self.current_node = Some(node);
        self.current_name = name.to_string();
        self.cached_bytes = Some(bytes);
        self.cached_ext = ext.to_string();
        self.status_text = format!(
            "Loaded {} ({})",
            name,
            ext.trim_start_matches('.').to_uppercase()
        );
        Ok(())
    }

    /// Start or resume audio playback.
    pub fn play(&mut self) {
        if self.is_paused {
            if let Some(sink) = &self.sink {
                sink.play();
                self.is_paused = false;
                self.is_playing = true;
                self.status_text = "Playing".to_string();
                return;
            }
        }

        let Some(bytes) = self.cached_bytes.clone() else {
            self.status_text = "No audio loaded".to_string();
            return;
        };

        if let Err(e) = self.ensure_stream() {
            self.status_text = e;
            return;
        }

        let Some(stream) = &self.stream else {
            self.status_text = "Audio stream not initialized".to_string();
            return;
        };

        let sink = Sink::connect_new(stream.mixer());
        sink.set_volume(self.volume);

        let cursor = Cursor::new(bytes);
        let decoder = match Decoder::try_from(cursor) {
            Ok(d) => d,
            Err(e) => {
                self.status_text = format!("Failed to decode audio: {e}");
                return;
            }
        };

        if self.loop_playback {
            sink.append(decoder.buffered().repeat_infinite());
        } else {
            sink.append(decoder);
        }

        self.sink = Some(sink);
        self.is_playing = true;
        self.is_paused = false;
        self.status_text = if self.loop_playback {
            "Playing (Loop)".to_string()
        } else {
            "Playing".to_string()
        };
    }

    /// Play a BGM track with seamless looping, keeping uninterrupted playback if the track is identical.
    pub fn play_bgm_seamless(
        &mut self,
        track_name: &str,
        bytes: Vec<u8>,
        ext: &str,
    ) -> Result<(), String> {
        // If currently playing the same track, do not restart to ensure seamless continuity
        if self.is_playing && !self.is_paused && self.current_name.eq_ignore_ascii_case(track_name)
        {
            return Ok(());
        }

        self.stop();
        self.current_node = None;
        self.current_name = track_name.to_string();
        self.cached_bytes = Some(bytes);
        self.cached_ext = ext.to_string();
        self.loop_playback = true;
        self.play();
        Ok(())
    }

    /// Pause audio playback.
    pub fn pause(&mut self) {
        if let Some(sink) = &self.sink {
            sink.pause();
            self.is_paused = true;
            self.is_playing = false;
            self.status_text = "Paused".to_string();
        }
    }

    /// Stop audio playback completely and reset position.
    pub fn stop(&mut self) {
        if let Some(sink) = self.sink.take() {
            sink.stop();
        }
        self.is_playing = false;
        self.is_paused = false;
        if self.cached_bytes.is_some() {
            self.status_text = "Stopped".to_string();
        } else {
            self.status_text = "Ready".to_string();
        }
    }

    /// Adjust playback volume (clamped between 0.0 and 1.0).
    pub fn set_volume(&mut self, vol: f32) {
        self.volume = vol.clamp(0.0, 1.0);
        if let Some(sink) = &self.sink {
            sink.set_volume(self.volume);
        }
    }

    /// Toggle or set looping mode. If currently playing, restarts with loop.
    pub fn set_loop(&mut self, looping: bool) {
        self.loop_playback = looping;
        if self.is_playing && !self.is_paused {
            self.play();
        }
    }

    /// Periodic poll called in GUI update to detect natural end of playback.
    pub fn update(&mut self) {
        if self.is_playing && !self.is_paused {
            if let Some(sink) = &self.sink {
                if sink.empty() {
                    self.is_playing = false;
                    self.status_text = "Finished".to_string();
                }
            }
        }
    }
}
