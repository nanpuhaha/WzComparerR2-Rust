---
type: root
status: tentative
last-updated: 2026-11-19
---

## Active Context (recent ~7 days)
- wz-dumper-rust: Phase 6 (crates/wz-charasim 실데이터 파이프라인 및 인게임 툴팁 그래픽 렌더러) complete as of 2026-11-19 (0d). All workspace tests pass, clippy clean, 0 compiler warnings.
- Recent completions: WzCatalog WZ tree indexer, dynamic Base.wz/zmap.img binding, WeaponActionMapper (28 weapon categories), TooltipVisualRenderer (9-slice RGBA rasterizer, Star Force, potential banners), clipboard image copy (arboard).
- Current focus: Phase 6 deliverables landed (commit `174e422`).

## Recent Patterns

### Transparent reference resolution at facade layer
- Resolve links (`_inlink`, `_outlink`, `source`, `UOL`) directly inside core accessors (`Structure::canvas_page`) rather than requiring callers to handle links manually. Enforce cycle protection and a recursion depth limit (16 steps).

### Consolidated container loading and tree merging
- Parse headers and directory trees once; transition directly into shard discovery and companion pack ingestion on the existing slice handle rather than reopening files.
- Companion pack trees (`Packs/*.ms`) must merge into the root tree via `merge_tree_nodes` without overwriting the existing root node identifier (`NodeId(0)`).

### Verifying a decoder against an independent implementation
- When a port has test vectors from a reference decoder, check the vectors reproduce the live reference before believing a failure. See `memory/daily/2026-10-05.md` and `crates/wz-core/tests/verify_oracle.py`.
- Group failures by a structural field (mode, rotation, selector) rather than aggregate counts.
- Fetch and read the upstream source (`bcdec.h`) directly instead of guessing. Revert fixes that worsen conformance.

### Crossing FFI boundaries (pyo3 / wasm)
- Anything held across `py.allow_threads` must be `Send` (e.g. `Arc<Mutex<Structure>>`).
- Pure in-memory formatting (`image_xml`, `image_json`) eliminates dummy filesystem options in WASM/Python frontends.
- Cargo lib-name collisions are real errors (`wz_wasm` vs `wz_core`).

## Historical Summary
- 2026-10-26 (tasks #23, #24-review, #25): Transparent canvas link resolution across inlink/outlink/UOL; issue #24 review resolved and closed; container ingestion, KMST1125 shard discovery, and tree merging consolidated into `container.rs`.
- 2026-10-25 (task #24): In-memory `image_xml`/`image_json` decoupled from filesystem dumper; direct facade serialization on `Structure`.
- 2026-10-05 (bc7 & bindings): BC7 and RGBA32Float canvases decoded; Python (PyO3) and JS/WASM bindings completed; in-memory `Source`/`Slice` added; all 728 BC7 vectors pass. 107 tests.

## Topics Index
<!-- topic: keywords, references -->
- wz-dumper-rust [project, 0d]: wz-core, wz-cli (`wzd`), wz-gui, wz-python, wz-wasm, cross-platform WZ dumper → `crates/`, README.md
- transparent-canvas-links [project, 0d]: canvas_page auto-resolution, resolve_linked_node, resolve_outlink, find_child_flexible, UOL preview → `crates/wz-core/src/structure.rs`, `crates/wz-gui/`
- container-ingestion / KMST1125 [project, 0d]: deep module `container.rs`, single-inspection load_wz, .ini parsing, merge_tree_nodes companion packs → `crates/wz-core/src/container.rs`
- in-memory serialization [project, 1d]: Structure::image_xml / image_json, format_node_walk, dump_assets_walk, byte parity → `crates/wz-core/src/structure.rs`, `adapter.rs`
- PyO3 / Python bindings [project, 0d]: pyo3 0.23.5, with_gil, allow_threads, format_image_py, WzImage/WzFile xml/json/canvas_png/sound_bytes → `crates/wz-python/src/lib.rs`
- WASM bindings [project, 0d]: wasm-bindgen, image_xml / image_json, format_image, `wz_wasm` lib name, Options backwards-compat → `crates/wz-wasm/`
- PKG1 / PKG2 containers [project, 0d]: 64-bit V2 offset decoding, randomized headers, V6 string keystream, pkg1_calc_offset guard → `crates/wz-core/src/`
- BC7 decoding [project, 21d]: endpoint plane order B,G,R,A, mode 0 p-bit per endpoint, rotation = alpha target, anchors bit 7, 728/728 vectors → `crates/wz-core/src/bc7.rs`
- RGBA32Float canvases [project, 21d]: Decoded::Rgba32F, tone-map by finite peak → `crates/wz-core/src/png.rs`
- differential oracle [project, 21d]: texture2ddecoder, verify_oracle.py, group failures by structural field → `crates/wz-core/tests/`
- clippy hygiene [project, 0d]: div_ceil normalisation, zero compiler and clippy warnings across workspace
