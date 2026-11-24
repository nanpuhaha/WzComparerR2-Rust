//! Modern KMS/KMST `Data/` directory-based WZ structure saver.
//!
//! Recent MapleStory clients (KMS/KMST) have moved away from monolithic single-file
//! `.wz` archives to a hierarchical filesystem structure under a `Data/` folder.
//! In this structure, subdirectories mirror the logical category tree (e.g. `Character/Cap`,
//! `Item/Consume`, `Map/Map/Map1`), and individual `.img` properties are saved as standalone
//! binary `.img` files serialized with regional encryption (KMS, GMS, MSEA, BMS).

use std::fs;
use std::path::{Path, PathBuf};
use wz_core::crypto::KeyType;
use wz_core::node::{NodeData, NodeId};
use wz_core::Structure;

use crate::error::{PatcherError, Result};
use crate::repacker::serializer::PropertySerializer;

/// Configuration options for saving a WZ structure into a `Data/` directory.
#[derive(Debug, Clone)]
pub struct DataDirOptions {
    /// Cryptographic key applied to string and canvas payloads.
    pub key: KeyType,
    /// Whether to strip the root node name if it matches "Data" or the structure name.
    pub flatten_root: bool,
    /// Client version (used if packaging any hybrid archive shards).
    pub client_version: u32,
}

impl Default for DataDirOptions {
    fn default() -> Self {
        Self {
            key: KeyType::Kms, // Modern KMS default
            flatten_root: true,
            client_version: 400,
        }
    }
}

/// Execution summary of a `Data/` directory packaging run.
#[derive(Debug, Clone, Default)]
pub struct DataSaveReport {
    /// Number of standalone `.img` files written to disk.
    pub images_saved: usize,
    /// Number of subdirectories created on disk.
    pub directories_created: usize,
    /// Total bytes written across all `.img` files.
    pub total_bytes: u64,
    /// Relative or absolute paths of saved `.img` files.
    pub saved_images: Vec<PathBuf>,
}

/// Directory-based WZ exporter.
pub struct DataDirectorySaver;

impl DataDirectorySaver {
    /// Save an entire in-memory `Structure` into a modern `Data/` directory hierarchy.
    pub fn save(
        structure: &Structure,
        target_dir: &Path,
        options: &DataDirOptions,
    ) -> Result<DataSaveReport> {
        fs::create_dir_all(target_dir)?;

        let serializer = PropertySerializer::with_key(structure, options.key);
        let root_id = structure.root;
        let root_node = structure.tree.get(root_id);

        let mut report = DataSaveReport::default();

        // If the root node is "Data" (case-insensitive) or flatten_root is true,
        // we export its children directly into target_dir.
        let is_data_root = root_node.text.eq_ignore_ascii_case("data")
            || root_node.text.eq_ignore_ascii_case("wz")
            || options.flatten_root;

        if is_data_root {
            for &child_id in &root_node.children {
                let child = structure.tree.get(child_id);
                Self::export_node(
                    child_id,
                    child,
                    structure,
                    &serializer,
                    target_dir,
                    &mut report,
                )?;
            }
        } else {
            let sub_dir = target_dir.join(&root_node.text);
            fs::create_dir_all(&sub_dir)?;
            report.directories_created += 1;
            for &child_id in &root_node.children {
                let child = structure.tree.get(child_id);
                Self::export_node(
                    child_id,
                    child,
                    structure,
                    &serializer,
                    &sub_dir,
                    &mut report,
                )?;
            }
        }

        Ok(report)
    }

    fn export_node(
        node_id: NodeId,
        node: &NodeData,
        structure: &Structure,
        serializer: &PropertySerializer,
        current_dir: &Path,
        report: &mut DataSaveReport,
    ) -> Result<()> {
        let is_image = node.image.is_some() || node.text.ends_with(".img");

        if is_image {
            let filename = if node.text.ends_with(".img") {
                node.text.clone()
            } else {
                format!("{}.img", node.text)
            };

            let payload = serializer.serialize_image_node(node_id)?;
            let file_path = current_dir.join(&filename);

            fs::write(&file_path, &payload).map_err(|e| {
                PatcherError::RePackerError(format!(
                    "Failed to write image file {}: {e}",
                    file_path.display()
                ))
            })?;

            report.images_saved += 1;
            report.total_bytes += payload.len() as u64;
            report.saved_images.push(file_path);
        } else {
            // Sub-directory node
            let dir_name = &node.text;
            let next_dir = current_dir.join(dir_name);
            if !next_dir.exists() {
                fs::create_dir_all(&next_dir)?;
                report.directories_created += 1;
            }

            for &child_id in &node.children {
                let child = structure.tree.get(child_id);
                Self::export_node(child_id, child, structure, serializer, &next_dir, report)?;
            }
        }

        Ok(())
    }
}
