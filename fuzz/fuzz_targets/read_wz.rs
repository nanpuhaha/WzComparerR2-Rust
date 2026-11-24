//! Fuzz the WZ container path: open whatever bytes arrive, then touch every
//! entry point that reads attacker-controlled lengths.
//!
//! Why a fuzzer and not `malformed.rs`: that file sweeps a checked-in fixture
//! one byte at a time, which proves the *neighbourhood* of one valid input. A
//! fuzzer explores input space no mutation of a 713-byte fixture can reach.
//!
//! Why `-runs=` bounded and not open-ended: this is a CI gate, not a research
//! campaign. The value is that it is deterministic enough to gate on and cheap
//! enough to run per PR, so a seeded corpus plus a fixed run count is the whole
//! design. A target that only finds something after an hour of wall clock is a
//! target CI cannot run.
//!
//! The first four bytes are rewritten with a real `PKG1` magic before the parse
//! so the corpus starts inside the WZ path. Without it, container sniffing sends
//! almost every input down the `.img` branch and the directory parser — the part
//! with the most untrusted arithmetic in the crate — is never reached.
#![no_main]

use libfuzzer_sys::fuzz_target;
use wz_core::node::Value;
use wz_core::Structure;

fuzz_target!(|data: &[u8]| {
    // Below a few dozen bytes the target only ever measures the length check;
    // above a few MB it spends its budget on allocations rather than parsing.
    if !(64..=4 * 1024 * 1024).contains(&data.len()) {
        return;
    }
    let mut bytes = data.to_vec();
    bytes[0..4].copy_from_slice(b"PKG1");

    let Ok(mut wz) = Structure::from_bytes(bytes, "fuzz.wz") else {
        return;
    };

    let count = wz.image_count;
    for idx in 0..count {
        if wz.verify_checksum(idx).is_err()
            || wz.image_slice(idx).is_err()
            || wz.extract_image(idx).is_err()
        {
            return;
        }
    }

    for idx in 0..count {
        let Some(root) = wz.image_node(idx) else {
            continue;
        };
        let mut nodes = Vec::new();
        wz.tree.walk(root, &mut |id, _| nodes.push(id));
        for node in nodes {
            let _ = wz.node_count(node);
            let _ = wz.full_path(node);
            let _ = wz.resolve_uol(node);
            let _ = wz.resolve_linked_node(node);
            let _ = wz.ensure_extracted(node);

            // A canvas header's width, height and format are read straight out
            // of the blob, and `decode_pixels` allocates from their product —
            // the most attacker-controlled allocation in the crate.
            if let Some(Value::Canvas(info)) = wz.tree.get(node).value {
                let _ = wz.canvas_page(idx, node, 0);
                let _ = wz_core::png::decode_pixels(&info, &[0u8; 64]);
            }

            if wz.blob_bytes(idx, node).is_err() {
                return;
            }
        }
    }
});