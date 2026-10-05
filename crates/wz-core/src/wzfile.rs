//! WZ directory tree: entry discovery, version/offset resolution, and the
//! recursive read that produces the `.img` / sub-directory nodes.
//!
//! The hard part of modern PKG1 files is that image offsets are *hashed*: the
//! value stored in the directory has to be run through a keyed transform whose
//! key is derived from the client version, which in turn is only known from a
//! 2-byte field that was removed in KMST1132. So we preread the tree with no
//! decryption at all, derive candidate versions, and pick the one whose decoded
//! offsets tile the data section without overlapping.
//!
//! Ported from `Wz_File.GetDirTree` / `Pkg1OffsetCalc` / `WzVersionHasher`.

use crate::crypto::{self, Keystream, StringEncoding};
use crate::error::{Error, Result};
use crate::header::Header;
use crate::node::NodeId;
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
    let mut reader = file.sub(header.dir_start(), file.file_len() - header.dir_start())?;
    reader.seek(0);
    let addend = dir_entry_string_addend(header);
    preread_level(&mut reader, addend, &mut tree)?;
    tree.dir_end = header.dir_start() + reader.pos();
    Ok(tree)
}

fn preread_level(r: &mut Slice, addend: i32, out: &mut DirTree) -> Result<()> {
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
        let offset_pos = r.read_u32()? as u64;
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
        preread_level(r, addend, out)?;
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

/// `WzVersionHasher.ComputePkg1HashVersion`.
///
/// A rolling `sum = sum << 5; sum += (c + 1)` over the decimal version digits.
pub fn compute_pkg1_hash_version(version: u32) -> u32 {
    let text = version.to_string();
    let mut sum: u32 = 0;
    for ch in text.chars() {
        sum = sum.wrapping_shl(5);
        sum = sum.wrapping_add((ch as u32).wrapping_add(1));
    }
    sum
}

/// `WzVersionVerifier.Pkg1VersionIterator.CalcEncryptedVersion`.
fn calc_encrypted_version(hash_version: u32) -> u32 {
    0xFF ^ ((hash_version >> 24) & 0xFF)
        ^ ((hash_version >> 16) & 0xFF)
        ^ ((hash_version >> 8) & 0xFF)
        ^ (hash_version & 0xFF)
}

/// `Pkg1OffsetCalc.CalcOffset`.
///
/// The stored value is not an offset; it is a keyed, rotated, complemented
/// value that decodes to one.
pub fn pkg1_calc_offset(header_len: u32, hash_version: u32, file_pos: u64, hashed: u32) -> u64 {
    let mut o = (file_pos.wrapping_sub(header_len as u64)) as u32;
    o = !o;
    o = o.wrapping_mul(hash_version);
    o = o.wrapping_sub(0x581C3F6D);
    let distance = o & 0x1F;
    o = o.rotate_left(distance);
    o ^= hashed;
    o = o.wrapping_add(header_len.wrapping_mul(2));
    o as u64
}

/// A client version plus the key derived from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pkg1Version {
    pub wz_version: u32,
    pub hash_version: u32,
}

/// Candidate versions for a PKG1 header.
///
/// When the encver field is present it is only a checksum over the derived key,
/// so several versions can match and each has to be validated.
pub fn pkg1_candidate_versions(header: &Header) -> Vec<Pkg1Version> {
    let h = match header {
        Header::Pkg1(h) => h,
        _ => return Vec::new(),
    };
    if h.encver_missing {
        let v = 777;
        return vec![Pkg1Version {
            wz_version: v,
            hash_version: compute_pkg1_hash_version(v),
        }];
    }
    let mut out = Vec::new();
    for v in 1..=i16::MAX as u32 {
        let hv = compute_pkg1_hash_version(v);
        if calc_encrypted_version(hv) == h.encver as u32 {
            out.push(Pkg1Version {
                wz_version: v,
                hash_version: hv,
            });
        }
    }
    out
}

/// Check that decoded offsets tile the data section without overlapping.
fn validate_offsets(tree: &DirTree, header_len: u32, hash_version: u32, file_len: u64) -> bool {
    let mut ranges: Vec<(u64, u64)> = Vec::new();
    for node in &tree.nodes {
        let offs = pkg1_calc_offset(
            header_len,
            hash_version,
            node.offset_pos,
            node.hashed_offset,
        );
        if node.is_image() {
            let len = node.data_len;
            if (offs as i64) < tree.dir_end as i64 || len < 0 {
                return false;
            }
            let end = offs + len as u64;
            if end > file_len {
                return false;
            }
            ranges.push((offs, end));
        } else {
            // A sub-directory entry points back into the directory itself.
            if offs < tree.dir_start || offs + 1 > tree.dir_end {
                return false;
            }
            ranges.push((offs, offs + 1));
        }
    }
    ranges.sort_unstable();
    for w in ranges.windows(2) {
        if w[0].1 > w[1].0 {
            return false;
        }
    }
    true
}

/// Find the PKG1 version whose decoded offsets are self-consistent.
pub fn detect_pkg1_version(header: &Header, tree: &DirTree, file_len: u64) -> Option<Pkg1Version> {
    let header_len = header.header_size();
    pkg1_candidate_versions(header)
        .into_iter()
        .find(|&candidate| validate_offsets(tree, header_len, candidate.hash_version, file_len))
}

/// Detect the keystream from the preread's first entry name.
pub fn detect_key_type(tree: &DirTree, fallback: KeyTypeFallback) -> crypto::KeyType {
    match &tree.first_name {
        Some((raw, enc)) if !raw.is_empty() => crypto::detect_key_type(raw, *enc),
        _ => fallback.0,
    }
}

/// Wrapper so callers can pass "the key already known from the header".
#[derive(Clone, Copy, Debug)]
pub struct KeyTypeFallback(pub crypto::KeyType);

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
    let dir_start = header.dir_start();
    let mut reader = file.sub(dir_start, file.file_len() - dir_start)?;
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
        let offset_pos = r.read_u32()? as u64;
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
        read_level_into(tree, node, r, addend, header_len, hash_version, keys, out)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_version_matches_reference_algorithm() {
        // sum = (sum << 5) + (digit + 1) over the decimal version.
        assert_eq!(compute_pkg1_hash_version(0), '0' as u32 + 1);
        assert_eq!(compute_pkg1_hash_version(1), '1' as u32 + 1);
        let expected = {
            let mut s: u32 = 0;
            for c in ['7', '7', '7'] {
                s = (s << 5).wrapping_add(c as u32 + 1);
            }
            s
        };
        assert_eq!(compute_pkg1_hash_version(777), expected);
    }

    #[test]
    fn encrypted_version_is_an_xor_checksum() {
        // 0xFF xor every byte of the derived key.
        let hv = compute_pkg1_hash_version(777);
        let expected =
            0xFFu32 ^ ((hv >> 24) & 0xFF) ^ ((hv >> 16) & 0xFF) ^ ((hv >> 8) & 0xFF) ^ (hv & 0xFF);
        assert_eq!(calc_encrypted_version(hv), expected);
    }

    #[test]
    fn candidate_versions_respect_encver() {
        let v = 95u32;
        let hv = compute_pkg1_hash_version(v);
        let hdr = Header::Pkg1(crate::header::Pkg1Header {
            copyright: String::new(),
            header_size: 60,
            data_size: 0,
            file_size: 0,
            dir_start: 60,
            encver_missing: false,
            encver: calc_encrypted_version(hv) as u16,
        });
        let cands = pkg1_candidate_versions(&hdr);
        assert!(cands.iter().any(|c| c.wz_version == v), "{cands:?}");
    }

    #[test]
    fn missing_encver_pins_version_777() {
        let hdr = Header::Pkg1(crate::header::Pkg1Header {
            copyright: String::new(),
            header_size: 60,
            data_size: 0,
            file_size: 0,
            dir_start: 60,
            encver_missing: true,
            encver: 0,
        });
        let cands = pkg1_candidate_versions(&hdr);
        assert_eq!(cands.len(), 1);
        assert_eq!(cands[0].wz_version, 777);
    }

    #[test]
    fn offset_round_trips_through_the_hash_transform() {
        // Sanity: the transform is not the identity and is deterministic.
        let a = pkg1_calc_offset(60, 0x1234_5678, 200, 0xDEAD_BEEF);
        let b = pkg1_calc_offset(60, 0x1234_5678, 200, 0xDEAD_BEEF);
        assert_eq!(a, b);
        assert_ne!(a, 200);
    }

    /// Invert [`pkg1_calc_offset`], so tests can plant a known payload offset.
    ///
    /// The forward transform rotates by an amount derived from the value being
    /// rotated, so the amount is not directly recoverable. Instead we try all 32
    /// possible rotations and keep the one that round-trips.
    ///
    /// The transform multiplies by `hash_version`, so it is only invertible when
    /// that value is odd, which holds for any client version whose last decimal
    /// digit is even.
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
        // count + nodeType + len + name + dataLen + checksum + offsetPos + hash
        let dir_end = dir_start as usize + 1 + 1 + 1 + 5 + 1 + 1 + 4 + 4;
        let hashed = 0xAABB_CCDDu32;
        let offset_pos = invert_pkg1_offset(header_len, hash_version, dir_end as u64, hashed);
        assert_eq!(
            pkg1_calc_offset(header_len, hash_version, offset_pos, hashed),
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
        bytes.extend_from_slice(&(offset_pos as u32).to_le_bytes());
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

        let version = detect_pkg1_version(&header, &pre, file.file_len()).unwrap();
        assert_eq!(version.wz_version, 776, "offsets must validate for 776");
        assert_eq!(version.hash_version, hash_version);

        let mut tree = Tree::new();
        let root = tree.alloc("Test.wz");
        let mut imgs = Vec::new();
        read_dir_tree_into(
            &mut tree,
            root,
            &mut file,
            &header,
            crypto::KeyType::Bms,
            version,
            &mut imgs,
        )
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
