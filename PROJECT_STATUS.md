# Project status and handover

Written so that a fresh agent — or a human — can pick this up cold. If you are
changing anything here, update this file in the same commit.

## What this project is

A pure-Rust port of [WZ-Dumper](https://github.com/jwseo/WZ-Dumper), a C#/.NET
MapleStory WZ archive dumper. One binary runs on Windows, Linux and macOS with no
.NET runtime. The C# original was a GUI tool; this keeps the parsing and
serialisation behaviour and replaces the window with a CLI, plus bindings for
Python and JavaScript/WebAssembly.

## Layout

```
crates/wz-core     the reader: containers, crypto, canvas decoding, serialisers
crates/wz-cli      the `wzd` binary: dump, info, tree
crates/wz-gui      cross-platform desktop WZ explorer (egui/eframe)
crates/wz-python   PyO3 bindings, module name `wz_core`
crates/wz-wasm     wasm-bindgen bindings, for browsers and Node
```

`wz-core` depends on nothing else in the workspace.

## Ground rules

**Output parity is the contract.** The C# original's output is consumed by other
tools, so its quirks are reproduced deliberately: the doubled canvas asset path,
`0.0########` float formatting, `True`/`False` booleans, UOL nodes left as
references. Before "fixing" anything that looks wrong in `crates/wz-core/src/dumper/`,
check the comment — it probably explains why.

Two intentional departures, both documented in `README.md`: JSON is a single
well-formed document rather than the original's comma-separated stream, and a
corrupt BC7 block degrades to transparent black rather than being guessed at.

**Never decode a container with another container's rules.** PKG1 and PKG2 have
different offset transforms and directory formats. Running the wrong reader produces
plausible-looking wrong data, which is worse than an error. Container dispatch is
unified behind `archive::read_tree`, while internal decoders enforce strict
container validation.

**Verify decoders against an independent reference.** Two decoders in this
project's history agreed with each other and were both wrong; the disagreement
with a third implementation is what exposed it. See "BC7" below.

## Build and test

```sh
cargo build --release                              # wz-core and wzd
cargo test --workspace --exclude wz-python         # runs core, cli, gui, and wasm tests (107+ tests)
cargo clippy --workspace --all-targets --exclude wz-python
```

For the Python bindings (`wz-python` cdylib):

```sh
RUSTFLAGS='-C link-arg=-undefined -C link-arg=dynamic_lookup' cargo build -p wz-python
python3 crates/wz-python/tests/smoke_test.py       # 8 smoke and native parity tests
```

The test suite is self-contained: `crates/wz-core/tests/end_to_end.rs` builds a
synthetic PKG1 archive in memory. No game files are needed.

For the wasm bindings:

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-pack
cd crates/wz-wasm && wasm-pack build --target nodejs --out-dir pkg --release
node crates/wz-wasm/example.mjs ../../samples/Sample.wz
node crates/wz-wasm/test/smoke.test.mjs
```

## Current state

| Area | State |
| --- | --- |
| PKG1 archives, XML/JSON output, assets | working, byte-compatible with the original (resolved in M1) |
| Randomised PKG2 archives | working (KMST 1205/1206 headers, 64-bit V2 offsets, V6 string keystream) |
| Canvas decoding: Raw, ARGB4444/8888/1555, RGB565, R16, A8, RGBA1010102, DXT1/3/5, BC7 | working |
| RGBA32Float (HDR) canvases | working; tone-mapped when written to PNG |
| SNOW 2.0, MS bundles (`.ms`/`.mn`) | working |
| `List.wz`, KMST1125 split archives | working (shard merging resolved in M1) |
| Desktop GUI explorer (`wz-gui`) | working, headless-testable egui/eframe UI (M3) |
| wasm32 under Node and Web | working, tested |

## Format Milestones and Resolutions

### PKG1 Version Detection & Offset Parsing (M1)

The initial version detection issue on client archives (such as 507 MB `_Canvas_042.wz`)
was traced to directory entry reading: reading only the 4-byte `hashed_offset` and
treating `offset_pos` as absolute stream position resolved the offset validation
across real client archives. Shard children under KMST1125 are merged directly into
`Structure::root`.

### PKG2 Modern Archives (#16, #17, #18, #19, #20)

PKG2 archives from modern client installs (KMST 1205/1206) use randomized 163-byte
and 353-byte headers, 64-bit V2 offset decoding (`Pkg2OffsetCalc64V2`), and V6
keystream string decryption.
- `header.rs`: Detects and parses both 163-byte and 353-byte PKG2 randomized headers.
- `pkg2.rs`: Implements 64-bit V2 offset calculation with `KMST1205_1206_VERSION_STRING`
  and V6 directory string decryption.
- End-to-end integration and unit tests verify complete directory walking, Canvas decoding,
  and PNG/XML dumping for PKG2.

### Architectural Deepening & Front-End Parity (#21, #22, #23, #24, #25, #26)

Deepened core architecture and unified front-end integration across CLI, desktop GUI, WebAssembly, and Python:
- `container.rs`: Consolidated container format detection, single-inspection header and directory loading, KMST1125 shard discovery via `.ini`, and companion package (`Packs/*.ms`, `*.mn`) attachment.
- Transparent Canvas Link Resolution: Integrated `_inlink`, `_outlink`, and `UOL` cycle-safe resolution directly into `Structure::canvas_page` / `canvas_rgba8` / `canvas_png`, providing valid pixel decoding to all front ends.
- Decoupled Memory Serialization: Decoupled property tree XML/JSON formatting (`image_xml`, `image_json`) from the filesystem batch dumper, eliminating dummy filesystem options in WebAssembly and Python bindings.
- Test Suite Hardening: Automated headless GUI suite (`wz-gui`), CLI selective dump filter parity, skip options, and error isolation suite (`wz-cli`), and Python smoke & parity suite (`wz-python`) with 100% byte-for-byte fidelity against native exports.

## BC7, and a lesson worth keeping

BC7 was parsed but rejected on decode. It is now implemented as a port of
`bcdec.h` (Sergii Kudlai, dual MIT / Unlicense) and checked against that
reference on 728 generated blocks covering all eight modes.

The reference was chosen the hard way, and the wrong choice nearly shipped:

- First attempt: the PyPI package `texture2ddecoder`, which wraps Perfare's
  Texture2DDecoder. It **returns red and blue swapped** on 722 of 728 generated
  blocks (the other 6 have `r == b`, so the swap is a no-op). The first BC7
  implementation matched it on all 728 and was therefore wrong in the same way.
- What exposed it: compiling `bcdec.h` and finding the two references disagreed.
- What settled it: a mode-6 block built by hand from the specification, plus
  `basis_universal`'s BC7 *encoder*, whose write order confirms the first
  endpoint plane in the bitstream is **red**. (`basis_universal` stores colour as
  `color_rgba(sr, sg, sb, sa)`, so `m_comps[0]` is red.)

So: `tests/data/bc7_vectors.rs` is generated from `bcdec` compiled by
`tests/tools/build_bc7_ref.ps1`, and `tests/gen_bc7_vectors.py` documents why the
obvious reference was rejected. `endpoint_plane_order_is_red_first` pins the
channel order with a hand-derived block that regeneration cannot paper over.

Two decoders agreeing is not evidence. Check a third, or derive the answer from
the format's own definition.

## Two bugs that only real data found

- **Stack overflow.** `load_wz_folder` called `load_wz`, which re-ran the
  `is_kmst1125` check and called `load_wz_folder` again. Every KMST1125 folder
  recursed until the stack was exhausted. Fixed by parsing the base file
  directly rather than re-entering the dispatcher.
- **HDR alpha.** `tone_map_to_16bit` originally scaled *all* channels by the
  colour peak, which turns an opaque HDR image with a bright highlight into a
  mostly transparent one. Alpha is not luminance and is now scaled by its own
  peak.

A synthetic archive cannot produce either of these. Real files are worth the disk.

## Notes for the next agent

**More than one agent has worked in this tree.** Commits exist from a second
agent (licence files, CI, a pinned toolchain, a browser viewer under
`crates/wz-wasm/viewer/`). At one point a BC7 implementation on disk had a
transposed endpoint plane order (`PLANE_ORDER = [2, 1, 0, 3]`) and explanatory
comments that were themselves wrong. It was rewritten and verified, but if a
change to canvas or offset code appears already applied and already commented,
**verify it against a reference rather than reading the comment.**

Test counts move as work lands. Trust `cargo test`, not this table.

## Where things are

| Thing | Path |
| --- | --- |
| PKG1 wire parsing and offset math | `crates/wz-core/src/pkg1.rs` |
| PKG2 archives and offsets (KMST 1205/1206) | `crates/wz-core/src/pkg2.rs` |
| Header variants, including PKG2 probes | `crates/wz-core/src/header.rs` |
| Load dispatch, KMST1125 | `crates/wz-core/src/structure.rs` |
| Desktop GUI explorer | `crates/wz-gui/` |
| Canvas decode and PNG encode | `crates/wz-core/src/png.rs` |
| BC7 decoder | `crates/wz-core/src/bc7.rs`, tables in `bc7_tables.rs` |
| Synthetic-archive round trip | `crates/wz-core/tests/end_to_end.rs` |
| BC7 conformance and reference build | `crates/wz-core/tests/bc7_conformance.rs`, `tests/tools/` |
| Synthetic fixture for manual testing | `samples/Sample.wz` |
| Fuzz targets (cargo-fuzz / libFuzzer) | `fuzz/` |
| Porting notes and platform substitutions | `README.md` |