# Agent engineering guide

This repository enforces quality in five layers, strongest first. Prefer fixing recurring mistakes in architecture, types, lints, or CI before adding prose rules.

## Enforcement map

| Rule or mistake class | Layer | What enforces it |
|---|---|---|
| Reverse or unauthorized crate dependencies (`wz-cli`, `wz-gui`, `wz-python`, `wz-wasm`, `wz-map`, `wz-render`, `wgpu`, `eframe`, `rfd`) | Layer 1 + 2 | `python3 scripts/check-crate-boundaries.py --self-test` in [ci.yml](.github/workflows/ci.yml) `lint` job |
| Unreviewed `unsafe` blocks or crate missing workspace lint inheritance | Layer 1 + 2 | `[workspace.lints.rust] unsafe_code = "deny"` in [Cargo.toml](Cargo.toml), checked per crate via `tomllib` in [check-crate-boundaries.py](scripts/check-crate-boundaries.py) |
| Formatting drift and Clippy warnings | Layer 2 | `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --all-features -- -D warnings` in [ci.yml](.github/workflows/ci.yml) `lint` job |
| Broken workspace behavior, BC7 oracle drift, Python binding drift, or missing crate `LICENSE` | Layer 2 | `cargo test --workspace --all-features`, `verify_oracle.py`, `smoke_test.py`, and `cargo package --list` in [ci.yml](.github/workflows/ci.yml) `test` job |
| False MSRV claims or OS-specific compilation breaks | Layer 2 | `msrv` and `cross` (`ubuntu-24.04`, `macos-15`) jobs in [ci.yml](.github/workflows/ci.yml) |
| WASM, browser viewer, or parser panic/OOM regressions | Layer 2 + 5 | `wasm`, `viewer`, and `fuzz` jobs in [ci.yml](.github/workflows/ci.yml) |
| CLI workflow regressions or stale verify-skill links | Layer 5 | `python3 scripts/verify-smoke.py` in [ci.yml](.github/workflows/ci.yml) `test` job and [the verify skill](.agents/skills/verify/SKILL.md) |
| Merging with failing checks or unresolved review threads | Layer 2 + 4 | GitHub branch protection on `main` (`required_status_checks`, `enforce_admins`, `required_conversation_resolution`) |
| Compatibility judgment calls and boundary/`unsafe` exception rationale | Layer 4 | [Pull request template](.github/pull_request_template.md) and [CODING_STANDARDS.md](CODING_STANDARDS.md) |

## Local pre-PR checks

Run these from the repository root before opening or updating a pull request:

```bash
python3 scripts/check-crate-boundaries.py --self-test
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
python3 scripts/verify-smoke.py
```

For feature-level runtime evidence beyond the smoke suite, follow [the verify skill](.agents/skills/verify/SKILL.md).

## Issue triage labels

Use the five repository triage labels on GitHub issues: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, and `wontfix`.
