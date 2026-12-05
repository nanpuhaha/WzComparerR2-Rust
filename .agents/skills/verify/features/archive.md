# Archive inspection, dump, and audit

Users inspect, list, export, and audit `.wz`, `.img`, and `.ms` archives with `wzd`.

## Sub-features

- `archive-info` reports container format, version, image count, and node count (`wzd info`).
- `archive-tree` emits the directory tree (`wzd tree`).
- `archive-dump` exports XML or JSON property trees and optional assets (`wzd dump`).
- `archive-audit` verifies archives, canvas decoding, sound payloads, and link resolution (`wzd audit`).

## Driving with the checked-in fixture (`samples/Sample.wz`)

`python3 scripts/verify-smoke.py` executes all four commands below and verifies the exact assertions:

```bash
./target/debug/wzd info samples/Sample.wz --json
./target/debug/wzd tree samples/Sample.wz --json
./target/debug/wzd dump samples/Sample.wz -o /tmp/wz-verify-dump --format json
./target/debug/wzd audit samples/Sample.wz --format json --verify-canvas --verify-sound --verify-links
```

Expected assertions on `samples/Sample.wz`:

- `info --json`: `image_count == 2`, `node_count == 4`, `version == 776`, `files[0].header == "PKG1 (v47)"`.
- `tree --json`: root `Sample.wz` contains `Flat.img` and `Item/100.img`.
- `dump --format json`: exits `0` and writes valid non-empty JSON to `Flat.img.json` and `Item/100.img.json`.
- `audit --format json --verify-canvas --verify-sound --verify-links`: `archives_failed == 0`, `images_failed == 0`, `canvases_verified == 1`, `canvas_failures == 0`, `sounds_verified == 1`, `sound_failures == 0`, `failures == []`.

## Gotchas

- `fuzz/seeds/read_wz/Sample.wz` is a fuzz seed, not a complete client-versioned sample for `wzd info`. Use `samples/Sample.wz` for deterministic CLI smoke checks.
- For large real-data audits, add `--fail-fast` only when triaging the first failure; omit it when collecting a full compatibility report.
