# Operations live in `wz-app`; every surface runs them in-process, the daemon is optional

The CLI, the MCP server, the daemon and the GUI all call one registry of operations in a
new `wz-app` crate. Each operation is a typed input and output (serde + JSON Schema), so
CLI arguments, MCP tool schemas and IPC messages come from one definition. Any surface can
run an operation inside its own process. The daemon (`wz daemon run`) only keeps an
`Engine` (open archives and caches) alive and answers the same operations over a
per-user local socket. When it is not running, `wz` and `wz mcp` fall back to in-process
execution, and `wz-gui` never depends on it.

Chosen for stability: no surface fails because another process is missing or crashed,
and outputs are identical with or without the daemon.

**Consequences**:

- The async runtime (tokio), the MCP SDK (rmcp) and the IPC library (interprocess) stay in
  the outer crates `wz-ipc`, `wz-mcp`, `wz-daemon`; `wz-app` and the domain crates stay
  synchronous. `cargo deny` bans and `cargo xtask verify-arch` enforce this.
- MCP uses stdio only. rmcp's HTTP server feature pulls in `rand`, which ADR-0005 bans.
- The release profile uses `panic = "unwind"` and `wz-app` wraps each operation in
  `catch_unwind`, so one failing operation cannot take the daemon down.
- Two binaries: `wz` (CLI, MCP, daemon) and `wz-gui` (ADR-0003 unchanged).
- The daemon is never started implicitly; service registration is per-user only.
- The plan and crate boundaries are in [`docs/service-architecture.md`](../service-architecture.md).
