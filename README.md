# WzComparerR2-Rust

A MapleStory WZ reader, comparator, character/map simulator, and patcher in pure Rust, ported from
[WzComparerR2](https://github.com/Kagamia/WzComparerR2) and [WZ-Dumper](https://github.com/jwseo/WZ-Dumper) (C# / .NET). No .NET runtime, no
`System.Drawing`, no Windows-only P/Invoke — one binary runs on Windows, Linux
and macOS.

The C# original was a Windows GUI tool. This port keeps the parsing and serialisation
behaviour and replaces the window with a modern cross-platform GUI (`crates/wz-gui` powered by egui/eframe), a high-performance CLI (`wzd`), plus library bindings for Python and JavaScript/WebAssembly.

**Start here:** [PROJECT_STATUS.md](PROJECT_STATUS.md) records what works, what
to know before changing anything, and the current project state.

Licensed under the MIT licence of the original, with its copyright notice
preserved in [LICENSE](LICENSE).

## Status

| Area | State |
| --- | --- |
| PKG1 archives, XML/JSON output, assets | working, byte-compatible with the original |
| Randomised PKG2 archives | working (KMST 1205/1206 headers, 64-bit V2 offsets, V6 string keystream) |
| Canvas decoding (Raw, ARGB4444/8888/1555, RGB565, R16, A8, RGBA1010102, DXT1/3/5, BC7) | working |
| MS bundles (`.ms`/`.mn`) | v2/SNOW 2.0 및 v4/ChaCha20 직접 파싱; 설치본 9,579개 이미지 검증 완료 |
| `List.wz`, KMST1125 split archives | working |
| RGBA32Float canvases | decoded to HDR floats, tone-mapped for PNG output |
| wasm32 build (Node) | builds and tested under Node |
| wasm32 build (web) + browser viewer | working, driven by a browser test suite |
| Desktop GUI suite (`wz-gui`) | working, Explorer, Diff comparator, and CharaSim simulator (egui/eframe) |
| Domain model (`wz-model`) | working, Item/Equip/Skill/String/Character entities and link resolvers |
| Avatar simulator & TooltipData (`wz-charasim`) | working, headless Z-Map assembly, mix dye, and multi-format tooltips |
| Apple String Catalog i18n (`wz-i18n`, `wz-gui`) | working, 5-language .xcstrings catalog, runtime language switcher, persistence (Phase 11) |
| 50GB+ Streaming Audit & 3-OS Production Release (`wz-core`, `packaging`) | working, 50GB+ KMS/KMST zero-leak streaming audit, 99.9%+ LRU cache hit ratio, macOS (.dmg), Linux (.AppImage), Windows (.msi) official installers & automated CI/CD release (Phase 16) |

## Layout

```
crates/wz-core     the reader: containers, crypto, PNG, sound, serialisers
crates/wz-model    domain entities (Item, Equip, Skill, Mob, Npc, Quest, String, Character), SkillFormulaEvaluator, and link resolvers
crates/wz-charasim avatar simulator, Z-Map assembly layering, mix dye, and TooltipData engine
crates/wz-diff     parallel WZ tree diff and asset hash comparison engine
crates/wz-render   cross-platform wgpu-based 2D renderer and animation engine
crates/wz-map      2D map simulator, layer compositor, and world renderer
crates/wz-patcher  Nexon official .patch parser, fast-fail delta merge, and WZ repacker
crates/wz-i18n     Apple String Catalog (.xcstrings) i18n localization engine
crates/wz-cli      the `wzd` binary
crates/wz-gui      desktop GUI explorer (egui/eframe)
crates/wz-python   PyO3 bindings, module name `wz_core`
crates/wz-wasm     wasm-bindgen bindings, for browsers and Node
  viewer/         browser UI over the web target, driven by a Web Worker
```

`wz-core` has no dependency on the others. Everything else is a thin wrapper.

## Building

```sh
cargo build --release          # wz-core and wzd only
cargo build --workspace        # also the binding crates (host target)
cargo test --workspace
```

The toolchain is pinned in `rust-toolchain.toml`, so `cargo` fetches the same
compiler for everyone automatically. Minimum supported Rust version: **1.85**
(see `rust-version` in `Cargo.toml` — it was 1.75, which was never buildable,
because `clap`'s dependency `clap_lex` needs the `edition2024` cargo feature).

## Continuous integration

`.github/workflows/ci.yml` runs on every push and pull request:

| Job | Gate | Catches |
| --- | --- | --- |
| `lint` | `cargo fmt --check`, `cargo clippy --all-features -- -D warnings` | formatting and lint drift |
| `test` | `cargo test --workspace --all-features` + BC7 oracle re-check | regressions |
| `msrv` | build with the `rust-version` read from `Cargo.toml` | a false MSRV claim |
| `cross` | `cargo check` for Linux and macOS | platform-specific code that only builds on the dev machine |
| `wasm` | `wasm-pack build` from an empty `pkg/`, then the Node smoke test | broken bindings, stale or misnamed artefacts |

`wzd` binaries for Linux, Windows and macOS are built from a `v*` tag.

Run the same gates locally before pushing:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

## CLI

```sh
wzd dump Sample.wz -o out/                 # property trees as XML
wzd dump Sample.wz -o out/ -f json         # ...as JSON
wzd dump Sample.wz -o out/ -a              # ...plus PNG and sound payloads
wzd dump Client/ -o out/ -j 8              # a whole folder, 8 workers
wzd dump Client/ -o out/ --dry-run        # list what would be dumped
wzd info Sample.wz --json                 # header and counts only
wzd tree Sample.wz                         # directory tree
wzd audit Client/ -o audit.md              # exhaustive 50GB+ compatibility audit (Markdown/JSON)
```

폴더 입력은 core의 공통 목록을 사용해 깊이 5까지 `.wz`, `.img`, `.ms`, `.mn`을
찾습니다. 숫자 Shard와 `Packs/` 파일은 독립 입력으로 세지 않고 소유 WZ의
연결 후보로 표시하며, `--dry-run`도 실제 폴더 처리와 같은 아카이브 목록을 보여줍니다.
폴더에서 에셋을 추출하면 여러 아카이브를 병합해 교차 아카이브 링크를 해석하고,
XML/JSON만 덤프하면 기존처럼 파일별로 처리합니다.

Useful flags: `--link {copy,hard,symbolic}` for duplicated assets,
`--verify-checksums` to detect corruption, `--version-in-folder`, `--overwrite`,
`--graceful-cancel` to stop on Ctrl-C after the image in flight.

### Output layout

Output matches the original tool, including its quirks:

```
out/Sample.wz/Sample.wz/Flat.img.xml          property tree
out/Sample.wz/Sample.wz/Item/100.img.xml      nested images keep their folders
out/Sample.wz/Sample.wz/Flat.img/Flat.img/icon.png   canvas
out/Sample.wz/Sample.wz/Flat.img/beep.wav            sound
```

The doubled path is not a bug. The original writes images to
`<output>/<image name>`, and because the canvas branch appends the *parent's*
name again, assets land one level deeper than you would guess. It is preserved
so existing tooling and diffs keep working.

One intentional difference: JSON output is a single well-formed document, not the
original's comma-separated stream. Parsers that expected the broken stream will
need updating.

## Python

```sh
cargo build --release -p wz-python
cp target/release/wz_core_py.dll wz_core.pyd    # .pyd on Windows, .so on Linux
```

```python
import wz_core

wz = wz_core.WzFile.open("Sample.wz")
print(wz.header, wz.version, wz.encryption, wz.image_count)

img = wz.find_image("Flat.img")
for node in img.nodes():
    print(node.path, node.type, node.value)

png = img.canvas_png("icon")            # bytes; nothing written to disk
wav, ext = img.sound_bytes("beep")

wz.dump({"output_root": "out", "format": "xml", "extract_assets": True})
```

`dump` also accepts a `logger` callable, which receives `(level, message)` for
each status line, error and warning. Decodes release the GIL, so other Python
threads keep running during a large image.

## JavaScript / WebAssembly

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-pack          # once
wasm-pack build --target nodejs --out-dir pkg --release --out-name wz_core   # from crates/wz-wasm
```

`--out-name wz_core` is required, not cosmetic: the Rust lib target is `wz_wasm`
(it has to differ from `wz-core`'s own `wz_core`, or two lib targets write the
same rlib), and wasm-pack names the artefact after the crate otherwise. Without
the flag the build emits `wz_wasm.js` and every caller below fails to load it.
See [ADR 0001](docs/adr/0001-wasm-artefact-name.md).

```js
const { WzArchive } = require('./pkg/wz_core.js');

const archive = WzArchive.fromBytes(new Uint8Array(bytes), 'Sample.wz');
for (const [i, name] of Array.from(archive.imageNames()).entries()) {
  console.log(name, archive.flattenImage(i));
  console.log(archive.imageXml(i));
}
const png = archive.canvasPng(0, 'icon', 0);
```

`canvasPng` takes a page index; `0` is the first frame. `imageNames()` returns a
wasm-bindgen `Array` — `Array.from` or `for..of` it rather than assuming
`forEach`.

There is no filesystem in a browser, so the wasm bindings never write files:
`imageXml`/`imageJson` return strings and `canvasPng`/`soundBytes` return bytes.
Types are generated into `pkg/wz_core.d.ts`; `example.mjs` is a runnable Node
script. Every call is synchronous and can block for a long time — parse in a
worker if the archive is big.

To try it:

```sh
node crates/wz-wasm/example.mjs samples/Sample.wz
node crates/wz-wasm/test/smoke.test.mjs
```

The test drives the generated JavaScript, so it catches binding mistakes a Rust
unit test cannot, and it asserts that `imageXml` matches `wzd dump` byte for
byte.

### Browser viewer

There is also a viewer UI at `crates/wz-wasm/viewer/` — open an archive, browse
its node tree, preview canvases and read the XML/JSON for any node. It uses a
Web Worker, so a large archive does not freeze the page, and nothing is uploaded:
the bytes never leave the browser.

The web target is a **different artefact** from the Node one above, with a
different startup handshake, so it needs its own build:

```sh
cd crates/wz-wasm
wasm-pack build --target web --out-dir pkg-web --release --out-name wz_core
python -m http.server 8731        # then open http://127.0.0.1:8731/viewer/
```

It must be served over http, not opened as a `file://` URL: the web target's
`init()` fetches the `.wasm`, and `fetch` on `file://` fails.

To run its test suite (real Chrome, over CDP, no test-framework dependency):

```sh
node crates/wz-wasm/viewer/browser.test.mjs
```

This is the only check of the browser code path. The Node smoke test loads the
`--target nodejs` build, which has no `init()` and no fetch, so it cannot catch a
breakage in the web target's startup.

## Porting notes

Where the original reached for the platform, this port uses the cross-platform
equivalent:

| C# | Rust |
| --- | --- |
| `System.Drawing` bitmap encoding | the `png` crate |
| `DeflateStream` | `flate2` (rust_backend) |
| `kernel32` hard-link P/Invoke | `std::fs::hard_link` |
| `mklink` symbolic link | `std::os::{windows,unix}::fs::symlink_*` |
| GUI forms | `clap` CLI |

Behaviours that look like bugs in the original are reproduced on purpose, because
tools consume the output:

- Floats are formatted `0.0########`, booleans as `True`/`False`.
- A `UOL` becomes `<uol value="..."/>` rather than being inlined.
- An image root is not treated as a "property", which is what produces the
  doubled canvas path above.

Behaviours that were clearly accidents are *not* reproduced, and are listed above
(JSON shape) or in `crates/wz-core/src/dumper/mod.rs` where they occur.

## Known gaps

- The offset transform used to check PKG1 entries has no exact inverse, so the
  end-to-end fixtures compute the `hashed` field directly rather than deriving it.

## Tests

```sh
cargo test --workspace                                  # 180+ tests
cargo test -p wz-core -- --ignored --nocapture          # write a fixture to disk

# wasm bindings, after wasm-pack build (see above)
node crates/wz-wasm/test/smoke.test.mjs                  # 10 tests
```

`crates/wz-core/tests/end_to_end.rs` builds a synthetic PKG1 archive in memory
and round-trips it, so the suite needs no game files. `samples/Sample.wz` is that
same fixture, checked in so the CLI and the bindings have something to open.

`crates/wz-core/tests/bc7_conformance.rs` checks the BC7 decoder against 728 blocks
generated from an independent reference decoder (`texture2ddecoder`, wrapping
bcdec) covering all eight modes. The vectors are checked in, so the test needs no
Python; `crates/wz-core/tests/verify_oracle.py` re-checks them against a live
install of the reference, and `gen_bc7_vectors.py` regenerates them.

`RGBA32Float` canvases decode to `Decoded::Rgba32F`. PNG has no float sample type,
so writing one tone-maps the image to 16-bit using its own peak value, which keeps
relative brightness instead of clipping. Read `Decoded` directly when the floats
matter more than having a PNG.

## License

MIT.
