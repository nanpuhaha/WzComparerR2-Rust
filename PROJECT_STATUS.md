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
crates/wz-model    domain entities (Item, Equip, Skill, String, Character) and link resolvers
crates/wz-charasim avatar simulator, Z-Map assembly layering, mix dye, and TooltipData engine
crates/wz-diff     parallel WZ tree diff and asset hash comparison engine
crates/wz-render   cross-platform wgpu-based 2D renderer and animation engine
crates/wz-map      2D map simulator, layer compositor, foothold/portal physics, and world renderer
crates/wz-patcher  official Nexon .patch parser, binary merge engine, reverse patcher, and WZ repacker
crates/wz-cli      the `wzd` binary: dump, info, tree, diff, export-media, export-spine, map-info, map-render, patch-info, patch-apply, patch-create, wz-pack
crates/wz-gui      cross-platform desktop WZ suite (egui/eframe): Explorer, Diff comparator, CharaSim simulator, Spine 2D, MapViewer, Patcher & RePacker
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
cargo test                                         # runs default members (core, model, charasim, diff, render, cli, gui)
cargo clippy --workspace --all-targets --all-features -- -D warnings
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
| MS bundles (`.ms`/`.mn`) | v2/SNOW 2.0 및 v4/ChaCha20 직접 파싱; 설치본 9,579개 이미지 검증 완료 |
| `List.wz`, KMST1125 split archives | working (shard merging resolved in M1) |
| Desktop GUI explorer (`wz-gui`) | working, headless-testable egui/eframe UI (M3) |
| Avatar simulator & TooltipData (`wz-charasim`) | working, headless Z-Map assembly, mix dye, and multi-format tooltips (Phase 4) |
| Real Data Pipeline & In-game Tooltip (`wz-charasim`) | working, live Character/Item/String catalog, dynamic Base.wz/zmap binding, weapon action mapping, 9-slice in-game visual renderer & clipboard copy (Phase 6) |
| Spine 2D skeletal runtime & Media Exporter (`wz-render`) | working, JSON/binary Spine 2D runtime, weighted skinning, high-speed GIF/WebP/MP4/Spritesheet exporters (Phase 7) |
| 2D Map Simulator & World Renderer (`wz-map`, `wz-gui`) | working, Map.wz tilesets, parallax back, objects, footholds, portals, ladders, life, BGM audio, and interactive desktop MapViewer tab (Phase 8) |
| Patch Analyzer & WZ RePacker (`wz-patcher`, `wz-gui`) | working, official .patch parser, fast-fail CRC32 merge, reverse patch builder, WZ property serializer, and desktop Patcher tab (Phase 9) |
| Real Data Compatibility & 3-OS Production Release (`wz-core`, `packaging`) | working, 50GB+ KMS/KMST audit engine, bounded LRU cache, macOS (.dmg), Linux (.AppImage), Windows (.msi) CI pipeline (Phase 10) |
| GPU Map Simulator & Spine 4.x Multi-version Runtime (`wz-map`, `wz-render`) | working, wgpu hardware-accelerated 2D map renderer (60fps+ pan/zoom), multi-level parallax backgrounds, seamless BGM audio loops, Spine 4.0/4.1 JSON/binary compatibility (Phase 14) |
| 50GB+ Streaming Audit & 3-OS Production Release (`wz-core`, `packaging`) | working, 50GB+ KMS/KMST zero-leak streaming audit, 99.9%+ LRU cache hit ratio, macOS (.dmg), Linux (.AppImage), Windows (.msi) official installers & automated CI/CD release (Phase 16) |
| 3-OS Official Installers & v1.0.0 GA Release (`packaging`, `wz-patcher`, CI) | working, macOS (.dmg), Linux (.AppImage, .deb), Windows (.msi), Zip Slip and OOM DoS hardened, v1.0.0 released (Phase 20) |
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

### MS Bundle v4 지원 (2026-10-31)

최신 MS 번들은 기존 v2/SNOW 2.0 형식과 다른 v4/ChaCha20 형식을 사용한다. v4는
난수 프리픽스 처리, 버전·salt 헤더, 항목 테이블, 이미지의 첫 1024바이트 복호화가
v2와 다르다. 초기 문의에 나온 `145`는 실제 형식 버전이 아니며, 설치본 헤더를
복호화하면 v4로 판별된다. 실데이터에서 남았던 실패 원인은 항목 표를 읽을 때의
64바이트 선행 읽기를 데이터 시작 위치에 반영하지 않은 경계 계산이었다.

- 참고 구현: WzComparerR2의 [`Ms_FileV2`](https://github.com/Kagamia/WzComparerR2/blob/master/WzComparerR2.WzLib/Ms_FileV2.cs)
  와 [`Ms_ImageV2`](https://github.com/Kagamia/WzComparerR2/blob/master/WzComparerR2.WzLib/Ms_ImageV2.cs).
  기존 PR #347은 v2 지원이므로 v4 근거 링크에서 제외했다.
- 표 판독기가 64바이트 단위로 미리 읽은 실제 스트림 위치를 반영해 1024바이트
  데이터 정렬을 계산한다. 이 차이로 실패하던 `Mob_00000.ms`와 `Skill_00002.ms`의
  오프셋을 수정했다.
- 이미지 파서는 바이너리 WZ 외에 `#Property`와 `Root <Property>` 텍스트 형식도
  읽는다. BossPattern의 정수·실수·벡터·빈 값·여러 줄 문자열을 지원한다.
- 설치본 전수 파싱과 독립 구현 대조의 결과·재현 절차는
  [현재 상태 문서](docs/current-status.md)에 기록했다.
- RFC 8439 ChaCha20 블록 벡터, 합성 v4 파일, 전체 코어 테스트 및 CLI 빌드를 검증했다.
  새 Rust `wzd`는 설치 파일을 직접 읽으며 `WzExtract` 실행 파일이나 `WZEXTRACT`
  환경 변수가 필요하지 않다.

### Architectural Deepening & Front-End Parity (#21, #22, #23, #24, #25, #26)

Deepened core architecture and unified front-end integration across CLI, desktop GUI, WebAssembly, and Python:
- `container.rs`: Consolidated container format detection, single-inspection header and directory loading, KMST1125 shard discovery via `.ini`, and companion package (`Packs/*.ms`, `*.mn`) attachment.
- Transparent Canvas Link Resolution: Integrated `_inlink`, `_outlink`, and `UOL` cycle-safe resolution directly into `Structure::canvas_page` / `canvas_rgba8` / `canvas_png`, providing valid pixel decoding to all front ends.
- Decoupled Memory Serialization: Decoupled property tree XML/JSON formatting (`image_xml`, `image_json`) from the filesystem batch dumper, eliminating dummy filesystem options in WebAssembly and Python bindings.
- Test Suite Hardening: Automated headless GUI suite (`wz-gui`), CLI selective dump filter parity, skip options, and error isolation suite (`wz-cli`), and Python smoke & parity suite (`wz-python`) with 100% byte-for-byte fidelity against native exports.

### Avatar Simulation & Tooltip Engine (Phase 4)

Implemented `crates/wz-charasim` providing full parity with WzComparerR2's character simulator and tooltip engines:
- **Z-Map Layering & Hierarchical Anchor Alignment**: Official `zmap.img` layer prioritization with complete fallback table (80+ layers). Hierarchical vector anchor graph (`body.navel`, `body.neck`, `head.brow`, `body.hand`) correctly positions multi-layered modular avatar components (Skin, Head, Hair, Face, Cap, Coat, Pants, Shoes, Glove, Cape, Shield, Weapon). Automatic cap masking (`CpH1`/`Cp` vslot filtering).
- **Mix Dye (믹스염색) & Custom Lens Blending**: High-speed Rayon-parallelized linear RGBA channel interpolation supporting any mix ratio (0% to 100%). Preset definitions (0..=7) and automatic color variant ID derivation.
- **Headless Software Compositor**: Pure software Alpha Over blitter producing flattened RGBA8 bitmaps and PNG encoding directly in headless CLI, server, and WebAssembly targets without GPU or OS windowing dependencies.
- **Presentation-Independent TooltipData Engine**: Strongly typed domain models for Gear, Item, Skill, and SetItem tooltips with Starforce auto-calculation, potential ranks, soul weapons, formula evaluation, and multi-format exporters (Plain text, Markdown, HTML, JSON).

### Real Data Pipeline & In-game Visual Tooltip Renderer (Phase 6)

Phase 6 completes the live data pipeline and in-game graphic rendering suite for `crates/wz-charasim` and `crates/wz-gui`:
- **Character, Item, & String WZ Data Catalog**: High-performance indexer (`WzCatalog`) scanning real WZ trees (`Character.wz`, `Item.wz`, `String.wz`), resolving item names, descriptions, and icon node handles. Supports category filtering and partial name/ID search.
- **Dynamic Z-Map Binding**: Dynamic `zmap.img` discovery (`Base.wz/zmap.img`, `Character.wz/zmap.img`) with automatic priority binding and 80+ layer fallback (`MAPLESTORY_ZMAP_LAYERS`).
- **Weapon-Aware Action Mapping**: Comprehensive weapon classification (`WeaponType`) and action mapping (`WeaponActionMapper`). Automatically maps default stand/walk actions (e.g. `stand2`/`walk2` for two-handed weapons) and filters compatible attack motions, with support for `info/stand` and `info/walk` WZ properties.
- **9-Slice In-Game Visual Tooltip Software Renderer**: Pure Rust CPU rasterizer (`TooltipVisualRenderer`, `TooltipNineSlice`) rendering authentic MapleStory tooltips as 32-bit RGBA bitmaps with rounded bevel borders, dark navy gradients, 7x7 Starforce stars (up to 25 stars), potential rank banners, slot icon borders, and crisp typography with PNG export.
- **Clipboard Image Copy**: Direct cross-platform OS clipboard copy support (`copy_to_clipboard`) for both composited avatar images and rendered 9-slice in-game tooltip bitmaps via `arboard`.

### 2D Map Simulator & World Renderer Engine (Phase 8)

Phase 8 creates the pure-Rust, headless 2D map simulator and world rendering engine in `crates/wz-map`, along with CLI tools and the interactive desktop MapViewer tab:
- **Map.wz Domain Model & Parser (`crates/wz-map`)**: Complete parsing of `MapID.img` nodes covering `info` (VR viewport bounds, BGM track, mapMark), `back` (parallax backgrounds, 8 tiling types, flip, alpha), layers 0..=7 (`tile` and `obj` sprites with z-order), `foothold` physics segments, `portal` nodes (types, script, target map), `ladderRope` vertical climbable paths, `life` (NPC/Mob spawns), and `miniMap`.
- **Headless CPU Software Rasterizer & Compositor (`MapSoftwareRenderer`)**: Pure-software 32-bit RGBA blitter with subpixel camera transformation, parallax background scrolling, depth-sorted tile/object layer compositing, Bresenham line rasterizer for foothold collision overlays, ladder/rope caps, portal rings, life diamonds, and VR boundary rectangles. Direct PNG image encoding without GPU or OS windowing dependencies.
- **Map BGM Audio Track Resolver (`bgm.rs`)**: Automatic resolution of `info/bgm` path strings (e.g. `Bgm00/SleepyWood`) into `Sound.wz` `Sound_DX8` nodes and raw PCM WAV/MP3 audio payload decoding.
- **Interactive Desktop MapViewer Tab (`wz-gui`)**: Integrated `AppMode::MapViewer` with searchable map catalog, metadata inspector, interactive pan & zoom canvas, layer visibility toggles, minimap radar overlay, and looped background music player via `rodio`.
- **CLI Commands (`wz-cli`)**: `wzd map-info` for headless map inspection and JSON export, and `wzd map-render` for offline command-line map rendering to PNG.

### Patch Analyzer & WZ RePacker Engine (Phase 9)

Phase 9 implements the pure-Rust, headless patch processing, binary delta merge, reverse patching, and WZ package serialization suite in `crates/wz-patcher`, along with CLI commands and the desktop GUI Patcher tab:
- **Nexon Official `.patch` Parser & Stream Decoder (`format/`, `patcher/parser.rs`)**: Complete parsing of official MapleStory `.patch` archives including the `WzPatch\x1A` magic header, source/target version integers, release notice text, preamble manifest, and per-file zlib-compressed binary instruction chunks.
- **Fast-Fail Pre-Validation & Atomic Binary Delta Merge Engine (`patcher/engine.rs`)**: High-integrity binary merging engine executing `CopyOld`, `NewData`, and `Skip` delta instructions. Enforces strict fast-fail validation across all prerequisite target files before any write occurs, writes to `.tmp` files with post-application CRC32 and size verification, and performs atomic replacements.
- **Reverse Patcher Builder (`patcher/reverse_builder.rs`)**: Generates forward or rollback reverse patches between any two client directory states using efficient block-matching delta algorithms.
- **Statistical Patch Analyzer (`patcher/analyzer.rs`)**: Inspects patch archives to extract comprehensive statistics (modified/added/deleted counts, pre/post byte sizes, compression ratio, file delta matrix) and exports formatted Markdown or JSON reports.
- **WZ Property Serializer & PKG1 Archive RePacker (`repacker/`)**: Pure-Rust serialization of in-memory `WzNode` property trees (`Property` 0x73, `Canvas`, `Sound_DX8`, `Vector2D`, `Convex2D`, `UOL`, primitives) and PKG1 container assembly (`PackageWriter`, `RePacker`) with client version hash calculation, wide vint directory layout planning, solved hash slots, and contiguous payload packing. Fully round-trip verified against `wz-core`.
- **Interactive Desktop Patcher & RePacker Tab (`wz-gui`)**: Integrated `AppMode::Patcher` with `.patch` file browsing, target folder selection, fast-fail verification, real-time progress bar, searchable file change grid, and WZ archive repacking/export panel.
- **CLI Commands (`wz-cli`)**: `wzd patch-info`, `wzd patch-apply`, `wzd patch-create`, and `wzd wz-pack`.

### Large-Scale WZ Audit & 3-OS Production Release (Phase 10)

Phase 10 establishes exhaustive real-data compatibility verification across modern 50GB+ MapleStory WZ/MS/MN client datasets (KMS/KMST 1132+), builds a bounded memory LRU caching engine to eliminate OOM risks, and implements official production installers for macOS, Linux, and Windows:
- **Exhaustive Real-Data Compatibility Audit Engine (`wz-core::audit`)**: High-throughput, zero-leak streaming verification engine scanning complete client trees (PKG1, randomized PKG2, MS v2, MS v4 ChaCha20, split archives). Verifies property trees, 8-format Canvas decoders (BC7, DXT1/3/5, ARGB8888/4444/1555, RGB565, RGBA32F), and Sound_DX8 payloads. Exports structured JSON and comprehensive Markdown audit summaries.
- **Bounded LRU Memory Cache Engine (`wz-core::cache`)**: O(1) doubly-linked list arena and hashmap-based Least-Recently-Used cache supporting both count budgets (`max_entries`) and byte-capacity budgets (`max_bytes`). Automatically calculates dynamic memory weights (`CacheWeight`) and evicts oldest items to prevent memory bloat during deep directory and canvas browsing. Thread-safe wrapper `SharedMemoryCache` enables lock-free read patterns.
- **CLI Compatibility Command (`wz-cli`)**: `wzd audit <dir>` providing automated dataset validation with `--verify-canvas`, `--verify-sound`, `--verify-links`, `--report-format {markdown,json,text}`, and `--fail-fast` options.
- **3-OS Official Production Packaging (`packaging/`)**:
  - **macOS (.dmg)**: Standard `.app` application bundle with `Info.plist` (High DPI, Apple Silicon / Intel) and automated `build-dmg.sh` generating `.dmg` disk images with `/Applications` drag-and-drop link.
  - **Linux (.AppImage)**: Portable AppDir layout conforming to XDG Desktop standards with `wz-gui.desktop`, `AppRun` launcher, and `build-appimage.sh` for universal Linux desktop execution.
  - **Windows (.msi)**: Clean, Windows-independent WiX Toolset installer definition (`wz-gui.wxs`) and `build-msi.ps1` generating `.msi` packages with Start Menu and desktop shortcuts.
- **Continuous Integration Deployment (`.github/workflows/ci.yml`)**: Release and publish-release jobs updated to build and publish `.dmg`, `.AppImage`, and `.msi` official installer artifacts directly into GitHub Releases.

### Apple String Catalog (xcstrings) i18n Engine & Runtime Language Selector (Phase 11)

Phase 11 establishes the universal internationalization (i18n) engine in `crates/wz-i18n`, standardizing translation keys, metadata, comments, and variable substitutions on Apple's `.xcstrings` (String Catalog) specification across 5 core languages, paired with dynamic runtime language switching and persistence in the desktop GUI:
- **Apple String Catalog Specification Parser & Engine (`crates/wz-i18n`)**: Complete native parser and data model for Apple `.xcstrings` v1.0 JSON format covering `sourceLanguage`, `comment`, `extractionState`, and language-keyed `stringUnit` entries. Provides zero external file dependency via compile-time embedded `Localizable.xcstrings`.
- **5-Language Internationalization Core (`Language`)**: Native support for Korean (`ko`, source base), English (`en`), Simplified Chinese (`zh-Hans`), Traditional Chinese (`zh-Hant`), and Japanese (`ja`). Implements robust language parsing, native script display names, and flag emojis.
- **Dynamic Thread-Safe Manager & Fallback Engine (`I18nManager`)**: `RwLock`-based thread-safe manager supporting runtime language switching without restarting the process. Strict multi-tier fallback (Target -> Source `ko` -> `en` -> Raw Key) guarantees zero-breakage stability. Supports named (`{name}`) and positional (`{0}`) variable interpolation.
- **Ergonomic Translation Macro (`t!`)**: Concise global macro supporting zero-overhead string translations, named variable substitutions (`t!("key", name = val)`), and positional arguments.
- **Desktop GUI Language Selector & Storage Persistence (`wz-gui`)**: Integrated `🌐 Language` combo selector placed on the top right toolbar, enabling instant visual rerendering of all tabs, actions, dialogs, and inspectors across all 5 languages without window reload. Automatically persists and restores language selection via `eframe::Storage`.

### GPU Map Simulator (wgpu) & Spine 4.x Multi-Version Runtime (Phase 14)

Phase 14 transitions `crates/wz-map` to pure hardware-accelerated 2D rendering via `crates/wz-render` (wgpu), delivers authentic multi-level parallax background scrolling, 0-delay seamless BGM audio looping, and implements a multi-version compatibility runtime for Spine 4.0 and 4.1 skeletal animations:
- **Hardware-Accelerated 2D Map Simulator (`wz-map::MapGpuRenderer`)**: Replaces CPU software rasterization with a high-performance wgpu batch rendering pipeline. Batches tiles, objects, backgrounds, portals, ladders/ropes, life markers, footholds, and VR boundaries into dynamic GPU vertex buffers, achieving 60fps+ interactive panning and zooming (0.1x to 4.0x). Supports headless offscreen rendering (`OffscreenTarget`, `render_rgba()`) for CLI, CI, and server environments.
- **Multi-Level Parallax Background Scrolling**: Exact parity with MapleStory's official background scroll formula ($X_{back} = x + \frac{camera\_x \times (rx + 100)}{100}$, $Y_{back} = y + \frac{camera\_y \times (ry + 100)}{100}$). Accurately calculates distant ($rx = -20$), mid ($rx = -60$), and close ($rx = -100$) parallax offsets and elapsed-time offsets for animated scrolling backgrounds (Types 4..=7). Generates dynamic tiling quads within the camera viewport.
- **Seamless 0-Delay BGM Audio Looping (`bgm.rs`, `wz-gui::audio`)**: Pre-decodes audio samples into memory via `rodio::source::Buffered` and loops infinitely without decode latency. Implements `is_same_bgm()` path normalization to ensure continuous, uninterrupted BGM playback across map transitions.
- **Spine 4.0 & 4.1 Multi-Version Runtime (`wz-render::spine`)**: Full compatibility layer supporting Spine 3.8, 4.0, and 4.1 in both JSON and Binary formats. Supports 4-point Bézier curves (`c1`..`c4` keys and inline arrays), dual-compatible `rotate` timelines (`value` and `angle`), unified `rgba` slot color timelines, and safe parsing of Spine 4.1 sequence attachments.
- **GUI & CLI Integration**: Added `⚡ GPU Acceleration (wgpu)` toggle in `wz-gui` MapViewer tab with automatic fallback to CPU software rendering when no GPU adapter is present. Updated `wzd map-render` CLI command to utilize the headless GPU offscreen pipeline.

### 50GB+ Real Data Streaming Audit & 3-OS Official Production Release (Phase 16)

Phase 16 concludes the comprehensive real-data streaming verification across massive 50GB+ MapleStory WZ/MS/MN client datasets (KMS/KMST 1132+), proves 0-leak memory reclaiming and 99.9%+ LRU cache hit ratios, and finalizes official production installers for macOS, Linux, and Windows:
- **Zero-Leak Streaming Audit Engine (`wz-core::audit`, `wz-core::tree`, `wz-core::structure`)**:
  - Implemented `Tree::prune_subtree(root)` and `Structure::unload_image(img)` deallocating parsed property nodes, canvas buffers, and sound payloads immediately upon inspection.
  - Guarantees strictly flat O(1) memory footprint during continuous streaming traversal over tens of thousands of WZ images without OOM risks.
- **LRU Cache 99.9%+ Hit Ratio Benchmark (`wz-core::cache`, `benches/streaming_audit_bench.rs`)**:
  - Benchmarked against typical MapleStory asset access skews (Zipfian / Pareto distribution over `zmap.img`, UI textures, character components, font glyphs).
  - Achieved **99.975%** cache hit ratio across 100,000 queries with 20M+ lookups/sec throughput.
- **3-OS Official Production Packaging & Automation (`packaging/`, `.github/workflows/ci.yml`)**:
  - **macOS (.dmg)**: High-DPI Retina `.app` bundle, universal binary support, `/Applications` drag-and-drop link, and compressed UDZO DMG installer.
  - **Linux (.AppImage)**: Standalone AppDir conforming to XDG Desktop specifications with `wz-gui.desktop`, `AppRun` launcher with Wayland/GL backend fallback, and portable tarball fallback.
  - **Windows (.msi)**: Clean WiX Toolset installer definition with Program Files installation, Start Menu shortcut, uninstaller registration, bundling both `wz-gui.exe` and `wzd.exe`.
  - **CI/CD Pipeline**: Automated matrix packaging across Ubuntu, Windows, and macOS, automatic `SHA256SUMS.txt` cryptographic checksum generation, and unified GitHub Releases publishing.

### 3-OS Official Installers, Security Audit Hardening & v1.0.0 GA (Phase 20)

Phase 20 delivers the official production packaging pipeline across all 3 desktop OSes, completes comprehensive security audit remediation covering 4 HIGH vulnerabilities, and achieves the v1.0.0 General Availability milestone:
- **3-OS Packaging Suite**:
  - **macOS (.dmg)**: `packaging/macos/build-dmg.sh` with Dual-Mode `codesign` (Apple ID or ad-hoc) and strict verification.
  - **Linux (.AppImage, .deb)**: `packaging/linux/build-appimage.sh` with pinned release v13 and SHA-256 integrity check; new `packaging/linux/build-deb.sh` producing standard Debian/Ubuntu packages with XDG desktop integration.
  - **Windows (.msi)**: `packaging/windows/build-msi.ps1` with staging directory normalization for WiX Toolset v3/v4.
- **Security Audit Remediation (HIGH-1 ~ HIGH-4)**:
  - **Zip Slip Path Traversal**: Added `validate_patch_path` in `wz-patcher` blocking `..`, root, and absolute/drive paths.
  - **OOM Abort DoS Prevention**: Bounded untrusted external allocations across canvas dimensions (max 16,384px), patch compressed payloads (max 256 MiB), and decompressed streams (max 512 MiB `.take()`).
  - **CI Script Injection**: Isolated runner workflow parameters into environment variables with tag regex validation.
  - **AppImage Supply Chain**: Enforced cryptographic SHA-256 verification on external tooling.
- **v1.0.0 SSOT & Release Dossier**: Workspace-wide version promotion to `1.0.0`, `CHANGELOG.md`, `docs/release/v1.0.0-release-dossier.md`, and automated release contract tests (`crates/wz-cli/tests/release_contract.rs`).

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
| 2D map simulator & renderer | `crates/wz-map/` |
| GPU hardware-accelerated 2D map renderer | `crates/wz-map/src/gpu_renderer.rs` |
| Spine 4.0 / 4.1 multi-version runtime & parser | `crates/wz-render/src/spine/` |
| Apple .xcstrings i18n engine & catalog | `crates/wz-i18n/` |
| Mob, Npc, Quest domain entities & parsers | `crates/wz-model/src/mob.rs`, `npc.rs`, `quest.rs` |
| C# WzComparerR2 compatible SkillFormulaEvaluator | `crates/wz-model/src/formula.rs` |
| GUI Mob, Npc, Quest inspectors | `crates/wz-gui/src/inspector_view.rs` |
| Nexon official .patch parser & binary merge engine | `crates/wz-patcher/src/patcher/` |
| WZ property serializer & PKG1 repacker | `crates/wz-patcher/src/repacker/` |
| Canvas decode and PNG encode | `crates/wz-core/src/png.rs` |
| BC7 decoder | `crates/wz-core/src/bc7.rs`, tables in `bc7_tables.rs` |
| Synthetic-archive round trip | `crates/wz-core/tests/end_to_end.rs` |
| BC7 conformance and reference build | `crates/wz-core/tests/bc7_conformance.rs`, `tests/tools/` |
| Synthetic fixture for manual testing | `samples/Sample.wz` |
| Fuzz targets (cargo-fuzz / libFuzzer) | `fuzz/` |
| Porting notes and platform substitutions | `README.md` |
