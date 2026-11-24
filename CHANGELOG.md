# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.0.0] - 2026-11-23

### Added
- **Core WZ Engine (`wz-core`)**:
  - Full support for PKG1, PKG2 (KMST 1205/1206, 64-bit V2 offsets, V6 string keystream), MS v2 (SNOW 2.0) and modern MS v4 (ChaCha20, `#Property` text format).
  - Canvas decoders: Raw, ARGB4444/8888/1555, RGB565, R16, A8, RGBA1010102, DXT1/3/5, BC7 (all 8 modes), RGBA32Float (HDR tone-mapped).
  - Transparent cycle-safe `_inlink`, `_outlink`, and `UOL` node resolution.
  - O(1) memory streaming audit traversal engine with `Tree::prune_subtree` and `Structure::unload_image`.
  - Two-tier bounded LRU memory cache with 99.975% hit ratio under realistic Zipfian workloads.
- **Domain Models & Formula Evaluator (`wz-model`)**:
  - Strongly typed domain entities: `Item`, `Equip`, `Skill`, `StringTable`, `Character`, `Mob`, `Npc`, `Quest`.
  - Full C# WzComparerR2 parity `SkillFormulaEvaluator` supporting arithmetic operators, functions (`u`, `d`, `round`, `sqrt`, `min`, `max`), implicit multiplication, and description template interpolation (`#h1#`, `#damage#%`).
- **Avatar Simulator & Tooltip Renderer (`wz-charasim`)**:
  - Hierarchical anchor graph alignment (`navel`, `neck`, `brow`, `hand`) and dynamic `zmap.img` (80+ layers).
  - Rayon-parallelized Mix Dye (0-100% linear interpolation) and custom lens blending.
  - 9-slice CPU rasterizer rendering authentic in-game tooltips (rounded bevel borders, dark navy gradients, 25-star Starforce, potential banners, item icons).
  - `cosmic-text` multilingual CJK text layout and cross-platform OS clipboard image copy (`arboard`).
- **GPU 2D Map Simulator (`wz-map`)**:
  - Map.wz parser covering tiles, objects, parallax backgrounds, footholds, ladders/ropes, portals, and life spawns.
  - `wgpu` hardware-accelerated 60fps+ renderer with interactive pan/zoom (0.1x to 4.0x) and headless CPU offscreen fallback.
  - Zero-delay seamless BGM audio looping via `rodio`.
- **Spine 2D Runtime & Media Exporters (`wz-render`)**:
  - Multi-version Spine runtime supporting Spine 3.8, 4.0, 4.1, and 4.2+ (JSON and Binary formats).
  - Spine 4.2+ Physics Constraints simulation.
  - High-speed parallel media exporters: GIF, WebP, MP4, and texture atlas spritesheets.
- **Patch Engine & WZ RePacker (`wz-patcher`)**:
  - Official Nexon `.patch` parser, fast-fail CRC32 pre-validation, and atomic binary delta merge.
  - Reverse patch generator and `WzWriter` supporting PKG1 archive repacking and modern `Data/` directory structure.
- **Desktop GUI & i18n (`wz-gui`, `wz-i18n`)**:
  - Cross-platform `egui`/`eframe` desktop application with Explorer, Diff, CharaSim, MapViewer, Spine, and Patcher tabs.
  - Mob, NPC, and Quest inspectors.
  - Apple String Catalog (`.xcstrings`) universal translation engine with 5 languages (Korean, English, Simplified Chinese, Traditional Chinese, Japanese) and dynamic runtime switching.
- **Packaging & CI/CD**:
  - Official production installers: macOS (`.dmg`), Linux (`.AppImage`, `.deb`), and Windows (`.msi`).
  - Dual-mode code signing and cryptographic `SHA256SUMS.txt` integrity verification.

### Security
- Hardened `.patch` engine against Zip Slip Path Traversal attacks (`validate_patch_path`).
- Added multi-layered OOM Abort DoS limits against untrusted canvas dimensions (max 16,384px), patch compressed payloads (max 256 MiB), and decompressed streams (max 512 MiB `.take()`).
- Hardened CI/CD workflows against script injection using environment variable isolation and strict tag regex validation.
- Pinned `appimagetool` release v13 with mandatory SHA-256 checksum verification.
