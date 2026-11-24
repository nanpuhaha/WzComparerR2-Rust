# ADR 0001 — The wasm artefact is named by `--out-name`, not by the crate name

- **Status:** accepted
- **Date:** 2026-10-05
- **Context:** the wz-wasm lib target rename, the bc7/RGBA32Float work, and the
  wasm artefact naming that followed it

## Context

`wz-wasm`'s Rust lib target was called `wz_core`, so wasm-pack emitted
`pkg/wz_core.js`. That collides with `wz-core`'s own lib target, which is also
`wz_core`: two lib targets produce the same `libwz_core.rlib`, and
`cargo test --workspace` fails the wz-wasm doctest with *multiple candidates for
`rlib` dependency `wz_core` found*. The lib target was therefore renamed to
`wz_wasm`.

The rename fixed cargo but silently broke the JS side. wasm-pack derives the
emitted filename from the Rust crate name unless `--out-name` is passed, so the
documented build command produced `pkg/wz_wasm.js` while the README, `example.mjs`
and the smoke test all load `pkg/wz_core.js`. This did not surface locally,
because a `pkg/wz_core.js` left over from a pre-rename build was sitting in the
ignored `pkg/` directory and the smoke test kept loading that stale file — so a
"10 passed" run proved nothing about the current build.

Confirmed by deleting `pkg/` and rebuilding with the documented command:
`pkg/wz_wasm.js`, and the smoke test fails with `MODULE_NOT_FOUND`.

## Options considered

1. **Keep `wz_wasm` and add `--out-name wz_core` to the build command.**
   Rejected as the default: the artefact name then lives in the command, so the
   command is the only thing holding it together. Anyone who runs the obvious
   `wasm-pack build` gets a directory the test cannot load.

2. **Keep `wz_wasm` and update all callers to `pkg/wz_wasm.js`.**
   Rejected: it leaks an internal crate name into the published API surface, and
   the package is already `wz-wasm` — `wz_core.js` is the name documented in the
   README, the example and the test.

3. **Keep `wz_wasm`, pass `--out-name wz_core`, and make the failure loud.**
   Accepted. The command is documented in one place and repeated in three files
   that must not drift; the smoke test now distinguishes "never built" from
   "built under the wrong name", because those two failures look identical from
   the outside and have opposite fixes.

## Decision

`wz-wasm`'s Rust lib target stays `wz_wasm`. The JS artefact stays `wz_core.js`,
produced by `wasm-pack build --target nodejs --out-dir pkg --release --out-name wz_core`,
documented in the README, `example.mjs` and `smoke.test.mjs`.

`smoke.test.mjs` distinguishes the two failure modes: if `pkg/wz_core.js` is
absent but `pkg/wz_wasm.js` exists, it says the build was named from the crate
and prints the `--out-name` command; otherwise it prints the plain build command.

## Consequences

- The build command carries a flag that must not be dropped. Accepted: the
  diagnostic makes a dropped flag self-explaining instead of a bare
  `MODULE_NOT_FOUND`, and the wrong-name case can no longer hide behind a stale
  artefact.
- `pkg/` is git-ignored, so a stale artefact from a previous build can always
  mask a broken build. The smoke test asserting a byte-exact XML match against
  the native dumper is what makes such a stale file harmless in practice; a
  pure existence check would not have caught this at all.
