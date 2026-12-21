# Operations live in `wz-app`; every surface runs them in-process, the daemon is optional

The CLI, the MCP server, the daemon and the GUI all call one registry of operations in a
new `wz-app` crate. Each operation is a typed input and output (serde + JSON Schema), so
CLI arguments, MCP tool schemas and IPC messages come from one definition. Any surface can
run an operation inside its own process. The daemon (`wz daemon run`) only keeps an
`Engine` (open archives and caches) alive and answers the same operations over a
per-user local socket. When it is not running, `wz` and `wz mcp` fall back to in-process
execution, and `wz-gui` never depends on it.

Chosen for stability: no surface depends on another process being up, and outputs are
identical with or without the daemon. One exception is stated on purpose: if the daemon
dies during a call that writes files, the client reports an error instead of re-running
the call, because the outcome is uncertain. Read-only calls are re-run in-process.

**Consequences**:

- The async runtime (tokio), the MCP SDK (rmcp) and the IPC library (interprocess) stay in
  the outer crates `wz-ipc`, `wz-mcp`, `wz-daemon`; `wz-app` and the domain crates stay
  synchronous. `cargo deny` bans and `cargo xtask verify-arch` (#56) enforce this; each
  PR that adds one of these crates adds its `deny.toml` rule in the same change.
- MCP uses stdio only. rmcp's HTTP server feature pulls in `rand`, which ADR-0005 bans.
- The release profile is `panic = "abort"` today, which `catch_unwind` cannot recover
  from. The PR that introduces `wz-app` (#57) switches it to `panic = "unwind"` and wraps
  each operation in `catch_unwind`; no daemon ships before that, so one failing operation
  cannot take the daemon down.
- Cancellation is cooperative: operations check their cancellation token at bounded
  intervals and before writing any output.
- Two binaries: `wz` (CLI, MCP, daemon) and `wz-gui` (ADR-0003 unchanged).
- The daemon is never started implicitly; service registration is per-user only.
- The plan and crate boundaries are in [`docs/service-architecture.md`](../service-architecture.md).
