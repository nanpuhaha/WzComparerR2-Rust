//! Malformed-input tests: a WZ reader must never panic.
//!
//! Why this file exists: `wz-core` parses attacker-controlled binary blobs. A
//! `.wz` arrives from a download, a mod, or a patcher — not from our own
//! writer. Every length, offset, count and string length in that data is
//! attacker-controlled, so every `sub()`, index and `unwrap()` on it is a
//! potential panic. Until now `cargo test` only ever fed this parser bytes its
//! own test builder produced — the one input class that cannot disagree with the
//! reader — plus a 713-byte fixture. Nothing had ever handed it a file it did
//! not write.
//!
//! These tests mutate the checked-in fixture byte-for-byte and demand a clean
//! `Result`: never a panic. `outcomes_are_deterministic_across_runs` at the
//! bottom is the reproducibility contract — a failure here is replayable by byte
//! index, with the one-line repro printed in the assertion message.
//!
//! A mutation the parser *accepts* is deliberately not asserted against here:
//! many land in opaque payload bytes where acceptance is correct, so treating
//! it as a failure would bury the real signal. This file asserts the one
//! invariant a WZ reader must never break.

use wz_core::NodeId;
use wz_core::Structure;

// Relative to *this file*, not to CARGO_MANIFEST_DIR: an integration test's
// `include_bytes!` resolves against the test file's own directory, so the repo
// root is three levels up (`crates/wz-core/tests/`).
const SAMPLE: &[u8] = include_bytes!("../../../samples/Sample.wz");

/// Outcome of probing one mutated archive.
#[derive(Debug, PartialEq)]
enum Outcome {
    /// Refused at load, or an error surfaced while walking. Correct behaviour.
    Rejected,
    /// Every entry point ran and the archive still parsed.
    Accepted,
    /// A panic was caught. The byte index reported by the caller replays it.
    Panicked,
}

thread_local! {
    /// Set by the inner closure of [`probe`]; read by [`probe`] to pick its arm.
    static REJECTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f` with the default panic hook silenced, so a panic becomes data.
///
/// The hook is restored immediately afterwards: leaving it installed would
/// swallow the backtrace that the whole file exists to produce.
fn guarded(f: impl FnOnce()) -> bool {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    std::panic::set_hook(previous);
    outcome.is_ok()
}

/// Drive every public entry point that touches attacker-controlled bytes.
///
/// Refuses on the first clean error. Anything that survives is `Accepted`,
/// which is recorded but not asserted on.
fn probe(bytes: Vec<u8>) -> Outcome {
    REJECTED.with(|r| r.set(false));
    if !guarded(move || walk(bytes)) {
        return Outcome::Panicked;
    }
    if REJECTED.with(|r| r.get()) {
        Outcome::Rejected
    } else {
        Outcome::Accepted
    }
}

/// The actual walk. Separated so `catch_unwind` covers only the parsing work.
fn walk(bytes: Vec<u8>) {
    let mut wz = match Structure::from_bytes(bytes, "probe.wz") {
        Ok(wz) => wz,
        Err(_) => {
            REJECTED.with(|r| r.set(true));
            return;
        }
    };

    let count = wz.image_count;
    for idx in 0..count {
        if wz.verify_checksum(idx).is_err()
            || wz.image_slice(idx).is_err()
            || wz.extract_image(idx).is_err()
        {
            REJECTED.with(|r| r.set(true));
            return;
        }
    }

    // Everything reachable from each image root: property trees, blobs, UOL and
    // link resolution. `image_node` returns None for a directory tree the walk
    // cannot attribute, which is itself a clean rejection.
    for idx in 0..count {
        let Some(root) = wz.image_node(idx) else {
            continue;
        };
        let mut nodes: Vec<NodeId> = Vec::new();
        wz.tree.walk(root, &mut |id, _| nodes.push(id));
        for node in nodes {
            let _ = wz.node_count(node);
            let _ = wz.full_path(node);
            let _ = wz.resolve_uol(node);
            let _ = wz.resolve_linked_node(node);
            let _ = wz.ensure_extracted(node);
            if wz.blob_bytes(idx, node).is_err() {
                REJECTED.with(|r| r.set(true));
                return;
            }
        }
    }
}

#[test]
fn no_single_byte_mutation_anywhere_panics() {
    // XOR 0xFF at every offset, then every single-bit flip. A flipped length or
    // offset byte is the cheapest way to make a parser read out of bounds, and
    // the fixture is small enough that this sweep is exhaustive, not sampled.
    let mut ff_panics: Vec<usize> = Vec::new();
    for pos in 0..SAMPLE.len() {
        let mut bytes = SAMPLE.to_vec();
        bytes[pos] ^= 0xFF;
        if probe(bytes) == Outcome::Panicked {
            ff_panics.push(pos);
        }
    }
    assert!(
        ff_panics.is_empty(),
        "parser panicked on {} byte(s) XORed with 0xFF: {ff_panics:?}\n\
         Replay: python -c \"d=bytearray(open('samples/Sample.wz','rb').read()); \
         d[{}]^=0xFF; open('repro.wz','wb').write(d)\"",
        ff_panics.len(),
        ff_panics[0]
    );

    let mut bit_panics: Vec<(usize, u8)> = Vec::new();
    let mut checked = 0usize;
    for pos in 0..SAMPLE.len() {
        for bit in 0..8 {
            let mut bytes = SAMPLE.to_vec();
            bytes[pos] ^= 1 << bit;
            checked += 1;
            if probe(bytes) == Outcome::Panicked {
                bit_panics.push((pos, bit));
            }
        }
    }
    assert_eq!(
        checked,
        SAMPLE.len() * 8,
        "the bit sweep must be exhaustive"
    );
    assert!(
        bit_panics.is_empty(),
        "parser panicked on {} single-bit flip(s): {bit_panics:?}",
        bit_panics.len()
    );
}

#[test]
fn truncation_never_panics() {
    // The most likely real-world failure: an interrupted download, a full disk, a
    // cancelled copy. Every prefix must parse or fail cleanly.
    let mut panics: Vec<usize> = Vec::new();
    for len in 0..=SAMPLE.len() {
        if probe(SAMPLE[..len].to_vec()) == Outcome::Panicked {
            panics.push(len);
        }
    }
    assert!(
        panics.is_empty(),
        "a truncated fixture panicked at these prefix lengths: {panics:?}"
    );
}

#[test]
fn a_rotated_body_never_panics() {
    // Header parsed from the tail of the file while the body's length fields
    // still describe the front. This is the combination that turns a size /
    // capacity disagreement into an under-allocation or an over-read, and no
    // prefix truncation can produce it.
    let mut panics: Vec<usize> = Vec::new();
    for len in 1..SAMPLE.len() {
        let mut bytes = SAMPLE[len..].to_vec();
        bytes.extend_from_slice(&SAMPLE[..len]);
        if probe(bytes) == Outcome::Panicked {
            panics.push(len);
        }
    }
    assert!(
        panics.is_empty(),
        "a rotated fixture panicked at these rotation offsets: {panics:?}"
    );
}

#[test]
fn extreme_length_fields_never_panic() {
    // Overwrite every 4-byte window with the values a parser is most likely to
    // read as a length or count. Distinct from a bit flip: `0xFFFFFFFF` is the
    // classic `Vec::with_capacity` / `read_exact` bomb, and `0x7FFFFFFF` is the
    // classic signed-length truncation.
    let bombs: [[u8; 4]; 5] = [
        [0xFF, 0xFF, 0xFF, 0xFF],
        [0xFF, 0xFF, 0xFF, 0x7F],
        [0x00, 0x00, 0x00, 0x80],
        [0x01, 0x00, 0x00, 0x00],
        [0xFF, 0xFF, 0xFF, 0x00],
    ];
    let mut panics: Vec<(usize, usize)> = Vec::new();
    for (bi, bomb) in bombs.iter().enumerate() {
        for pos in 0..SAMPLE.len().saturating_sub(4) {
            let mut bytes = SAMPLE.to_vec();
            bytes[pos..pos + 4].copy_from_slice(bomb);
            if probe(bytes) == Outcome::Panicked {
                panics.push((pos, bi));
            }
        }
    }
    assert!(
        panics.is_empty(),
        "parser panicked on {} length-bomb write(s) (offset, bomb index): {panics:?}",
        panics.len()
    );
}

#[test]
fn outcomes_are_deterministic_across_runs() {
    // The reproducibility contract for this file. A panic that only happens
    // sometimes is still a bug, and it must be nameable in a bug report.
    for pos in 0..SAMPLE.len() {
        let mut bytes = SAMPLE.to_vec();
        bytes[pos] ^= 0xFF;
        let first = probe(bytes.clone());
        let second = probe(bytes);
        assert_eq!(
            first, second,
            "byte {pos} gave {first:?} then {second:?} — the parser is not deterministic, \
             so a failure reported from this file could not be trusted"
        );
    }
}
