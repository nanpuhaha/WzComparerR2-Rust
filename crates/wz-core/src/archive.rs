//! Archive directory tree reading and unified format dispatch seam.
//!
//! Provides symmetrical directory tree reading and format dispatch across
//! PKG1 and PKG2 archives.

use crate::crypto::KeyType;
use crate::error::Result;
use crate::header::Header;
use crate::node::NodeId;
use crate::reader::Slice;
use crate::tree::Tree;

/// Directory entry node type: `.img` stored with a string offset.
pub(crate) const TYPE_STRING_REF_IMAGE: u8 = 0x02;
/// Directory entry node type: sub-directory.
pub(crate) const TYPE_DIRECTORY: u8 = 0x03;
/// Directory entry node type: `.img` with an inline name.
pub(crate) const TYPE_IMAGE: u8 = 0x04;

/// One entry of a directory listing, read from an archive.
#[derive(Debug, Clone)]
pub(crate) struct DirEntry {
    pub node_type: u8,
    pub name: String,
    pub data_len: i32,
    pub checksum: i32,
    /// Raw value stored in the offset field.
    pub offset_pos: u64,
    /// Raw hash field paired with `offset_pos`.
    pub hashed_offset: u32,
    /// Absolute offset of the payload, once resolved.
    pub offset: u64,
}

impl DirEntry {
    /// `true` when this entry is an `.img` rather than a sub-directory.
    pub(crate) fn is_image(&self) -> bool {
        self.node_type == TYPE_IMAGE || self.node_type == TYPE_STRING_REF_IMAGE
    }
}

/// Where an `.img` node ended up in the tree, and the entry that describes it.
#[derive(Debug, Clone)]
pub(crate) struct ImageBinding {
    pub node: NodeId,
    pub entry: DirEntry,
}

/// Open and read an archive (PKG1 or PKG2) into `tree` under `parent`.
///
/// Hides format detection and dispatch details behind a unified interface,
/// returning the resolved `KeyType` and detected client version number.
pub(crate) fn read_tree(
    tree: &mut Tree,
    parent: NodeId,
    file: &mut Slice,
    header: &Header,
    fallback_key: KeyType,
    out: &mut Vec<ImageBinding>,
) -> Result<(KeyType, Option<u32>)> {
    if header.is_pkg1() {
        let archive = crate::pkg1::open(file, header, fallback_key)?;
        archive.read_tree(tree, parent, file, out)?;
        Ok((archive.key, Some(archive.version.wz_version)))
    } else {
        crate::pkg2::read_dir_tree_pkg2(tree, parent, file, header, fallback_key, out)?;
        Ok((fallback_key, header.wz_version()))
    }
}
