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
different offset transforms and the PKG1 one is partly lossy. Running the wrong
reader produces plausible-looking wrong data, which is worse than an error. This
is why PKG2 files are refused at the header (see below).

**Verify decoders against an independent reference.** Two decoders in this
project's history agreed with each other and were both wrong; the disagreement
with a third implementation is what exposed it. See "BC7" below.

## Build and test

```sh
cargo build --release          # wz-core and wzd
cargo build --workspace        # including the binding crates
cargo test --workspace         # 123 tests
cargo clippy --workspace --all-targets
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
| PKG1 archives, XML/JSON output, assets | working, byte-compatible with the original |
| Randomised PKG2 headers | detected, and **refused with a clear error** |
| Canvas decoding: Raw, ARGB4444/8888/1555, RGB565, R16, A8, RGBA1010102, DXT1/3/5, BC7 | working |
| RGBA32Float (HDR) canvases | working; tone-mapped when written to PNG |
| SNOW 2.0, MS bundles (`.ms`/`.mn`) | working |
| `List.wz`, KMST1125 split archives | working |
| **Current MapleStory client data (PKG2)** | **not readable — the main open blocker** |
| wasm32 under Node | working, tested |

## The blocker: PKG2

`wzd` cannot read a current MapleStory install. Measured against
`C:\Nexon\M\Data` (788 archives): **0 of 15 sampled files parse.**

Those archives carry randomised PKG2 headers. Everything up to the header works
— `header::parse` recognises the layout and reports e.g.
`PKG2/random (353 byte header)`. What is missing is the offset transform and the
per-image block decoding that follow.

### What already happens

`Structure::wz_from_slice` refuses a non-PKG1 header immediately after parsing it,
naming the detected format. This is deliberate. Previously the PKG1 reader ran
over PKG2 bytes and failed with `unknown directory node type 0x25`, which reads
like a parsing bug rather than "unsupported format".

### What implementing it needs

The directory tree is read the same way as PKG1; what differs is:

1. **Offset resolution.** PKG2 stores offsets through `Pkg2OffsetCalc`, which
   XORs each entry's offset field with a keystream derived from the header's
   copyright text. Unlike PKG1's `pkg1_calc_offset`, this one has an inverse, so
   forward and backward conversion must agree.
2. **Per-image block framing.** PKG2 splits each image into `blockSize` chunks
   (0x10000 in practice). Each chunk is prefixed by a 4-byte word whose low bits
   carry the compressed length and a flag for whether the payload is deflated.
3. **PKG2 headers come in variants** — a small one with two 32-bit hashes, and a
   randomised one whose length identifies the client. Both are already parsed;
   only the payload path is missing.

The reference is WzComparerR2's `Wz_Pkg2_File`, `Pkg2Header`, `Pkg2RandomHeader`
and `Pkg2OffsetCalc`. That is the same source the PKG1 offset code in
`crates/wz-core/src/wzfile.rs` was ported from, so follow its structure.

### How to verify it

Real archives, not synthetic ones — a synthetic PKG2 fixture would only prove the
fixture matches itself. `wzd info` on a few files from `C:\Nexon\M\Data` is the
smoke test; then `wzd dump` one small archive and check the PNGs are not garbage.
Worth watching for: canvas colour channel order (see the BC7 section), and image
offsets that are self-consistent but wrong, which is the failure mode PKG2's
lossy transform makes likely.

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
| PKG1 offset math (the model for PKG2) | `crates/wz-core/src/wzfile.rs` |
| Header variants, including PKG2 probes | `crates/wz-core/src/header.rs` |
| Load dispatch, KMST1125 | `crates/wz-core/src/structure.rs` |
| Canvas decode and PNG encode | `crates/wz-core/src/png.rs` |
| BC7 decoder | `crates/wz-core/src/bc7.rs`, tables in `bc7_tables.rs` |
| Synthetic-archive round trip | `crates/wz-core/tests/end_to_end.rs` |
| BC7 conformance and reference build | `crates/wz-core/tests/bc7_conformance.rs`, `tests/tools/` |
| Synthetic fixture for manual testing | `samples/Sample.wz` |
| Porting notes and platform substitutions | `README.md` |