---
name: verify
description: Verify WzComparerR2-Rust (`main`) CLI (`wzd`), desktop GUI (`wz-gui`), WASM/viewer, and fuzz targets against real artifacts and preserved evidence.
---

# Verify WzComparerR2-Rust

Run from the repository root. Select the affected journeys in [the feature map](features/README.md) before changing or signing off on behavior.

## Launch

Build only the binaries needed for the affected journey. Require exit code zero for each build.

```bash
cargo build --locked -p wz-cli --bin wzd
cargo build --locked -p wz-gui --bin wz-gui
```

Run the automated CLI and link smoke suite before manual journeys:

```bash
python3 scripts/verify-smoke.py
```

## Doctor

Check that the built CLI binary and checked-in sample archive work before driving feature checks:

```bash
./target/debug/wzd --help
./target/debug/wzd info samples/Sample.wz --json
```

For real MapleStory installation checks, set `WZ_DATA_ROOT` to a read-only `Data` directory and confirm the target `.wz` or `.ms` file exists before running.

## Drive

Follow the entry point and concrete assertions in the matching feature map:

- [Archive inspection, dump, and audit](features/archive.md)
- [Archive comparison (diff)](features/diff.md)
- [Desktop GUI and WASM viewer](features/gui-and-web.md)
- [Patcher, repacker, and fuzz targets](features/patcher-and-fuzz.md)

## Evidence

Record the exact command, exit code, observed output or JSON assertions, and input path for every check. Keep temporary outputs under `target/verify/<run-id>/` (ignored by Git via `/target`). Report any skipped surface (such as missing GPU or real game fixtures) explicitly.

## Cleanup

Remove temporary dump directories under `/tmp` or `target/verify/` after verifying outputs. Never modify read-only game data roots.
