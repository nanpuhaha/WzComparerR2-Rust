use wz_core::node::NodeId;
use wz_core::Structure;

use crate::error::{MapError, Result};

/// Resolve the `Sound_DX8` node and its owning image index for a given `info/bgm` path.
///
/// BGM paths in MapleStory typically follow `{SoundImgName}/{TrackName}`
/// (e.g. `"Bgm00/SleepyWood"`, `"Bgm02/FloralLife"`, or `"BgmEvent.img/SummerNight"`).
pub fn resolve_bgm_node(st: &Structure, bgm_path: &str) -> Option<(NodeId, usize)> {
    let tree = &st.tree;
    let parts: Vec<&str> = bgm_path.split('/').collect();
    if parts.len() < 2 {
        return None;
    }

    let img_stem = parts[0].trim_end_matches(".img");
    let img_name = format!("{img_stem}.img");
    let track_name = parts[1];

    // Candidate search paths
    let candidate_paths = [
        format!("Sound/{img_name}/{track_name}"),
        format!("Sound.wz/{img_name}/{track_name}"),
        format!("{img_name}/{track_name}"),
    ];

    for path in &candidate_paths {
        if let Some(node_id) = tree.find_path(st.root, path) {
            if let Some(img_idx) = tree.image_of(node_id) {
                return Some((node_id, img_idx));
            }
        }
    }

    // Fallback: search tree for matching `.img` node
    let mut found = None;
    tree.walk(st.root, &mut |node_id, node_data| {
        if found.is_some() {
            return;
        }
        if node_data.image.is_some() && node_data.text.eq_ignore_ascii_case(&img_name) {
            if let Some(track_id) = tree.child_ignore_case(node_id, track_name) {
                if let Some(img_idx) = tree.image_of(track_id) {
                    found = Some((track_id, img_idx));
                }
            }
        }
    });

    found
}

/// Metadata and audio payload for a map's background music track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapBgmTrack {
    pub path: String,
    pub img_name: String,
    pub track_name: String,
    pub bytes: Vec<u8>,
    pub extension: &'static str,
}

/// Normalize and check whether two BGM path references point to the same audio track.
///
/// Handles case-insensitivity and optional `.img` suffix (e.g. `"Bgm00.img/SleepyWood"` == `"Bgm00/SleepyWood"`).
pub fn is_same_bgm(path_a: &str, path_b: &str) -> bool {
    let norm = |p: &str| -> (String, String) {
        let parts: Vec<&str> = p.split('/').collect();
        if parts.len() < 2 {
            return (p.to_ascii_lowercase(), String::new());
        }
        let img = parts[0].trim_end_matches(".img").to_ascii_lowercase();
        let track = parts[1].to_ascii_lowercase();
        (img, track)
    };

    norm(path_a) == norm(path_b)
}

/// Load raw audio bytes and extension for a map's BGM.
pub fn load_bgm_audio(st: &Structure, bgm_path: &str) -> Result<(Vec<u8>, &'static str)> {
    let (node_id, img_idx) = resolve_bgm_node(st, bgm_path)
        .ok_or_else(|| MapError::AssetNotFound(format!("BGM track not found: {bgm_path}")))?;

    st.sound_bytes(img_idx, node_id).map_err(MapError::Core)
}

/// Load complete BGM track information and audio bytes for seamless playback.
pub fn load_bgm_track(st: &Structure, bgm_path: &str) -> Result<MapBgmTrack> {
    let (bytes, extension) = load_bgm_audio(st, bgm_path)?;
    let parts: Vec<&str> = bgm_path.split('/').collect();
    let img_name = parts
        .first()
        .map(|s| s.trim_end_matches(".img").to_string())
        .unwrap_or_default();
    let track_name = parts.get(1).map(|s| s.to_string()).unwrap_or_default();

    Ok(MapBgmTrack {
        path: bgm_path.to_string(),
        img_name,
        track_name,
        bytes,
        extension,
    })
}
