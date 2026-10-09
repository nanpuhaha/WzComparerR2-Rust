---
type: root
status: tentative
last-updated: 2026-10-08
---

## Active Context (recent ~7 days)
- wz-dumper-rust: bindings + BC7 work complete as of 2026-10-05 (3d). 107 tests pass, clippy clean, two commits (`57c3799`, `b21185d`).
- No task currently in progress (WORKING.md empty).
- Immediate priorities: PKG2 offset transform (only substantive functional gap); build wz-wasm for real with `wasm-pack build --out-name wz_core` (target + wasm-pack currently unavailable in this environment).

## Recent Patterns

### Verifying a decoder against an independent implementation
- When a port has test vectors from a reference decoder, check the vectors
  reproduce the *live* reference before believing a failure. See
  `memory/daily/2026-10-05.md` and `crates/wz-core/tests/verify_oracle.py`.
- Group failures by a structural field (mode, rotation, selector) rather than
  reading an aggregate count. Clustering on one field's value localises the bug
  in one step; the BC7 rotation bug was invisible until failures were grouped
  that way.
- Probe the reference empirically - prime one field, observe which output slot
  moves - when the spec and the reference disagree or are ambiguous. Do not infer
  channel order from a passing subset: a red/blue transposition leaves green and
  alpha matching exactly.
- Fetch and read the upstream source the port was based on. Two of the four BC7
  bugs were settled by reading bcdec.h directly instead of reasoning.
- If a change makes conformance worse, revert it. Two spec-recalled "fixes" here
  did; the passing modes disproved them.

### Failing loudly instead of returning plausible-wrong data
- An unconditional `pkg1_calc_offset` would have silently corrupted randomised
  PKG2 archives. Prefer an explicit `Error::unsupported` guard to a
  plausible-looking wrong answer, even when the archive is valid.

### Crossing FFI boundaries (pyo3 / wasm)
- Anything held across `py.allow_threads` must be `Send`. `Py<T>` is not `Send`;
  `Arc<Mutex<Structure>>` is. Prefer shared interior mutability at the FFI
  boundary over Python object back-references.
- A WASM target cannot touch the filesystem: expose a string-returning
  `render_image` that reuses the dumper's tree walk rather than abstracting
  every I/O call behind a `sink` trait.
- Cargo lib-name collisions are real errors, not cosmetic. A `wz_core` lib in
  wz-wasm broke the workspace doctest with "multiple candidates for `rlib`".

## Historical Summary
- 2026-10-05 (bc7 session): BC7 and RGBA32Float canvases decoded (previously
  `Error::unsupported`); wz-wasm lib name collision fixed; all 728 BC7
  conformance vectors pass. 107 tests, clippy clean.
- 2026-10-05 (bindings session): Python (PyO3) and JS/WASM bindings completed;
  in-memory `Source`/`Slice::from_bytes`/`Structure::from_bytes` + `ContainerKind`
  content sniffing added; `Dumper::render_image` added; PKG2 offset transform
  guarded. 101 tests, clippy clean.

## Topics Index
<!-- topic: keywords, references -->
- wz-dumper-rust [project, 3d]: wz-core, wz-cli (`wzd`), wz-python, wz-wasm,
  cross-platform port of the C# WZ-Dumper → `crates/`, README.md
- PyO3 / Python bindings [project, 3d]: pyo3 0.23.5, with_gil, allow_threads,
  Arc<Mutex<Structure>>, WzImage nodes/find/canvas_png/sound_bytes,
  ValueError → `crates/wz-python/src/lib.rs`
- WASM bindings [project, 3d]: wasm-bindgen, render_image, strings+bytes only,
  `wz_wasm` lib name, `wz.d.ts`, `example.mjs`, package.json artefact pinning,
  wasm-pack unverified → `crates/wz-wasm/`
- in-memory loading [project, 3d]: Slice::from_bytes, Source enum (File/Memory),
  MsFile::open_bytes, Structure::from_bytes, wz_from_slice, img_from_slice,
  merge_ms_bytes/into, ContainerKind detect_kind → `crates/wz-core/src/reader.rs`,
  `structure.rs`, `ms.rs`
- PKG1 / PKG2 containers [project, 3d]: pkg1_calc_offset, is_pkg1 guard,
  Error::unsupported for PKG2, hashed field no exact inverse, PKG1 v47 fixture
  → `crates/wz-core/src/wzfile.rs`
- BC7 decoding [project, 3d]: endpoint plane order B,G,R,A, p-bit per endpoint in
  mode 0, rotation = channel alpha rotates into (1=blue, 2=green, 3=red), anchors
  in partition-table bit 7, reserved prefix 0x00, 728/728 vectors, bcdec.h
  → `crates/wz-core/src/bc7.rs`
- RGBA32Float canvases [project, 3d]: Decoded::Rgba32F, Eq dropped from Decoded,
  encode_png tone-maps by finite peak → `crates/wz-core/src/png.rs`
- conformance / differential oracle [project, 3d]: texture2ddecoder,
  verify_oracle.py, group failures by structural field, revert-worse-fixes
  → `crates/wz-core/tests/`
- clippy hygiene [project, 3d]: identity_op on spec DXT weights, div_ceil
  normalisation, needless_range_loop → workspace clippy-clean