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
| `controlbitmap` | implemented | `DrawToBitmap` composite textures, 320×240, 6 kinds × 4 conditions = 12 cases. See below. |
| `pluginribbonlive` | planned (#17 item 05) | Live RibbonBar injection (`AddRibbonBar`, event→`Invalidate` order). |
| `luaeditor` | planned (#17 item 06) | `ICSharpCode.TextEditor` highlight segments. |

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
