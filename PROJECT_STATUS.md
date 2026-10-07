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
`C:\Nexon\M\Data` (787 `.wz` files): **none parse.**

### Status of the reference implementation

The reference fork is `C:\Users\jwseo\GitHub\WzComparerR2-seotbeo`. Its KMST 1206
support is annotated **"KMST1206 POC"** in `Wz_File.cs:134` — proof of concept,
not a verified implementation. Treat its 1206 constants as a starting point that
must be validated, not as ground truth. The pre-1206 profiles (1196–1205) are
longstanding and should be more trustworthy.

### Measured against the real install

Of the 787 files, using the offsets in `crates/wz-core/src/header.rs`:

| Result | Count |
| --- | --- |
| Match the 353-byte KMST 1206 layout | 181 |
| Match none of the five probed layouts | 488 |
| Too small for any layout (descriptor stubs) | 118 |

The 181 matches are **not** evidence that the 1206 path works. Splitting them
further:

- The `data_size` field check (`data_size == file_size - 353`) passes for all
  181, which means the **data offsets are correct** — a 32-bit check passing 181
  times by chance is impossible.
- But `ComputeHash2(hash1, hashVersion) == hash2` fails for **all 181**. So the
  **hash1 / hash2 offsets are wrong**, even though they sit in the same
  `KMST1206_HASH1` / `KMST1206_HASH2` tables as the correct data offsets.

`header.rs` therefore cannot currently identify these files correctly, even
though it reports a plausible-looking `PKG2/random (353 byte header)` for some of
them. **This is the first thing to fix, and fixing it is cheap: find the real
offsets and re-run the check above.**

### What is settled

`hashVersion` for KMST 1206 needs no search. It is derived deterministically
from a version string by `WzVersionHasher.ComputePkg2HashVersion1206`, and for
the string in the fork (`"v410_260106_1_A1F3C9E2"`) it evaluates to:

```
hash_version = 0xA350F4F9CB279DEF
```

That removes the backtracking search older profiles need. The full key schedule
is in `Pkg2Kmst1205Hash.cs` and ports directly — `MathHelper.ROL`/`ROR` become
`rotate_left`/`rotate_right`, `XorShiftRight` is `v ^ (v >> n)`, and
`XorFold64To32` is `(v as u32) ^ ((v >> 32) as u32)`. Functions needed:
`ComputeSharedHash`, `ComputeHash2`, `ComputeImageOffset`, `ComputeEntryFieldKey`,
`ComputeDirectoryCountKey`, `ComputeDirEntryNameKey`.

### What is left after that

1. Correct hash1/hash2 offsets, proven by the `ComputeHash2` round trip.
2. The KMST 1206 directory-string reader
   (`Pkg2MixedKeyDirStringReader64` with `Pkg2DirStringKeyV6`), which derives its
   keys from `Pkg2Kmst1205Hash.ComputeDirEntryNameKey`. A wrong key still yields
   plausible bytes, so verify against a real file's entry names.
3. 64-bit entry-count decryption and `CalcLength` for the encrypted
   length/checksum fields.
4. Per-image block framing: images are split into `blockSize` chunks (0x10000 in
   practice), each prefixed by a 4-byte word carrying a compressed length and a
   deflate flag.

All of it must be verified against real archives, not a synthetic fixture: the
offset transform has an inverse, so a wrong-but-self-consistent implementation
produces offsets that look fine and point at the wrong bytes.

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