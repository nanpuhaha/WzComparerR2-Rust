# Windows capture harness

Runs on Windows only (GDI+/WinForms). Captures ground-truth fixtures for
GitHub #17 (Windows host parity campaign) as `{mode, host, cases}` JSON.

## Run

```
dotnet run --project tools/csharp-windows/WindowsCapture.csproj -c Release -- measuretext crates/wz-db/tests/fixtures/measuretext_windows.json
set WZ_LUA_CONSOLE_DIR=C:\path\to\WzComparerR2\WzComparerR2.LuaConsole (defaults to the local checkout)
dotnet run --project tools/csharp-windows/WindowsCapture.csproj -c Release -- luaeditor crates/wz-db/tests/fixtures/luaeditor_windows.json
```

`luaeditor` needs the original `WzComparerR2.LuaConsole` checkout (example
`.lua` files + `FrmConsole.Designer.cs` / `FrmLuaEditor.Designer.cs`). Point
`WZ_LUA_CONSOLE_DIR` (or `WZ_LUA_EXAMPLES_DIR`) at it; if it is missing, the
`script` cases are emitted as `status: error` and `layout` as `unavailable`
instead of crashing. `Lua.xshd` is embedded in the harness (verbatim copy of
`Resources/Lua.xshd`).

| Mode | Status | What it captures |
|---|---|---|
| `measuretext` | implemented | `Graphics.MeasureString` (Typographic/Default), `MeasureCharacterRanges` ink box, WinForms `TextRenderer.MeasureText(NoPadding\|NoPrefix)` + plain. 35 strings × 8 font specs = 280 cases. |
| `gdiptooltip` | implemented | `ItemTooltipRender2.RenderItem` faithful GDI+ reconstruction, 300×235 canvas `(w,h,sha256,straight_alpha_sha256,alpha_stats)`. 7 cases (title/attr/desc/expire/req + semi-transparent icon/shadow). |
| `winformdump` | implemented | STA WinForms tree (`Form>Panel>{Button,Label,TextBox,TabControl+TabPage,ListBox}` with `Location/Size/Parent/Controls` order), `SuspendLayout`/`Dock`/`Anchor`/`AutoSize` layout, `Invalidate(rect)→Paint` counts/clips (rect+full), `Load<Shown<Resize/Layout<Paint` handler order, DPI `AutoScaleMode` (Inherit vs Font) layout keys. |
| `controlbitmap` | implemented | `DrawToBitmap` composite textures, 320×240, 6 kinds × 4 conditions = 12 cases. See below. |
| `pluginribbonlive` | implemented | Live RibbonBar injection (real DevComponents + `PluginContext.AddRibbonBar`): tab/panel/bar order, 6 fixture calls, click→event→`Invalidate` order, `OnLoad` exception partial state. See below. |
| `luaeditor` | implemented | `TextEditorControl` (STA) + `Lua.xshd` rules + word-level segments (start, length, color, style) for the 5 `Examples/` scripts + `Lua/CLRPackage.lua`, caret/selection/scroll coordinates, `FrmConsole`/`FrmLuaEditor` designer layout/fonts/colors, and a real `NLua RegisterLuaDelegateType` probe. 8 cases: `xshd_rules`, 6× `script`, `delegate_probe`. |

Unimplemented modes exit 7 with a pointer to `docs/windows-capture.md`.

`measuretext` is the `TextRenderer.MeasureText` baseline (#17 item 02):
`GearGraphics.FormattedTextRenderer` measures with `Graphics.MeasureCharacterRanges`
(32-range batches, `GenericTypographic`, `Math.Round` banker's rounding) in the
original. The harness records float + banker's-rounded int for every engine so the
Rust side can lock the rounding contract (`measuretext_int_equals_bankers_round_of_float`).

```
dotnet run --project tools/csharp-windows/WindowsCapture.csproj -c Release -- controlbitmap crates/wz-db/tests/fixtures/controlbitmap_windows.json
```

## Fixture

`crates/wz-db/tests/fixtures/measuretext_windows.json` on the committed host:
Windows 10.0.26200, .NET 8.0.33 (net8.0-windows), DPI 96, culture ko-KR.

```json
{
  "mode": "measuretext",
  "host": { "os": "...", "framework": ".NET 8.0.33", "dap_x": 96, "dpi_y": 96, "culture": "ko-KR", "fonts_present": [...] },
  "cases": [
    {
      "id": 0, "text": "", "text_utf16_len": 0,
      "font": "굴림", "font_actual": "굴림", "font_is_fallback": false,
      "size": 12, "style": "Regular",
      "graphics_typographic": { "width": 0, "height": 0, "width_float": 0, "height_float": 0 },
      "graphics_default": { ... },
      "ranges_total": { "left": 0, "width": 0, "height": 0, ... },
      "forms_noprefix_nopadding": { "width": 0, "height": 0 },
      "forms_plain_left": { "width": 0, "height": 0 },
      "sha256": "..."
    }
  ]
}
```

`sha256` is over `font|size|style|text|wTypo|hTypo` (UTF-8), so a GDI metric
regression shows up as a sha mismatch. `宋体` resolves to `SimSun` on Korean
Windows (`font_actual: SimSun`); that mapping is canonical, not a failure.

## Verify

```
cargo test -p wz-db --test measuretext_parity
cargo test -p wz-db --test controlbitmap_parity
```

`controlbitmap` (#17 item 04): 320×240 frames, 6 kinds (`panel`, `button`,
`tabcontrol`, `listbox`, `animationview`, `label`) × 4 conditions
(`opaque_background`, `transparent_background`, `double_buffered`,
`highcontrast_proxy`) = 12 cases. Each case records `{id, kind, condition,
width, height, sha256, alpha_stats{transparent_ratio, r/g/b/a_mean}, error,
note}` with no PNG committed — `sha256` is over in-memory 32bppArgb pixel
rows (row-major, top-down, B,G,R,A byte order). `error` is non-null only
when a single case fails; one bad control never fails the whole harness.

Two empirically observed WinForms limits are baked into the design and the
Rust assertions:

- `Visible=false` renders only the root control itself — child controls
  (Button/Label/TabControl/ListBox) are skipped — so non-transparent cases
  `Show()` the form off-screen at (-10000,-10000). Transparent cases must
  NOT `Show()` (the opaque parent background would composite through and
  erase alpha), so they stay `Visible=false` and paint their own content
  in `OnPaint`.
- GDI+ 32bppArgb is premultiplied: transparent pixels have RGB=0, so the
  channel means of transparent cases collapse (transparent label records
  `r_mean=g_mean=b_mean=0`, `a_mean>0`). Rust `sprite_compose` takes
  non-premultiplied input; this fixture deliberately does NOT claim pixel
  identity with it — it documents the premultiplication difference via
  `alpha_stats`.

`highcontrast_proxy` uses `SystemColors.HighContrast*` proxy colors; the
system HighContrast theme cannot be toggled in-process.

```
cargo test -p wz-db --test luaeditor_parity
```

`luaeditor_parity` locks: `{mode, host, cases}` schema with 8 cases
(xshd rules / 6 script segment dumps / delegate probe), segment ordering +
non-overlap + bounds, color/style enumerations restricted to the `Lua.xshd`
palette, coordinate non-negativity, layout ground truths (console editor
font, form sizes), and the `RegisterLuaDelegateType` probe result
(`probe:zones/000010000`, `each` contract with `1=a;2=b;`).
It makes no pixel-identical (raster/gradient) claims: segment offsets are
UTF-16 code units of the editor document, and on-screen coordinates are
recorded headless (no visible window), which the fixture notes.

This locks schema + a 280-case SHA regression, the banker's-rounding contract,
the ink-box-vs-line-box relationship, and the CJK advance rule
(fullwidth = font size).

## `pluginribbonlive` notes

`PluginRibbonLiveCapture.cs` runs the real `PluginContext.AddRibbonBar` and
real plugin `OnLoad` code paths against a live `DevComponents.DotNetBar2`
`RibbonControl` hosted in an `Office2007RibbonForm` named `ribbonControl1`
(STA thread, `CreateControl` + `Application.DoEvents` before snapshots).
The 6 calls and 3 panels mirror `crates/wz-db/tests/fixtures/plugin_ribbon_input.json`
(the Rust `plugin_ribbon` model fixture).

Key facts the fixture locks:

- Injected bars land at `panel.Controls[0]` (newest first) with
  `x = prevBar.X + prevBar.Width`; a brand-new `RibbonBar` has default
  size 0×0, so injected bars are `max(1, 0) = 1` px wide
  (the Rust model takes width as a parameter — same rule, different number).
- Tab lookup is `OrdinalIgnoreCase` ("plugin" finds "Plugin");
  a missing tab throws the original `无法找到RibbonPanel。`;
  an empty panel throws `ArgumentOutOfRangeException` from `Controls[0]`
  (the Rust model's `"empty panel (...)"` string is model-only).
- A plugin throwing from `OnLoad` leaves its already-added bar in place
  (no rollback) and does not stop later plugins, matching
  `PluginManager.PluginOnLoad`'s per-plugin try/catch isolation.
  The real `PluginOnLoad` also shows a modal `MessageBoxEx`; the harness
  invokes `OnLoad` directly to avoid that modal (recorded in the fixture).
- Click propagation order is `click → context-event → invalidate`
  (button `Click` → `PluginContext.SelectedNode1Changed` → `Invalidate`).

Requires the original repo on this machine: `References\DevComponents.DotNetBar2.dll`
plus `WzComparerR2.PluginBase`/`WzComparerR2.Common` build outputs
(`net8.0-windows`). The csproj references are conditional on those paths,
so on machines without them (e.g. CI) the build still succeeds and
`pluginribbonlive` reports itself unavailable via
`PLUGINRIBBONLIVE_AVAILABLE`. No pixel-equality claim is made anywhere.

```
dotnet run --project tools/csharp-windows/WindowsCapture.csproj -c Release -- pluginribbonlive crates/wz-db/tests/fixtures/pluginribbonlive_windows.json
```

## Notes

- CI (`.github/workflows/windows-capture.yml`, `windows-latest`) builds and runs
  the harness and validates the regenerated JSON shape, but does **not** diff
  the committed numbers: GDI+ metrics are host/font-specific (self-hosted
  Windows runner is recommended for byte-level comparisons; Wine is not).
- Pixel-identical text rasterization (`gdiptooltip`) is deliberately out of
  scope here. Rust still rasterizes via `fontdue`; this fixture is metrology
  (width/height) ground truth for a future `gdi_measure` module.
