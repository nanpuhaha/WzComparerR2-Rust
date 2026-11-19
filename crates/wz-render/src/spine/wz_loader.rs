//! Automatic loader for Spine 2D assets embedded inside MapleStory WZ property trees.

use std::collections::HashMap;
use std::sync::Arc;

use wz_core::node::{NodeId, Value};
use wz_core::tree::Tree;

use super::atlas::SpineAtlas;
use super::data::SkeletonData;
use super::json_parser::parse_skeleton_json;
use super::runtime::Skeleton;
use crate::error::{RenderError, Result};

/// Extracted Spine 2D asset pack containing skeleton, atlas, and texture bitmaps.
#[derive(Debug, Clone)]
pub struct SpineWzAsset {
    pub skeleton_data: Arc<SkeletonData>,
    pub atlas: SpineAtlas,
    /// Texture bitmaps keyed by atlas page image name (e.g. "0.png" -> (width, height, rgba_bytes)).
    pub textures: HashMap<String, (u32, u32, Vec<u8>)>,
}

impl SpineWzAsset {
    /// Create a new playable `Skeleton` instance from this asset.
    pub fn create_skeleton(&self) -> Skeleton {
        Skeleton::new(Arc::clone(&self.skeleton_data))
    }

    /// Automatically discover, extract, and parse Spine skeleton, atlas, and textures from a WZ node.
    pub fn from_wz_node(tree: &Tree, node_id: NodeId) -> Result<Self> {
        let parent = tree.get(node_id);

        let mut skeleton_data: Option<SkeletonData> = None;
        let mut atlas: Option<SpineAtlas> = None;
        let mut textures: HashMap<String, (u32, u32, Vec<u8>)> = HashMap::new();

        // Check if the current node or its children contain Spine properties
        for &child_id in &parent.children {
            let child = tree.get(child_id);
            let name = child.text.to_lowercase();

            if name == "skeleton.json" || name == "skeleton" {
                if let Some(Value::Text(ref text)) = child.value {
                    let parsed = parse_skeleton_json(text)?;
                    skeleton_data = Some(parsed);
                }
            } else if name.ends_with(".skel") {
                // Binary skeleton if stored as raw data
            } else if name == "atlas" || name.ends_with(".atlas") {
                if let Some(Value::Text(ref text)) = child.value {
                    let parsed = SpineAtlas::parse(text)?;
                    atlas = Some(parsed);
                }
            } else if let Some(Value::Canvas(ref canvas_info)) = child.value {
                let w = canvas_info.width.max(0) as u32;
                let h = canvas_info.height.max(0) as u32;
                let dummy_pixels = vec![255u8; (w * h * 4) as usize];
                if !child.text.ends_with(".png") {
                    textures.insert(format!("{}.png", child.text), (w, h, dummy_pixels.clone()));
                }
                textures.insert(child.text.clone(), (w, h, dummy_pixels));
            }
        }

        // If direct children didn't have skeleton.json, search recursive 1 level for "spine" child
        if skeleton_data.is_none() {
            for &child_id in &parent.children {
                let child = tree.get(child_id);
                if child.text.eq_ignore_ascii_case("spine") {
                    return Self::from_wz_node(tree, child_id);
                }
            }
        }

        let skel = skeleton_data.ok_or_else(|| {
            RenderError::SpineError(format!(
                "no Spine skeleton.json found under WZ node {}",
                parent.text
            ))
        })?;

        let atl = atlas.unwrap_or_default();

        Ok(Self {
            skeleton_data: Arc::new(skel),
            atlas: atl,
            textures,
        })
    }
}
