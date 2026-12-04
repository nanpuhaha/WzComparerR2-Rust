# Patcher, repacker, and fuzz targets

Users inspect/apply/create `.patch` files (`wzd patch-*`), repack WZ archives (`wzd wz-pack`), and fuzz archive parsers (`fuzz/fuzz_targets/`).

## Sub-features

- `patcher` handles `.patch` metadata, apply, create, and WZ repacking (`crates/wz-patcher`).
- `fuzz-wz` and `fuzz-ms` exercise untrusted WZ and MS inputs under `libFuzzer` ([read_wz.rs](../../../../fuzz/fuzz_targets/read_wz.rs), [read_ms.rs](../../../../fuzz/fuzz_targets/read_ms.rs)).

## Driving

Run the patcher unit and integration tests plus CLI help smoke:

```bash
cargo test --locked -p wz-patcher --all-features
./target/debug/wzd patch-info --help
./target/debug/wzd wz-pack --help
```

Run bounded seeded fuzzing (matches the `fuzz` job in [ci.yml](../../../../.github/workflows/ci.yml)):

```bash
cargo +nightly install cargo-fuzz --locked
mkdir -p fuzz/corpus/read_wz fuzz/corpus/read_ms
cp fuzz/seeds/read_wz/* fuzz/corpus/read_wz/
cp fuzz/seeds/read_ms/* fuzz/corpus/read_ms/
cargo +nightly fuzz run read_wz -- -max_total_time=60 -rss_limit_mb=2048
cargo +nightly fuzz run read_ms -- -max_total_time=60 -rss_limit_mb=2048
```

## Gotchas

- `cargo-fuzz` requires the nightly toolchain (`rustup toolchain install nightly`) and Linux/macOS libFuzzer support.
- Any newly discovered crash or OOM input belongs under `fuzz/seeds/` alongside a deterministic unit test in `crates/wz-core/tests/`.
