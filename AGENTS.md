# Agent skills

### Issue tracker

Issues and specs live as GitHub issues. See `docs/agents/issue-tracker.md`.

### Triage labels

Five canonical triage roles mapped to GitHub labels. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context layout: `GLOSSARY.md` + `docs/adr/` at the repo root. See `docs/agents/domain.md`.

### Verification

Done means `cargo xtask gate` passes. It runs `verify-arch` (crate boundaries in manifests and source paths, and no tracked game assets), `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`, `cargo doc`, `cargo deny check bans` when cargo-deny is installed, and the `wz-gui` checks. CI runs the same command on Windows, Linux and macOS. "It worked on my machine" is not done.

Crate boundaries live in code, not prose: `deny.toml` for the transitive graph and `RULES` in `xtask/src/arch.rs` for direct dependencies and source paths. A change that widens either needs review and a reason in the PR. Never widen a rule to make a change pass. The shared service structure is in [ADR-0007](docs/adr/0007-in-process-first-optional-daemon.md) and [`docs/service-architecture.md`](docs/service-architecture.md).

For crate dependency changes, run `cargo xtask verify-deny-cases`. See the [workspace policy](deny.toml) and [GUI policy](crates/wz-gui/deny.toml).

For CLI and desktop behavior, follow the [verify skill](.agents/skills/verify/SKILL.md) and keep the results for the affected entry points. Use the [release parity procedure](docs/release-parity-testing.md) for Kagamia and seotbeo compatibility. The [C# source comparison workflow](docs/differential.md#ci--githubworkflowsdifferential-ciyml-33) runs on manual dispatch with a pinned oracle revision.

### Review pitfalls

These recur in review. Check them before calling a change done:

- Never preallocate or read whole inputs on a length or count field from an
  external file (WZ, Unity) or network response. Validate the bound first,
  and add a rejection test for oversized or malformed values.
- Validate external input at the boundary where it enters, not after it has
  been rendered, written, or compared. A late failure must not discard work
  that already succeeded.
- Do not silently truncate, skip, or fall back to a default on bad data. If
  truncation is unavoidable, surface it so the caller can tell.
- Keep one source of truth per piece of state. Do not mirror the same state
  in two structures, and do not use a display name or string key as identity
  where duplicates can collide.
- Placeholder and sentinel values (empty names, `0x0` sizes, missing entries)
  must not leak into XML, search results, file names, or other output.
- Cancellation must leave no orphaned worker, stale preview, or half-written
  file behind, and must not let a cancelled run overwrite its replacement.
- Tests cover the rejection, boundary, and cancellation paths, not only the
  success path. A test that only round-trips through the code's own builder
  does not prove the format is handled.

<!-- pstack-models:start -->
## pstack model configuration

feature, refactoring: gpt-6.2-sol
bug-fix: gpt-6.2-astra @high
perf-issue: gpt-6.2-astra @high
hillclimb: gpt-6.2-astra @high
judgment and prose: gpt-6.2-astra @high
strongest judgment: gpt-6.2-astra @xhigh
arena runners: gpt-6.2-astra, gpt-6.2-sol, gpt-6.1-terra, gpt-6-astra
arena cross-judge pool: gpt-6.2-astra, gpt-6.2-sol, gpt-6.1-terra, gpt-6-astra
swarm workers: gpt-6.2-sol
interrogate reviewers: gpt-6.2-astra, gpt-6.2-sol, gpt-6.1-terra, gpt-6-astra
thermos reviewers: gpt-6.2-astra @high
no-comments reviewer: gpt-6.2-sol

default effort: session
<!-- pstack-models:end -->
