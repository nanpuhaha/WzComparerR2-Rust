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
