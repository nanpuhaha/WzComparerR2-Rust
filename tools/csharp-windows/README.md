# Windows capture harness

Runs on Windows only (GDI+/WinForms). Captures ground-truth fixtures for
GitHub #17 (Windows host parity campaign) as `{mode, host, cases}` JSON.

## Run

```
dotnet run --project tools/csharp-windows/WindowsCapture.csproj -c Release -- measuretext crates/wz-db/tests/fixtures/measuretext_windows.json
```

| Mode | Status | What it captures |
|---|---|---|
| `measuretext` | implemented | `Graphics.MeasureString` (Typographic/Default), `MeasureCharacterRanges` ink box, WinForms `TextRenderer.MeasureText(NoPadding\|NoPrefix)` + plain. 35 strings × 8 font specs = 280 cases. |
| `gdiptooltip` | implemented | `ItemTooltipRender2.RenderItem` faithful GDI+ reconstruction, 300×235 canvas `(w,h,sha256,straight_alpha_sha256,alpha_stats)`. 7 cases (title/attr/desc/expire/req + semi-transparent icon/shadow). |
| `winformdump` | implemented | STA WinForms tree (`Form>Panel>{Button,Label,TextBox,TabControl+TabPage,ListBox}` with `Location/Size/Parent/Controls` order), `SuspendLayout`/`Dock`/`Anchor`/`AutoSize` layout, `Invalidate(rect)→Paint` counts/clips (rect+full), `Load<Shown<Resize/Layout<Paint` handler order, DPI `AutoScaleMode` (Inherit vs Font) layout keys. |
| `controlbitmap` | planned (#17 item 04) | `DrawToBitmap` composite textures for 5+ control kinds. |
| `pluginribbonlive` | planned (#17 item 05) | Live RibbonBar injection (`AddRibbonBar`, event→`Invalidate` order). |
| `luaeditor` | planned (#17 item 06) | `ICSharpCode.TextEditor` highlight segments. |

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
```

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
