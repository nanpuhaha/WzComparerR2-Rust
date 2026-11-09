# Windows capture harness (`tools/csharp-windows`)

GitHub #17 (Windows host parity campaign) 의 공통 하네스 인프라 + 6개 검증
항목(`measuretext`/gdi/`winformdump`/control/`pluginribbonlive`/luaeditor) 모두
구현 완료. macOS에서는 GDI+ 결과를 만들 수 없으므로, 이 하네스는 Windows .NET 8 (`net8.0-windows`) 으로만
실행된다. 메인/비교 창 파리티 — 목표는 (B) 워크플로 동등으로 결정되었다 (07).

| 모드 | 상태 | 항목 |
|---|---|---|
| `measuretext` | ✅ 구현 | #17 검증 항목 02 (`TextRenderer.MeasureText` 기준값) |
| `gdiptooltip` | ✅ 구현 | 01 `ItemTooltip` GDI+ 픽셀 파리티 |
| `winformdump` | ✅ 구현 | 03 WinForms 컨트롤 인스턴스화/이벤트 |
| `controlbitmap` | ✅ 구현 | 04 WinForms 결합 텍스처 (`DrawToBitmap`, 320×240 12케이스) |
| `pluginribbonlive` | ✅ 구현 | 05 플러그인 메뉴/RibbonBar 실제 주입 |
| `luaeditor` | ✅ 구현 | 06 `LuaConsole` UI/문법 강조 렌더 |
| 메인/비교 창 파리티 | ✅ 목표 결정: (B) 워크플로 동등 | 07 |

## 실행

```
dotnet run --project tools/csharp-windows/WindowsCapture.csproj -c Release -- measuretext crates/wz-db/tests/fixtures/measuretext_windows.json
dotnet run --project tools/csharp-windows/WindowsCapture.csproj -c Release -- controlbitmap crates/wz-db/tests/fixtures/controlbitmap_windows.json
dotnet run --project tools/csharp-windows/WindowsCapture.csproj -c Release -- luaeditor crates/wz-db/tests/fixtures/luaeditor_windows.json
```

`luaeditor` 는 원본 `WzComparerR2.LuaConsole` 체크아웃이 필요하다
(`WZ_LUA_CONSOLE_DIR` / `WZ_LUA_EXAMPLES_DIR` 환경변수; 없으면 `script`
케이스는 `error`, `layout` 는 `unavailable` 로 남긴다).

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

### `gdiptooltip` (항목 01)

`crates/wz-db/tests/fixtures/gditooltip_windows.json` (7 케이스, 300×235):

- 원본 `ItemTooltipRender2.cs` + `GearGraphics.cs` 의 폰트/색/배치를 faithful
  하게 재구성한 GDI+ 오프스크린 렌더. (`ItemTooltipRender22.cs` 는 원본 리포에
  없음 — 실제 경로는 `ItemTooltipRender2.cs` `RenderItem`.)
- 케이스: title(굴림/宋体), attr, desc(`#c` rich), expire, icon 반투명+그림자,
  req/trade, rich full. 각 케이스는 `(width, height, sha256 premultiplied BGRA,
  straight_alpha_sha256, layout_sha256, alpha_stats, notes)` 를 담는다.
  불투명 5케이스는 `sha == straight_alpha_sha`, 반투명 2케이스는
  premultiplied ≠ straight 다 (감마/premultiplied 합성의 원본 동작).
- 9-patch `DrawNewTooltipBack` 은 solid `(24,26,36)` + 2px border 로 재현하고
  `TimeLimited`(`DateTime.Now`) 는 고정 날짜로 잠근다. 픽셀 동등은 주장하지
  않는다. Rust `fontdue` straight-alpha 와 GDI+ premultiplied 의 차이가
  fixture `alpha_stats` 로 문서화된다.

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

### `winformdump` (항목 03)

`crates/wz-db/tests/fixtures/winformdump_windows.json` (9 케이스):

- STA thread 에서 실제 WinForms 트리(`Form>Panel>{Button,Label,TextBox,
  TabControl+TabPage,ListBox}`)를 생성해 덤프한다. 케이스 9개:
  `tree`(Location/Size/Parent/Controls 순서), `layout` 3종(SuspendLayout/
  Dock·Anchor/AutoSize), `invalidate` 2종(rect/full → Paint 횟수/클립),
  `order`(Load<Shown<Resize/Layout<Paint 핸들러 순서), `dpi` 2종.
- Invalidate(rect)→Paint 는 두 경우 모두 `paint_count=1`로 발화한다.
  rect/full 클립은 숨김+`Update/Show` 합성으로 전체(200×150)로 기록된다 —
  rect와 정확히 같다는 주장은 하지 않는다.
- DPI 96 기준 `AutoScaleMode` Inherit/Font 의 레이아웃 키(패널 200×150 등)는
  양수이며 일치한다. 픽셀 동일 주장은 하지 않는다.

### `pluginribbonlive` (항목 05)

`crates/wz-db/tests/fixtures/pluginribbonlive_windows.json`:

- 실제 DevComponents RibbonBar + `PluginContext.AddRibbonBar` 경로 그대로
  실행. 새 RibbonBar 기본 0×0 → `max(1,0)=1px` (Rust 모델은 width 파라미터 —
  규칙 동일, 수치 상이). 바 순서 `E,B,A,Base`(최신 바를 `Controls[0]`).
  x 체이닝 `A.x=120, B.x=121, E.x=122`.
- 누락 탭 메시지 `无法找到RibbonPanel。` (접미사 없음 — Rust 모델 `(tab)`
  접미사와 상이), 빈 패널은 원본이 `ArgumentOutOfRangeException` 을 던진다.
- `OnLoad` 예외 시 Bad 플러그인이 추가한 바가 Tools 패널에 롤백 없이
  남고 후속 플러그인은 정상 완료한다. 클릭→context 이벤트→`Invalidate`
  전파 순서를 확인했다.
- `PluginContext`/`Provider` 가 internal 이라 `InternalsVisibleTo` 동명
  동적 어셈블리 + `Reflection.Emit` 으로 실제 생성자를 호출했다.
  `PluginOnLoad` 의 모달 MessageBoxEx 는 직접 호출하지 않고 코드 경로로
  기록한다. 원본 리포가 없을 때 참조/심볼을 끄는 폴백 빌드도 검증했다
  (`PLUGINRIBBONLIVE_AVAILABLE`, CI 유지).

### `luaeditor` (#17 항목 06)

`LuaConsole` 에디터 캡처. fixture: `crates/wz-db/tests/fixtures/luaeditor_windows.json`
(8 케이스):

- `xshd_rules` : `Resources/Lua.xshd` 의 파싱 규칙 덤프
  (Digits/Spans/MarkPrevious/KeyWords/Delimiters + strategy 이름/확장자/기본색).
- `script` 6종 : 원본 예제 5종(`DumpAnimations`/`DumpImages`/`DumpSounds`/
  `DumpXml`/`Helper`) + `Lua/CLRPackage.lua` 를 실제 `TextEditorControl`
  (STA, `ICSharpCode.TextEditor` 3.2.1.6466 = 원본 `LuaConsole.csproj` 와
  동일한 NuGet 버전), `SetHighlighting("Lua")` → `MarkTokens` →
  `LineSegment.Words` 의 단어별 세그먼트 `(start, length, color, style)`
  덤프. 스크립트 원문은 넣지 않고 파일명 + raw bytes SHA-256 만 기록한다.
  오프셋은 UTF-16 코드 단위이며 공백(Space/Tab) 더미 워드는 제외한다.
  색은 `Lua.xshd` 팔레트로 제한된다 (주석 Green, 문자열 Red, 숫자 DarkBlue,
  구두점 DarkGreen, 키워드 Blue, 호출 앞 토큰 MidnightBlue+Bold).
  캐럿/선택/스크롤 좌표와 `FrmConsole`/`FrmLuaEditor` Designer 레이아웃/
  폰트/색(디자인 원문값 verbatim)도 함께 잡는다. 자동완성 좌표는 원본이
  데이터 프로바이더를 주입하지 않는 구조라 `unavailable` 로 기록한다.
- `delegate_probe` : NLua 1.7.3 win-x64 네이티브로
  `RegisterLuaDelegateType` 실제 실행 (`LuaFindProbe("zones/000010000")` →
  `"probe:zones/000010000"`, `each` 계약). 네이티브가 없으면
  케이스 `error` 로 남긴다.

Rust 차원에서 고정하는 계약은 토큰/세그먼트 스키마, 팔레트/스타일 허용집합,
단조+겹침금지+범위, 좌표 양수, 레이아웃 상수, 프로브 결과값이다.
라스터/픽셀 동일(gradient 포함) 주장은 하지 않는다.

## 검증

```
cargo test -p wz-db --test measuretext_parity
cargo test -p wz-db --test gditooltip_parity
cargo test -p wz-db --test winformdump_parity
cargo test -p wz-db --test controlbitmap_parity
cargo test -p wz-db --test pluginribbonlive_parity
cargo test -p wz-db --test luaeditor_parity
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

## 남은 작업(#17)

- ~~메인/비교 창 파리티 — 목표는 (B) 워크플로 동등으로 결정·구현됨~~
  `wz-gui` 에 “비교 (Easy Compare)” 패널을 추가해 원본 워크플로
  (열린 WZ 2개 → 폴더 선택 → 옵션 → HTML 산출)를 egui 에서 동일하게 열릴 수
  있다. 비교 박스는 CLI 와 동일한 `wz-diff` 액티션을 사용하므로 워크플로
  동등(픽셀 동일 아님)을 달성한다. (A) 기능 동등/(C) 픽셀·레이아웃
  동일/(D) 원본 UI 래핑 중 (C)는 02/08 선행 + 별도 캡처 캠페인이 필요해
  채택하지 않았다. GUI `--smoke` 는 GPU 어댑터가 없는 호스트에서는
  실행할 수 없으며(egress),self-compare 로직은 단위 테스트로 검증한다.
- self-hosted Windows runner 에서 fixture 바이트 단위 재현 CI
  (windows-latest 는 형태(shape) 검증만; GDI+ 수치 diff 는 하지 않는다).
- `cargo deny check`, GUI 테스트/`--smoke` 는 Rust 워크스페이스 게이트로
  별도 실행한다.

## CI

`.github/workflows/windows-capture.yml` (`windows-latest`): 하네스를 빌드·실행해
생성 JSON 의 형태(shape) 를 검증하고 Rust fixture 테스트를 돌린다.
커밋된 숫자를 CI 에서 재생성해 바이트 단위로 비교하지 않는다 —
GDI+ 메트릭은 호스트/폰트에 따라 다르므로 self-hosted Windows runner
권장(Wine 제외. 이슈 전제 참조).

바이트 단위 재현(self-hosted): Actions → Windows capture → Run workflow 에서
`runs_on: self-hosted, Windows` 와 `byte_repro: true` 로 실행하면 6모드 전부
재생성해 `capture-fixtures-*` artifact 로 올린다. runner 측은 굴림/돋움/宋体
폰트 + 원본 `WzComparerR2` 체크아웃(DevComponents/PluginBase/LuaConsole) 을
준비하고 `WZ_LUA_CONSOLE_DIR` 을 원본 `LuaConsole` 디렉터리로 설정한다.
비교는 사람이 설치된 폰트/원본 DLL 환경에서 수행한다 (바이트 동일 보장 없음).

## 원본 앵커

- `WzComparerR2.CharaSimControl/GearGraphics.cs`
  (`ItemNameFont`/`ItemDetailFont`(= "宋体" 12/14px), `TahomaFont`,
  `FormattedTextRenderer` 의 `MeasureRuns`/`MeasureChars`/`Flush`).
- `WzComparerR2.Common/Text/TextRenderer.cs` (`LayoutRuns` 순수 코어).
- `WzComparerR2.Common/Rendering/XnaFont.cs`
  (`g.MeasureString` + `GenericTypographic` 의 글리프 캐시 경로).
