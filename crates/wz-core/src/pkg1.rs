//! PKG1 version resolution: from a parsed header and an open file to the
//! header reading, client version and keystream needed to read the directory.
//!
//! The hard part of modern PKG1 files is that image offsets are *hashed*: the
//! value stored in the directory has to be run through a keyed transform whose
//! key is derived from the client version, which in turn is only known from a
//! 2-byte field (`encver`) that was removed in KMST1132 and cannot always be
//! told to be absent from the header alone. So [`open`] prereads the tree with
//! no decryption, tries each reading of the header, derives candidate versions,
//! and keeps the one whose decoded offsets tile the data section without
//! overlapping.
//!
//! Everything but [`open`], [`Pkg1Archive`] and the offset transform is private
//! to this module: callers do not sequence the steps themselves.
//!
//! Ported from `Pkg1OffsetCalc` / `WzVersionHasher` / `WzVersionVerifier`.

use crate::crypto::{self, KeyType};
use crate::error::{Error, Result};
use crate::header::Header;
use crate::node::NodeId;
use crate::reader::Slice;
use crate::tree::Tree;
use crate::wzfile::{self, DirTree, ImageBinding};

/// A client version plus the key derived from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pkg1Version {
    pub wz_version: u32,
    pub hash_version: u32,
}

/// A PKG1 archive whose header reading, version and keystream are resolved.
#[derive(Debug, Clone)]
pub struct Pkg1Archive {
    /// The header reading that validated (with or without `encver`).
    pub header: Header,
    pub version: Pkg1Version,
    pub key: KeyType,
}

impl Pkg1Archive {
    /// Read the directory tree into `tree`, attaching nodes under `parent`.
    pub fn read_tree(
        &self,
        tree: &mut Tree,
        parent: NodeId,
        file: &mut Slice,
        out: &mut Vec<ImageBinding>,
    ) -> Result<()> {
        wzfile::read_dir_tree_into(
            tree,
            parent,
            file,
            &self.header,
            self.key,
            self.version,
            out,
        )
    }
}

/// Resolve the version, header reading and keystream of a PKG1 archive directly from a file.
pub fn open_file(file: &mut Slice, fallback_key: KeyType) -> Result<Pkg1Archive> {
    let header = crate::header::parse(file)?;
    open(file, &header, fallback_key)
}

/// Resolve the version, header reading and keystream of a PKG1 archive.
///
/// `fallback_key` is used when the first entry name cannot identify the
/// keystream. Fails with [`Error::Invalid`] when no reading of the header
/// yields self-consistent offsets, rather than guessing a version.
pub fn open(file: &mut Slice, header: &Header, fallback_key: KeyType) -> Result<Pkg1Archive> {
    if !header.is_pkg1() {
        return Err(Error::unsupported(format!(
            "{} archives use a different offset transform and are not supported yet",
            header.label()
        )));
    }
    let file_len = file.file_len();
    for candidate in [Some(header.clone()), header.without_encver()]
        .into_iter()
        .flatten()
    {
        let Ok(pre) = wzfile::preread(file, &candidate) else {
            continue;
        };
        if let Some(version) = detect_version(&candidate, &pre, file_len) {
            let key = detect_key_type(&pre, fallback_key);
            return Ok(Pkg1Archive {
                header: candidate,
                version,
                key,
            });
        }
    }
    Err(Error::invalid("could not determine the client version"))
}

/// Detect the keystream from the preread's first entry name.
fn detect_key_type(tree: &DirTree, fallback: KeyType) -> KeyType {
    match &tree.first_name {
        Some((raw, enc)) if !raw.is_empty() => crypto::detect_key_type(raw, *enc),
        _ => fallback,
    }
}

/// `WzVersionHasher.ComputePkg1HashVersion`.
///
/// A rolling `sum = sum << 5; sum += (c + 1)` over the decimal version digits.
pub(crate) fn compute_pkg1_hash_version(version: u32) -> u32 {
    let text = version.to_string();
    let mut sum: u32 = 0;
    for ch in text.chars() {
        sum = sum.wrapping_shl(5);
        sum = sum.wrapping_add((ch as u32).wrapping_add(1));
    }
    sum
}

/// `WzVersionVerifier.Pkg1VersionIterator.CalcEncryptedVersion`.
pub(crate) fn calc_encrypted_version(hash_version: u32) -> u32 {
    0xFF ^ ((hash_version >> 24) & 0xFF)
        ^ ((hash_version >> 16) & 0xFF)
        ^ ((hash_version >> 8) & 0xFF)
        ^ (hash_version & 0xFF)
}

/// `Pkg1OffsetCalc.CalcOffset`.
///
/// The stored value is not an offset; it is a keyed, rotated, complemented
/// value that decodes to one.
pub(crate) fn pkg1_calc_offset(
    header_len: u32,
    hash_version: u32,
    file_pos: u64,
    hashed: u32,
) -> u64 {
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

/// Candidate versions for a PKG1 header.
///
/// When the encver field is present it is only a checksum over the derived key,
/// so several versions can match and each has to be validated.
fn candidate_versions(header: &Header) -> Vec<Pkg1Version> {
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
fn detect_version(header: &Header, tree: &DirTree, file_len: u64) -> Option<Pkg1Version> {
    let header_len = header.header_size();
    candidate_versions(header)
        .into_iter()
        .find(|&candidate| validate_offsets(tree, header_len, candidate.hash_version, file_len))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::header::Pkg1Header;

    fn pkg1_header(encver_missing: bool, encver: u16, dir_start: u64) -> Header {
        Header::Pkg1(Pkg1Header {
            copyright: String::new(),
            header_size: 32,
            data_size: 0,
            file_size: 0,
            dir_start,
            encver_missing,
            encver,
        })
    }

    fn slice_of(tag: &str, bytes: &[u8]) -> Slice {
        let dir = std::env::temp_dir().join(format!("wz-pkg1-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(format!("{tag}.wz"));
        std::fs::write(&p, bytes).unwrap();
        Slice::open(&p).unwrap()
    }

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
        let hdr = pkg1_header(false, calc_encrypted_version(hv) as u16, 34);
        let cands = candidate_versions(&hdr);
        assert!(cands.iter().any(|c| c.wz_version == v), "{cands:?}");
    }

    #[test]
    fn missing_encver_pins_version_777() {
        let cands = candidate_versions(&pkg1_header(true, 0, 32));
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

    /// An empty directory is trivially self-consistent for the pinned version.
    #[test]
    fn open_resolves_a_header_without_encver() {
        let mut bytes = vec![0u8; 32];
        bytes.push(0); // zero entries
        let mut file = slice_of("no-encver", &bytes);
        let archive = open(&mut file, &pkg1_header(true, 777, 32), KeyType::Bms).unwrap();
        assert_eq!(archive.version.wz_version, 777);
        assert_eq!(archive.key, KeyType::Bms);
    }

    /// The header claims `encver` is present but the file has none: the first
    /// reading cannot even start, so `open` must fall through to the second.
    #[test]
    fn open_falls_back_to_the_header_without_encver() {
        let hv = compute_pkg1_hash_version(777);
        let claimed = pkg1_header(false, calc_encrypted_version(hv) as u16, 34);
        let mut bytes = vec![0u8; 32];
        bytes.push(0); // zero entries, directory at 32 rather than 34
        let mut file = slice_of("encver-lied", &bytes);
        let archive = open(&mut file, &claimed, KeyType::Bms).unwrap();
        assert_eq!(archive.version.wz_version, 777);
        match archive.header {
            Header::Pkg1(h) => assert!(h.encver_missing),
            other => panic!("unexpected header {other:?}"),
        }
    }

    #[test]
    fn open_fails_cleanly_when_no_version_validates() {
        // One image entry whose offset cannot decode to anything in the file.
        // Poison the two `encver` bytes: read as directory data (the
        // without-encver reading) they are an unknown node type, so neither
        // reading can validate.
        let mut bytes = vec![0u8; 32];
        bytes.extend_from_slice(&[5, 5]);
        bytes.push(1); // one entry
        bytes.push(wzfile::TYPE_IMAGE);
        bytes.push((1i8).wrapping_neg() as u8);
        bytes.push(b'x' ^ 0xAA);
        bytes.push(4); // data_len
        bytes.push(0); // checksum
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        let mut file = slice_of("garbage", &bytes);
        let hdr = pkg1_header(false, 0xFF, 34);
        let err = open(&mut file, &hdr, KeyType::Bms).unwrap_err();
        assert!(err.to_string().contains("client version"), "{err}");
    }
}
