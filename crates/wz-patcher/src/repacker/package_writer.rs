//! Package container writer for PKG1 WZ archives.

use wz_core::crypto::KeyType;

use crate::error::{PatcherError, Result};
use crate::repacker::serializer::{compute_image_checksum, write_wz_string_with_key};

pub const DEFAULT_HEADER_LEN: u32 = 60;
pub const TYPE_DIRECTORY: u8 = 0x03;
pub const TYPE_IMAGE: u8 = 0x04;

/// Emit a fixed 5-byte wide variable-length integer (0x80 + i32 LE).
///
/// Using the wide escape ensures every offset field occupies fixed, predictable
/// bytes in directory listings.
pub fn write_vint_wide(v: i32, out: &mut Vec<u8>) {
    out.push(0x80);
    out.extend_from_slice(&v.to_le_bytes());
}

/// Represents a node to be packed into the WZ directory tree.
#[derive(Debug, Clone)]
pub enum PackageNode {
    /// A sub-directory containing child nodes.
    Directory {
        name: String,
        children: Vec<PackageNode>,
    },
    /// An image payload (.img).
    Image { name: String, payload: Vec<u8> },
}

impl PackageNode {
    /// Bytes this entry occupies in its own level's directory listing.
    pub fn listing_len(&self) -> usize {
        let name_len = match self {
            PackageNode::Directory { name, .. } => name.len(),
            PackageNode::Image { name, .. } => name.len(),
        };
        // 1(type) + 1(mask_len) + name_len + 5(wide vint len) + 5(wide vint checksum) + 4(hashed u32)
        1 + 1 + name_len + 5 + 5 + 4
    }

    /// Total bytes this subtree's listings occupy, including recursive child listings.
    pub fn listing_len_recursive(nodes: &[PackageNode]) -> usize {
        let mut total = 5; // 5 bytes for this level's wide entry count
        for n in nodes {
            total += n.listing_len();
        }
        for n in nodes {
            if let PackageNode::Directory { children, .. } = n {
                total += PackageNode::listing_len_recursive(children);
            }
        }
        total
    }
}

/// Compute version key for PKG1 archives.
pub fn compute_pkg1_hash_version(version: u32) -> u32 {
    let mut sum: u32 = 0;
    for ch in version.to_string().chars() {
        sum = sum
            .wrapping_shl(5)
            .wrapping_add((ch as u32).wrapping_add(1));
    }
    sum
}

/// Calculate decoded offset from wire offset and hash.
pub fn pkg1_calc_offset(header_len: u32, hash_version: u32, file_pos: u64, hashed: u32) -> u64 {
    let mut o = (file_pos.wrapping_sub(header_len as u64)) as u32;
    o = !o;
    o = o.wrapping_mul(hash_version);
    o = o.wrapping_sub(0x581C_3F6D);
    let distance = o & 0x1F;
    o = o.rotate_left(distance);
    o ^= hashed;
    o = o.wrapping_add(header_len.wrapping_mul(2));
    o as u64
}

/// Solve for the `hashed` field that causes offset decoding to yield `target`.
pub fn solve_hashed(header_len: u32, hash_version: u32, offset_pos: u64, target: u64) -> u32 {
    let base = pkg1_calc_offset(header_len, hash_version, offset_pos, 0);
    let pre = base.wrapping_sub(header_len as u64 * 2);
    (pre ^ target.wrapping_sub(header_len as u64 * 2)) as u32
}

struct Slot {
    offset_pos: u64,
    hashed: u32,
}

/// Pre-calculate wire offset positions for directory entries and image payloads.
fn plan_positions(
    nodes: &[PackageNode],
    cursor: &mut u64,
    dir_positions: &mut Vec<(u64, usize)>,
    dir_targets: &mut Vec<u64>,
    image_positions: &mut Vec<u64>,
    key: KeyType,
) {
    let mut temp = Vec::new();
    write_vint_wide(nodes.len() as i32, &mut temp);
    *cursor += temp.len() as u64;

    let mut subdirs = Vec::new();

    for n in nodes {
        match n {
            PackageNode::Directory { name, children } => {
                let mut entry = Vec::new();
                entry.push(TYPE_DIRECTORY);
                write_wz_string_with_key(name, key, &mut entry);
                write_vint_wide(0, &mut entry);
                write_vint_wide(0, &mut entry);
                *cursor += entry.len() as u64;
                let dir_id = dir_targets.len();
                dir_targets.push(0); // placeholder
                dir_positions.push((*cursor, dir_id));
                *cursor += 4; // hashed u32
                subdirs.push((dir_id, children));
            }
            PackageNode::Image { name, payload } => {
                let mut entry = Vec::new();
                entry.push(TYPE_IMAGE);
                write_wz_string_with_key(name, key, &mut entry);
                write_vint_wide(payload.len() as i32, &mut entry);
                write_vint_wide(compute_image_checksum(payload), &mut entry);
                *cursor += entry.len() as u64;
                image_positions.push(*cursor);
                *cursor += 4; // hashed u32
            }
        }
    }

    for (dir_id, children) in subdirs {
        dir_targets[dir_id] = *cursor;
        plan_positions(
            children,
            cursor,
            dir_positions,
            dir_targets,
            image_positions,
            key,
        );
    }
}

/// Emit directory listings into stream using solved slots.
fn emit_level(
    nodes: &[PackageNode],
    dir_slots: &[Slot],
    image_slots: &[Slot],
    dir_idx: &mut usize,
    img_idx: &mut usize,
    bytes: &mut Vec<u8>,
    key: KeyType,
) {
    write_vint_wide(nodes.len() as i32, bytes);
    for n in nodes {
        match n {
            PackageNode::Directory { name, .. } => {
                bytes.push(TYPE_DIRECTORY);
                write_wz_string_with_key(name, key, bytes);
                write_vint_wide(0, bytes); // data length
                write_vint_wide(0, bytes); // checksum
                let s = &dir_slots[*dir_idx];
                assert_eq!(bytes.len() as u64, s.offset_pos);
                bytes.extend_from_slice(&s.hashed.to_le_bytes());
                *dir_idx += 1;
            }
            PackageNode::Image { name, payload } => {
                bytes.push(TYPE_IMAGE);
                write_wz_string_with_key(name, key, bytes);
                write_vint_wide(payload.len() as i32, bytes);
                write_vint_wide(compute_image_checksum(payload), bytes);
                let s = &image_slots[*img_idx];
                assert_eq!(bytes.len() as u64, s.offset_pos);
                bytes.extend_from_slice(&s.hashed.to_le_bytes());
                *img_idx += 1;
            }
        }
    }

    for n in nodes {
        if let PackageNode::Directory { children, .. } = n {
            emit_level(
                children,
                dir_slots,
                image_slots,
                dir_idx,
                img_idx,
                bytes,
                key,
            );
        }
    }
}

fn collect_images<'a>(nodes: &'a [PackageNode], out: &mut Vec<(&'a str, &'a [u8])>) {
    for n in nodes {
        match n {
            PackageNode::Directory { children, .. } => {
                collect_images(children, out);
            }
            PackageNode::Image { name, payload } => {
                out.push((name, payload));
            }
        }
    }
}

/// Assembles a compliant PKG1 WZ archive byte buffer using a specific regional encryption key.
pub fn build_pkg1_archive_with_key(
    nodes: &[PackageNode],
    client_version: u32,
    header_len: u32,
    key: KeyType,
) -> Result<Vec<u8>> {
    let hv = compute_pkg1_hash_version(client_version);
    let encver = {
        let mut e = 0xFFu32;
        for shift in [24, 16, 8, 0] {
            e ^= (hv >> shift) & 0xFF;
        }
        e as u16
    };

    let dir_start = header_len as u64 + 2; // header + encver
    let dir_end = dir_start + PackageNode::listing_len_recursive(nodes) as u64;

    let mut dir_positions = Vec::new();
    let mut dir_targets = Vec::new();
    let mut image_positions = Vec::new();
    let mut cursor_plan = dir_start;
    plan_positions(
        nodes,
        &mut cursor_plan,
        &mut dir_positions,
        &mut dir_targets,
        &mut image_positions,
        key,
    );

    if cursor_plan != dir_end {
        return Err(PatcherError::RePackerError(format!(
            "Directory size planning mismatch: expected {}, got {}",
            dir_end, cursor_plan
        )));
    }

    // Sub-directories point to their own child listing start offset inside the directory section
    let dir_slots: Vec<Slot> = dir_positions
        .iter()
        .map(|&(pos, dir_id)| {
            let target = dir_targets[dir_id];
            Slot {
                offset_pos: pos,
                hashed: solve_hashed(header_len, hv, pos, target),
            }
        })
        .collect();

    // Images are placed contiguously immediately after directory listings
    let mut images = Vec::new();
    collect_images(nodes, &mut images);

    let mut cursor = dir_end;
    let mut image_slots = Vec::with_capacity(images.len());
    for (i, (_, payload)) in images.iter().enumerate() {
        let pos = image_positions[i];
        image_slots.push(Slot {
            offset_pos: pos,
            hashed: solve_hashed(header_len, hv, pos, cursor),
        });
        cursor += payload.len() as u64;
    }
    let data_end = cursor;

    // Header buffer
    let mut bytes = vec![0u8; header_len as usize];
    bytes[0..4].copy_from_slice(b"PKG1");
    bytes[4..12].copy_from_slice(&((data_end - dir_start) as i64).to_le_bytes());
    bytes[12..16].copy_from_slice(&(header_len as i32).to_le_bytes());
    bytes.extend_from_slice(&encver.to_le_bytes());

    // Emit listings
    let mut dir_idx = 0usize;
    let mut img_idx = 0usize;
    emit_level(
        nodes,
        &dir_slots,
        &image_slots,
        &mut dir_idx,
        &mut img_idx,
        &mut bytes,
        key,
    );

    assert_eq!(bytes.len() as u64, dir_end);

    // Append image payloads
    for (_, payload) in images {
        bytes.extend_from_slice(payload);
    }

    Ok(bytes)
}

/// Assembles a compliant PKG1 WZ archive byte buffer (default BMS key).
pub fn build_pkg1_archive(
    nodes: &[PackageNode],
    client_version: u32,
    header_len: u32,
) -> Result<Vec<u8>> {
    build_pkg1_archive_with_key(nodes, client_version, header_len, KeyType::Bms)
}
