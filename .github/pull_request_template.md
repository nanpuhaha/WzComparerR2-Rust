## Why

What user-visible behavior, parser invariant, or repository rule does this change affect?

## Verification

List the exact commands executed, observed outputs, and any checks that could not run in this environment.

- [ ] `python3 scripts/check-crate-boundaries.py --self-test`
- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- [ ] `cargo test --workspace --all-features`
- [ ] `python3 scripts/verify-smoke.py`

## Compatibility and review

For changes that affect archive parsing, serialization, diffing, or rendering output, state how the output compares with prior behavior or upstream WZ tools and highlight any behavior that requires a reviewer decision.

## Boundary and unsafe exceptions

If this PR adds a crate dependency exception in `scripts/check-crate-boundaries.py` or a localized `#[allow(unsafe_code)]`, name the crate, target, safety or architectural rationale, and why a higher-layer alternative did not work.
