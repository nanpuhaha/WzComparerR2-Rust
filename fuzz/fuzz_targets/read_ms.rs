//! Fuzz the `.ms` container path.
//!
//! This target exists for a reason no amount of `catch_unwind` can substitute
//! for. `read_entries` allocates `Vec::with_capacity(entry_count)` where
//! `entry_count` comes out of an SNOW-encrypted header, *before* it has read
//! that many records. A header can carry `i32::MAX` and still pass the hash
//! check, because the hash is computed from the same bytes that were just
//! decrypted — so the guard that rejects the file is the guard that also
//! authorises the claim.
//!
//! The consequence is that the request is for ~160 GB. Rust's allocator aborts
//! the process on failure: no unwind, no panic, no `Result`. Every in-process
//! harness — including `malformed.rs` — records that as a clean run and moves
//! on. A fuzzer runs each input in a subprocess, so the abort is a non-zero
//! exit with libFuzzer's crash artefact, which is a gate.
//!
//! The header block is the fuzzed region rather than the whole file, because
//! every field that matters (`salt_len`, `version`, `entry_count`) is either
//! there or derived from it, and the SNOW keystream is keyed on the file name.
//! Rebuilding the container around each candidate is what lets libFuzzer's
//! mutations reach `read_entries` at all.
#![no_main]

use libfuzzer_sys::fuzz_target;
use wz_core::ms::MsFile;
use wz_core::reader::Slice;
use wz_core::snow2::Snow2;

const MS_NAME: &str = "bundle.ms";

/// The 16-byte SNOW key for the 9-byte header block.
fn header_key(file_name: &str, salt: &str) -> [u8; 16] {
    let combined: Vec<char> = format!("{file_name}{salt}").chars().collect();
    let mut key = [0u8; 16];
    for (i, b) in key.iter_mut().enumerate() {
        *b = (combined[i % combined.len()] as u16).wrapping_add(i as u16) as u8;
    }
    key
}

/// Assemble a container whose header block is `plain_header`, encrypted with
/// the key the reader will derive, and whose declared hash matches it.
///
/// Keeping the hash self-consistent is the point: it is the only check between
/// the header and `Vec::with_capacity`, so an inconsistent header is refused
/// and the abort is unreachable.
fn build_from_header(plain_header: [u8; 9]) -> Vec<u8> {
    let file_name = MS_NAME;
    let salt = "s4lt";

    let rand_byte_count = file_name.chars().map(|c| c as usize).sum::<usize>() % 312 + 30;
    let rand_bytes: Vec<u8> = (0..rand_byte_count)
        .map(|i| (i as u8).wrapping_mul(7).wrapping_add(31))
        .collect();
    let salt_len = salt.as_bytes().len();
    let hashed_salt_len: i32 = i32::from(rand_bytes[0] ^ salt_len as u8);
    let salt_bytes: Vec<u8> = (0..salt_len)
        .flat_map(|i| [rand_bytes[i] ^ salt.as_bytes()[i], 0u8])
        .collect();

    // Recompute the hash from whatever the fuzzer chose, so the container is
    // always internally consistent. Without this the target spends its whole
    // budget on `hash check failed` and never reaches the allocator.
    let entry_count = i32::from_le_bytes([plain_header[5], plain_header[6], plain_header[7], plain_header[8]]);
    let salt_sum: i32 = salt_bytes
        .chunks_exact(2)
        .fold(0, |acc, pair| acc.wrapping_add(u16::from_le_bytes([pair[0], pair[1]]) as i32));
    let hash = hashed_salt_len
        .wrapping_add(i32::from(plain_header[4]))
        .wrapping_add(entry_count)
        .wrapping_add(salt_sum);
    let mut header_block = plain_header;
    header_block[0..4].copy_from_slice(&hash.to_le_bytes());
    Snow2::new(&header_key(file_name, salt), None).encrypt(&mut header_block);

    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(&rand_bytes);
    out.extend_from_slice(&hashed_salt_len.to_le_bytes());
    out.extend_from_slice(&salt_bytes);
    out.extend_from_slice(&header_block);
    let pad = file_name.chars().map(|c| (c as usize) * 3).sum::<usize>() % 212 + 33;
    out.extend(vec![0u8; pad]);
    // A generous table region, so a plausible `entry_count` is *read* rather
    // than refused for want of bytes — the failure under test is the
    // allocation, not the read.
    out.extend(vec![0u8; 64 * 1024]);
    out
}

fuzz_target!(|data: &[u8]| {
    if data.len() < 9 {
        return;
    }
    let mut plain_header = [0u8; 9];
    plain_header.copy_from_slice(&data[..9]);
    // Version 2 is the only one in the wild; anything else is refused before
    // the entry table, so pin it and let the fuzzer spend its bytes on the
    // fields that are actually unchecked.
    plain_header[4] = 2;

    let bytes = build_from_header(plain_header);
    let mut slice = Slice::from_bytes(bytes, MS_NAME);
    let _ = MsFile::open_bytes(&mut slice, MS_NAME);
});