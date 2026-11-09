# 데이터 부재 항목 (전수 스캔)

`wz parity-scan <Data>`는 원본 기능 중 클라이언트 데이터가 없어 비교 검증이
불가능한 항목을 실제 데이터 트리에서 다시 센다. 재현 명령:

```
cargo run -q -p wz-cli -- parity-scan Data
```

## 2026-11-06 실행 결과

```
Data root: Data
Skill: 7055 skill nodes, 0 common nodes, 3 level nodes
WorldMap: 168 images
WorldMap node QuestLimit/Fog: 0
Mob: 3524 images, 227 info nodes, 0 level, 0 elemAttr
Achievement files: 6
Recipe.img files: 0
Familiar files: 0
BIN files: 0
weather: 원본 C# 소스에 weather 구현 없음
```

## 해석

| 항목 | 근거 | 상태 |
|---|---|---|
| Skill `common`/`level` 수치 치환 | skill 7,055개 중 `common` 0, `level` 3, `req` 0, `reqLev` 0. `Skill/MobSkill`·`Skill/Dragon`에는 `skill` 노드 자체가 0 | 데이터 없음. resolver 실패 경로 20,629행은 C#과 일치 |
| WorldMap `QuestLimit`/`Fog` | WorldMap 168 이미지에 노드 0개 | 데이터 없음 (fixture 단위 테스트만 존재) |
| Familiar | `Character/Familiar`, `Etc/FamiliarInfo.img` 파일 0개 | 데이터 없음 (행 모델은 합성 fixture로만 검증) |
| BIN | `.BIN` 파일 0개 | 데이터 없음. 포맷 자체는 C# `BinaryWriter`와 바이트 단위 일치 검증 |
| weather | 원본 `WzComparerR2`, `WzComparerR2.Common`, `WzComparerR2.WzLib`에 `weather` 문자열 없음 | 원본 기능 아님 |
| MobTooltip 스탯 | Mob 3,524 이미지 중 info 227개, `level`/`elemAttr` 0개 | 스탯/속성 라인은 데이터 없음. 이름/ID는 StringMob으로 검증 가능 |
| RecipeTooltip | `Recipe.img` 0개 | 데이터 없음 |
| DB2 Map7 파티션 | `Map/Map/Map7` WZ 파일 0개 | 빈 파티션 (빈 결과가 정상) |
| DB2 Mob `info/link` | Mob 3,524 이미지 중 `info` 227, `link` 0 | 링크 컬럼 전부 null |
| ItemTooltip exp/펫 명령어 | `Item` 71,249개 중 `exp_minLev` 0, `interact` 0, `spec/recipe*` 827 | 레시피만 실데이터 비교, 나머지는 규칙 구현 |
| ItemTooltip 사용기간 | `consumableFrom` 76, `endUseDate` 446 (유효 450필드/449행, 12자 미만 72필드) | 구현·C# 비교 완료 |
| ItemTooltip desc_leftalign/pointCost/cant | desc_leftalign 1,359(`#t` 25), pointCost 20, cant 5 | 구현·C# 비교 완료 (1,242행) |
| ItemTooltip `#cosmetic_EULO#` | `desc`에 1,133건 (desc_leftalign에는 0) | 구현·C# 비교 완료 |
| WorldArchiveTooltip | `Etc_002.wz/worldArchive.img` 894KB, 1,845 항목 (NPC 대사 767) | 구현·검증 완료 (`wz world-archive`) |
| AchievementTooltip | Achievement 파일 6개 | 구현·검증 완료 (1,579개, `wz achievements`) |

이 항목들은 구현 누락이 아니라 검증 대상 데이터가 없는 경우이며, 데이터가
추가되면 `wz parity-scan` 수치가 바뀌므로 즉시 드러난다.

## 2026-11-09 Familiar 모델

`Familiar.CreateFromNode`(`WzComparerR2.Common/CharaSim/Familiar.cs`)를
`wz-avatar::Familiar` 로 옮겼다. 실데이터는 여전히 0건이다.

```
Data/Character/Familiar/*      0
Data/Etc/FamiliarInfo.img      0
wz parity-scan                 Familiar files: 0
```

따라서 검증은 합성 fixture 로만 한다.

| 항목 | 근거 | 상태 |
|---|---|---|
| `Familiar.CreateFromNode` | `Character/Familiar`·`Etc/FamiliarInfo.img` **0개** | 🟡 합성 `familiar_input.json` 11개 루트 (모델 6, null 5) |
| 커버 `stand/0` UOL 체인, `info` UOL, `portrait` 덮어쓰기, 기본값, `Int32` 오버플로 | C# `familiarmodels` 전 필드 | 구현·C# 비교 완료 (`familiar_models_parity`) |
| DB2 Familiar 그리드 행 | 같은 데이터 0건 | 기존 `db2_familiar` 합성 단위 테스트 |

`Etc/FamiliarInfo.img` 는 DB2 그리드의 `mob`/`consume` 폴백에만 쓰이고,
`Familiar` 모델은 `Character/Familiar/<id>.img` 하나만 본다. 데이터가
추가되면 `wz parity-scan` 과 위 표가 즉시 바뀐다.

## 2026-11-09 Updater

`WzComparerR2.Updater` 는 Windows 프로세스 종료/실행과 WinForms 가 섞여 있어
파일 로직만 추출했다 (`docs/updater.md`). 이 항목은 게임 데이터 부재와
무관하며, 합성 zip fixture 로 C# `ZipFile` 참조 구현과 대조한다.

| 항목 | 값 |
|---|---:|
| zip 파일 엔트리 | 8 (설치 6, 무시 2) |
| 삭제 / 백업 | 7 / 9 |
| 최종 트리 | 10 파일, SHA-256 C# 일치 |
| `../evil.txt` zip | 양쪽 모두 거부 |

## 2026-11-06 범위 확대 재스캔

```
Map: 137 WZ files, 28,490 images, QuestLimit=0, fog=4 (모두 무관한 스프라이트)
Data: 792 WZ files, Recipe.img=0, Familiar* 이미지=0, weather* 이미지=0
```

- `fog` 4건은 `Effect3.img/BossLucid/fog`, `ForestTraining.img/obj/fog`로
  WorldMap 안개 필드가 아니다.
- `Recipe.img`는 파일명이 아니라 WZ 내부 이미지 이름으로 찾아도 0건이다.

## 2026-11-08 CharaSim 모델 재스캔

`wz parity-scan` 추가 출력(Character+Item `*_000.wz` 전체):

```
CharaModels: level 300 images/1528 nodes, sealed 0 images/0 nodes,
             addition 183 images/295 nodes, morph 289 images
```

Character+Item 전체 39,144 이미지를 파싱한 결과다.

| 항목 | 근거 | 상태 |
|---|---|---|
| `GearSealedInfo` (`info/sealed`) | 39,144 이미지 중 `info/sealed` **0개** | 데이터 없음 → 합성 fixture 4케이스만 검증 (`sealed_input.json`) |
| `GearLevelInfo` (`info/level`) | 300 이미지 / 1,528 `info/N` 노드 / 470 `case` 노드 | 구현·C# 전 필드 비교 완료 |
| `Addition` (`info/addition`) | 183 이미지 / 295 Addition 노드 (`knockback` 2개는 원본도 무시) / `hideDesc` 10 | 구현·C# 문자열 비교 완료 |
| `Morph` (`Morph_000.wz`) | 289 이미지, 모든 프레임 캔버스는 1x1 placeholder | 구현·C# 비교 완료. `Default`는 마지막 `fly/0` 1x1 |

`sealed` 는 데이터가 추가되면 `parity-scan` 수치가 바뀌므로 즉시 드러난다.

## 2026-11-08 `Gear.CreateFromNode` 전 필드 스캔

Character 22개 카테고리 **41,120개** 장비를 C# `gearfx` 로 파싱한 결과다
(오류 0, 파일별 SHA-256 은 `gear_models_parity` 가 재계산).

| 항목 | 근거 | 상태 |
|---|---|---|
| `GearSealedInfo` (`info/sealed`) | 41,120개 중 **0개** | 데이터 없음 → 모델 필드만 구현, 합성 4케이스 (`sealed_input.json`) |
| `KarmaScissor_WZ2.img` 컷 횟수 오버라이드 | `Etc_000`~`Etc_002` 에 이미지 **0개** | 데이터 없음 → 분기 미검증 (모델은 `GearDeps` 로 구현) |
| `info/level` 300 / `info/addition` 183 / `option` 372 / `variableStat` 24 / `abilityTimeLimited` 157 / `onlyUpgrade` 211 / `epic` 6 / `gatherTool` 18 / `reqSpecJobs` 28 / `limitedLabel` 121 / `specificTarget` 8 / `toolTipPreview` 5 / 환영 반지 136 / `fixLevel` 44 / C 이외 등급 372 / cash 29,333 / timeLimited 727 / genesis 111 | C# `gearfx` 합계 (41,120) | 구현·C# 전 필드 비교 완료 |
| Afterimage | 8자리 이미지 0개 (무기별 이름) | gear 스캔 대상 아님 |

## 2026-11-09 CharaSim `Mob`/`Npc`/`Skill`/`Recipe` 모델 스캔

C# 하네스 `mobmodels`/`npcmodels`/`skillmodels`/`recipemodels` 실행 결과다.

```
Mob:   139 WZ files, 3,488 parsed (36 rejected by ^\d{7}\.img$ — BossPattern)
Npc:   1 WZ file,   12,188 parsed (0 errors; _outlink 해석 포함)
Skill: 128 WZ files, 7,055 skills (109 images without `skill` root)
Recipe: Recipe_*.img 0
```

| 항목 | 근거 | 상태 |
|---|---|---|
| Mob `info` 스탯 | 3,488개 중 `info` **0개** (7자리 이름 이미지) | 실데이터 없음 → 합성 `mob_input.json` 2행으로 전 필드 검증 |
| Mob `elemAttr`/`link`/`revive`/`avatarLook` | 3,488개 중 각 **0** | 실데이터 없음 → 합성 fixture 로 검증 |
| Mob BossPattern 36 이미지 | `BossAzmothCanyon.img` 등 7자리 아님 | 원본 `Mob.CreateFromNode` 가 거부하는 이름이라 모델 대상 아님 |
| Npc `_outlink` 프레임 | 12,188개 중 기본 프레임 PNG 12,175, `_outlink`/link 256 | `DataRootLookup` 으로 실제 크기/origin 비교 |
| Npc `illustration2` | base/face 콘텐츠 1,862, 합성(base 위 face) 194, 다중 프레임 1,077 | 구현·C# 전 필드 비교 |
| Npc `shop`/`component` | 395 / 141 | 구현·C# 비교 |
| Skill `common`/`PVPcommon` | 7,055개 중 **0** | 원본 기본값 경로(수치 치환 없음)를 C# 과 비교 |
| Skill `level` | 3개 (`000.img` 계열 `0001000`) | `PreBBSkill`/`MaxLevel` 포함 비교 |
| Skill `req`/`action`/`attackInfo`/`lt`/`rb`/`relationSkill`/`hyper`/`vSkill` | 7,055개 중 **0** | 실데이터 없음 → 합성 `skill_input.json` 2행 |
| Skill `forceCon` 아이콘 오버레이 | `common` 0건 | 경로/예외 분기는 구현·합성 8케이스. 실제 `UI/UIWindow2.img/Skill/main/Force/*`는 존재하나 GDI 픽셀 합성은 제외 |
| Recipe `target`/`recipe`/`props` | `Recipe_*.img` **0건** | 실데이터 없음 → 합성 `recipe_input.json` 5케이스 |

## 2026-11-09 CharaSim `Quest`/`Map` 모델 스캔

C# 하네스 `questmodels`/`mapmodels` 실행 결과다.

```
Quest: 1 WZ (QuestData_000.wz), 18,964 parsed (0 errors)
Map:  10 WZ (Map0/1/2/3/4/5/6/8/9), 17,469 parsed (0 errors, 0 rejected)
      Map_000.wz(AreaCode/FieldGenerator/Graph)와 _Canvas 분할은 제외
```

| 항목 | 근거 | 상태 |
|---|---|---|
| Quest `name`/`desc` | 18,964 / 15,483 | 구현·C# 전 필드 비교 |
| Quest `blocked`/`recommend_except`/`lv_limit` | 4,125 / 4,020 / 858 | 구현·C# 비교 |
| Quest `QuestInfo/reward` | 6,079 (아이템 2,154, 메소 239) | 구현·C# 비교 (`QuestReward.CreateFromNode`) |
| Quest `Act/1` 보상 | 5,609 (성향 136, SP 4, pop 99) | 구현·C# 비교 |
| Quest `Check/0/npc` | 18,130 (`Npc` 모델 포함) | GDI `Bitmap` 대신 PNG 존재/크기/origin 비교 |
| Quest `Check/1` | npc 12,551 / mob·item 5,496 / infoex 2,092 | 구현·C# 비교 |
| Quest `category`/`medalCategory` | 15,685 / 712 | 구현·C# 비교 |
| Quest `demand_summary`/`place_summary`/`reward_summary`/`summary` | 5,040 / 486 / 3,364 / 360 | 구현·C# 비교 (원본은 렌더러 태그를 치환하지 않는다) |
| Quest `demand/base` | 526 | 구현·C# 비교 |
| Quest `state` | 18,964 전부 0 (원본 `CreateFromNode` 는 설정하지 않음) | 클램프 setter 단위 테스트만 |
| Quest `fromInfoNode` 경로 (`QuestInfo.img`/`Check.img`/`Act.img` 단독 이미지) | `Quest_000.wz` 에 `QuestInfo.img`·`Check.img`·`Act.img` **0개** | 이 클라이언트는 모든 퀘스트가 `QuestData_000.wz` 한 이미지에 인라인. 경로는 구현(`quest_from_info_node`)했지만 실데이터 미검증 |
| Map `info/link` | 17,469 중 4,198 | 링크 대상 이미지의 `miniMap`/`life`/`portal` 비교 |
| Map 미니맵 | 15,385 | 4값 + 아이콘 4종 비교 |
| Map `mapMark`/`bgm` | 17,461 / 17,469 | 구현·C# 비교 |
| Map `Etc/MapObjectInfo` | 17,469 조회 | 몹/NPC 목록 병합 순서까지 비교 |
| Map `life` | 4,685 맵에 몹, 5,867 맵에 NPC | `hide`/`miniMapType`/`trunkPut`/`fly` 분기 비교 |
| Map 미니맵 아이콘 | NPC 5,178 / 몹 4,678 / 포탈 8,942 / 발광군집 9 | 아이콘 좌표·type 비교 |
| Map `illuminantCluster` | 9 맵 | `start` 벡터 비교 (실데이터 희소) |

## 2026-11-09 CharaSim 툴팁 텍스트 4종

`Skill.forceCon`, `FamiliarTooltipRender`, `MobTooltipRenderer`,
`RecipeTooltipRender` 의 **문자열/정수 배치**를 옮겼다. GDI 비트맵 합성은
여전히 범위 밖이다.

| 렌더러 | 실데이터 | 검증 |
|---|---|---|
| `Skill.forceCon` | `Skill` 7,055개 중 `common` **0**, `level` 3 | 합성 Skill 8케이스 (`skill_force_parity`) + 실제 `UI/UIWindow2.img/Skill/main/Force/<n>` 존재 |
| `FamiliarTooltipRender` | `Character/Familiar` **0**, `StringFamiliarSkill` **0** | 합성 5케이스 (`familiar_tooltip_parity`) |
| `MobTooltipRenderer` | Mob **3,524** 이미지, `info` 227, `level`/`elemAttr` **0** | 실제 이름/등장위치(100100/100101) + 합성 `info` 5케이스 (`mob_tooltip_parity`) |
| `RecipeTooltipRender` | `Recipe_*.img` **0** | 합성 4케이스 (`recipe_tooltip_parity`), 아이템 이름은 실제 `StringLinker` |

- **Skill forceCon**: `UIWindow2.img` 가 `UI/UI_000.wz` 에 있고
  `Skill/main/Force/0..n` 노드가 실제로 존재한다. `common` 이 0건이라 실
  스킬은 전부 `NotApplicable` 이지만, 경로/`SkillZero`/`levelCommon[0]`
  예외는 합성 노드로 검증한다. GDI 로 아이콘 3장에 그리는 픽셀 합성은
  의도된 차이다.
- **Familiar**: `Character/Familiar`·`FamiliarSkill.img` 가 0건이라 몹 이름/
  스킬 이름은 fixture override 다. 커버 UOL/`portrait`/`Crop` 정수 기하는
  합성 노드로 C# 참조 구현과 일치한다.
- **Mob**: 스탯은 `info` 227개에 일부만 있고 `level`/`elemAttr` 은 0건이다.
  실제 `StringLinker.StringMob` 이름과 `Etc/MobLocation.img` 위치는 실데이터로
  검증하고, 나머지 줄은 합성 `info` 로 순서/구분자를 검증한다.
- **Recipe**: `Recipe.img` 0건이라 레시피 자체는 합성이다. `GetSRByItemID`
  (장비/소비/설치/기타/캐시) 이름 조회만 실제 `String` 데이터로 검증한다.

원본 `Render` 는 `System.Drawing` 을 요구해 macOS 에서 직접 호출할 수 없다.
하네스 `tools/csharp-worldmap/TooltipTextReference.cs` 는 문자열 구간만 옮긴
**참조 구현**이며 파일 머리말에 그 사실을 명시한다. `Skill.forceCon` 만은
`Skill.CreateFromNode` 안에 있어 실제 C# 메서드를 호출하고 `FindNode` 를
감싸 Force 경로를 가로챈다.
