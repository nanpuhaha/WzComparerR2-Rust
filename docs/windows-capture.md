# Windows capture harness (`tools/csharp-windows`)

GitHub #17 (Windows host parity campaign) 의 공통 하네스 인프라 + 첫 검증
항목(`measuretext`) 구현. macOS에서는 GDI+ 결과를 만들 수 없으므로,
이 하네스는 Windows .NET 8 (`net8.0-windows`) 으로만 실행된다.

| 모드 | 상태 | 항목 |
|---|---|---|
| `measuretext` | ✅ 구현 | #17 검증 항목 02 (`TextRenderer.MeasureText` 기준값) |
| `gdiptooltip` | ⬜ 예정 | 01 `ItemTooltip` GDI+ 픽셀 파리티 |
| `winformdump` | ⬜ 예정 | 03 WinForms 컨트롤 인스턴스화/이벤트 |
| `controlbitmap` | ✅ 구현 | 04 WinForms 결합 텍스처 (`DrawToBitmap`, 320×240 12케이스) |
| `pluginribbonlive` | ⬜ 예정 | 05 플러그인 메뉴/RibbonBar 실제 주입 |
| `luaeditor` | ⬜ 예정 | 06 `LuaConsole` UI/문법 강조 렌더 |
| 메인/비교 창 파리티 | ⬜ 목표 결정 필요 | 07 (A/B/C/D 중 선택) |

## 실행

```
dotnet run --project tools/csharp-windows/WindowsCapture.csproj -c Release -- measuretext crates/wz-db/tests/fixtures/measuretext_windows.json
dotnet run --project tools/csharp-windows/WindowsCapture.csproj -c Release -- controlbitmap crates/wz-db/tests/fixtures/controlbitmap_windows.json
```

출력은 항상 `{ "mode", "host", "cases": [...] }` JSON 으로 파일을 쓰거나
stdout 으로 낸다. 미구현 모드는 종료 코드 7 로 종료된다.

## fixture

`crates/wz-db/tests/fixtures/measuretext_windows.json` (280 케이스):

- 문자열 35종: 빈/공백/단일 글자, 실사용 레이블(`착용 레벨 : 0` 등),
  `#c` 태그 줄, 한글/영문/숫자/기호/공백/전각 혼합, 길이 1/10/50/100/200,
  `\n`/`\t` 경계 케이스.
- 폰트 8규격: `굴림` 12R/14B, `돋움` 12R/11R, `宋体` 12R/14B,
  `Tahoma` 12R, `맑은 고딕` 12R. 원본 대응은 `GearGraphics`의
  `ItemNameFont2`=`宋体` 14 Bold, `ItemDetailFont2`=`宋体` 12 Regular,
  `ItemReqLevelFont`=`宋体` 11 Regular, `TahomaFont`=`Tahoma` 12 Regular 이고,
  전제는 굴림/돋움이다.
- 엔진 3개: `graphics_typographic`(`Graphics.MeasureString`,
  `GenericTypographic`), `graphics_default`, `ranges_total`
  (`MeasureCharacterRanges` 잉크 상자 — 원본 `FormattedTextRenderer`의
  레이아웃 입력), `forms_noprefix_nopadding` /
  `forms_plain_left`(WinForms `TextRenderer.MeasureText`).
- 각 측정은 float 값과 `Math.Round`(은행가 반올림) 정수값을 함께 담는다.
- `sha256` 은 `font|size|style|text|wTypo|hTypo`(UTF-8) 위 해시다.

### `measuretext` 에서 잡은 원본 동작

1. **세 엔진은 서로 다르다.** 원본 레이아웃 입력(`ranges_total`)은 잉크
   상자라 라틴/혼합 텍스트에서 `graphics_typographic` advance 보다
   최대 ~10px 작다. 높이는 ranges=폰트 크기, typo=줄 높이다.
   `forms_*`(Uniscribe) 높이도 폰트 크기 기준이라 typo 줄 높이와 다르다.
   Rust 가 `fontdue` advance 를 쓰면 줄바꿈 경계가 1~3px 어긋날 수 있다.
2. **반올림은 은행가(`Math.Round`)다.** 280케이스 × 3엔진 × 2축 = 전수
   `int == RoundHalfEven(float)` (Rust `round_ties_even`).
3. **'\n' 줄바꿈:** `${typo}` 높이는 두 줄 값이 되고 `ranges_total` 은
   `infinityRect`(한 줄 높이)에 잘려 한 줄로 남는다.
4. **전각/CJK advance = 폰트 크기** (굴림 12px `가`/`Ａ` = 12).
   매핑: `宋体` → `SimSun` 은 한국어 Windows 의 정식 해석이며,
   프레임 `font_is_fallback=true` 는 이 매핑에 대한 기록이다.

### `controlbitmap` (항목 04)

`crates/wz-db/tests/fixtures/controlbitmap_windows.json` (12 케이스):

- 공통 프레임 320×240. PNG는 커밋하지 않고 메모리상의 32bppArgb
  픽셀 행(Row-major, top-down, B,G,R,A)에 대해서만 SHA-256 +
  채널 통계를 계산한다.
- 컨트롤 6종: Panel(Button+Label 자식), Button(FlatStyle Standard/Flat),
  TabControl(2 tabs, 선택 탭 자식 포함), ListBox(항목 20개, 스크롤/
  선택), AnimationView(커스텀 `OnPaint`, 결정적 프레임 0/3/1),
  Label(투명 배경).
- 조건 분리 (a) `opaque_background`, (b) `transparent_background`,
  (c) `double_buffered`(`OptimizedDoubleBuffer` — .NET Framework의
  `DoubleBuffered`의 .NET 8 개명), (d) `highcontrast_proxy`
  (`SystemColors.HighContrast*` 대리색, 테마 토글 불가 한계 note).
- 각 케이스: `{id, kind, condition, width, height, sha256,
  alpha_stats{transparent_ratio, r/g/b/a_mean}, error, note}`.
  개별 케이스 실패는 `error` 필드로 기록되고 전체 하네스는
  실패하지 않는다 (이번 캡처에서는 전 케이스 `error: null`).

### `controlbitmap` 에서 잡은 WinForms 한계

1. **`Visible=false` 에서는 자식이 그려지지 않는다.** 루트 컨트롤
   자체(Panel 배경, Label 텍스트, AnimationView 타원)만 렌더링되고
   Button/TabControl/ListBox 자식은 통째로 빠진다 (배경색 단일 sha로
   동일해짐). 불투명 외 조건은 폼을 화면 밖(-10000,-10000)에 `Show()`
   한 뒤 캡처한다.
2. **투명 배경은 `Show()` 하면 사라진다.** 부모 폼의 불투명 배경이
   합성되어 `a_mean=255`, `transparent_ratio=0` 이 된다. 투명 조건은
   `Visible=false` 를 유지하고 루트 자체의 `OnPaint` 로만 그린다.
3. **비트맵은 premultiplied 다.** 투명 픽셀 RGB=0 이라 투명 라벨은
   `r_mean=g_mean=b_mean=0, a_mean>0`, 투명 패널 채널 평균은 불투명
   패널의 1/4 미만이다. Rust `sprite_compose` 의 non-premultiplied
   입력과 직접 비교하지 않고, premultiplied 차이로 문서화한다.
   픽셀 동일은 주장하지 않는다.
4. 애니메이션 프레임(0↔3), Button FlatStyle(Standard↔Flat)은
   sha가 서로 다르다 — 조건/프레임이 실제로 픽셀에 반영된다.

## 검증

```
cargo test -p wz-db --test measuretext_parity
cargo test -p wz-db --test controlbitmap_parity
```

- schema/id 유일성/UTF-16 길이/SHA-256 정준값 회귀
- `int == RoundHalfEven(float)` 계약
- ranges 잉크 상자 vs typo 줄 상자 관계 + `\n` 절단
- CJK advance = 폰트 크기
- `宋体` → `SimSun` 정식 매핑
- fixture 측정폭을 `text_layout` 에 먹인 wrap 스모크

픽셀 동등(글리프 래스터) 은 이 항목의 범위가 아니다. Rust 는 여전히
`fontdue` 로 그리고 픽셀 동등을 주장하지 않는다. fixture 는 후속
`gdi_measure` 모듈을 위한 폭/높이 지상 진실(ground truth)이다.

## CI

`.github/workflows/windows-capture.yml` (`windows-latest`): 하네스를 빌드·실행해
생성 JSON 의 형태(shape) 를 검증하고 Rust fixture 테스트를 돌린다.
커밋된 숫자를 CI 에서 재생성해 바이트 단위로 비교하지 않는다 —
GDI+ 메트릭은 호스트/폰트에 따라 다르므로 self-hosted Windows runner
권장(Wine 제외. 이슈 전제 참조).

## 원본 앵커

- `WzComparerR2.CharaSimControl/GearGraphics.cs`
  (`ItemNameFont`/`ItemDetailFont`(= "宋体" 12/14px), `TahomaFont`,
  `FormattedTextRenderer` 의 `MeasureRuns`/`MeasureChars`/`Flush`).
- `WzComparerR2.Common/Text/TextRenderer.cs` (`LayoutRuns` 순수 코어).
- `WzComparerR2.Common/Rendering/XnaFont.cs`
  (`g.MeasureString` + `GenericTypographic` 의 글리프 캐시 경로).
