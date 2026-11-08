# wz-config

WzComparerR2 `Setting.config`(System.Configuration XML) 읽기/쓰기.
macOS .NET 10 에서 원본 `ConfigurationManager` 동작을 실측해 재현했다.

- 7개 섹션, 16개 설정 클래스, 117개 속성 (중첩 요소 포함)
- `ConfigItem<T>` / `ConfigArrayList<T>` / `PatcherSettingCollection` 직렬화
- `Color` 이름/CSV/hex, enum 이름, `int?` 생략, `int[]` 변환
- 알 수 없는 섹션/`configSections` 선언 보존, 폐기 항목 skip
- C# `ConfigurationManager` 로 만든 fixture 와 전 필드 JSON 파리티

```rust
use wz_config::ConfigDocument;

let mut doc = ConfigDocument::defaults();
doc.set("WcR2.sortWzOnOpened", "false")?;
doc.set("WcR2.CharaSim.skill.defaultLevel", "LevelMaxWithCO")?;
doc.save("Setting.config")?;
```

상세 규칙/함정/블로커: [`docs/config-parity.md`](../../docs/config-parity.md).
검증 도구: `tools/csharp-worldmap` 의 `config` 모드.
