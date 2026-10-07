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

## The blocker: PKG1 version detection

`wzd` cannot read a current MapleStory install, but **not** for the reason
recorded here previously. An earlier version of this file claimed PKG2 was the
blocker, based on a 15-file sample. That sample was drawn from
`Data\*\*.wz`, which is mostly KMST1125-style `_NNN.wz` shards — the least
representative files in the tree. A full census of the 787 files in
`C:\Nexon\M\Data` gives:

| Signature | Count |
| --- | --- |
| `PKG1` (literal) | **595** |
| randomised PKG2 | 181 |
| other / descriptor stubs | 11 |

So the bulk of the install is PKG1, which this port already supports in
principle. The real blocker is narrower:

> **`wzfile::detect_pkg1_version` fails on real archives.**
> `wzd info` on a 507 MB `_Canvas_042.wz` returns
> `could not determine the client version`.

`pkg1_candidate_versions` is exhaustive — it tries every version 1..=32767 and
keeps those whose `calc_encrypted_version(hash_version)` matches the file's
`encver` — so an empty candidate set means `encver` is being mis-parsed. If
candidates *do* exist and the version is still rejected, the cause is
`validate_offsets`, which demands every decoded entry tile the data section
without overlap and start after `dir_end`. Modern files probably violate one of
those two assumptions.

Diagnose in that order: print the parsed `encver` / `encver_missing` and the
candidate count first, then relax `validate_offsets` and see whether the decoded
offsets become sane.

### What is known so far

`_Canvas_042.wz` (507 MB) parses its header as:

```
PKG1, dataSize = 506987987, headerSize = 60
copyright = "Package file v1.0 Copyright 2002 Wizet, ZMS"
bytes at offset 60: 22 00 01 04 f0 ef ...
```

`0x22` = 34 is a plausible top-level entry count and `0x00` a directory node
type, so those two bytes are most likely the start of the directory, not an
`encver`. But read as a `u16` they give `0x0022` = 34, which is under `0xFF`, so
the existing sniff concludes the field *is* present and sets
`dir_start = header_size + 2`, skipping the directory's first two bytes.

That ambiguity is real, not a misparse: KMST1132+ removed `encver`, and the
"first `u16` should exceed 0xFF" test cannot distinguish a real small `encver`
from a small entry count followed by a zero node type.
`Header::without_encver` and the two-reading loop in `wz_from_slice` now try
both, keeping whichever validates. **Neither reading validates on this file
yet**, so the ambiguity is handled but not solved; the directory itself still
fails to yield consistent offsets.

Next step is to dump the directory entries under both readings — including the
WZ string mask (`byte ^ (0xAA + i)`) and the string-reference node types, whose
names are indices into a string table rather than inline — and see whether the
entries parse into something sane. A naive inline-name parse reads 34 entries
and then walks off the end, which suggests the string-reference path is being
missed rather than the offset transform being wrong.

### The tiny files are a red herring

The 63-byte files like `Data\Character\Accessory\_Canvas\_Canvas.wz` are
KMST1125 folder *descriptors*, not archives: `PKG1`, `dataSize = 3`,
`headerSize = 60`, then the copyright string. They have no images and are meant
to be opened through their sibling `.ini` and `_NNN.wz` shards. Loading one
standalone fails with `unknown directory node type 0x9C`, which is expected and
not the bug to chase.

### PKG2 is real, but secondary

181 files are randomised PKG2, and none of them can be read. The reference fork
annotates its own KMST 1206 support as **"POC"** (`Wz_File.cs:134`), and it
verifiably does not work on this install:

- `ComputeHash2(hash1, hash_version) == hash2` fails for all 181 files.
- `DecryptEntryCount` on the real directory yields counts in the trillions.

`hash_version` for 1206 is settled at `0xA350F4F9CB279DEF`, derived
deterministically from a version string via HMAC-SHA256, so no candidate search
is needed. `Pkg2Kmst1205Hash` ports directly onto Rust rotates. Treat the POC's
offsets as unverified.

Fix PKG1 first: it is 595 of 787 files, and the same install will then prove or
disprove the PKG2 work far more cheaply than a synthetic fixture.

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