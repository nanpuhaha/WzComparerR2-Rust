# Archive comparison (diff)

Users compare two `.wz` archives or `.img` files from the CLI or desktop GUI.

## Sub-features

- `diff-cli` generates Markdown or JSON diff reports (`wzd diff OLD NEW`).
- `diff-gui` runs tree diff and report generation inside `wz-gui` (`crates/wz-gui/tests/diff_gui_headless.rs`).

## Driving

Self-comparison smoke on `samples/Sample.wz` (covered by `python3 scripts/verify-smoke.py`):

```bash
./target/debug/wzd diff samples/Sample.wz samples/Sample.wz --format json
```

Expected assertions: exit `0`, `summary.total_changes == 0`, `entries == []`.

Headless GUI diff integration test:

```bash
cargo test --locked -p wz-gui --test diff_gui_headless
```

## Gotchas

- Self-comparison proves only the zero-change path. When modifying diff rules or formatters, also run `cargo test --locked -p wz-diff` and verify a pair with expected additions, removals, and modifications.
