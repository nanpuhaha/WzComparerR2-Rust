# Config 계층 파리티 (`Setting.config`)

원본:

- `WzComparerR2.Common/Config/*.cs` — `ConfigManager`, `ConfigItem<T>`,
  `ConfigArrayList<T>`, `ConfigItemCollectionBase<T>`, `ConfigSectionBase<T>`,
  `SectionNameAttribute` (6파일, 355 LOC)
- `WzComparerR2/Config/*.cs` — `WcR2Config` + CharaSim 하위 10개 +
  `UIStateConfig`, `ImageHandlerConfig`, `MosaicInfo`, `CustomCSSConfig`
  (16파일, 1,086 LOC)
- `WzComparerR2.MapRender/Config/MapRenderConfig.cs`
- `WzComparerR2.LuaConsole/Config/LuaConsoleConfig.cs`

Rust: `crates/wz-config`, CLI: `wz config show|get|set`.

## 검증 환경과 접근

- macOS 26.6 (arm64), .NET SDK 10.0.401 / 런타임 10.0.12.
- **`ConfigurationManager.OpenMappedMachineConfiguration` 은 macOS .NET 10 에서
  정상 동작한다.** 임시 파일에 섹션을 추가하고 `Save(ConfigurationSaveMode.Full)`
  → 재로드까지 실측했다.
- 그러나 원본 `WzComparerR2.dll` 의 Config 타입은 macOS 에서 **로딩 자체가
  불가능**하다. `WcR2Config` 는 `DevComponents.DotNetBar2`(WinForms 전용)를,
  `UIStateConfig` 는 `System.Windows.Forms` 를 요구한다. 실제로
  `Assembly.LoadFrom(WzComparerR2.dll)` + `GetTypes()` 는
  `ReflectionTypeLoadException` 을 던진다(DevComponents/System.Windows.Forms
  누락).
- 그래서 프로젝트 관례대로 **참조 구현**을 하네스에 컴파일했다:
  `tools/csharp-worldmap/ConfigReference.cs` 는 원본 소스에서 UI 의존성만
  제거하고 `[SectionName]`/`[ConfigurationProperty]` 이름·기본값·타입·
  컬렉션 형태·`OnDeserializeUnrecognizedElement` 를 그대로 옮긴 것이다.
  `ConfigHarness.cs` 가 이 객체들을 **실제 `ConfigurationManager`** 로
  저장/재로드한다. 즉 검증 대상은 우리가 만든 XML 해석기가 아니라
  .NET 의 직렬화기다.

## `.NET System.Configuration` 실측 규칙

`tools/csharp-worldmap config defaults|write` 로 확인한 사실:

| 항목 | 규칙 |
|---|---|
| 섹션 이름 | `[SectionName]` 이 있으면 그 값, 없으면 타입 이름. 예: `WcR2.CharaSim` |
| `ConfigItem<T>` | `<이름 value="..." />` 자식 요소 |
| 단순 속성 | 섹션 요소의 **속성** (`CustomCSSConfig` 의 색 9개) |
| 중첩 `ConfigurationElement` | `<skill showID="true" ... />` — 자식 속성 |
| 컬렉션 | `<recentDocuments><clear /><add hash="..." value="..." /></recentDocuments>` |
| `PatcherSetting` | `<add serverName=".." urlFormat=".." version0=".." maxVersion=".." versions="1,2" />` |
| `bool` | `true`/`false`, 읽기는 대소문자 무시(`TRUE`, `True`). `1`/`0` 불가 |
| `int`/`long` | 앞뒤 공백 허용, 32비트 범위 검사 |
| `float` | 불변 문화권, 지수 허용, 단정밀도 반올림. `1` → `"1"`, `1e-5` → `"1E-05"` |
| enum | **멤버 이름만**. 숫자·다른 대소문자 거부 |
| `Color` | `Color.Empty` → `""`; 이름 있는 색 → 이름; 그 외 `"R, G, B"`(알파 255) / `"A, R, G, B"` |
| `int?` | null 이면 **요소/속성 자체를 생략** |
| `int[]` | `TypeConverter` 로 `"1,2,3"` |
| 누락 속성 | `DefaultValue` 또는 `default(T)`. ctor 에서 대입한 값은 유지 |
| 알 수 없는 요소/속성 | 오류. `WcR2Config` 만 `wzVersionVerifyMode` 를 대소문자 무시로 skip |
| 중복 요소 | 오류 (`may only appear once`) |
| 요소/속성 이름 | 대소문자 구분 |
| 문자열 | 엔티티 `&lt; &amp; &gt; &quot;`, `&#xA;`/`&#xD;`; 탭은 **그대로** 기록(.NET 실측) |
| 섹션 저장 | `SaveMode.Full` 이어도 **변경 없는 섹션은 파일에 안 나온다** (실측) |

### 함정: 이름 있는 색 vs `Color.FromArgb`

`Color.FromArgb(255,255,255)` 은 `IsNamedColor == false` 이므로
`"255, 255, 255"` 로 저장된다. 반면 `Color.White` 는 `"White"` 다.
- `WcR2.CustomCSS` 기본값은 ctor 가 `Color.FromArgb(int)` 를 쓰므로 전부 CSV.
- `ImageHandlerConfig` 의 `BackgroundColor = Color.White`, `OverlayRectColor = Color.Cyan`
  는 이름으로 저장.
- Rust 모델은 `ConfigColor { argb, name: Option<&'static str> }` 로 이름 여부를
  보존한다. 이름 테이블은 macOS .NET 10 `KnownColor` 175개.

### 함정: 섹션 누락

기본값만 있는 `WcR2.CharaSim`, `WcR2.UIState`, `WcR2.LuaConsole` 은 C# 파일에
나타나지 않는다. 읽을 때는 `configSections` 선언이 있으면 .NET 이 기본 인스턴스를
돌려주므로 값은 정상이다. Rust 도 누락 섹션을 스키마 기본값으로 채운다.

## 지원 범위

7개 섹션, 16개 설정 클래스(중첩 요소 포함), 속성 117개
(중첩 요소 내부 속성 포함, 컬렉션 항목 제외).

| 섹션 | 클래스 | 속성 수 |
|---|---|---:|
| `WcR2` | `WcR2Config` + `PatcherSetting(Collection)` | 13 (+`add` 7) |
| `WcR2.CharaSim` | `CharaSimConfig` + 10개 하위 요소 | 2 + 47 |
| `WcR2.CustomCSS` | `CustomCSSConfig` | 9 |
| `WcR2.ImageHandler` | `ImageHandlerConfig` + `MosaicInfo` | 15 + 3 |
| `WcR2.UIState` | `UIStateConfig` | 15 |
| `WcR2.MapRender` | `MapRenderConfig` | 12 |
| `WcR2.LuaConsole` | `LuaConsoleConfig` | 1 |

Windows 전용 값은 값 모델로만 둔다:
- `mainStyle` — `DevComponents.DotNetBar.eStyle` 15개 멤버 이름(기본
  `Office2007VistaGlass`). Rust 는 문자열로 보존하고 이름 목록으로 검증한다.
- `UIStateConfig` 의 창 상태/컬럼 폭 — WinForms 값이지만 직렬화 타입은
  `int`/`bool`/`string` 이므로 그대로 지원.
- `ImageHandlerConfig` 의 경로(`ffmpegBinPath` 등), `WcR2.comparerOutputFolder`
  — 문자열 값 모델.
- `PatcherSetting.Url`/`ToString` 은 계산 속성이라 직렬화 대상이 아니다
  (`urlFormat`/`versions`/`maxVersion` 만 값으로 다룬다).

## Rust API

```rust
use wz_config::{ConfigDocument, LoadOptions};

let mut doc = ConfigDocument::load("Setting.config")?;      // 엄격
doc.set("WcR2.CharaSim.skill.defaultLevel", "LevelMaxWithCO")?;
doc.set("WcR2.MapRender.topBar.Visible", "false")?;         // 속성 이름에 '.' 포함
doc.set("WcR2.ImageHandler.overlayRectColor", "DimGray")?;
doc.save("Setting.config")?;

let doc = ConfigDocument::parse_str(xml, LoadOptions { lenient: false })?;
let json = doc.to_json();       // C# 하네스와 동일 표현
let value = doc.get("WcR2.mapStyle")?; // 없다면 ConfigError
```

- `ConfigDocument::defaults()` — 모든 섹션 기본값.
- `to_xml()` 은 결정적이다(같은 문서 → 같은 문자열).
- 알 수 없는 최상위 섹션과 `configSections` 선언은 보존/재기록한다.
- `get/set` 경로: `섹션.속성` 또는 `섹션.요소.속성`. 섹션 이름 자체에 점이
  있으므로 **가장 긴 접두사**로 섹션을 찾고, 속성 이름의 점(`topBar.Visible`)도
  가장 긴 일치로 찾는다.
- `CharaSimQuestConfig.DefaultState` 의 0..=2 clamp 를 읽기/쓰기 모두 재현.

## CLI

```text
wz config show <file> [--json] [--lenient]
wz config get  <file> <section.item> [--lenient]
wz config set  <file> <section.item> <value> [--lenient]
```

파일이 없으면 기본값 문서를 만들고 저장한다. `show` 사람용 출력은
`[섹션]` + `항목 = 값` (중첩은 `skill.showID = true`).

## 검증

fixture: `crates/wz-config/tests/fixtures/`

| 파일 | 출처 |
|---|---|
| `setting.default.config` | `WorldMapHarness config defaults` (타입 이름만 원본 어셈블리로 정규화) |
| `setting.sample.config` | `WorldMapHarness config write` — 모든 타입/특수문자/컬렉션 |
| `*.expected.json` | `WorldMapHarness config read` — C# 이 읽은 값 |

테스트 (`cargo test -p wz-config`, 35개):

- C# fixture 2개: `to_json()` == C# `config read` 출력 (전 필드).
- 왕복: 기본값 → XML → 파싱 → 값 동일/2차 저장 동일, 샘플 → 저장 → 재파싱,
  hash 보존, 특수문자(`<>&"'`, 탭, 개행, 한글).
- 누락 섹션 기본값, 빈 컬렉션, 알 수 없는 요소(엄격 오류/lenient 무시),
  폐기 `wzVersionVerifyMode` skip, 중복 요소 오류, `value` 누락 오류,
  잘못된 enum/bool/int/color 오류, `int?` 생략, 색 이름/CSV 구분,
  알 수 없는 섹션·선언 보존, `get/set/clamp`, 새 recentDocument GUID.

교차 검증 (수동, 재현 가능):

1. Rust 로 C# 샘플을 재저장(`wz config set ...`) → C# `config read` 결과가
   Rust `to_json` 과 **완전 일치**.
2. Rust 기본값 파일(모든 섹션 기록) → C# `config read` 결과도 완전 일치.

## 원본과 다른 점(의도적)

1. Rust writer 는 **모든 스키마 섹션을 기록**한다. C# 은 변경 없는 섹션을
   생략한다. 값 의미는 같고 C# 도 읽는다.
2. `configSections` 는 파싱한 선언을 보존하고, 빠진 섹션만
   `"<Type>, <Assembly>"` 짧은 형식으로 보강한다. C# 은
   `AssemblyQualifiedName`(Version/PublicKeyToken 포함)을 쓴다.
3. XML 줄바꿈/들여쓰기 폭은 .NET XmlWriter 와 다르다(의미 없음). UTF-8 BOM 은
   쓰지 않는다(.NET 은 BOM 을 쓸 수 있으나 읽기에는 영향 없음).
4. `ConfigItem<string>` 의 null 과 `""` 는 Setting.config 에서 구분되지 않으므로
   Rust 모델은 `""` 로 통일한다.
5. float 서식은 .NET Core 의 "가장 짧은 왕복 + 지수 < -4 또는 >= 9 일 때
   `E±NN`" 을 재현했다. 극단값(비정상 서브노멀 등)은 실측 표본으로 고정했다.
6. 시스템 색(`ActiveBorder` 등)의 ARGB 는 플랫폼/테마 의존이다. Rust 는 macOS
   .NET 10 표를 쓰지만, 직렬화는 이름으로 하므로 왕복은 안전하다.

## 남은 블로커

- 원본 `WzComparerR2.dll` Config 타입을 macOS 에서 직접 인스턴스화하는 것은
  불가능(DevComponents/WinForms). 실제 WinForms 앱의 저장 경로를 end-to-end 로
  돌리는 대신, .NET `ConfigurationManager` + 원본 소스 복사본으로 XML/값
  수준을 양방향 검증했다.
- `eStyle` 은 DevComponents 어셈블리 메타데이터에서 멤버 이름 15개만 추출했다
  (값 숫자는 직렬화에 쓰이지 않는다).
- `MainStyleColor` 등에 Windows 시스템 색이 들어간 파일은 ARGB 가 macOS 와
  다를 수 있다(이름 보존으로 왕복은 보장).
