# Agent skills

### Issue tracker

Issues and specs live as GitHub issues. See `docs/agents/issue-tracker.md`.

### Triage labels

Five canonical triage roles mapped to GitHub labels. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context layout: `GLOSSARY.md` + `docs/adr/` at the repo root. See `docs/agents/domain.md`.

### Verification

For crate dependency changes, run `python scripts/check-crate-boundaries.py`. See the [workspace policy](deny.toml) and [GUI policy](crates/wz-gui/deny.toml).

For CLI and desktop behavior, follow the [verify skill](.agents/skills/verify/SKILL.md) and keep the results for the affected entry points. Use the [release parity procedure](docs/release-parity-testing.md) for Kagamia and seotbeo compatibility. The [C# source comparison workflow](docs/differential.md#ci--githubworkflowsdifferential-ciyml-33) runs on manual dispatch with a pinned oracle revision.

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
