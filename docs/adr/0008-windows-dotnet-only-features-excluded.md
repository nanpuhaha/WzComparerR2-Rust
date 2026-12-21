# Windows- and .NET-only parts of the original are not ported

The port reproduces what the original WzComparerR2 reads, computes and outputs, on every
platform. It does not reproduce the parts that exist only because the original is a .NET
WinForms application on Windows:

- **.NET plugins.** The original loads `Plugin/**/WzComparerR2.*.dll` assemblies and lets them
  add ribbon bars (`PluginBase`, `PluginContext.AddRibbonBar`). A Rust process cannot host
  those assemblies. The port keeps the discoverable parts (plugin file search, PE/CLI metadata,
  entry types: `wz plugin-files`, `wz plugin-metadata`, `wz-db::dotnet_metadata`) and replaces
  extension with the operation registry: CLI `wz call`, MCP tools and the daemon (ADR-0007).
- **The WinForms/DevComponents shell.** Ribbon, quick access toolbar, docking containers, MDI
  tabs and Windows font pickers. `wz-gui` (egui) offers the same functions with its own layout;
  missing functions are tracked as issues, not as layout parity.
- **GDI+ pixel parity.** Tooltips, minimap text and other bitmaps that the original draws with
  GDI+ (`Graphics.DrawString`, `TextRenderer`, ClearType) are drawn with the game font and a
  deterministic CPU renderer. Text, layout positions and colours are compared with the
  original; pixels are not (see `docs/windows-capture.md` for the measured differences).
- **The in-place .NET updater.** `WzComparerR2.Updater` replaces its own executable through a
  helper process. The port keeps the file logic as a plan/verify step (`wz updater-plan`,
  `wz-db::updater`) and leaves installing releases to the platform's normal channels.

**Consequences**:

- `docs/parity-matrix.md` marks these rows as intentionally excluded and links here; every
  other row that is not fully ported links to an issue.
- A future request for one of these (for example running .NET plugins through an external
  host process) needs a new ADR that replaces this one, not a quiet addition.
