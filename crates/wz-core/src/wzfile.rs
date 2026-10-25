//! WZ directory tree: entry discovery and the recursive read that produces the
//! `.img` / sub-directory nodes. Version and offset resolution live in
//! [`crate::pkg1`].
//!
//! Ported from `Wz_File.GetDirTree`.

use crate::crypto::{self, Keystream, StringEncoding};
use crate::error::{Error, Result};
use crate::header::Header;
use crate::node::NodeId;
use crate::pkg1::{pkg1_calc_offset, Pkg1Version};
use crate::reader::Slice;
use crate::tree::Tree;

/// Directory entry node type: `.img` stored with a string offset.
pub const TYPE_STRING_REF_IMAGE: u8 = 0x02;
/// Directory entry node type: sub-directory.
pub const TYPE_DIRECTORY: u8 = 0x03;
/// Directory entry node type: `.img` with an inline name.
pub const TYPE_IMAGE: u8 = 0x04;

/// One entry of a directory listing, read without decryption.
#[derive(Debug, Clone)]
pub struct DirEntry {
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
    pub fn is_image(&self) -> bool {
        self.node_type == TYPE_IMAGE || self.node_type == TYPE_STRING_REF_IMAGE
    }
}

/// Flattened, pre-order view of the whole directory tree.
#[derive(Debug, Default)]
pub struct DirTree {
    pub nodes: Vec<DirEntry>,
    /// Offset of the first directory entry.
    pub dir_start: u64,
    /// Offset just past the last directory entry — image payloads start here.
    pub dir_end: u64,
    /// Raw bytes of the first inline entry name, for key-type detection.
    pub first_name: Option<(Vec<u8>, StringEncoding)>,
}

/// A window over the directory section, or an error if it starts past the end.
fn dir_reader(file: &mut Slice, header: &Header) -> Result<Slice> {
    let start = header.dir_start();
    let len = file
        .file_len()
        .checked_sub(start)
        .ok_or_else(|| Error::invalid("directory starts past the end of the file"))?;
    file.sub(start, len)
}

fn dir_entry_string_addend(header: &Header) -> i32 {
    match header {
        // KMST1132+ removed the encver field, shifting every string reference.
        Header::Pkg1(h) if h.encver_missing => 2,
        Header::Pkg1(_) => -1,
        _ => 0,
    }
}

/// Read the directory tree without decrypting names.
///
/// Names are skipped rather than decoded so that key detection can run on the
/// raw bytes afterwards.
pub fn preread(file: &mut Slice, header: &Header) -> Result<DirTree> {
    let mut tree = DirTree {
        dir_start: header.dir_start(),
        ..Default::default()
    };
    let mut reader = dir_reader(file, header)?;
    reader.seek(0);
    let addend = dir_entry_string_addend(header);
    preread_level(&mut reader, header.dir_start(), addend, &mut tree)?;
    tree.dir_end = header.dir_start() + reader.pos();
    Ok(tree)
}

fn preread_level(r: &mut Slice, dir_start: u64, addend: i32, out: &mut DirTree) -> Result<()> {
    let count = r.read_compressed_i32()?;
    let mut subdirs = 0usize;
    for _ in 0..count {
        let node_type = r.read_u8()?;
        let name;
        match node_type {
            TYPE_STRING_REF_IMAGE => {
                r.read_i32()?; // string reference; resolved in the real pass
                name = String::new();
            }
            TYPE_DIRECTORY | TYPE_IMAGE => {
                let (raw, enc) = r.read_string_raw()?;
                if out.first_name.is_none() {
                    out.first_name = Some((raw.clone(), enc));
                }
                name = decode_without_keys(&raw, enc);
            }
            other => {
                return Err(Error::invalid(format!(
                    "unknown directory node type 0x{other:02X}"
                )))
            }
        }
        let data_len = r.read_compressed_i32()?;
        let checksum = r.read_compressed_i32()?;
        // The directory stores only the hashed offset; the position it is
        // mixed with is that field's own absolute file position.
        let offset_pos = dir_start + r.pos();
        let hashed_offset = r.read_u32()?;
        if node_type == TYPE_DIRECTORY {
            subdirs += 1;
        }
        let _ = addend;
        out.nodes.push(DirEntry {
            node_type,
            name,
            data_len,
            checksum,
            offset_pos,
            hashed_offset,
            offset: 0,
        });
    }
    for _ in 0..subdirs {
        preread_level(r, dir_start, addend, out)?;
    }
    Ok(())
}

/// Undo the wire mask (but not the keystream) to get a readable name.
///
/// Prereading happens before the key type is known, so this yields the best
/// guess available: the name with the position-dependent mask removed. It is
/// used for logging and for the structural checks in [`preread`]; the real
/// decrypted names come from the second pass.
fn decode_without_keys(raw: &[u8], enc: StringEncoding) -> String {
    let mut buf = raw.to_vec();
    match enc {
        StringEncoding::Ascii => {
            crypto::apply_ascii_mask(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        }
        StringEncoding::Utf16 => {
            crypto::apply_utf16_mask(&mut buf);
            let units: Vec<u16> = buf
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        }
        StringEncoding::Empty => String::new(),
    }
}

/// Where an `.img` node ended up in the tree, and the entry that describes it.
#[derive(Debug, Clone)]
pub struct ImageBinding {
    pub node: NodeId,
    pub entry: DirEntry,
}

/// Read the directory tree into `tree`, attaching nodes under `parent`.
///
/// This mirrors `Wz_File.GetDirTree`: images are attached as they are read,
/// and a sub-directory's own entry block appears *after* every entry of its
/// parent level, so the recursion has to defer to a second pass per level.
pub fn read_dir_tree_into(
    tree: &mut Tree,
    parent: NodeId,
    file: &mut Slice,
    header: &Header,
    key: crypto::KeyType,
    version: Pkg1Version,
    out: &mut Vec<ImageBinding>,
) -> Result<()> {
    let mut reader = dir_reader(file, header)?;
    reader.seek(0);
    let mut keys = Keystream::new(key);
    let addend = dir_entry_string_addend(header);
    // Only PKG1's offset transform is implemented. PKG2's is a different,
    // partly lossy algorithm, so guessing here would produce plausible-looking
    // but wrong offsets — worse than refusing.
    if !header.is_pkg1() {
        return Err(Error::unsupported(
            "PKG2 archives use a different offset transform and are not supported yet",
        ));
    }
    read_level_into(
        tree,
        parent,
        &mut reader,
        header.dir_start(),
        addend,
        header.header_size(),
        version.hash_version,
        &mut keys,
        out,
    )
}

#[allow(clippy::too_many_arguments)]
fn read_level_into(
    tree: &mut Tree,
    parent: NodeId,
    r: &mut Slice,
    dir_start: u64,
    addend: i32,
    header_len: u32,
    hash_version: u32,
    keys: &mut Keystream,
    out: &mut Vec<ImageBinding>,
) -> Result<()> {
    let count = r.read_compressed_i32()?;
    if count < 0 {
        return Err(Error::invalid(format!(
            "negative directory entry count {count}"
        )));
    }
    let mut subdir_nodes: Vec<NodeId> = Vec::new();

    for _ in 0..count {
        let node_type = r.read_u8()?;
        let name = match node_type {
            TYPE_STRING_REF_IMAGE => {
                let raw = r.read_i32()?;
                let target = raw.checked_add(addend).filter(|v| *v >= 0).ok_or_else(|| {
                    Error::invalid("negative string reference in directory entry")
                })?;
                r.read_string_at(target as u64, keys)?
            }
            TYPE_DIRECTORY | TYPE_IMAGE => r.read_string(keys)?,
            other => {
                return Err(Error::invalid(format!(
                    "unknown directory node type 0x{other:02X}"
                )))
            }
        };
        let data_len = r.read_compressed_i32()?;
        let checksum = r.read_compressed_i32()?;
        // The directory stores only the hashed offset; the position it is
        // mixed with is that field's own absolute file position.
        let offset_pos = dir_start + r.pos();
        let hashed_offset = r.read_u32()?;
        let offset = pkg1_calc_offset(header_len, hash_version, offset_pos, hashed_offset);

        let entry = DirEntry {
            node_type,
            name: name.clone(),
            data_len,
            checksum,
            offset_pos,
            hashed_offset,
            offset,
        };
        let node = tree.add_child(parent, name);
        if entry.is_image() {
            out.push(ImageBinding { node, entry });
        } else {
            subdir_nodes.push(node);
        }
    }

    // Sub-directory payloads immediately follow this level's entries, in order.
    for node in subdir_nodes {
        read_level_into(
            tree,
            node,
            r,
            dir_start,
            addend,
            header_len,
            hash_version,
            keys,
            out,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pkg1::{self, calc_encrypted_version, compute_pkg1_hash_version, pkg1_calc_offset};

    /// Invert [`pkg1_calc_offset`], so tests can plant a known payload offset.
    ///
    /// The forward transform rotates by an amount derived from the value being
    /// rotated, so the amount is not directly recoverable. Instead we try all 32
    /// possible rotations and keep the one that round-trips.
    ///
    /// The transform multiplies by `hash_version`, so it is only invertible when
    /// that value is odd, which holds for any client version whose last decimal
    /// digit is even.
    #[allow(dead_code)]
    fn invert_pkg1_offset(header_len: u32, hash_version: u32, offset: u64, hashed: u32) -> u64 {
        for k in 0..32u32 {
            let mut o = (offset as u32).wrapping_sub(header_len.wrapping_mul(2));
            o ^= hashed;
            o = o.rotate_right(k);
            o = o.wrapping_add(0x581C3F6D);
            o = mul_inv32(hash_version, o);
            o = !o;
            let pos = o.wrapping_add(header_len) as u64;
            if pkg1_calc_offset(header_len, hash_version, pos, hashed) == offset {
                return pos;
            }
        }
        panic!("no rotation inverts the offset transform")
    }

    /// Solve `a * x == b (mod 2^32)` for an odd `a`, by Newton iteration.
    #[allow(dead_code)]
    fn mul_inv32(a: u32, b: u32) -> u32 {
        assert_eq!(a & 1, 1, "modular inverse needs an odd multiplier");
        let mut inv = a;
        for _ in 0..5 {
            // Each pass doubles the number of correct bits.
            inv = inv.wrapping_mul(2u32.wrapping_sub(a.wrapping_mul(inv)));
        }
        inv.wrapping_mul(b)
    }

    /// Build a one-level PKG1 directory listing by hand and read it back.
    ///
    /// Uses client version 776 because its derived key is *odd*, which is what
    /// makes the offset transform invertible enough to plant a known payload
    /// offset in a synthetic file.
    #[test]
    fn reads_a_single_level_listing() {
        let hash_version = compute_pkg1_hash_version(776);
        assert_eq!(hash_version & 1, 1, "776 must give an invertible key");
        let header_len = 32u32;
        let encver = calc_encrypted_version(hash_version) as u16;
        let dir_start = header_len as u64 + 2; // header + encver

        let payload = vec![0xAB; 64];
        // count + nodeType + len + name + dataLen + checksum + hash
        let dir_end = dir_start as usize + 1 + 1 + 1 + 5 + 1 + 1 + 4;
        // The offset is mixed with the position of the hashed field itself,
        // which is the last four bytes of the entry.
        let hashed_pos = dir_end as u64 - 4;
        let rotated = (pkg1_calc_offset(header_len, hash_version, hashed_pos, 0) as u32)
            .wrapping_sub(header_len * 2);
        let hashed = rotated ^ (dir_end as u32).wrapping_sub(header_len * 2);
        assert_eq!(
            pkg1_calc_offset(header_len, hash_version, hashed_pos, hashed),
            dir_end as u64,
            "the offset transform must round-trip"
        );

        let mut bytes: Vec<u8> = vec![0u8; header_len as usize];
        bytes.extend_from_slice(&encver.to_le_bytes());
        bytes.push(1); // one entry
        bytes.push(TYPE_IMAGE); // node type 0x04: inline name, image payload
                                // Inline image name; BMS means only the wire mask is left to undo.
        let name = b"T.img";
        bytes.push((name.len() as i8).wrapping_neg() as u8);
        for (i, b) in name.iter().enumerate() {
            bytes.push(b ^ (0xAAu8).wrapping_add(i as u8));
        }
        bytes.push(payload.len() as u8); // data_len
        bytes.push(7); // checksum
        bytes.extend_from_slice(&hashed.to_le_bytes());
        bytes.extend_from_slice(&payload);

        let p = temp_path("single-level");
        std::fs::write(&p, &bytes).unwrap();
        let mut file = Slice::open(&p).unwrap();

        let header = Header::Pkg1(crate::header::Pkg1Header {
            copyright: String::new(),
            header_size: header_len as i32,
            data_size: payload.len() as i64,
            file_size: bytes.len() as i64,
            dir_start,
            encver_missing: false,
            encver,
        });

        let pre = preread(&mut file, &header).unwrap();
        assert_eq!(pre.nodes.len(), 1);
        assert_eq!(pre.nodes[0].name, "T.img");

        let archive = pkg1::open(&mut file, &header, crypto::KeyType::Bms).unwrap();
        assert_eq!(
            archive.version.wz_version, 776,
            "offsets must validate for 776"
        );
        assert_eq!(archive.version.hash_version, hash_version);

        let mut tree = Tree::new();
        let root = tree.alloc("Test.wz");
        let mut imgs = Vec::new();
        archive
            .read_tree(&mut tree, root, &mut file, &mut imgs)
            .unwrap();

        assert_eq!(imgs.len(), 1);
        assert_eq!(imgs[0].entry.name, "T.img");
        assert_eq!(imgs[0].entry.offset, dir_end as u64);
        assert_eq!(tree.child(root, "T.img"), Some(imgs[0].node));
    }

    fn temp_path(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("wz-wzfile-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(format!("{tag}.wz"))
    }
}
