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
| `gdiptooltip` | planned (#17 item 01) | `ItemTooltipRender22` GDI+ raster, 300×235 canvas `(w,h,sha256)`. |
| `winformdump` | planned (#17 item 03) | Control `Location/Size/Parent/Controls` order, `Invalidate→Paint` regions/counts, `SuspendLayout`/`Dock`/`Anchor`. |
| `controlbitmap` | planned (#17 item 04) | `DrawToBitmap` composite textures for 5+ control kinds. |
| `pluginribbonlive` | planned (#17 item 05) | Live RibbonBar injection (`AddRibbonBar`, event→`Invalidate` order). |
| `luaeditor` | implemented (#17 item 06) | `TextEditorControl` (STA) + `Lua.xshd` rules + word-level segments (start, length, color, style) for the 5 `Examples/` scripts + `Lua/CLRPackage.lua`, caret/selection/scroll coordinates, `FrmConsole`/`FrmLuaEditor` designer layout/fonts/colors, and a real `NLua RegisterLuaDelegateType` probe. 8 cases: `xshd_rules`, 6× `script`, `delegate_probe`. |

Unimplemented modes exit 7 with a pointer to `docs/windows-capture.md`.

`measuretext` is the `TextRenderer.MeasureText` baseline (#17 item 02):
`GearGraphics.FormattedTextRenderer` measures with `Graphics.MeasureCharacterRanges`
(32-range batches, `GenericTypographic`, `Math.Round` banker's rounding) in the
original. The harness records float + banker's-rounded int for every engine so the
Rust side can lock the rounding contract (`measuretext_int_equals_bankers_round_of_float`).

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

## Notes

- CI (`.github/workflows/windows-capture.yml`, `windows-latest`) builds and runs
  the harness and validates the regenerated JSON shape, but does **not** diff
  the committed numbers: GDI+ metrics are host/font-specific (self-hosted
  Windows runner is recommended for byte-level comparisons; Wine is not).
- Pixel-identical text rasterization (`gdiptooltip`) is deliberately out of
  scope here. Rust still rasterizes via `fontdue`; this fixture is metrology
  (width/height) ground truth for a future `gdi_measure` module.
