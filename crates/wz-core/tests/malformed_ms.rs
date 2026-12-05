//! Malformed-input coverage for the `.ms` container.
//!
//! Why this is a second file rather than more cases in `malformed.rs`: that file
//! sweeps a PKG1 fixture, and `Structure::from_bytes` sniffs the container from
//! the leading magic, so a PKG1 fixture cannot reach a single line of `ms.rs`.
//! The "a WZ reader must never panic" invariant is therefore proven for one of
//! the three container parsers. This file builds an MS container byte by byte
//! so the sweep lands on that path instead.

use wz_core::ms::MsFile;
use wz_core::reader::Slice;
use wz_core::snow2::Snow2;

/// The file name is load-bearing: its bytes fix `rand_byte_count`, the pad
/// length and both key derivations.
const MS_NAME: &str = "bundle.ms";

// ---- fixture builder ------------------------------------------------------
//
// Mirrors `ms.rs::read_header` / `read_entries` field for field. A builder that
// drifts from the parser yields a fixture the parser rejects at the header,
// which would make every sweep below vacuously green — so
// `a_built_container_parses` is the guard on this whole file.

/// The 16-byte SNOW key for the 9-byte header block.
fn header_key(file_name: &str, salt: &str) -> [u8; 16] {
    let combined: Vec<char> = format!("{file_name}{salt}").chars().collect();
    let mut key = [0u8; 16];
    for (i, b) in key.iter_mut().enumerate() {
        *b = (combined[i % combined.len()] as u16).wrapping_add(i as u16) as u8;
    }
    key
}

/// The 16-byte SNOW key for the entry table.
fn entry_key(file_name_with_salt: &str) -> [u8; 16] {
    let chars: Vec<u32> = file_name_with_salt.encode_utf16().map(u32::from).collect();
    let len = chars.len();
    let mut key = [0u8; 16];
    for (i, b) in key.iter_mut().enumerate() {
        *b = (i as u32 + ((i % 3 + 2) as u32) * chars[len - 1 - (i % len)]) as u8;
    }
    key
}

/// Assemble a syntactically valid MS container carrying `entry_records`.
///
/// `entry_count_field` is the count the *header* claims, which the caller can
/// set independently of the records actually present — the shape that makes
/// `Vec::with_capacity(entry_count)` the wrong amount of trust.
fn build_ms(file_name: &str, salt: &str, entry_count_field: i32, entry_names: &[&str]) -> Vec<u8> {
    let lower = file_name.to_lowercase();

    // `sum(fileName) % 312 + 30` random bytes. With `hashed_salt_len == 0` the
    // salt length is exactly `rand_bytes[0]`, and the first salt character is
    // `rand_bytes[0] ^ salt_bytes[0]` — so the length has to be fixed before
    // the salt bytes are derived from it.
    let rand_byte_count = file_name.chars().map(|c| c as usize).sum::<usize>() % 312 + 30;
    let rand_bytes: Vec<u8> = (0..rand_byte_count)
        .map(|i| (i as u8).wrapping_mul(7).wrapping_add(31))
        .collect();
    let salt_len = salt.len();
    assert!(
        salt_len < rand_byte_count,
        "the salt must fit inside the random-byte run"
    );
    // `salt_len == (hashed_salt_len as u8) ^ rand_bytes[0]`, so the obfuscated
    // length is whatever makes that come out right.
    let hashed_salt_len: i32 = i32::from(rand_bytes[0] ^ salt_len as u8);
    let salt_bytes: Vec<u8> = (0..salt_len)
        .flat_map(|i| [rand_bytes[i] ^ salt.as_bytes()[i], 0u8])
        .collect();

    // The header hash covers the obfuscated length, the version, the count and
    // every salt byte pair, so it can only be computed once those are fixed.
    let version: u8 = 2;
    let hash: i32 = salt_bytes.as_chunks::<2>().0.iter().fold(
        hashed_salt_len
            .wrapping_add(version as i32)
            .wrapping_add(entry_count_field),
        |acc, pair| acc.wrapping_add(u16::from_le_bytes([pair[0], pair[1]]) as i32),
    );
    let mut header_block = [0u8; 9];
    header_block[0..4].copy_from_slice(&hash.to_le_bytes());
    header_block[4] = version;
    header_block[5..9].copy_from_slice(&entry_count_field.to_le_bytes());
    Snow2::new(&header_key(file_name, salt), None).encrypt(&mut header_block);

    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(&rand_bytes);
    out.extend_from_slice(&hashed_salt_len.to_le_bytes());
    out.extend_from_slice(&salt_bytes);
    let header_start = out.len();
    out.extend_from_slice(&header_block);

    let pad = file_name.chars().map(|c| (c as usize) * 3).sum::<usize>() % 212 + 33;
    out.extend(vec![0u8; pad]);

    // One keystream across the whole table: record N+1 is decrypted with the
    // cipher state left by record N, so encrypting each record on its own would
    // desynchronise it.
    let mut cipher = Snow2::new(&entry_key(&format!("{lower}{salt}")), None);
    for name in entry_names {
        let units: Vec<u16> = name.encode_utf16().collect();
        let mut name_bytes: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
        let size = i32::try_from(units.len()).expect("test names are short");
        // checksum, flags, start_pos (in 1024-blocks), size, size_aligned,
        // unk1, unk2, then the 16-byte per-image key: 44 bytes, matching the
        // length `read_entries` now reads.
        let mut rest = [0u8; 4 + 4 + 4 + 4 + 4 + 4 + 4 + 16];
        for (field, value) in [0i32, 0, 0, size, size, 0, 0].into_iter().enumerate() {
            let at = field * 4;
            rest[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        cipher.encrypt(&mut name_bytes);
        cipher.encrypt(&mut rest);
        out.extend_from_slice(&i32::try_from(units.len()).expect("short").to_le_bytes());
        out.extend_from_slice(&name_bytes);
        out.extend_from_slice(&rest);
    }

    // Payloads start past the next 1024-byte boundary, so a real container has
    // room for them and a payload offset means something.
    let entry_start = header_start + 9 + pad;
    assert!(entry_start <= out.len());
    while !out.len().is_multiple_of(0x400) {
        out.push(0);
    }
    out.extend(vec![0u8; 1024]);
    out
}

/// A container that parses cleanly, with two entries and both names intact.
fn valid_ms() -> Vec<u8> {
    build_ms(MS_NAME, "s4lt", 2, &["Flat.img", "Dir/100.img"])
}

// ---- probe ----------------------------------------------------------------

/// Parse `bytes` as an MS container, discarding the result.
fn probe(bytes: &[u8]) {
    let mut slice = Slice::from_bytes(bytes.to_vec(), MS_NAME);
    let _ = MsFile::open_bytes(&mut slice, MS_NAME);
}

/// `probe` under a silenced panic hook, reported as data.
fn panics(bytes: &[u8]) -> bool {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| probe(bytes)));
    std::panic::set_hook(previous);
    outcome.is_err()
}

// ---- the fixture guard ----------------------------------------------------

#[test]
fn a_built_container_parses() {
    // The fixture is only worth anything if the reader accepts it. Without this
    // guard a drift between this builder and `ms.rs` turns every sweep below
    // into a test that passes because the header was rejected.
    let bytes = valid_ms();
    let mut slice = Slice::from_bytes(bytes, MS_NAME);
    let ms = MsFile::open_bytes(&mut slice, MS_NAME).expect("the built container must parse");
    assert_eq!(ms.header.entry_count, 2, "the count must survive the hash");
    let names: Vec<&str> = ms.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["Flat.img", "Dir/100.img"]);
    assert!(ms.header.entry_start > ms.header.header_start);
}

// ---- the sweeps -----------------------------------------------------------

#[test]
fn no_single_byte_mutation_anywhere_panics() {
    let bytes = valid_ms();
    let bad: Vec<usize> = (0..bytes.len())
        .filter(|&pos| {
            let mut mutated = bytes.clone();
            mutated[pos] ^= 0xFF;
            panics(&mutated)
        })
        .collect();
    assert!(
        bad.is_empty(),
        "{} of {} byte(s) panicked under XOR 0xFF; first at offset {}",
        bad.len(),
        bytes.len(),
        bad[0]
    );
}

#[test]
fn no_single_bit_flip_anywhere_panics() {
    let bytes = valid_ms();
    let mut hits: Vec<(usize, u8)> = Vec::new();
    for pos in 0..bytes.len() {
        for bit in 0..8 {
            let mut mutated = bytes.clone();
            mutated[pos] ^= 1 << bit;
            if panics(&mutated) {
                hits.push((pos, bit));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "{} single-bit flip(s) panicked on a {}-byte container; first at offset {} bit {}",
        hits.len(),
        bytes.len(),
        hits[0].0,
        hits[0].1
    );
}

#[test]
fn truncating_the_container_anywhere_never_panics() {
    // A truncated archive is what an interrupted download leaves behind. Every
    // prefix must be refused by value, never by index.
    let bytes = valid_ms();
    let bad: Vec<usize> = (0..bytes.len())
        .filter(|&len| panics(&bytes[..len]))
        .collect();
    assert!(
        bad.is_empty(),
        "{} truncation point(s) panicked; first at prefix length {} of {}",
        bad.len(),
        bad[0],
        bytes.len()
    );
}
