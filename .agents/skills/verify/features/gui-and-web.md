# Desktop GUI and WASM viewer

Users browse archives, preview canvases, simulate characters, switch UI languages, and inspect WZ files in the native egui app (`wz-gui`) or browser viewer (`wz-wasm`).

## Sub-features

- `gui-headless` exercises archive loading, canvas preview, linked canvas resolution, inspector tabs, and dumping.
- `gui-charasim` exercises canonical presets, animation/expression switching, and mix-dye blending.
- `gui-i18n` exercises runtime language switching and persistence.
- `wasm-node` and `viewer-web` exercise the `wasm32-unknown-unknown` package in Node and headless Chromium.

## Driving

Run the headless desktop GUI integration suite:

```bash
cargo test --locked -p wz-gui --tests
```

For WASM and browser viewer verification, keep `--out-name wz_core` (see [ci.yml](../../../../.github/workflows/ci.yml) `wasm` and `viewer` jobs) and run the runtime tests:

```bash
wasm-pack build crates/wz-wasm --target nodejs --out-dir pkg --out-name wz_core
node --test crates/wz-wasm/test/smoke.test.mjs
wasm-pack build crates/wz-wasm --target web --out-dir pkg-web --out-name wz_core
node crates/wz-wasm/viewer/browser.test.mjs
```

## Gotchas

- On Linux hosts, building `wz-gui` requires `libasound2-dev` (ALSA headers for `rodio`), and GPU tests require Vulkan ICD drivers (`libvulkan1`, `mesa-vulkan-drivers`).
- Do not mix `crates/wz-wasm/pkg` (`--target nodejs`) and `crates/wz-wasm/pkg-web` (`--target web`); each target produces different JS glue.
