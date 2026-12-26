# C# → Rust 기능 인벤토리

상태: ✅ 구현+실데이터/합성 테스트, 🟡 부분/데이터 없음, ⬜ 미착수.

## 1. WzLib / 데이터 계층

| C# | Rust | 상태 | 검증 |
|---|---|---|---|
| `Wz_Image.cs` 노드/값/Canvas/Sound/RawData/Video | `crates/wz-core/src/image.rs` | ✅ | image 단위 테스트, oracle tree |
| `Wz_Crypto.cs` BMS/KMS/GMS AES, PKG2 키 (KMST1196–1208) | `crates/wz-core/src/crypto/*`, `offset.rs`, `verify.rs`, `detect/mod.rs` | ✅ | crypto 단위 테스트, `test_kmst1208_synthetic_archive_roundtrip`, 실데이터 `String_000.wz` (KMST1208 26엔트리) |
| `Ms_FileV2.cs` / `Ms_ImageV2.cs` | `crates/wz-core/src/ms.rs` | ✅ | `Mob_00000.ms` (9,060 엔트리 + 10개 이미지 복호화/파싱) |
| `Wz_Sound.cs` / `TryDecryptWaveFormatEx` | `crates/wz-core/src/sound.rs` | ✅ | `sound::tests::*`, 실제 BGM 추출 |
| `WzPatcher.cs` / `CheckSum.cs` | `crates/wz-core/src/patch.rs` | ✅ | 실패치 43개 SHA-256, 수정 길이 42,701,118,706 |
| `StringLinker.cs` | `crates/wz-db/src/linker.rs` | ✅ | `string_linker_real_wz`, `map_display_names_real_wz` |

## 2. Avatar / CharaSim

| C# | Rust | 상태 | 검증 |
|---|---|---|---|
| `AvatarCanvas.cs` body/equipment/action/delay | `crates/wz-avatar/src/loader.rs` | ✅ | 84 avatar tests |
| Android `Etc/Android` basic/costume | `loader.rs` | ✅ | `android_item_assembles_avatar_from_etc_android` |
| Ring `Effect/ItemEff.img` | `loader.rs` | ✅ | `ring_effect_loads_from_item_eff` |
| CharaSim `Gear` 모델 (`Gear.cs` `CreateFromNode`/helper) | `crates/wz-avatar/src/gear.rs` | ✅ | Character 22 카테고리/41,120 장비 전 필드 SHA-256 + 22+46 행, C# `gearfx`/`gearmodels`/`gearhelpers` |
| `Gear.Upgrade`/`CombineProperties`/`Clone` | `crates/wz-avatar/src/gear.rs` | ✅ | 실제 스크롤 12종 × 41,120 장비 × count 1/2/5 = 1,480,320 케이스 SHA-256, 합성 조합 34케이스, Clone 프로브 5장비, C# `gearupgrade`/`gearcombine`/`gearclone` |
| `Gear` 스탯 집계/세트/잠재/최대별 | `crates/wz-avatar/src/stats.rs` | ✅ | 3 stats tests |
| `CharacterStatus.cs` + `CharaProp.GetSum/GetGearReqSum` | `crates/wz-avatar/src/character_status.rs` (+ `wz-db::chara_prop`) | ✅ | 합성 12 시나리오 전 필드(25개 `CharaProp` × 12필드 + HP/MP/EXP/AP), C# `charstatus` |
| `CharaEquip.cs` 슬롯 매핑/빈 슬롯/추가·교체 | `crates/wz-avatar/src/chara_equip.rs` | ✅ | 슬롯 18,387조합(타입 0..2000+enum 경계 × index -1..7) + 빈 슬롯 11 + 추가/교체 39, C# `charequip` |
| `Character.cs` `UpdateProps`/`ChangeGear`/`CheckGearEnabled`/`CheckJobReq`/`CalcAttack`/`ExpToNextLevel` | `crates/wz-avatar/src/character.rs` | ✅ | `CalcAttack` 288케이스 double 비트, `ExpToNextLevel` 0..300, `CheckJobReq` 72케이스, 실제 WZ 장비 6 시나리오(세트 포함), C# `charstatus`/`character` |
| `CharaSimLoader.cs` 통합 적재 + `LoadSetItem`/`ClearAll`/`GetActionDelay` | `crates/wz-avatar/src/chara_loader.rs` | ✅ | 실제 Data: 세트 644/아스트라 147/데스티니 2/배타 19/SN 19,585/아이템ID 1,224/가격 1,782+0, 액션 3,916 delay, C# `charaloader` |
| `GearPropType.cs` 이름/값 표 + `Enum.Parse` | `crates/wz-db/src/gear_prop.rs` | ✅ | C# `Enum.GetNames/Values` 194개 완전 일치(seotbeo `a718a32`·릴리스 `m26111600`, #222) |
| `Item.cs` + `ItemBase.cs` (`info`/`spec`/`corespec`) | `crates/wz-avatar/src/item.rs` | ✅ | 6개 그룹 이미지 455 + 기능 13 + 전체 33,334 해시, C# `itemmodels`/`itemhash` |
| `ItemPropType.cs` / `ItemSpecType.cs` / `ItemCoreSpecType.cs` + `Enum.Parse` | `crates/wz-db/src/item_prop.rs` | ✅ | C# `itemenums` 55+8+17 완전 일치 |
| `GearLevelInfo.cs` + `Gear/Item`의 case 병합 | `crates/wz-avatar/src/gear_level_info.rs` | ✅ | 실제 300 이미지/1,528 레벨, C# 전 필드 일치 (`chara_models_parity`) |
| `GearSealedInfo.cs` | `crates/wz-avatar/src/gear_sealed_info.rs` | 🟡 | 실데이터 0건 → 합성 4케이스. 아이콘은 `PngRef`(UOL 해석)만 |
| `Addition.cs` / `AdditionType.cs` | `crates/wz-avatar/src/addition.rs` | ✅ | 실제 183 이미지/295 노드 + `GetPropString`/`GetConString` C# 일치 |
| `Morph.cs` | `crates/wz-avatar/src/morph.rs` | ✅ | `Morph_000.wz` 289 이미지, info/기본 프레임(1x1 placeholder 포함) 일치 |
| `Mob.cs` + `MobElemAttr.cs`/`ElemResistance` | `crates/wz-avatar/src/mob.rs` | ✅ | 139 WZ/3,488 몬스터 해시 + 샘플/기능 행, C# `mobmodels`/`mobfixture` |
| `Npc.cs` (`illustration2` 합성 좌표 포함) | `crates/wz-avatar/src/npc.rs` | ✅ | `Npc_000.wz` 12,188 NPC 해시 + 샘플/기능 행, C# `npcmodels` |
| `Skill.cs` + `HyperSkillType.cs` | `crates/wz-avatar/src/skill.rs` | ✅ | `Skill` 7,055 스킬 해시 + 샘플/기능 행, C# `skillmodels`/`skillfixture` |
| `Recipe.cs` + `RecipeItemInfo.cs`/`RecipePropType.cs` | `crates/wz-avatar/src/recipe.rs` | 🟡 | 실데이터 0건 → 합성 5케이스, C# `recipemodels` |
| `Quest.cs` + `QuestReward.cs` (`QuestInfo`/`Check`/`Act`/`recommend`/`demand`) | `crates/wz-avatar/src/quest.rs` | ✅ | `QuestData_000.wz` 18,964 퀘스트 전 필드 SHA-256 + 샘플/기능 행, C# `questmodels` |
| `Map.cs` (link/miniMap/life/portal/illuminantCluster) | `crates/wz-avatar/src/map_model.rs` | ✅ | Map 10개 분할 WZ/17,469 맵 전 필드 SHA-256 + 샘플/기능 행, C# `mapmodels` |
| UOL/`_outlink` 데이터 루트 조회 | `crates/wz-avatar/src/chara_node.rs` (`DataRootLookup`) | ✅ | NPC 12,188 `_outlink` 프레임, 분할 WZ 이미지 인덱스, 이미지 LRU 캐시 |
| 비트맵 툴팁 | `render_tooltip_bitmap` | ✅ | `tooltip_bitmap_renders_title_and_lines` |
| CharaSim gear tooltip | `wz-avatar/src/gear_tooltip.rs` | ✅ | C# `gear`/`set`/`potential` 출력과 라인 일치 + 비트맵 |
| Skill `forceCon` 오버레이 경로/존재 | `wz-avatar/src/skill_force.rs` | ✅ | 합성 Skill 8케이스 + 실제 `UIWindow2.img` 존재 확인, C# `skillforce` |
| FamiliarTooltip 텍스트/`Crop` 배치 | `wz-avatar/src/familiar_tooltip.rs` | 🟡 | 합성 5케이스 (실데이터 0건), C# `familiartooltip` |
| MobTooltip 텍스트 블록 | `wz-avatar/src/mob_tooltip.rs` | 🟡 | 실제 이름/등장위치 + 합성 `info` 5케이스, C# `mobtooltip` |
| RecipeTooltip 텍스트 | `wz-avatar/src/recipe_tooltip.rs` | 🟡 | 합성 4케이스 + 실제 아이템 이름, C# `recipetooltip` |
| Skill description summary | `wz-db/src/skill_summary.rs` | ✅ | C# `SummaryParser.GetSkillSummary` 20629행과 완전 일치 |
| ItemTooltip 속성 태그/이름/설명 | `wz-db/src/item_tooltip.rs` | ✅ | C# `GetItemAttributeString` + StringLinker `02000012` 완전 일치 |
| Ring/Android 일부 UI 값 | GUI `avatar_panel` | 🟡 | 일부 입력/표시만 |

## 3. MapRender 데이터

| C# | Rust | 상태 | 검증 |
|---|---|---|---|
| `MapData.LoadInfo` vrect/bgm/mapMark/town/return | `crates/wz-db/src/map.rs` | ✅ | `test_map_scene_parsing_and_footholds` |
| Foothold/LadderRope/Portal/Life | `map.rs` | ✅ | 동일 + oracle map-scene |
| `BackItem` + `GetMeshBack` | `crates/wz-gui/src/background.rs` | ✅ | 4 background tests, 실제 000010000 |
| `ObjItem`/`TileItem` | `map.rs` + GUI loader | ✅ | GUI smoke, oracle |
| `MapLight`/`Light2D` | `map.rs` + `wz-render::SpotLight` | ✅ | spot mesh tests, 실맵 파싱 |
| `ParticleItem`/`ParticleSystem`/`ParticleEmitter`/`ParticleRandom` | `crates/wz-db/src/particle.rs`(설명) + `particle_sim.rs`·`dotnet_random.rs`(시뮬레이션) + `wz-gui/src/particles.rs` | ✅ | 배포본 C# `ParticleSystem` 직접 실행 오라클과 **비트 단위 일치**(4 desc × 시드 2+ × 60~120프레임), .NET `Random(seed)` 수열 일치 |
| `MapEvent` effect | `map.rs` + `map_event.rs` | ✅ | 실제 100000000 effect 01 + `Enum.TryParse` 32케이스 C# 일치 |
| `ReactorItem` stage/hit | `crates/wz-gui/src/reactor.rs` | ✅ | 1002009/100000 실데이터 |
| `LifeItem` + `BehaviorController` 이동/전투/비행 | `crates/wz-db/src/behavior.rs`(순수 상태 머신) + `crates/wz-gui/src/life.rs`(렌더용 단순 AI) | 🟢 | 배포본 **실제 `BehaviorController`** 오라클(`behavior`)과 6 케이스/42 스텝/2,340 프레임/11 프로브 비트 단위 일치 + 실맵 `000020000` 스모크 |
| `SkyWhaleItem` | `map.rs` + GUI overlay | ✅ | 합성 파서 테스트 |
| `IlluminantClusterItem` 시작/끝 스프라이트 | `wz-gui/src/illuminant.rs` | ✅ | sellas cluster 0/1 실데이터 |
| `ToolTip` 맵 오브젝트 | `map.rs` + `String/ToolTipHelp.img` | ✅ | 실제 000050000 |
| MiniMap canvas/icons/names | `map.rs` + `wz-db::map_ui` + GUI `minimap_panel` | ✅ | 2313x1592, 캔버스 144x99, 아이콘 11종, String 이름, 스크롤/클램프 C# 하네스 |
| `WorldMap` BaseImg/MapList/MapLink | `wz-gui/src/worldmap.rs` + `worldmap_panel` | ✅ | 실제 WorldMap000 7 spots/50 mapImage, WorldMap010 MapLink |
| WorldMap `QuestLimit`/`Fog` | `worldmap.rs` + `wz-db::map_ui` 상태 기계 | ✅ | WZ-node JSON fixture + C# `mapui` 상태/베이스 오버라이드 fixture |
| `/summon preset` 프리셋 테이블/선택 | `wz-db/src/summon_preset.rs` | ✅ | C# `SummonPreset.MapPresets`/`AllPresets` 23+9행 + `/summon preset` 19케이스 일치, 실데이터 맵 23/23·몹 9/11 |
| `/summon`·`/skill`·`/ani` 명령 파싱 | `wz-db/src/command_parser.rs` | ✅ | C# `CommandParser` 25케이스(플래그/옵션 패딩/별칭 중단/unknown flag/음수 positional) |
| 채팅 명령 분해(`Split`/`StartsWith("/")`) | `wz-db/src/dotnet_text.rs` | ✅ | C# `String.Split(null, RemoveEmptyEntries)`/`int.TryParse`/`char.IsWhiteSpace` 10+27+22케이스 |

## 4. MapRender 렌더링

| C# | Rust | 상태 | 검증 |
|---|---|---|---|
| `MsSpriteRenderer` / `SpriteBatch` | `crates/wz-render/src/batch.rs` | ✅ | batch tests |
| `LightRenderer.DrawSpotLight` | `wz-render/src/light.rs` | ✅ | 36분할 메시 테스트 |
| `waterBack`/`waterFront` 파이프라인 | `wz-render/src/device.rs`, `water.rs` | ✅ | 실제 993258900 텍스처 + 픽셀 리드백 |
| waterBack→scene→waterFront 합성 | `wz-gui/src/compose.rs` | ✅ | `back_is_behind_scene...`, 993258900 픽셀 회귀 |
| waterFront bg_tex 장면 캡처 | `render_bridge.rs` | ✅ | 현재 scene RGBA를 bg_tex로 바인딩 |
| water 셰이더 상수 | `parse_water_back_params`/`front` | ✅ | min/max 4500/19500, aberration 0.005, godray 4754/5248 |
| Camera pan/zoom/키보드 관성 | `wz-render/src/camera.rs`, `camera_input.rs` | ✅ | camera_input 2 tests |
| `Camera.cs` ClipRect/ScaledClipRect/Origin/Scale/AdjustToWorldRect/CameraToWorld/MeasureDrawingRect | `wz-db/src/map_camera.rs` (`MapCamera`) | ✅ | `mapmath` 7 상태 × 스프라이트/포인트, bit-exact |
| `MathHelper2.cs` Round/Transform/Max/Min/Lerp(Color[])/HSVtoColor | `wz-db/src/map_math.rs` | ✅ | `mapmath` 인자 그리드 356 케이스, bit-exact |
| `PatchVisibility.cs` + `RenderObjectType.cs` | `wz-db/src/patch_visibility.rs` | ✅ | `mapmath` 10 op 시퀀스 (타입 13/태그/퀘스트/플래그) |
| `RenderAnimate.cs` 타임라인 + `RenderPatch.UpdateCurrentFrameIndex` | `wz-db/src/render_animate.rs` | ✅ | `mapmath` 504 케이스 (delay 7종 × Repeat 4 × 시간 9 × 오프셋 2) |
| `TileMode.cs` + `GetBackTileMode` + `GetMeshBack` 좌표/타일 | `wz-db/src/map_background.rs`, `wz-gui/src/background.rs` | ✅ | `mapmath` 3,912 케이스 (실맵 스모크 포함) |
| Minimap UI | `panels/minimap_panel.rs` | ✅ | C# `canvasPosCache`/아이콘 사각형 `wz-db::map_ui` + `mapui` 하네스 |
| WorldMap UI | `panels/worldmap_panel.rs` | ✅ | 실 WorldMap000/010, 퀘스트 상태/링크/줌 |
| Skill summon preview | `wz-gui/src/skill.rs` | ✅ | 1001005 effect 11프레임 |
| Weather | — | 🟡 | 클라이언트/원본 MapData에 weather 노드·자산 없음 |

### 4.1 순수 계산 포팅 노트 (`mapmath`)

`Camera.cs`/`MathHelper2.cs`/`PatchVisibility.cs`/`RenderAnimate.cs`/`TileMode.cs`
는 XNA/SharpDX 비의존 순수 계산이라 원본 본문을 그대로 옮겼다. 원본
`WzComparerR2.MapRender` 어셈블리는 `GraphicsDeviceManager` 와 XNA 타입이
없으면 로드되지 않으므로, 하네스 `mapmath` 는

- `MathHelper2.cs` — **원본 소스 그대로** 컴파일 (MonoGame 3.8.2.1105 의
  `Vector2`/`Matrix`/`Color`/`MathHelper` 사용, 원본과 같은 DLL)
- `Camera.cs` — `graphics.PreferredBackBufferWidth/Height` 만 `int` 로 치환
- `PatchVisibility.cs`, `RenderAnimate.UpdateTimeLine`,
  `RenderPatch.UpdateCurrentFrameIndex`, `BackItem.GetBackTileMode`,
  `GetMeshBack` 좌표/타일 블록 — 본문 그대로

로 구성한 참조 구현이다 (`tools/csharp-worldmap/MapMathHarness.cs`). 출력은
`crates/wz-db/tests/fixtures/map_math.json` 로 고정했고 float 결과는
**비트 패턴**(`*_bits`)으로 비교한다.

원본 함정을 그대로 유지한 지점:

- `ClipRect` 는 `(int)center.X - Width / 2` (버림 + 정수 나눗셈),
  `ScaledClipRect` 는 그 정수 사각형을 다시 `Scale` 로 나눠 버린다.
- `Camera.Scale` 은 `(float)Math.Pow(1.1, zoomLevel)` (1.1 은 double 상수).
- `CameraToWorld` 는 `int / float` → 0 방향 버림.
- WZ 배경 `type`(0~7)은 `TileMode` 비트와 다르다
  (`type 4 → Horizontal|ScrollHorizontal`, `type 6 → BothTile|ScrollHorizontal`).
- `GetBackScrollOffset` 의 기준 거리는 `w && |wx|` 일 때만 `|wx|`, 아니면 100.
- `IsQuestVisible`(사전에 없으면 표시) 과 `IsQuestVisibleExact`(숨김) 는
  **서로 다르다**.

### 4.2 `BehaviorController` 순수 상태 머신 (`behavior`)

`BehaviorController.cs`(1,630줄)는 게임 오브젝트/렌더와 분리 가능한 부분이
많아 다음처럼 나눴다.

**순수 계산으로 포팅 (`crates/wz-db/src/behavior.rs`)**

- 상태 enum/전이: `BaseState`/`HorizontalState`/`VerticalState`/`ProvokeState`/
  `FlyingState`, `SetBaseState`/`SetHorizontalState`/`SetVerticalState`/
  `SetProvokeState`, `Reset`/`SetRegen`/`SetBaseIdle`/`SetHit`/`SetDied`/
  `SetAttack`/`SetChase`/`RecoverHit`/`RecoverDied`/`EndAttack`/`EndRegen`.
- 시간/속도: `Update(TimeSpan)`(33ms 상한), rest 타이머, `SetSpeed` 공식,
  `finalSpeed`/`jumpTriggerDistance`, `EnableMovement`, `Fixed`.
- 이동/물리: `MoveX`/`MoveY`, 중력/최대 낙하 속도, 점프/낙하, `DoJump`/
  `DoFall`, `RandomJump`, `PosGuard`, `IntRelPos`/`IntCurPos`.
- 비행: `InitFlyState`, `FlyToTarget`(X/Y 축·바운스), `SetFlyTarget`
  (같은 그룹/다른 그룹/전체 그룹 후보, ±15px 금지 구간, 세그먼트 랜덤),
  `EndFlyTarget`.
- 충돌/발판 탐색: `GetNextFoothold`, `IsLastFoothold`,
  `IsEndOfAvailableRange`, `VRayCastingTest`(+현재 그룹), `HCollisionTest`,
  `CollisionTest`, `HandleHCollision`, `HandleFallVCollision`,
  `GetRelYOnFoothold`, `HasPossibleFoothold`(30fps 경로 시뮬레이션).
- 초기화: `InitCurFoothold`, `InitMoveXLimit`(rx0/rx1, 소환 몹 그룹 제한,
  평평한 발판 체인 ±20px 확장), `FootholdGraph`가 원본
  `FootholdManager`의 전역 그룹 인덱스/`GroupArea`/`FootholdArea`/
  prev·next 링크(같은 레이어 우선)/`Area` 합집합을 재현.
- 판단/랜덤: `DecideState`, `DecideAttack`, `DecideDie`, `DoDamage`,
  `RandomJump`, 고정 시드 `BehaviorRandom`(`.NET Random(seed)` 재현).

**게임/렌더 결합으로 남긴 부분**

- 애니메이션 재생/선택(`StateMachineAnimator`), regen/hit/die/attack 사운드,
  스프라이트 origin/flip 그리기, 툴팁 → `wz-gui` 담당. 여기서는
  `SetAnimationList`의 **문자열 존재 판정**(move/jump/fly/chase/attack*/skill*)만
  수행한다.
- `LifeItem`의 WZ 로딩/`LifeInfo`(speed/flySpeed/chaseSpeed), `ItemView`,
  소환/리스폰 수명주기, 데미지 입력, 화면 컬링은 GUI/맵 로더에 남는다.
  그래서 `LifeSeed`(원본이 읽는 필드만)와 `FootholdGraph`를 입력으로 받는다.
- C# 이벤트(`StateChanged`/`LayerChanged`/`MobHit`)는 구독자 대신
  `BehaviorEvent` 값 큐로 바꿨다. 생성자 중 발생한 전이는 원본 GUI도
  구독 전이라 큐를 비운다.
- `ExecuteOthers()`는 원본에서도 빈 함수, `Walk_Force`/`Walk_Drag` 감가속
  블록은 원본에서 주석 처리 상태라 그대로 비활성이다.
- 문서화된 차이: `VRayCastingTestInCurGroup`은 C#에서 그룹이 `-1`이면
  `NullReferenceException`이지만 Rust는 `false`로 방어한다.

검증:

- `tools/csharp-worldmap behavior` — 배포본 `WzComparerR2.MapRender.dll`의
  실제 `BehaviorController`를 macOS에서 직접 인스턴스화(그리기 경로 미사용).
  고정 `Random(seed)`로 상태 시퀀스(스폰→idle→hit→attack→chase→die→regen),
  평지/경사/절벽/비행 30fps 프레임, `HasPossibleFoothold` 경계 프로브를 캡처.
- `crates/wz-db/tests/behavior_parity.rs` — 6 케이스/42 스텝/2,340 프레임/
  11 프로브를 float 비트 단위로 대조.
- `crates/wz-db/tests/behavior_real_map.rs` — 실제 `000020000` 발판 위
  일반 몹 이동, `9833307`(fly/attack1) 비행 스모크 — 애니메이션 목록은 실제
  `Mob/_Canvas/_Canvas_087.wz` 루트 노드 이름에서 읽는다.
- GUI `crates/wz-gui/src/life.rs`는 기존 단순 AI를 그대로 두었다(최소 침습).
  순수 모듈은 `LifeSeed::from_map_life`로 GUI/CLI에서 바로 쓸 수 있다.

### 4.3 MapRender 잡다 순수 로직 (`mapmisc`)

우선순위 목록의 남은 파일을 분류한 결과다.

| C# | 판정 | Rust | 검증 |
|---|---|---|---|
| `SummonPreset.cs` (104) | 순수 — 정적 테이블 + 1-based 선택 | `wz-db/src/summon_preset.rs` | C# `SummonPreset.MapPresets`(23)/`AllPresets`(9) 전 필드 + `/summon preset` 19케이스, 실데이터 맵 23/23·몹 9/11 (`summon_preset_real_data.rs`) |
| `MapEvent.cs` (36) | 순수 — `Enum.TryParse<MapEventType>` | `wz-db/src/map_event.rs` (+`map.rs::MapEvent::resolved_type`) | C# `new MapEvent(...)`/`Enum.TryParse` 32케이스 |
| `Chat.cs` (117) | **N/A** — 파일 전체가 주석 처리된 죽은 SignalR 클라이언트 | — | `docs/known-bugs.md` #13 (원본 기능 아님) |
| `CommandParser.cs` (134) | 순수 — 토큰→플래그/옵션/포지셔널 | `wz-db/src/command_parser.rs` | C# `CommandParser` 25케이스 (3개 내장 스펙 + 커스텀 스펙) |
| 채팅 입력 분해 (`FrmMapRender2.cs:692`/`ChatBox_TextSubmit`) | 순수 — `Split(null, RemoveEmptyEntries)`/`StartsWith("/")` | `wz-db/src/dotnet_text.rs`, `command_parser::split_command_line`/`is_command_line` | C# `String.Split`/`int.TryParse`/`char.IsWhiteSpace` 59케이스 |
| `SceneNode.cs` (80) | 순수 — 부모/자식 컬렉션 | `wz-db/src/scene_node.rs` | C# `SceneNode` 9 op 시퀀스(추가/중복 부모/Set/Remove/Clear/Insert/범위) |
| `TextureAtlas.cs` (27) | **N/A** — `Texture2D`+`Rectangle?` 값 뿐. Rust 에는 `wz-render::GpuSlot`/`AtlasRect` 와 `atlas::AtlasShelfPacker` 가 이미 있음 | `wz-render` | `atlas` 단위 테스트 |
| `FpsCounter.cs` (93) | 순수(기반 클래스만 XNA) — 시간 기반 카운터 | `wz-db/src/fps_counter.rs` | C# `Update`/`Draw` 본문 전사, 4케이스 25콜 float 비트 일치 |
| `Coroutine.cs` (228) | 순수(스케줄링만) — `GameComponent`/`Task` 제외 | `wz-db/src/coroutine.rs` | C# `Update` 루프 전사 + **실제 C# 제너레이터** 8스크립트/38 update |

원본 함정을 그대로 유지한 지점:

- `Enum.TryParse<MapEventType>` 는 대소문자 구분이고, **첫 글자가 숫자/부호면
  정수 경로**라 `"0,1"`/`"1,2"` 는 실패한다. 이름 경로의 쉼표 조각은 이름만
  허용하므로 `"Unknown,2"` 도 실패한다. `"3"` 처럼 열거형에 없는 값은 그대로
  받는다 (`MapEvent.Type` 은 `int`).
- `CommandParser` 의 별칭 사전은 ordinal 대소문자 구분(`-F` ≠ `-f`)이고,
  옵션 값이 **어떤 별칭과 같으면** 소비를 멈추며, 모자란 값은 빈 문자열로
  채운다. `-` 로 시작해도 정수면 unknown flag 가 아니라 positional.
- 채팅 명령은 **따옴표/이스케이프가 없다**. `"a b"` → `"a`/`b"`.
  `ChatBox_TextSubmit` 은 `Trim` 하지 않으므로 앞 공백이 있으면 명령이 아니다.
  공백 판정은 현대 .NET 과 같은 `char.IsWhiteSpace` (U+001C..U+001F 제외).
- `FpsCounter` 는 game-time 경로에서 `lastUpdate`/`lastDraw` 가 `TimeSpan.Zero`
  에서 시작하고 간격을 넘길 때만 갱신된다. stopwatch 경로는 첫 호출에서
  스톱워치만 켜고 **return** 한다(그 프레임도 카운트에는 들어간다).
- `CoroutineManager` 는 자식이 끝나면 **같은 update 안에서** 부모를 이어서
  진행시키고, update 중 추가된 항목은 runList 끝에 붙어 같은 update 에서
  실행될 수 있다. `SceneNode` 는 자식 컬렉션에서 제거해도 자기 자식을 유지한다.
- `SummonPreset` 에는 랜덤 선택도 `Summon.img` 파싱도 없다 — 1부터 시작하는
  인덱스 선택뿐이다(무작위 소환은 `BehaviorController`/`IRandom` 쪽).

문서화한 차이:

- `SceneNode` 의 원본 `InsertItem` 은 사이클을 막지 않아 `Descendants()` 가
  무한 재귀한다. Rust 는 `Cycle` 오류로 거부한다. 인덱스 오류도
  `ArgumentOutOfRangeException` 대신 타입 있는 오류다.
- `CoroutineManager` 에서 진행 중인 코루틴을 자기 자신에 대해 정지하면 원본은
  이중 제거로 예외가 난다. Rust 는 두 번째 제거를 무시한다.
- `string.ToLower()`(현재 문화권) 대신 문화권 무관 소문자화를 쓴다 (터키어 `I`).
- `TextureAtlas`/`Chat` 은 위 표대로 N/A.

GUI 연결은 하지 않았다(최소 침습). `CommandParser`/프리셋은 채팅창이 없는
현재 GUI 에서 호출할 곳이 없고, 순수 모듈은 `wz-db` 공개 API 로 바로 쓸 수 있다.

## 5. Patcher / Sound / CLI

| C# | Rust | 상태 | 검증 |
|---|---|---|---|
| `WzPatcher` apply create/modify/delete | `patch.rs`, `wz patch` | ✅ | 실제 00419to00420.patch |
| `Wz_Sound.ExtractSound` | `wz sound` | ✅ | Bgm00 1,261,192B MP3, afplay exit 0 |
| GUI 사운드 재생 | `wz-gui/src/sound_player.rs` | ✅ | 실제 BGM, UOL 리액터 사운드 |
| oracle diff/tree/image/map-scene | `wz-cli/src/commands/oracle` | ✅ | JSON 스키마/실데이터 |
| `EasyComparer` HTML/인덱스/`style.css` | `wz-diff::easy_compare`, `wz easy-compare`, GUI “비교 (Easy Compare)” 패널 | ✅ (이미지 산출 제외) | C# 참조 구현과 10케이스 byte-for-byte 대조 + GUI 패널 self-compare 단위 테스트 |
| `EasyComparer` PNG/툴팁 비트맵 | — | ⬜ | GDI+ `Bitmap`/`Graphics` 의존 |

## 5.1 EasyComparer HTML

- 포팅: `EasyCompareWzStructures`(가상 노드 그룹)와 `EasyCompareWzFiles`의
  **비-Base 경로**. 파일 타입별 페이지, 메뉴/카운트, `.img` 펼침 표,
  인덱스 문서, `CreateStyleSheet` 바이트를 옮겼다.
- CLI: `wz easy-compare <old_wz> <new_wz> --out <dir>`.
- 검증: `crates/wz-diff/tests/fixtures/easy_compare/cases.json` 10케이스
  (변경/추가/제거/NotChanged/0건, 1·2·3파일, 2열 `OutputImg`/3열 `CompareImg`,
  커스텀 색, `OutputPng` 태그, Windows 파일명 MD5)를 C# 하네스
  `easycompare` 모드와 **byte-for-byte** 대조한다
  (`tests/easy_compare_parity.rs`).
- 시각: `DateTime.Now`는 `Clock` 주입. 테스트는 `FixedClock`. CLI의
  `SystemClock`은 로컬 오프셋을 얻을 수 없어 UTC로 출력한다.
- 미이식(GDI): 실제 PNG/MP3 저장, 툴팁 PNG(`SaveTooltip` 계열), Bitmap 합성.
  HTML 태그/경로/`_Canvas`/파일명 해시는 재현하며, 파일 쓰기는
  `AssetSink` 훅으로 비워 두었다.
- 미이식(비-GDI): Base WZ 하위 파일 분할, `ResolvePngLink` 해석 연결,
  `GetLinkedSourceNode` 기반 링크 해석(HTML의 `(link) ` 접두 자체는 픽스처로
  검증), 다중 링크(`HasMultiValues`) 쌍별 비교. `CompareImg`/`OutputImg`가
  쓰는 `WzFileComparer`의 기본 경로만 옮겼다.

## 6. 남은 항목

- ✅ Life 공격/추적/비행: `wz-db::behavior`가 원본 `BehaviorController`와
  상태 전이/이동/비행/`HasPossibleFoothold`를 비트 단위로 일치. 실 mob
  `9833307`(fly/attack1)은 GUI 애니메이션 로드 + 실맵 발판/실데이터
  애니메이션 목록 스모크로 검증.
  남은 결합: 애니메이션 재생/사운드/리스폰 수명주기.
- ✅ WorldMap QuestLimit/Fog: `tests/fixtures/worldmap_quest_fog.json`을
  실제 WZ 노드 구조로 파싱하고 expected JSON(QuestLimit open/close/quest/
  state/default, Fog quest/qState, MapList mapNo)과 GUI selector 라벨을 비교.
  실제 `WorldMap_000.wz` 85개 이미지에는 QuestLimit/Fog 0개임을
  `real_worldmap_has_no_quest_or_fog_nodes` 로 고정.
- ✅/N/A Weather: 원본 MapRender 코드에 weather 로더/셰이더가 없고,
  클라이언트 맵/WZ에도 weather 노드·자산이 없음 (문서화된 미지원 데이터).
- 🟡 정확한 water 셰이더 색수차/디스토션은 GPU 셰이더로 실행되지만,
  텍스처 바인딩은 실제 3장을 사용하고 배경 캡처는 단순화되어 있음.

## 검증 명령

```
WZ_DATA_ROOT="$PWD/Data" cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo deny check
WZ_DATA_ROOT="$PWD/Data" cargo test --manifest-path crates/wz-gui/Cargo.toml --no-default-features
cargo run -q --manifest-path crates/wz-gui/Cargo.toml --no-default-features -- --smoke Data/Map/Map/Map0/Map0_000.wz
```

## C# 비교 검증 (추가)

| 검증 | fixture/테스트 | 비교 대상 |
|---|---|---|
| MapData 기본/배경/포털/라이프/미니맵 | `crates/wz-db/tests/fixtures/map_scene_000010000.expected.json` + `map_scene_matches_csharp_expected_fixture` | C# `MapData.Load*` 필드/의미 |
| WorldMap Quest/Fog | `crates/wz-gui/tests/fixtures/worldmap_quest_fog.*.json` + `worldmap_quest_fog_fixture_matches_uiworldmap_behavior` | C# `UIWorldMap.LoadQuestLimit/LoadFog` |
| 미니맵/월드맵 UI 기하 | `crates/wz-db/tests/fixtures/map_ui_math.json` + `map_ui_parity.rs` | C# `UIMinimap2`/`UIWorldMap` 계산 블록 전사 (`tools/csharp-worldmap mapui`) |
| 카메라/수학/가시성/애니메이션/배경 타일 | `crates/wz-db/tests/fixtures/map_math.json` + `map_math_parity.rs` + `map_math_real_map.rs` | C# `Camera`/`MathHelper2`/`PatchVisibility`/`RenderAnimate`/`GetMeshBack` (`tools/csharp-worldmap mapmath`) + 실맵 `000010000` |
| 프리셋/이벤트/명령 파싱/씬 트리/FPS/코루틴 | `crates/wz-db/tests/fixtures/maprender_misc{,_cases}.json` + `maprender_misc_parity.rs` | C# `SummonPreset`/`MapEvent`/`CommandParser`/`SceneNode` 실제 타입 + `FpsCounter`/`CoroutineManager` 본문 전사 (`tools/csharp-worldmap mapmisc`) |
| 프리셋 맵/몹 실데이터 존재 | `summon_preset_real_data.rs` | `Map2_000.wz`/`Map4_000.wz` 23맵, `Mob/_Canvas` 9/11몹 |
| Water 상수/픽셀 | `loads_real_water_back_front_layers`, `water_shaders_produce_pixels` | C# `waterBack/waterFront` WZ 상수 + 렌더 출력 |
| Life 상태 | `attack_state_runs_and_recovers`, `chase_moves_toward_target`, `fly_state_moves_vertically`, `loads_real_ambient_mob_attack_and_fly` | C# `BehaviorController` 상태 |

WorldMap 실제 클라이언트 데이터는 QuestLimit/Fog 노드가 없어, 실제 WZ 파일 대신
동일 노드 구조의 fixture로 파서/UI 출력을 C# 동작과 비교한다.

## C# 실행 비교 (WzLib harness)

`tools/csharp-worldmap`는 원본 `WzComparerR2.WzLib.dll`을 참조해 실제 C# 파서를
실행한다.

| 입력 | C# 실행 결과 | Rust 결과 |
|---|---|---|
| `worldmap_quest_fog.json` fixture | expected JSON과 MATCH | 동일 expected JSON 테스트 통과 |
| `Data/Map/WorldMap/WorldMap_000.wz` | `{"images":85,"quest":0,"fog":0}` | `real_worldmap_has_no_quest_or_fog_nodes` 통과 (QuestLimit/Fog 0) |
| `mapui` (합성 입력) | layouts 7 / offsets 7 / icons 6 / camera 3 / base 6 / item 4 / quest 5 / fog 5 / current 3 / jump 3 / hit 5 | `wz-db::map_ui` + `map_ui_parity` 12 tests 전부 일치 |
| `mapmath` (합성 입력) | round 33 / transform 18 / max 5 / min 5 / lerp_color 40 / hsv 260 / camera 7 / anim 504 / visibility 10 / background 3,912 | `wz-db` `map_math`/`map_camera`/`patch_visibility`/`render_animate`/`map_background` + `map_math_parity` 9 tests bit-exact |
| `mapmisc` (합성 입력) | map_event 32 / summon resolved 19 / command 25 / scene_node 9 / fps 4케이스 25콜 / coroutine 8스크립트 38 update / int 27 / split 10 / whitespace 22 | `wz-db` `summon_preset`/`map_event`/`command_parser`/`dotnet_text`/`scene_node`/`fps_counter`/`coroutine` + `maprender_misc_parity` 8 tests |
| `QuestData_000.wz` 전체 | 18,964 퀘스트, 0 오류, SHA-256 | `questmodels` ↔ `quest_models_parity` 전 필드 일치 |
| Map0~Map9 분할 WZ 전체 | 17,469 맵, 0 오류, SHA-256 | `mapmodels` ↔ `map_models_parity` 전 필드 일치 |
| `Map0_000.wz / 000010000.img` | 4721 nodes | oracle `node_count=4722` = 4721 + outer Directory wrapper; per-node path diff 일치 |
| `Weapon_000.wz / 01302000.img` gear tooltip | `["착용 레벨 : 0","공격력 : +15","업그레이드 가능 횟수 : 8"]` | Rust `gear_tooltip` 동일 + 비트맵 |
| `Weapon_000.wz / 01302000.img` DB2 | 270 rows | Rust `wz db2` 270 rows path/type/value/children 완전 일치 |
| `_Canvas_000.wz / 01302000.img` icons | 18 canvases, RGBA SHA-256 | Rust `wz db2-icons` 18개 SHA-256 완전 일치 |
| `Item/Consume/Consume_000.wz / 0200.img` DB2 Item grid | 530 rows | Rust `wz db2-items` 530행 id/name/desc/has_icon 완전 일치 |
| `Map/Map/Map0/Map0_000.wz` DB2 Map grid | 87 rows | Rust `wz db2-maps` 87행 id/street/map/minimap/link 완전 일치 |
| `Mob/_Canvas/_Canvas_011.wz` DB2 Mob grid | 55 rows | Rust `wz db2-mobs` 55행 id/name/stand/fly/move/hit/die/thumbnail/link 완전 일치 |
| `Skill/_Canvas/_Canvas_000.wz` DB2 Skill grid | 165 rows | Rust `wz db2-skills` 165행 id/type/book/name/desc/icon/common/h 완전 일치 |
| `Npc/_Canvas/_Canvas_000.wz` DB2 NPC grid | 943 rows | Rust `wz db2-npcs` 943행 id/name/stand/default/link 완전 일치 |
| `Reactor/_Canvas/_Canvas_000.wz` DB2 Reactor grid | 441 rows | Rust `wz db2-reactors` 441행 id/icon/info/link 완전 일치 |
| `Sound/Sound_000.wz` DB2 Music grid | 40 rows | Rust `wz db2-music` 40행 path/bytes/ms 완전 일치 |
| `Item/Consume/Consume_000.wz` DB2 DamageSkin grid | 952 rows | Rust `wz db2-damage-skins` 952행 id/name/desc/icon/sample 완전 일치 |
| `Consume_000.wz` + `Morph_000.wz` DB2 Morph grid | 234 rows | Rust `wz db2-morphs` 234행 id/name/desc/morph/icon/walk 완전 일치 |
| `Character/TamingMob/TamingMob_000.wz` DB2 TamingMob grid | 1265 rows | Rust `wz db2-taming-mobs` 1265행 id/name/desc/h1/icon/reqLevel/reqJob/tuc/islot/tamingMob 완전 일치 |
| `Character/Coat/Coat_000.wz` DB2 Character grid | 682 rows | Rust `wz db2-characters` 682행 id/name/desc/h1/icon/reqLevel/reqJob/tuc/islot/vslot/stat 완전 일치 |
| `Character/Cap/Cap_000.wz` DB2 Character/Cap grid | 3166 rows | Rust `wz db2-characters` 3166행 동일 컬럼 완전 일치 |
| `Character/Shoes/Shoes_000.wz` DB2 Character/Shoes grid | 1703 rows | Rust `wz db2-characters` 1703행 동일 컬럼 완전 일치 |
| `Character/Accessory/Accessory_000.wz` DB2 Character/Accessory grid | 2369 rows | Rust `wz db2-characters` 2369행 동일 컬럼 완전 일치 |
| `Character/Longcoat/Longcoat_000.wz` DB2 Character/Longcoat grid | 2493 rows | Rust `wz db2-characters` 2493행 동일 컬럼 완전 일치 |
| `Character/Glove/Glove_000.wz` DB2 Character/Glove grid | 661 rows | Rust `wz db2-characters` 661행 동일 컬럼 완전 일치 |
| `Character/Pants/Pants_000.wz` DB2 Character/Pants grid | 579 rows | Rust `wz db2-characters` 579행 동일 컬럼 완전 일치 |
| `Character/Shield/Shield_000.wz` DB2 Character/Shield grid | 142 rows | Rust `wz db2-characters` 142행 동일 컬럼 완전 일치 |
| `Character/Cape/Cape_000.wz` DB2 Character/Cape grid | 1139 rows | Rust `wz db2-characters` 1139행 동일 컬럼 완전 일치 |
| `Character/PetEquip/PetEquip_000.wz` DB2 Character/PetEquip grid | 511 rows | Rust `wz db2-characters` 511행 동일 컬럼 완전 일치 |
| `Character/Weapon/Weapon_000.wz` DB2 Character/Weapon grid | 5655 rows | Rust `wz db2-characters` 5655행 동일 컬럼 완전 일치 |
| `Character/Hair/Hair_000.wz` DB2 Character/Hair grid | 9004 rows | Rust `wz db2-characters` 9004행 `default/hairOverHead` 포함 완전 일치 |
| `Character/Face/Face_000.wz` DB2 Character/Face grid | 7424 rows | Rust `wz db2-characters` 7424행 `default/face` 포함 완전 일치 |
| `Character/Mechanic/Mechanic_000.wz` DB2 Character/Mechanic grid | 23 rows | Rust `wz db2-characters` 23행 동일 컬럼 완전 일치 |
| `Character/Dragon/Dragon_000.wz` DB2 Character/Dragon grid | 16 rows | Rust `wz db2-characters` 16행 동일 컬럼 완전 일치 |
| `Character/Ring/Ring_000.wz` DB2 Character/Ring grid | 1127 rows | Rust `wz db2-characters` 1127행 동일 컬럼 완전 일치 |
| `String/Skill.img` skill desc + h | 20629 rows | Rust `wz skill-summary` 20629행 SummaryParser 출력 완전 일치 |
| `Consume_000.wz/0200.img/02000012` ItemTooltip | 1 item | Rust `wz item-tooltip` name/desc/auto_desc/attributes 완전 일치 |
| `Etc_000.wz` set -1 | `{"name":"결속의 반지","complete":5,"effects":[...]}` | Rust set effects 동일 |
| `Item_000.wz` potential 1/1 | `["STR : +1"]` | Rust potential lines 동일 |

실행 명령:

```
cd tools/csharp-worldmap
dotnet run -c Release -p:WzLibPath=<WzComparerR2.WzLib.dll> -- fixture ../../crates/wz-gui/tests/fixtures/worldmap_quest_fog.json
dotnet run -c Release -p:WzLibPath=<WzComparerR2.WzLib.dll> -- real ../../Data/Map/WorldMap/WorldMap_000.wz
dotnet run -c Release -p:WzLibPath=<WzComparerR2.WzLib.dll> -- mapnodes ../../Data/Map/Map/Map0/Map0_000.wz 000010000.img
```

## C# source anchors

| C# 원본 | Rust 대응 |
|---|---|
| `MapRender/MapData.cs` LoadInfo/Back/Portal/Life/Reactor/Light/Particle/MapEvents/ToolTip/SkyWhale/IlluminantCluster | `wz-db/src/map.rs`, GUI loader |
| `MapRender/LightRenderer.cs`, `MapLight.cs` | `wz-render/src/light.rs` |
| `MapRender/Patches2/BackItem.cs`, `GetMeshBack` | `wz-gui/src/background.rs` |
| `MapRender/Patches2/LifeItem.cs`, `BehaviorController.cs`, `LifeInfo.cs` | `wz-gui/src/life.rs` |
| `MapRender/Patches2/ReactorItem.cs` | `wz-gui/src/reactor.rs` |
| `MapRender/Patches2/ParticleItem.cs`, `ParticleSystem.cs`, `ParticleEmitter.cs`, `ParticleRandom.cs`, `ResourceLoader.cs` | `wz-db/src/particle.rs`, `wz-db/src/particle_sim.rs`, `wz-db/src/dotnet_random.rs`, `wz-gui/src/particles.rs` |
| `MapRender/Patches2/PortalItem.cs` | `wz-gui/src/portal.rs` |
| `MapRender/Patches2/TooltipItem.cs` | `wz-gui/src/state.rs` + `String/ToolTipHelp.img` |
| `MapRender/UI/UIMiniMap.cs`, `UIWorldMap.cs` | `wz-gui/src/panels/inspector.rs`, `worldmap.rs` |
| `MapRender/Effects/ShaderMaterials.cs`, `EffectResources.cs` | `wz-render/src/water.rs`, `device.rs`, `compose.rs` |
| `Patcher/WzPatcher.cs`, `Builder/CheckSum.cs` | `wz-core/src/patch.rs` |
| `WzLib/Wz_Sound.cs`, `Wz_Image.TryDecryptWaveFormatEx` | `wz-core/src/sound.rs` |

## 전체 C# 파일 커버리지

프로젝트/디렉터리별 파일 수·LOC·상태·미구현 목록은
[`docs/csharp-coverage.md`](csharp-coverage.md)에 있다.

이번 추가:
- `wz-diff::virtual_node` — `WzVirtualNode.Combine` 병합 규칙 구현.
- C# WzLib 실행 하네스로 WorldMap fixture/실데이터/맵 노드 수 비교.
- `000010000.img` 4721 vs 4722 차이는 Rust oracle의 outer Directory wrapper
  1개이며, per-node path multiset는 wrapper 제거 후 완전히 일치.

## DB2 data viewer

- `wz-db::db2` flattens a WZ image into `path/name/node_type/value/children`
  rows; Canvas subproperties (`origin`, `_outlink`, `map/...`) are included.
- `wz db2 <wz> <image> [--filter] [--json] [--limit]` prints the table.
- `wz db2-icons <wz> <image> [--filter] [--json]` decodes every Canvas and
  prints `path/width/height/format/RGBA SHA-256`; GUI Catalog also has an icon
  gallery. C# WzLib `icons` mode matches 18/18 canvases for 01302000.img.
- `wz db2-items <item.wz> <image> --string <String_000.wz>` builds the original
  `DB2Form.LoadItem` grid (id/name/desc/has_icon) using StringLinker; C#
  `items` mode matches 530/530 rows for `Consume_000.wz/0200.img`.
- `wz db2-maps <map.wz> --string <String_000.wz>` builds `DB2Form.LoadMap`
  (id/street/map/minimap/link); C# `maps` mode matches 87/87 rows for
  `Map0_000.wz`.
- `wz db2-mobs <mob.wz> --string <String_000.wz>` builds `DB2Form.LoadMob`
  (id/name/stand/fly/move/hit/die/thumbnail/link); C# `mobs` mode matches 55/55
  rows for `_Canvas_011.wz`. 이 클라이언트의 분할 Mob 이미지에는 `info` 스탯이
  거의 없어 DB2 stat 컬럼은 비어 있다.
- `wz db2-skills <skill.wz> --string <String_000.wz>` builds `DB2Form.LoadSkill`
  (book + skill rows, icon/common/h); C# `skills` mode matches 165/165 rows for
  `_Canvas_000.wz`.
- `wz db2-npcs <npc.wz> --string <String_000.wz>` builds `DB2Form.LoadNpc`
  (id/name/stand/default/link); C# `npcs` mode matches 943/943 rows for
  `_Canvas_000.wz`.
- `wz db2-reactors <reactor.wz>` builds `DB2Form.LoadReactor`
  (id/icon/info/link); C# `reactors` mode matches 441/441 rows for
  `_Canvas_000.wz`.
- `wz db2-music <sound.wz>` builds `DB2Form.LoadMusic` (recursive
  `Bgm*/PL_*` sound paths + bytes/duration); C# `music` mode matches 40/40 rows
  for `Sound_000.wz`.
- `wz db2-damage-skins <consume.wz> --string <String_000.wz>` builds
  `DB2Form.LoadDamageSkin` (name keyword + 0243/0263 icon/sample); C#
  `damageskins` mode matches 952/952 rows for `Consume_000.wz`.
- `wz db2-morphs <consume.wz> --morph <morph.wz> --string <String_000.wz>`
  builds `DB2Form.LoadMorph` (spec/morph + Morph walk/0); C# `morphs` mode
  matches 234/234 rows.
- `wz db2-taming-mobs <taming.wz> --string <String_000.wz>` builds the
  `DB2Form.LoadCharacter` TamingMob slice (Eqp names + info fields); C#
  `tamingmobs` mode matches 1265/1265 rows.
- `wz db2-characters <character.wz> --string <String_000.wz>` builds the
  general Character equipment slice (Eqp names + info fields); C# `characters`
  mode matches 682/682 rows for `Coat_000.wz`, 3166/3166 for `Cap_000.wz`,
  1703/1703 for `Shoes_000.wz`, 2369/2369 for `Accessory_000.wz`, and
  2493/2493 for `Longcoat_000.wz`, 661/661 for `Glove_000.wz`, 579/579 for
  `Pants_000.wz`, 142/142 for `Shield_000.wz`, 1139/1139 for
  `Cape_000.wz`, 511/511 for `PetEquip_000.wz`, 5655/5655 for
  `Weapon_000.wz`, 9004/9004 for `Hair_000.wz`, 7424/7424 for `Face_000.wz`,
  23/23 for `Mechanic_000.wz`, 16/16 for `Dragon_000.wz`, and 1127/1127 for
  `Ring_000.wz`. Afterimage is 0/0 in both (image names not `0`-prefixed).
- GUI `Catalog` panel loads the selected image into a filterable DB2 grid.
- C# WzLib harness `db2` mode prints the same rows. Real test:
  `Weapon_000.wz/01302000.img` → C# 270 == Rust 270 rows, exact match.

## 추가 Character 카테고리 및 이미지 뷰어

| 입력 | 결과 | 검증 |
|---|---|---|
| `Character/Android/Android_000.wz` | 215 rows | C# `characters`와 완전 일치 |
| `Character/ArcaneForce/ArcaneForce_000.wz` | 7 rows | 완전 일치 |
| `Character/AuthenticForce/AuthenticForce_000.wz` | 8 rows | 완전 일치 |
| `Character/Bits/Bits_000.wz` | 79 rows | 완전 일치 |
| `Character/EquipBag/EquipBag_000.wz` | 2 rows | 완전 일치 |

DB2 전체 화면 이미지 뷰어는 GUI Catalog에서 선택 이미지의 가장 큰 Canvas를
디코딩해 확대/스크롤 창으로 표시한다.

## DB2 Item 탭 (디렉터리 단위)

원본 `DB2Form.LoadItem` 의미 그대로 구현했다. `Iter.Text.IDString()`은
`int.Parse(...).ToString()`이라 앞뒤 공백이 허용되고, 문자열 노드가 **없을
때만** `"  "`를 쓴다(노드가 있고 값이 비면 빈 문자열 유지). Special은
`Etc/CashPackage.img` 목록으로 거르고 아이콘은 `icon`, Pet은 이미지 자체가
펫이며 아이콘은 `info/iconD`.

| 탭 | 행 수 | C# 비교 |
|---|---:|---|
| Cash | 3539 | 완전 일치 |
| Consume | 18377 | 완전 일치 (`02439339 ` 뒤공백 ID 포함) |
| Etc | 5238 | 완전 일치 |
| Install | 3851 | 완전 일치 |
| Pet | 614 | 완전 일치 |
| Special | 1224 | 완전 일치 |
| 합계 | **32843** | 6/6 탭 완전 일치 |

회귀 테스트는 `crates/wz-cli/tests/fixtures/db2_item_tabs.expected.json`의
행 수 + SHA-256으로 32,843행 전체를 고정한다
(`commands::db2::item_tab_tests::db2_item_tabs_match_csharp`).

## 데이터 부재 전수 스캔

`wz parity-scan Data` 실행 결과(2026-11-06, 실제 클라이언트 데이터):

```
Skill: 7055 skill nodes, 0 common nodes, 3 level nodes
WorldMap: 168 images
WorldMap node QuestLimit/Fog: 0
Familiar files: 0
BIN files: 0
weather: 원본 C# 소스에 weather 구현 없음
```

- Skill `common`이 0이라 `SummaryParser`의 수치 치환 경로는 검증할 데이터가
  없다(resolver 실패 경로 20,629행은 일치).
- WorldMap `QuestLimit`/`Fog` 노드가 없다.
- Familiar(`Character/Familiar`, `Etc/FamiliarInfo.img`)와 `.BIN` 파일이 없다.
- weather는 원본 `WzComparerR2`/`Common`/`WzLib` 소스에 등장하지 않는다.

## Gear 스탯 문자열 (`ItemStringHelper.GetGearPropString`)

`wz-avatar::gear_prop_line`을 원본 switch(signFlag=0) 그대로 옮기고,
실제 Character WZ의 `info` 정수/문자열 스탯을 전수 비교했다. C#은
`reqLevel`/`tuc`/`incACC`/`incEVA`/`incMDD`를 주석 처리해 null을 돌려주므로
Rust도 동일하게 null이며, 툴팁 표시용은 `tooltip_stat_line`이 담당한다.

| 카테고리 | 고유 (key,value) 쌍 | 결과 |
|---|---:|---|
| Coat | 228 | 완전 일치 |
| Weapon | 1262 | 완전 일치 |
| Cap | 965 | 완전 일치 |
| Accessory | 1576 | 완전 일치 |
| Face | 4 | 완전 일치 |
| Ring | 978 | 완전 일치 |
| TamingMob | 89 | 완전 일치 |
| 합계 | **5102** | 7/7 완전 일치 |

`wz gear-props <character.wz> --json`으로 출력하며, 회귀 테스트는
`crates/wz-cli/tests/fixtures/gear_props.expected.json`의 쌍 수 + SHA-256으로
고정한다 (`commands::db2::gear_props_tests::gear_props_match_csharp`).

## OpenAPI 오프라인 helpers (`NexonOpenAPI.Utils`)

Nexon API 키/HTTP 없이 검증 가능한 부분을 `crates/wz-openapi`로 옮겼다.

| 함수 | 설명 | C# 비교 |
|---|---|---|
| `decrypt` | `'A'` 오프셋 니블 문자열 → AES-128-CBC(패딩 없음) 복호화 | 16/32/64바이트 벡터 hex 완전 일치 |
| `check_ver` | `pack[len - len/16 - 1]` | 동일 |
| `get_item_id` | `CharTable` 8행 매핑, 8자 초과는 예외 → `None` | 동일 (예외 케이스 포함) |

fixture: `crates/wz-openapi/tests/openapi_vectors.json`,
테스트: `crates/wz-openapi/tests/csharp_parity.rs`.
C# 하네스: `tools/csharp-worldmap ... -- openapi <text>`.

HTTP 기반 캐릭터/아바타 조회는 API 키가 필요해 대상에서 제외한다.

## ItemTooltip 6탭 전수 비교

`wz db2-item-tab-tooltips <Data> <dir>`로 Item 6탭 모든 아이템의
name/desc/attributes를 만들고, C# `itemtooltips` 모드(같은 LoadItem 순회 +
`GetItemAttributeString`)와 비교했다.

| 탭 | 행 수 | 결과 |
|---|---:|---|
| Cash | 3539 | 완전 일치 |
| Consume | 18377 | 완전 일치 |
| Etc | 5238 | 완전 일치 |
| Install | 3851 | 완전 일치 |
| Pet | 614 | 완전 일치 |
| Special | 1224 | 완전 일치 |
| 합계 | **32843** | 6/6 완전 일치 |

`sharableOnce`는 `"월드 내 나의 캐릭터 간 1회 이동 가능\n(이동 후 교환불가)"`,
`accountSharableAfterExchange`는
`"1회 교환 가능\n(거래 후 월드 내 나의 캐릭터 간 이동만 가능)"`로 개행 위치까지
원본과 같다. 회귀 테스트는
`crates/wz-cli/tests/fixtures/db2_item_tab_tooltips.expected.json`의 행 수 +
SHA-256으로 고정한다 (`db2_item_tab_tooltips_match_csharp`).

## Network 오프라인 (`wz-network`)

| 요소 | 원본 | 검증 |
|---|---|---|
| RC4 스트림 | `RC4CryptoTransform` | C# 실행 결과와 12개 (key 길이 8/16/32 × 데이터 1/8/17/64B) 벡터 완전 일치 |
| 프레임 | `WcClient.EncodePack` (uint16 LE + UTF-8 JSON) | 인코딩/부분 수신/초과 길이 자체 테스트 |

fixture: `crates/wz-network/tests/rc4_vectors.json`,
테스트: `crates/wz-network/tests/csharp_parity.rs`,
C# 하네스: `tools/csharp-worldmap ... -- networkrc4 <Network.dll> <keyhex> <datahex>`.

TCP 연결, 재접속, 로그인 상태 머신은 서버가 필요해 제외한다.

## CharaSimControl 텍스트 헬퍼 (`ItemStringHelper`)

GDI 없이 호출 가능한 순수 텍스트 함수를 포팅하고 C# 실행 결과와 비교했다.

| 함수 | 입력 범위 | 결과 |
|---|---|---|
| `GetJobName` | 0..=60000 전 코드 | 417개 매핑 완전 일치 |
| `GetFifthJobName` | skill 9종 × jobId 22종 = 198 | 완전 일치 |
| `GetItemCoreSpecString` | 17종 × value 4종 × desc 6종 = 408 | 완전 일치 (받침 판정 포함) |

fixture: `crates/wz-avatar/tests/job_names.json`,
`crates/wz-avatar/tests/fifth_job_names.json`,
`crates/wz-db/tests/core_specs.json`.
C# 하네스: `jobnames 60000`, `fifthjobnames`, `corespec`.

## AchievementTooltip (`AchievementTooltipRenderer`)

`wz-db::achievement`가 `Achievement.CreateFromNode`와 렌더러의 텍스트 라인
순서를 옮겼다.

- 이름/설명, score, difficulty(`difficulty` 노드가 있을 때만, 기본 `normal`),
  uiForm(`uiType`이 있을 때만, 기본 `basic`), block(기본 `none`)
- 기간: `yyyyMMddHHmmss` → `yyyy년 MM월 dd일 HH시 mm분` 두 개를 ` ~ `로 연결
- 미션(`uiForm`이 `mission`/`all`일 때), `카테고리: 대/소분류`,
  `선행 업적: 이름(00037)`, `업적창에 표시되지 않음`

C# `Achievement.CreateFromNode` + 렌더러 리터럴과 비교:
`AchievementData_000.wz` **1,579개** 전부 일치 (13개 필드 + lines).
fixture: `crates/wz-cli/tests/fixtures/achievements.expected.json` (행 수 +
SHA-256), 테스트: `achievements_match_csharp`.
`wz achievements <wz> [--json]`로 출력한다.

## WorldArchiveTooltip (`WorldArchiveTooltipRender`)

`wz-db::world_archive`가 렌더러의 텍스트 라인 구성을 옮겼다.

- `SplitLine` 구분자 6종(`\r\n`, `\\r\\n`, `\\r`, `\\n`, `\r`, `\n`)
- 몹: 월드 아카이브 설명 → `[몬스터북]` → 도감 설명
- NPC: 월드 아카이브 설명, 대사만 있으면 `(정보 없음)`

- NPC 대사: `NpcQuote.CreateFromNode`(n/f/w/d 0..99, `dialogue`/`dialog`,
  `bubble`), `#p/#o/#m/#t/#q/#i/#v/#y/#illu` 치환, 태그 제거, HashSet 중복 제거
  후 `\r\n` 연결 → `NPC 대사` + ` - ` 라인

C# `StringLinker.StringWorldArchiveMob/Npc` + `StringMonsterBook` +
`NpcQuote.CreateFromNode`을 사용한 하네스와 비교:
`String_000.wz` + `Etc_004.wz` **1,846개** 항목(NPC 대사 767개) 완전 일치.
fixture: `crates/wz-cli/tests/fixtures/world_archive.expected.json`,
테스트: `world_archive_matches_csharp`, CLI: `wz world-archive`.

## PluginBase `FindWz` 경로 조회

`MainForm.CharaSimLoader_WzFileFinding` + `Wz_Node.FindNodeByPath` 동작을
`wz-db::plugin_find`로 옮겼다.

- 경로를 `/` 또는 `\`로 분리, 첫 세그먼트를 `Wz_Type`으로 해석
- 등록된 타입 WZ의 루트에서 나머지 세그먼트를 순서대로 탐색
- 중간에 `.img`를 만나면 추출 후 내부로 계속 진행
- 결과: 이름/값 분류(`null`/`int:`/`string:`/`canvas`/`sound`)/자식 수

C# `Wz_Structure.WzNode.FindNodeByPath(true, ...)`와 비교:
Mob/Npc/Skill/Reactor/String **57개 경로** 완전 일치 (found/name/value/children).
fixture: `crates/wz-cli/tests/fixtures/findwz.expected.json`,
테스트: `findwz_matches_csharp`, CLI:
`wz find-wz --map Mob=<wz> ... -- <path>`.
플러그인 DLL 로딩/메뉴 주입은 WinForms 호스트가 필요해 제외한다.

참고: `CharaSimLoader`(아래 "CharaSimLoader 통합 적재")는 이 경로 검색을 쓰지
않는다. 열린 WZ 목록을 주입할 호스트가 없으므로 데이터 루트에서 그룹별 이미지
인덱스를 직접 만든다.

## Network 패킷 계약 직렬화 (`WcClient.EncodePack`)

Newtonsoft `TypeNameHandling.Objects` + `[JsonObject("id")]` +
`byte[]`→Base64 컨버터 조합을 그대로 재현했다. 원본
`WzComparerR2.Network/Contracts`의 `[JsonObject]` 타입 **17개**(패킷 16 +
`UserInfo`)를 모두 옮겼다.

| 계약 | `$type` | 필드 (C# 선언 순서) |
|---|---|---|
| `PackHeartBeat` | 0 | — |
| `PackCryptReq` | 1 | `Exponent`, `Modulus` (Base64) |
| `PackCryptResp` | 2 | `KeyEncryptedS2C`, `KeyEncryptedC2S` (Base64) |
| `PackLoginReq` | 3 | `WcID`, `NickName` |
| `PackLoginResp` | 4 | `SessionID` |
| `PackGetServerInfoReq` | 5 | — |
| `PackGetServerInfoResp` | 6 | `Version`, `StartTimeUTC`, `CurrentTimeUTC`, `UserCount` |
| `PackGetAllUsersReq` | 7 | — |
| `PackGetAllUsersResp` | 8 | `Users` (`UserInfo[]`, 원소마다 `$type":"8A"`) |
| `UserInfo` | 8A | `ClientType`, `SID`, `UID`, `NickName`, `LoginTimeUTC` |
| `PackSendChat` | 9 | `Message`(object), `Group` |
| `PackOnChat` | 10 | `FromID`, `Message`, `Group` |
| `PackOnServerMessage` | 11 | `Type`, `Message` |
| `PackCustomPackage` | 12 | `Target`, `ID`, `Package` |
| `PackOnCustomPackage` | 13 | `FromID`, `Package` |
| `PackOnUserUpdate` | 14 | `UpdateReason`, `UserInfo` |
| `PackUserProfileUpdateReq` | 15 | `NickName` |

C# 실행 결과와 비교한 항목:

- **25개 케이스**의 JSON 문자열과 `uint16 LE 길이 + UTF-8` 프레임 바이트가
  byte-for-byte 일치. null 문자열, 빈 배열, 정수/object `Message`,
  중첩 `UserInfo`의 `$type`, `DateTime` ISO 8601(`Z`/소수점) 포함.
- `JsonConvert.DeserializeObject` → 재직렬화 결과와도 일치(`decoded_json`).
- `ByteArrayConverter`: byte[] → Base64, Base64 → byte[] (빈 문자열/`null` 포함).
- `TypeNameBinder`: `[JsonObject]` id ↔ C# 타입 전체 이름 17개 표 일치.

fixture: `crates/wz-network/tests/contracts.json` (구 7케이스는
`packets.json`으로 유지), 테스트:
`crates/wz-network/tests/contracts_csharp_parity.rs`.
C# 하네스: `netcontracts <Network.dll>`. macOS에는
`System.Windows.Forms`가 없어 `WcClient` 정적 생성자의
`Assembly.GetCallingAssembly().GetTypes()`가 실패하므로, 하네스는 바인더
생성자 대신 생성자 미실행 객체에 17개 `[JsonObject]` 사전을 채우고
**원본 `TypeNameBinder`/`ByteArrayConverter` 메서드**로 `JsonConvert`를
실행한다.
CLI: `wz net-pack <계약> '<json>'` (인코드),
`wz net-pack --decode <프레임hex|json>` (디코드).

## NPC/Reactor 툴팁 텍스트

- `NpcTooltipRenderer`: `StringLinker.StringNpc.Name`, `ID:n`,
  `등장위치 :`, `Etc/NpcLocation.img/<id>` 자식마다
  ` <StringMap.Name>(<원본 mapID>)`, 위치가 없으면 ` 불명`
  - 맵 이름은 렌더러와 같이 `StringResult.Name`(=`street : mapName`)을 쓴다.
- `ReactorTooltipRenderer`: `info/viewName` → `info/name` → `info/info`,
  `action`, 0부터 연속된 숫자 자식 수(`ClipCount`),
  `이름: …`/`클립: n개`/`액션: …`

C# `StringLinker` + 동일 필드 추출 하네스와 비교:
`Npc_000.wz` + `Reactor_000` **12,629개**(NPC 12,188 + Reactor 441)
완전 일치. fixture: `crates/wz-cli/tests/fixtures/chara_tooltips.expected.json`,
테스트: `chara_tooltips_match_csharp`, CLI: `wz chara-tooltips`.

## DamageSkin 모델 (`DamageSkin.CreateFromNode`)

`DamageSkinTooltipRenderer`는 텍스트 라인이 없어(ID/샘플만 그린다) 모델 필드를
비교 대상으로 삼았다.

- `desc`, `extractID`, `sample` 존재, `customType`
- `effect`/레거시 `NoRed0`,`NoRed1`,`NoCri0`,`NoCri1`,`NoCustom`
  - 각 섹션의 숫자 키 집합(직접 UOL/PNG 또는 자식 중 첫 UOL/PNG)
  - `numberSpace`, `bottomFix`(>0), `dotSpace`
- 원본 switch가 무시하는 `NoBlue*`/`NoViolet*`/`NoProduction*` 섹션은 제외

`Etc_000.wz/DamageSkin.img` **402개**가 C# 추출과 완전 일치.
fixture: `crates/wz-cli/tests/fixtures/damage_skins.expected.json`,
테스트: `damage_skin_models_match_csharp`, CLI: `wz damage-skin-model`.

## Network TCP 프레이밍/로그인 상태 머신

`WzComparerR2.Network.WcClient`의 세션 흐름을 `wz-network::session`으로 옮겼다.

- 프레임: `uint16 LE 길이 + 본문`. RC4가 켜지면 **길이까지** 암호화
  (`CryptoStream`이 길이를 포함해 감싸는 원본과 동일).
- 상태: `Connected → CryptoRequested → Ready → LoginSent → LoggedIn`
- `handle_crypt_resp`: `$type=="2"` 확인 → Base64 키 복호화(주입된
  `KeyDecryptor`) → `Rc4` 두 방향 시작
- `send_login`/`handle_login_resp`: `$type 3/4`

검증:
- `crates/wz-network/tests/loopback.rs` — 실제 TCP 루프백에서 CryptReq →
  CryptResp → RC4 LoginReq → LoginResp 전 구간
- 같은 파일 `contracts_round_trip_over_tcp` — Login 후
  `PackGetAllUsersReq/Resp`, `PackGetServerInfoReq/Resp`, `PackSendChat` →
  `PackOnChat`, `PackUserProfileUpdateReq` → `PackOnUserUpdate`,
  `PackCustomPackage` → `PackOnCustomPackage`, 서버발
  `PackOnServerMessage`/`PackOnUserUpdate`를 실제 `ClientSession`으로 주고받는다.
- `wz net-loopback` 실행 출력:
```
state Connected
send PackCryptReq -> CryptoRequested
recv PackCryptResp: s2c="s2c-key" c2s="c2s-key" -> Ready
send PackLoginReq -> LoginSent
recv PackLoginResp -> LoggedIn
OK: login flow complete
```
- 패킷 바이트는 앞 절의 C# `EncodePack` 17계약 fixture와 일치하므로,
  루프백에서 사용하는 코덱은 C# 검증을 공유한다.
- RSA 복호화는 `KeyDecryptor`로 주입한다(원본은 `RSACryptoServiceProvider`).
- C# `WcClient`는 WinForms/PluginBase 의존으로 macOS에서 실행할 수 없어
  동일 하네스 비교 대신 루프백 검증을 사용했다.

## OpenAPI 아바타 코드 비트팩 (`AvatarCodeStructure`/`Utils.Unpack`)

- 구조 정의는 C# `AvatarCodeStructure.Structure`를 덤프해
  `crates/wz-openapi/src/avatar_structure.json`에 넣었다(v26–36, 39–41, 43, 44).
- `Utils.Unpack`을 그대로 구현: 최상위부터 `bits`만큼 LSB-first로 읽고,
  값이 0이 아니고 하위 항목이 있으면 `ExpandOffset` 위치에 삽입.
- 없는 버전 보정은 `UnpackedAvatarData` 생성자와 동일(최소/최대 클램프).

검증: 19개 버전 × {zeros, random 2048B} = **38케이스**에서 필드 수와
`name/bits/value` 목록 해시가 C# `Utils.Unpack`과 완전 일치.
fixture: `crates/wz-openapi/tests/avatar_vectors.json`,
테스트: `avatar_csharp_parity.rs`, CLI: `wz avatar-unpack <version> <packhex>`.

## `Map` 모델 (`Map.cs`, CharaSim)

`Map.CreateFromNode`의 전 필드를 `crates/wz-avatar/src/map_model.rs`로 옮겼다.
`wz-db`의 툴팁 전용 부분집합(`MapTooltipFields`)은 이 모델로 **대체**했고,
렌더러 문자열은 `MapModel::text`가 낸다.

- ID: `^(\d{9})\.img$`
- `info`: `mapMark`, `link`, `barrier`, `barrierArc`, `barrierAut`, `bgm`,
  `AFKmob/flyingMob`(몹 목록 선두)
- `link` 대상 이미지(`Map/Map/Map{link/1e8}/{link:d9}.img`, `findNode` 있을 때)
  — 없으면 자기 자신에서 `miniMap`/`life`/`portal`/`illuminantCluster`를 읽는다
- `miniMap`: `width`/`height`/`centerX`/`centerY` (+ 존재 여부)
- `Etc/MapObjectInfo.img/<id>`: `mob`/`npc` 목록 — 읽으면 `life`의 중복 추가를
  막는다(원본 그대로)
- `life`: `n`/`m` 목록과 미니맵 아이콘
  - NPC: `info/shop`/`miniMapType`(1/2/3)/`trunkPut`으로 type 1~4,
    `hide`(life 또는 NPC info)면 제외
  - 몹: `Mob/<id>.img/fly` 존재 시 `y`, 아니면 `cy`
- `portal`: `pt` 2/7(type 0/1), 10(type 2 = 자기 맵 또는 `tm=999999999`+`tn`,
  아니면 3), 8/11(type 3, `shownAtMinimap`일 때만)
- `illuminantCluster`: `start` 벡터

**전체** Map 이미지(10개 분할 WZ, **17,469개**)가 C# 하네스와 필드별 SHA-256
일치. `Map0_000.wz` 87개도 포함된다.
fixture: `crates/wz-avatar/tests/fixtures/map_models_expected.json`,
테스트: `crates/wz-avatar/tests/quest_map_models_parity.rs::map_models_match_csharp`,
C# 하네스: `mapmodels <Data> [<file> <image>]`, CLI: `wz map-model`.

### 툴팁 텍스트 (`MapTooltipRenderer`)

- `GetMapName`/`GetMapDesc`: `StringMap[id]`, 없으면 `StringMap[link]`
  - street/mapName은 없으면 `(null)`, 설명은 `mapDesc`
- 몹/NPC 이름: `StringMob`/`StringNpc`, 없으면 `(null)`
- 몹 레벨 접미사는 `Mob/<id>.img/info/level`이 필요하지만 이 클라이언트에는
  `level` 노드가 0개라 생략(양쪽 동일)

`Map0_000.wz` **87개**가 C# 하네스와 완전 일치.
fixture: `crates/wz-cli/tests/fixtures/map_tooltips.expected.json`,
테스트: `map_tooltips_match_csharp`, CLI: `wz map-tooltips`.

## `Quest` 모델 (`Quest.cs` + `QuestReward.cs`, CharaSim)

`Quest.CreateFromNode`/`QuestReward.CreateFromNode`/`CreateFromAct1Node`를
`crates/wz-avatar/src/quest.rs`로 옮겼다. `wz-db::quest_tooltip`의 텍스트
전용 부분집합(`QuestTooltip`)은 이 모델로 **대체**했고, 렌더러 줄 묶음은
`Quest::summary_lines`가 낸다.

- ID: `fromInfoNode` 또는 `^(\d+)\.img$`
- `QuestInfo`(UOL 해석): `name`, `0/1/2`, `blocked`, `reward`
  (`QuestReward.CreateFromNode` — exp/meso/item), `category`(`0|0` 기본,
  `|` 분해), `medalCategory`, `demandSummary`/`placeSummary`/`rewardSummary`/
  `summary`, `recommend`, `demand`
- `Check/0`: `npc`(→ `Npc` 모델), `lvmin`, `lvmax`
- `Check/1`: `mob`/`item`(`key = {mob|item}{tag}`, id/count), `npc`, `infoex`
  (`exVariable` 중복 제거, `cond > 0`)
- `Act/1`: `QuestReward.CreateFromAct1Node`(exp/money/pop/pettameness,
  성향 6종, item(id/count/prop/job/gender), sp)
- `recommend` → `demand`는 **Check/Act 이후**에 적용된다. `recommend/lvmin`
  노드가 없으면 Check/0 값을 유지하고, `lvmax`가 있으면 `LvLimit`을 세운다.
- `State`는 `0..=2` 클램프 (`Quest::set_state`).

`QuestData_000.wz` **18,964개**, 오류 0건이 C# 하네스와 필드별 SHA-256 일치.
fixture: `crates/wz-avatar/tests/fixtures/quest_models_expected.json`,
테스트: `quest_map_models_parity.rs::quest_models_match_csharp`,
C# 하네스: `questmodels <Data> [<file> <image>]`, CLI: `wz quest-model`.
`wz quest-tooltips` 회귀 fixture는 같은 모델에서 다시 캡처했다
(`questtooltipcanon`, `quest_tooltips.expected.json`).
렌더러의 태그 치환/줄바꿈/GDI 레이아웃은 범위 밖이다.

## PluginBase 파일 탐색/메타데이터

- `GetPluginFiles`: `Plugin/` 아래 `WzComparerR2.*.dll` 재귀 수집.
  macOS의 C# `Directory.GetFiles`와 동일하게 대소문자를 구분하지 않고
  매칭한다. fixture 트리(하위 2단계 포함)에서 4개 파일이 C#과 일치.
- `PluginEntry` 메타데이터 규칙:
  `Name=AssemblyTitle`, `Author=AssemblyCompany`,
  `FileVersion=InformationalVersion(비어있지 않을 때) 또는 AssemblyFileVersion`.
- **미구현**: 어셈블리 로드 후 `PluginEntry` 서브클래스 열거/생성
  (`PluginManager.LoadPlugin`)은 .NET 메타데이터(PE/CLI) 리더가 필요하다.
  `PluginContext` 메뉴 주입도 WinForms 호스트 의존이다.

CLI: `wz plugin-files <dir>`, C# 하네스: `pluginfiles <dir>`.

## ItemTooltip 추가 텍스트

- `spec/recipeValidDay > 0` → `( 제작 가능 기간 : N일 )`
- `spec/recipeUseCount > 0` → `( 제작 가능 횟수 : N회 )`
- `info/exp_minLev`+`exp_maxLev` → `Character.ExpToNextLevel` 합계로
  `총  경험치량 :N` / `잔여 경험치량:N` (+ `cantAccountSharable/tooltip`)
- 펫 명령어: `interact` + `String/PetDialog.img` → `[사용 가능한 명령어]`,
  `Lv. n 이상 : …`, Tip 2줄

검증: `Item/Consume` 레시피 라인 **827개**가 C# `ItemTooltipRender2`
문구와 완전 일치. `exp_minLev`/펫 `interact`는 데이터 0개로 규칙만 구현.
fixture: `crates/wz-cli/tests/fixtures/item_extras.expected.json`,
테스트: `item_recipe_lines_match_csharp`, CLI: `wz item-extras <Data> <dir>`.

## Network 하트비트/재접속

- 하트비트: `$type=="0"` 수신 시 같은 패킷을 즉시 회신하고 상위로 올리지 않음
  (원본 `OnPackReceived(PackHeartBeat) => Client.Send(pack)`).
- 재접속: `ReconnectingClient`가 EOF/오류 시 `Backoff` 지연 후 재연결.
  지연은 `initial * factor^attempt`를 `max`로 상한, `max_attempts` 초과 시 중단.
  `max_attempts == 0`이면 재접속 비활성(즉시 오류).
- 검증: `crates/wz-network/tests/reconnect.rs`
  - 하트비트 에코 후 서버가 연결을 끊으면 재접속해 다음 패킷 수신
  - 백오프 100/200/300/300ms 상한
  - 재접속 비활성 시 `NotConnected`
- CLI 데모 `wz net-reconnect`:
```
connected (attempts=0)
heartbeat echoed, then reconnect #1; packet={"$type":"4","SessionID":"after-reconnect"}
OK: heartbeat echo + reconnect
```

## ItemTooltip 캐시/기간 태그

`ItemTooltipRender2`의 다음 라인을 순서/문구 그대로 옮겼다.

- `cash`일 때: `noMoveToLocker`, `onlyCash`, `cashTradeBlock`, 그 외
  `tradeBlock==0`이고 501/502/516·5157/5158이 아니면 기본 교환 안내
- `flatRate` → `기간 정액제`, `noScroll` → 펫 주문서/작명 불가,
  `noRevive` → 생명의 물 불가
- `id/1000 == 5533` → 상자 미리보기 안내(선두 개행 포함)

`Item/Cash` **2,503개**가 C# 하네스와 완전 일치.
fixture: `crates/wz-cli/tests/fixtures/item_cash_lines.expected.json`,
테스트: `item_cash_lines_match_csharp`, CLI: `wz item-cash-lines <Data> Cash`.

## ItemTooltip desc_leftalign/pointCost/cant

- `StringItem["desc_leftalign"]` → `ReplaceDescTags`
  - `#t<id>...#` → `StringItem`/`StringEqp` 이름, 없으면 숫자
  - `#cosmetic_EULO#`는 `desc_leftalign` 1,359개 중 0개라 미구현
- `info/pointCost > 0` → `· N 포인트`
- `info/cantAccountSharable/tooltip` → 문자열 그대로

검증: Cash **91** + Consume **1,151** = 1,242개가 C# 하네스와 완전 일치.
fixture: `crates/wz-cli/tests/fixtures/item_text_extras.expected.json`,
테스트: `item_text_extras_match_csharp`,
CLI: `wz item-text-extras <Data> <dir> --string <String_000.wz>`.

## ItemTooltip 성향/tradeAvailable

- 성향 순서: 카리스마/통찰력/의지/손재주/감성/매력, 값 >0만 `, 이름 N`으로
  합쳐 `장착 시 1회에 한해 …의 경험치를 얻을 수 있습니다.(일일제한, 최대치
  초과 시 제외)` 한 줄
- `tradeAvailable` 1/2 → 카르마 안내 문자열을 원본처럼 `"#c"+…+"#"`로 감쌈

검증: Consume **26** + Install **23** = 49개가 C# 하네스와 완전 일치.
fixture: `crates/wz-cli/tests/fixtures/item_incline.expected.json`,
테스트: `item_incline_lines_match_csharp`, CLI: `wz item-incline <Data> <dir>`.

## PluginBase 어셈블리 메타데이터 (`LoadPlugin` 타입 열거)

`wz-db::dotnet_metadata`가 최소 PE/CLI 리더로 다음을 읽는다.

- PE 섹션/RVA 매핑, CLI 헤더, 메타데이터 스트림(`#~`, `#Strings`, `#Blob`)
- 45개 테이블 스키마와 coded index(태그 비트 고정)로 TypeDef/TypeRef/
  NestedClass/Assembly/CustomAttribute/MemberRef 파싱
- 어셈블리 이름/버전, `AssemblyTitle/Company/InformationalVersion/FileVersion`
- public(중첩 public 포함) 타입의 이름, 기반 타입, abstract 여부
- `PluginEntry` 서브클래스(비추상) 판별

검증: fixture 어셈블리(`WzComparerR2.FixturePlugin.dll`)에서 C#
`Assembly.GetExportedTypes()` + 속성 결과와 **완전 일치**
(`Fixture.AlphaPlugin`, `Fixture.DerivedPlugin`, abstract/internal 제외).
fixture: `crates/wz-db/tests/fixtures/plugin_*.json|dll`,
테스트: `plugin_metadata_parity.rs`, CLI: `wz plugin-metadata <dll>`.
인스턴스화/메뉴 주입은 WinForms 의존으로 미구현.

## ItemTooltip 레시피 사용 제한조건

- `spec/recipe`(단일 값/자식 목록)가 있을 때
  - `reqSkill` 없으면 `recipe/10000*10000`
  - `reqSkillLevel` 없으면 1
  - `StringSkill` 이름, `장비제작`/`장신구제작`은 띄어쓰기 보정
  - `< 사용 제한조건 >`, `· {이름} {레벨}레벨 이상`

`Item/Consume` **1,039개**가 C# 하네스와 완전 일치.
fixture: `crates/wz-cli/tests/fixtures/item_recipe_req.expected.json`,
테스트: `item_recipe_requirements_match_csharp`,
CLI: `wz item-recipe-req <Data> Consume --string <String_000.wz>`.

## ItemTooltip 사용기간 (`consumableFrom`/`endUseDate`)

- `info/consumableFrom` → `yyyy년 M월 d일 HH시 mm분부터 사용가능`
- `info/endUseDate` → `yyyy년 M월 d일 HH시 mm분까지 사용가능`
- 두 값이 모두 있으면 각각 한 줄씩(선두 개행 없이 라인 단위로 비교)
- `timeLimited`/`life`는 원본이 `DateTime.Now` 기준 7일/만료일을 쓰므로
  결정적 비교 대상에서 제외

검증: Consume **418** + Cash **19** + Install **2** + Etc **10** = 449개가
C# 하네스와 완전 일치.
fixture: `crates/wz-cli/tests/fixtures/item_expire.expected.json`,
테스트: `item_expire_lines_match_csharp`,
CLI: `wz item-expire <Data> <dir>`.

데이터 주의: `consumableFrom`/`endUseDate` 값 중 **72개가 12자리 미만**
(`yyyyMMddHH` 10자리)이다. 원본 `ItemTooltipRender2`는 길이 검증 없이
`Substring(0, 4)`…를 호출하므로 이런 아이템은 원본에서도 예외가 난다.
Rust는 유효한 12자리 이상 숫자만 포맷하고, C# 하네스도 같은 가드를 두어
비교 가능한 450개 필드(449행)로 맞췄다.

## Common/Controls + Animation 순수 로직 (`wz-db::common_controls`)

원본 `FrameAnimator`/`AnimationRecoder`/`AnimationControl` 타입은
`Microsoft.Xna.Framework`/SharpDX(`Texture2D`, `GraphicsDevice`)에 묶여 있어
macOS에서 어셈블리 타입 로드가 실패한다(하네스에서 `GetTypes()` →
`ReflectionTypeLoadException`, `Could not load file or assembly
'SharpDX.Direct2D1'`). 따라서 아래는 원본 소스의 **메서드 본문을 그대로 옮긴
C# 참조 구현**을 하네스에서 컴파일해 기준값으로 썼다.

| 원본 | Rust | 규칙 |
|---|---|---|
| `FrameAnimator.CreateTimeline` | `create_timeline` | `0`으로 시작하는 지연 누적 |
| `FrameAnimator.GetProcessFromTimeline` | `get_process_from_timeline` | `Array.BinarySearch`, 미발견 시 `~index-1`과 구간 비율 |
| `AnimationRecoder.GetGifTimeLine` | `gif_timeline` | animated는 `preferred`로 분할 후 나머지를 직전 항목에 합산, 비animated는 `max`로 분할(없으면 원본 길이) |
| `AnimationRecoder.GetMaxLength` | `max_length` | 구간 끝 최댓값, 비면 0 |
| `AnimationControl.AddItem` | `add_item_times` | `(start, max(length,end)+start)` |
| `AnimationControl.GetPlayingAni` | `playing_indices` | `max==0`이면 전체, 아니면 `start<=t<end` |
| `AnimationControl.UpdateTimeOffset` | `update_time_offset` | 10ms 격자 반올림, `[0, (max-interval)/10*10]` 클램프 |
| `AnimationControl.Update` | `should_reset` | `cur > max - margin` |
| `AnimationControl.GlobalScale` | `clamp_scale` | `MathHelper.Clamp(v, 0.1, 10)` |

검증: 위 표의 경계/중복/음수 케이스 **160개**(7 + 30 + 90 + 6 + 4 + 5 + 5
+ 8 + 5)가 참조 구현과 완전 일치.
fixture: `crates/wz-db/tests/fixtures/anim_timeline.json`,
테스트: `crates/wz-db/tests/common_controls_parity.rs`,
C# 하네스: `tools/csharp-worldmap ... -- animtimeline`.

구현 불가로 남긴 부분: `GraphicsDeviceService`, `GraphicsDeviceControl`,
`SpriteBatchEx` 배치, 마우스 드래그 컨텍스트, `Timer`/`Stopwatch` 실시간 루프,
`AnimationRecoder` 렌더 타깃·GIF/PNG 인코딩, `AlphaForm`(WinForms 레이어드
윈도우). 모두 장치/윈도우 핸들 의존이다.

## 애니메이션 프레임 데이터 (`wz-db::animation`)

원본 `Common/Animation/Frame.cs`, `FrameAnimationData.cs`,
`MultiFrameAnimationData.cs` 의 **비-GPU(`loadTexture=false`) 경로**를 옮겼다.
텍스처 생성/GPU 업로드는 범위 밖이고, PNG 디스크립터·origin·z·delay·alpha·
`lt`/`rb`·링크/UOL 해석·바운드만 다룬다.

| 원본 | Rust | 규칙 |
|---|---|---|
| `Frame.CreateFromNode` (UOL 루프) | `animation::Frame::create_from_node` | UOL 체인을 끝까지 풀고, 끝이 `Wz_Png` 가 아니면 `None` |
| `Wz_NodeExtension2.GetLinkedSourceNode` | `linked_source_node` | `source` → `_outlink` 는 전역 조회, `_inlink` 는 **현재 이미지 안** 조회. 링크 결과가 PNG 가 아니면 자기 PNG 로 폴백 |
| `Frame` 필드 | `Frame` | `origin`/`z`/`delay`(`abs`, 0→120)/`a0`/`a1`/`lt`/`rb`/`pages`/`page`/`blend` |
| `Frame.Rectangle` | `Frame::rectangle` | `(-origin, png.width, png.height)` |
| `FrameAnimationData.CreateFromNode` | `FrameAnimationData::create_from_node` | 기본은 자식 `0`,`1`,… 만, 옵션은 모든 자식. 프레임이 0개면 `None` |
| `FrameAnimationData.CreateFromPngNode` | `create_from_png_node` | 단일 프레임 |
| `FrameAnimationData.GetBound` | `get_bound` | `Rectangle.Union` 누적 |
| `MultiFrameAnimationData.CreateFromNode` | `MultiFrameAnimationData::create_from_node` | 인덱스별 `delay` 를 모든 애니메이션 프레임에 적용, 첫 인덱스가 이름 집합을 정하고 이후 새 이름/불일치는 `None` |
| `MultiFrameAnimationData.CreateListFromNode` | `create_list_from_node` | 각 인덱스의 직접 PNG 자식 이름만 |
| `MultiFrameAnimationData.GetBound` | `get_bound(name)` | 이름별 바운드 |
| `FrameAnimator.CreateTimeline`/`GetProcessFromTimeline` | `common_controls` + `frame_animator` | 기존 구현 재사용, `FrameAnimatorState` 가 update/reset/key frame 까지 |
| `ApplyFlip`/`ApplyRotation` | `wz-avatar::frame_bake` | 이미 구현된 CPU 베이킹 재사용 (아래 절) |

### 원본과 다른 점 (의도)

- `Frame.Rectangle` 은 원본에서 `Texture` 가 없으면 `Rectangle.Empty` 다.
  `loadTexture=false` 로는 바운드를 검증할 수 없으므로, Rust와 C# 하네스 모두
  **GPU 경로가 만들 논리 사각형**(`-origin`, PNG width/height)을 기록한다.
- `blend` 는 `Frame` 필드에 있으나 원본 `Common/Animation/Frame.cs` 는 읽지
  않는다(`MapRender.ResourceLoader.LoadFrame` 만 읽음). 기본은 `false` 이고
  `FrameAnimationOptions::read_blend` 로 켤 수 있다.
- UOL 순환은 원본에서 무한 루프다. 여기서는 방문 집합으로 `None` 을 낸다.

### 검증

C# 원본 `Frame.CreateFromNode(..., loadTexture:false)` 는 `GraphicsDevice` 를
쓰지 않지만, **메서드 본문의 `png.ToTexture` 호출** 때문에 macOS JIT 이
`SharpDX.DXGI` 를 찾다 `FileNotFoundException` 으로 실패한다. 그래서 하네스
(`tools/csharp-worldmap/FrameDataReference.cs`)는 원본 세 메서드 본문을 그대로
옮기고 텍스처 생성 호출만 제거한 참조 구현을 쓴다(원본 소스 위치를 파일에 명시).

- 실제 데이터: `Character/00002000.img`(`_outlink` → `_Canvas`), `Mob/_Canvas`,
  `Effect` 3개 아카이브.
- **1,068 프레임 + 260 애니메이션 프레임 + 459 멀티 애니메이션 프레임**의
  PNG 디스크립터(width/height/format/scale/pages/unknown1/data_len), origin,
  z, delay, a0/a1, blend, lt/rb, rect, bound, timeline/length/key frame 전 필드 일치.
- 합성 단위 테스트가 `_inlink`(같은 이미지 안 조회), `source`/`_outlink`(전역
  조회), 링크 대상이 PNG 가 아닐 때 자기 PNG 폴백, 멀티 애니메이션 이름 불일치
  시 `None` 을 고정한다.
- fixture: `crates/wz-db/tests/fixtures/frame_data_cases.json` +
  `frame_data_expected.json`, 테스트: `crates/wz-db/tests/frame_data_parity.rs`,
  C#: `-- framedata <Data> frame_data_cases.json`.

남는 한계: `MergeAnimationData`/`CreateRectData`/`CreateCircleData`/
`CreatePolygonData`/`ApplyMovement` 는 `RenderTarget2D`·`SpriteBatch` 로
텍스처를 굽는다. `FrameAnimator`/`MultiFrameAnimator`/`AnimationControl` 의
실시간 루프·마우스 드래그·GIF 인코딩도 Device/Window 의존이라 `wz-gui` 범위다.

## DB2 Map 탭 3분할 + 링크 미니맵

원본 `LoadMap(Part)`는 `Map/Map` 아래 디렉터리를 파티션별로 고르고, 1패스에서
행을 만든 뒤 2패스에서 `info/link` 대상의 `miniMap/canvas`로 아이콘을 보완한다.

| 탭 | 대상 디렉터리 | 행 수 | 미니맵 보유 |
|---|---|---:|---:|
| 17 `Map1` | Map0–Map3 | 4,382 | 3,847 |
| 18 `Map2` | Map4–Map8 | 1,946 | 1,838 |
| 19 `Map3` | Map9 | 11,141 | 9,684 |
| 합계 | | **17,469** | 15,369 |

- 링크 해석은 원본과 같이 `"Map" + LeftStr(link,1)` 디렉터리일 때만 채택한다.
- 자체 캔버스가 없고 링크가 있는 행 4,197개 중 **3,309개**가 2차 패스로만
  미니맵을 얻는다. 단일 파일만 처리하던 기존 구현이 놓치던 부분이다.
- 이 클라이언트에 `Map7` 디렉터리는 비어 있다(파일 0개) — 빈 파티션도 처리.

fixture: `crates/wz-cli/tests/fixtures/db2_map_parts.expected.json`,
테스트: `db2_map_parts_match_csharp`,
CLI: `wz db2-map-part <Data> <part> --string <String_000.wz>`.

## DB2 Mob 탭 3분할

원본 `LoadMob(Part)`는 `String/Mob.img`를 순회하며 `Mob/<id>.img` 존재와
선행 숫자를 검사한다(탭20: 8·9 제외, 탭21: 8, 탭22: 9).

| 탭 | 필터 | 행 수 |
|---|---|---:|
| 20 `Mob` | 선행 숫자 ≠ 8,9 | 742 |
| 21 `Mob001` | 선행 숫자 = 8 | 1,160 |
| 22 `Mob2` | 선행 숫자 = 9 | 1,585 |
| 합계 | | **3,487** |

`id/name/stand/fly/move/hit/die/thumbnail/link` 9필드가 C#과 완전 일치.
이 데이터에서 `info/link`는 0개다(정보 노드 자체가 3,524 이미지 중 227개).

fixture: `crates/wz-cli/tests/fixtures/db2_mob_parts.expected.json`,
테스트: `db2_mob_parts_match_csharp`,
CLI: `wz db2-mob-part <Data> <part> --string <String_000.wz>`.

## Skill 툴팁 헤더 (`SkillTooltipRender2.RenderSkill`)

`wz-db::skill_tooltip`이 `Skill.CreateFromNode`의 관련 필드와 렌더러의 헤더
줄을 옮겼다.

- 이름: `StringLinker.StringSkill[id].Name`, 없으면 `(null)`
- `[최대 레벨 : N]` — `hyperStat != 0`
- `[마스터 레벨 : N]` — `hyperStat == 0` 이고 `PreBBSkill == false`
- `PreBBSkill` = `level` 자식이 1개 이상 (`levelCommon.Count > 0`)
- `MaxLevel` = `PreBBSkill` 이면 연속된 `level/1..n` 개수, 아니면
  `common/maxLevel`(없으면 0)
- `reqLev` / `req/level`, `req/reqAmount`, `req/<스킬ID>` 요구 레벨

검증: `Skill` 전체 **7,055개**가 C# 하네스와 9필드 + 줄 순서 완전 일치.
`desc`는 원문 그대로 비교했고, 렌더러의 `SummaryParser` 변환은 기존
`skill_summary` 슬라이스(20,629행)에서 이미 C#과 일치한다.

데이터 현황(같은 스캔): 7,055 스킬 중 `level` 3, `common` 0, `req` 0,
`reqLev` 0 → 7,052개가 `[마스터 레벨 : 0]`, 3개는 헤더 줄이 없다.

fixture: `crates/wz-cli/tests/fixtures/skill_tooltips.expected.json`,
테스트: `skill_tooltips_match_csharp`,
CLI: `wz skill-tooltips <Data> --string <String_000.wz>`,
C#: `-- skilltooltips <Data> <String_000.wz>`.

## LuaConsole 샌드박스 (`LuaSandbox.InitLuaEnv`)

원본 `LuaSandbox`는 NLua(Lua 5.1 + CLR 브리지)와 WinForms
(`Application.StartupPath`, `FrmConsole`)에 묶여 macOS에서 실행할 수 없다.
이식 가능한 결정적 부분을 `crates/wz-lua`(mlua, vendored Lua 5.4)로 옮겼다.

| 원본 | Rust | 비고 |
|---|---|---|
| `package.path` 구성(스크립트→플러그인→WCR2→현재, `Distinct`) | `package_path_entries`/`package_path` | 5조합 C# 참조 구현과 일치 |
| `lua["env"] = Env` | `Sandbox::init(env, ...)` | JSON → Lua 테이블 |
| `each(userData)` (IEnumerable) | Lua 배열 테이블용 `each` | CLR이 없어 테이블을 받는다 |
| `DoString` | `Sandbox::do_string` | 반환값/오류 전파 |
| `DoStringAsync` 취소 훅 | 미구현 | Lua debug hook + CancellationToken |

검증(실제 실행):
- `crates/wz-lua/tests/sandbox_parity.rs` 5종 — `package.path` 5조합,
  `require`가 스크립트 폴더의 `lua/<mod>/init.lua`·`<mod>.lua`에서 해석,
  다중 반환값, 런타임 오류 전파, non-table `each`가 0개 값을 돌려주는 계약.
- `crates/wz-lua/src/lib.rs` 단위 테스트 4종.
- CLI `wz lua-run <script>` 로 `env`/`each`/`require` 데모 실행 확인.

C# 대조:
- `package.path` — 원본 path 구성 블록을 그대로 옮긴 참조 구현
  (`-- luapath ...`).
- **CLR 브리지 — 실제 NLua 실행**. `NLua 1.7.5`가 macOS arm64에서 동작함을
  확인해(네이티브 Lua 포함), `LuaSandbox.InitLuaEnv`의 프렐류드를 **원문
  그대로** 돌렸다. `luanet.import_type('System.Collections.IEnumerable')` +
  `get_method_bysig` + `each()`가 CLR `IEnumerable`을 순회하는지 6케이스로
  기록했다 (`-- luaclr`).

| 케이스 | `select('#', each(x))` | 순회 결과 |
|---|---|---|
| `List<int>{10,20,30}` | 1 | `1=10;2=20;3=30;` |
| `List<string>{"가","나"}` | 1 | `1=가;2=나;` |
| `int[]{1,2,3}` | 1 | `1=1;2=2;3=3;` |
| 빈 `List<int>` | 1 | `` |
| Lua 테이블 `{1,2,3}` | 0 | 오류(반복자 없음) |
| `nil` | 0 | 오류(반복자 없음) |

Rust `wz-lua`는 같은 관찰 계약을 Lua **userdata**로 구현해(`each`는
`type()=='userdata'`일 때만 반복자 반환) 위 6케이스가 완전 일치한다
(`crates/wz-lua/tests/lua_clr_parity.rs`, fixture `lua_clr.json`).

주의(의도적 차이): 원본은 `env`도 CLR 객체(userdata)라 `type(env)`가
`userdata`지만, Rust는 JSON을 Lua 테이블로 넣어 `table`이다. `env.tag` 같은
필드 접근 결과는 동일하다.

여전히 재현하지 않는 것: `RegisterLuaDelegateType`, WinForms
콘솔/에디터(`FrmConsole`, `FrmLuaEditor`), 문법 강조
(`AppSyntaxModeProvider`).

## ItemTooltip `#cosmetic_EULO#`

원본 `ItemTooltipRender2.ReplaceDescTags`는 `desc`에 이 태그가 있으면 코스메틱
ID로 이름/성별/조사를 만들어 치환한다.

- `Gear.GetGearType` — 특수 코드 구간(1098/1099/1212…, 135xx, 119xx, 179x,
  172xx Astra 보조무기 표)을 그대로 옮김
- `Gear.IsSubWeapon`, `Gear.GetGender`, `Gear.GetCosmeticGender`
- 이름: `StringLinker.StringEqp[cosmetic]`, 없으면 `(null)`
- 조사: **치환 문자열 전체**(성별 접미어 포함)의 마지막 한글 음절 종성으로
  `으로`/`로` 결정 → `(남)`/`(여)`가 붙으면 받침이 있어 `으로`
- `AvatarCanvas.HairColor` 8색(검은/빨간/주황/노란/초록/파란/보라/갈색) 접두어 제거

검증: `desc`에 태그가 있는 **1,133개 아이템**이 C#(실제 `Gear.GetGender` 호출)
결과와 `gender/eqp_name/replacement/replaced`까지 완전 일치.
fixture: `crates/wz-cli/tests/fixtures/item_cosmetic_eulo.expected.json`,
테스트: `item_cosmetic_eulo_matches_csharp`,
CLI: `wz item-cosmetic-eulo <Data> --string <String_000.wz>`,
C#: `-- itemcosmetic <Data> <String_000.wz>`.

## `Gear.CreateFromNode` 모델 + 순수 helper (`Gear.cs`)

`WzComparerR2.CharaSim.Gear` 전체 필드를 `crates/wz-avatar/src/gear.rs` 로 옮겼다.
`GearLevelInfo`/`GearSealedInfo`/`Addition`/`Potential`(`wz-db::potential::PotentialOption`)/
`AstraSubWeaponInfo`/`GearPropType` 는 기존 구현을 재사용한다.

- 모델: `Grade`/`AdditionGrade`/`State`/`Options`/`AdditionalOptions`/`AlienStoneSlot`/
  `LimitedLabel`/`Star`/`ScrollUp`/`Hammer`/`HasTuc`/`PlatinumHammer`/`CanPotential`/
  `EpicHs`/`SpecificTargetDesc`/`ToolTIpPreview`/`IllusionRingPreview`/`FixLevel`/
  `Levels`/`Seals`/`Additions`/`AdditionHideDesc`/`Props`/`VariableStat`/
  `AbilityTimeLimited`/`ReqSpecJobs`/`StandardProps` + 아이콘 3종 + `diff`.
- `CreateFromNode` 순서: `icon`/`iconRaw`/`sample`/`toolTipPreview` → `addition` →
  `option` → `level` → `sealed` → `variableStat` → `abilityTimeLimited` →
  `onlyUpgrade` → `epic` → `gatherTool` → `reqSpecJobs` → `limitedLabel*` →
  `specificTarget*` → default. 이후 `tuc`/`CanPotential`, `fixedGrade`→`Grade`,
  기본 요구조건 6종, 악마 방패 `incMMP`→`incMDF`, 컷 횟수, `StandardProps`,
  한시 속성 반영, face/hair/head 아이콘 교체, icon↔iconRaw 대체, 환영 반지 미리보기.
- helper: `GetMaxStar`/`GetGenesisSkillList`/`GetAstraIndex`/`IsGenesisWeapon`/
  `IsFace`/`IsHair`/`IsCosmetic`/`IsCashWeapon`/`IsEmblem`/`IsArmor`/`IsAccessory`/
  `IsTamingMob`/`IsEnhanceable`/`CanEnhanceBonusStat`/`CanCustomIllust`/`CanPrism`/
  `IsMechanicGear`/`IsDragonGear`/`SpecialCanPotential`/`IsEpicPropType`/
  `IsV5SupportPropType`/`GetPropTypeWeight`/`Compare`(`diff`).
- `GetGearType`/`GetGender`/`GetCosmeticGender`/`IsSubWeapon` 는 기존
  `wz-db::cosmetic_eulo` 를 재사용한다. **Astra 보조무기 표가 원본과 달랐던 것을
  수정**했다 (예: index 0 → `135220`, 26/32 → `1099`). 0..2,000,000 전 코드 해시로 확인.
- 원본 `findNode` 는 `GearDeps`(ItemOption.img / KarmaScissor_WZ2.img / 0380.img)로
  대체했다. `source`/`_outlink` 아이콘 링크는 지원하지 않는다 (실데이터 해당 없음).

검증:
- C# `gearfx`: Character 22개 카테고리(Afterimage·`_Canvas` 제외) **41,120개** 장비를
  전부 파싱(오류 0). 파일별 수 + 모델 서명 SHA-256 일치.
- C# `gearfx`: 카테고리별 1개(22) + 기능 샘플 46행의 전 필드 JSON 일치.
- C# `gearhelpers`: `GetGearType`/`GetGender`/`GetCosmeticGender` 0..2,000,000
  SHA-256 + enum/`starData`/`AstraSubweaponTable` 완전 일치.
- fixture: `crates/wz-avatar/tests/fixtures/gear_models_expected.json`,
  `gear_helpers_expected.json`
- 테스트: `crates/wz-avatar/tests/gear_models_parity.rs`
- CLI: `wz gear-model <wz> [--image NAME] [--limit N]`
- C#: `-- gearfx <Data>`, `-- gearmodels <Data> <file> <image>`,
  `-- gearhelpers <max>`

## CharacterStatus / CharaEquip / Character

- 원본: `WzComparerR2/CharaSim/CharacterStatus.cs`, `CharaEquip.cs`,
  `Character.cs`, `CharaProp.cs`. GDI(BitmapOrigin) 의존은 없다.
- Rust: `wz-avatar::character_status`, `chara_equip`, `character`.
  `Character.Version`(static)은 인스턴스 필드로 바꿨고, 전역
  `CharaSimLoader.LoadedSetItems` 대신 `&mut [SetItem]` 을 받는다.
- `ItemSlots` 는 `ItemBase` 대신 `Gear` 만 담는다. 아이콘은 `Gear` 의
  `BitmapOriginRef`(PNG 존재/크기/origin)로만 남는다.
- C# 오라클은 **소스 복사본**을 쓴다. 배포 바이너리
  (`release_seotbeo_m26102401`)의 `Character.UpdateProps` 는 소스보다
  오래된 `addProp` 집합(incAllStat/incMHP/incPAD 등 누락)을 담고 있어
  `tools/csharp-worldmap/CharaRef/*.cs` 로 원본 소스를 그대로 컴파일한다
  (namespace 만 `CharaRef`).
- 검증:
  - `charstatus`: 합성 `Gear`/`SetItem` 12 시나리오(기본 생성자, Bigbang/Chaos
    공식, 세트 효과, ChangeGear 체인, 요구치 실패/자동 비활성, onlyEquip,
    캐시 슬롯, totalMax 클램프, Addition 8종, 리셋되지 않는 `CharaProp`) +
    `CalcAttack` 288케이스(무기 24종 × 스탯 6조합 × 버전 2, **double 비트**) +
    `ExpToNextLevel` 0..300 + `CheckJobReq` 72케이스.
  - `charequip`: `GetGearSlot` 18,387조합(0..=2000 + enum 경계 41값 ×
    index -1..7), `GetEmptySlotIndex` 11, `AddGear` 39.
  - `character`: 실제 WZ 장비 6 시나리오 — 15부위 착용, 실제 세트 352
    5부위 효과, 레벨 미달 비활성, coat/longcoat/pants 충돌, Option/Addition이
    있는 실제 장비, Chaos 공식.
  - fixture: `charstatus_cases/expected.json`, `charequip_cases/expected.json`,
    `character_cases/expected.json`;
    테스트: `crates/wz-avatar/tests/character_parity.rs`.
  - CLI: `wz character <Data> --job J --level L --version bigbang|chaos --eq ID...`
    (JSON은 `--json`), `wz chara-equip --gear-type 111 --index 3 [--range N]`.

원본 버그/관측 차이는 `docs/known-bugs.md` 의 "CharaSim 패리티 고정" 절에
정리했다. 특히 `shield` 슬롯 `-1`, 도달 불가능한 `pants` 분기, 충돌 장비를
슬롯에서 지우지 않는 동작은 **C# 과의 대조를 위해 그대로 재현**했다.

남는 것: GDI `Bitmap` 픽셀(의도된 차이)과 위에 적은 `findNode` 대체.

## 특수 스킬 반지 (`GearTooltipRender22`, seotbeo `712e107`, #226)

- `special_skill_ring`·`special_skill_ring_line`·`special_skill_ring_tags`·`gear_body_lines`
  (`crates/wz-avatar/src/gear_tooltip.rs`). `info/activeSkillRing > 0` 이면 액티브,
  아니고 `info/passiveSkillRing > 0` 이면 패시브. 툴팁 맨 앞에 `반지 종류 : {종류} 특수 스킬 반지`,
  능력치 줄 뒤에 `아이템 그룹 내 중복 장착 불가 (특수 스킬 반지)` / `{종류} 특수 스킬 반지 중복 장착 불가`.
- `build_gear_tooltip_full` 과 `wz-app` `tooltip.image`(장비) 가 이 줄을 쓴다. GUI 인스펙터는
  분할 WZ(`Character/Ring/*.wz`)에서 장비를 다시 찾으면 `build_gear_tooltip_full` 을, 못 찾으면
  (단일 `Character.wz` 등) 고른 이미지의 `info` 로 같은 줄을 붙인다.
  시험: `crates/wz-app/tests/tooltip_image_ops.rs` 의 합성 반지(순서 전체 비교).
- **`GearPropType` 표는 바꾸지 않았다.** 원본 `712e107` 은 `passiveSkillRing`(1158) 을 넣어
  `blockUpgradeExtraOption`·`blockUpgradeStarforce`·`mintable` 을 1씩 밀지만, 최신 원본 릴리스는
  아직 `m26111600` 이고 C# 하네스·fixture 가 그 릴리스 기준이다. 반지 값은 번호 대신 `info` 노드
  이름으로 읽는다. 원본 릴리스에 이 커밋이 들어가면 #222 처럼 `gearproptypes` 로 다시 맞춘다.
- 원본은 색 코드(`#$r…#`)와 2열 배치로 그리지만 Rust 장비 툴팁은 한 줄 텍스트라 색 코드를 뺐다.
- C# 대조 없음(릴리스 DLL 에 없는 변경). 시험 `crates/wz-avatar/tests/special_skill_ring.rs` 는
  원본 본문을 읽고 쓴 기대값.

## `Gear.Upgrade` / `Gear.CombineProperties` / `Gear.Clone` (`Gear.cs`)

`crates/wz-avatar/src/gear.rs` 의 `Gear::upgrade`, `combine_properties` /
`combine_properties_object`, `Gear::clone_memberwise`(`Clone` 구현)로 옮겼다.

### `Upgrade(infoNode, count)`

원본 `Gear.cs:239` 그대로다.

- `ScrollUp += count`
- `infoNode.Nodes` 순서대로:
  - **숫자 이름은 건너뛴다** (`int.TryParse(text, out _)` 성공 → skip).
  - `Enum.TryParse(text, ignoreCase: true)` 실패 → skip.
  - `(int)type < 100` 인 속성만 (`incSTR`..=49 구간).
  - `Props[type] += Convert.ToInt32(value) * count` (기존 값에 누적, 없으면 추가).
- `Props` 에 `tuc` 가 있으면 `tuc -= count`.
- C# `int` 연산은 unchecked 라 넘침은 `wrapping_*` 로 감싼다.
- `Convert.ToInt32` 실패는 `CreateFromNode` 와 같은 이유로 그 노드를 건너뛴다
  (실데이터 스크롤에는 해당 없음).

### `CombineProperties`

- `combine_properties(&BTreeMap<GearPropType, i32>)` — int 오버로드.
- `combine_properties_object(&[(GearPropType, PropValue)])` — object 오버로드.
  `PropValue` 는 `Int`/`Float`/`Double` 이고 `object.Equals` 의 **타입까지 같은**
  비교를 재현한다. `incAllStat` 분기의 `(int)prop.Value` 언박싱 실패는
  `CombinePropertiesError::NotInt`, 중복 키는 `DuplicateKey` 로 돌려준다.
- 입력은 `SortedDictionary` 처럼 키 오름차순으로 처리하고, 출력도 키
  오름차순이다. 조합 키 7쌍(`incAllStat`+`incMHP`/`incMMP`,
  `incMHP`+`incMMP`, `incMHPr`+`incMMPr`, `incPAD`+`incMAD`,
  `incPDD`+`incMDD`, `incACC`+`incEVA`)과 이미 합쳐진 키가 있을 때의 skip
  순서를 원본 `switch`/`goto` 그대로 유지했다.

### `CombinePropertiesV2` (seotbeo `a718a32`, 릴리스 `m26111600`)

- `combine_properties_v2`(int) / `combine_properties_v2_object`(object). 값은
  `CombinedPropValue::Value(PropValue)` 이거나, 원본이 `List<int>` 를 넣는 두 키
  `incAllStat_incMHP`(MMP 없음)·`incAllStat_incMHP_incMMP`(MHP == MMP) 의
  `CombinedPropValue::AllStatHp { all_stat, hp }`.
- V1 과 달리 HP 가 올스탯×25/×50 일 필요가 없고 `incAllStat_incMHP25`·
  `incAllStat_incMHP50_incMMP50` 을 만들지 않는다. 나머지 쌍은 V1 과 같다.
- 언박싱 순서는 `new List<int>{ (int)올스탯, (int)HP }` 그대로라 `NotInt` 는
  `incAllStat` 를 먼저 본다. 합성 키 번호가 원래 키보다 작아 `combinedProps.Add`
  가 겹치는 경우는 없다.
- 세트 툴팁 `build_set_item_tooltip(.., combine_properties)` 가 인자를 따른다.
  효과 속성은 원본 `PropsV5` 처럼 키 번호 순으로 돌고 `IsV5SupportPropType`
  이 거짓인 키를 뺀다. 두 새 키는 릴리스 `m26111600` 처럼
  `올스탯  +{a}, 최대 HP  +{b}` / `올스탯  +{a}, 최대 HP / 최대 MP  +{b}` 로
  그린다.
- 시험: `crates/wz-avatar/tests/gear_combine_v2.rs`. 원본 본문을 따라간 기대값과,
  C# `gearcombinev2` 가 릴리스 `m26102401`·`m26111600` 에서 똑같이 낸
  `gear_combine_v2_expected.json` 24케이스가 일치한다.
- 세트 툴팁 문구: 릴리스 `m26111600` 에 맞춘다. 일반 속성 줄은 `:` 를 지우고,
  스킬 줄은 `[{이름}] 스킬 사용 가능`(이름이 없으면 스킬 번호), `bonusByTime` 은
  `{n}小时后` 줄(원본이 중국어)을 먼저 내고 속성 줄의 `:` 는 남긴다.
  `OptionToMob` 은 몹마다 `{몹} 공격시 {속성}, {속성}` 한 줄이다. 두 목록의 속성은
  데이터에 있는 순서다.
- 시험: `crates/wz-avatar/tests/set_tooltip_v22.rs` 가 C# `settooltip` 출력
  `set_tooltip_v22_expected.json`(입력 `set_tooltip_v22_cases.json`, 17케이스 ×
  합산 켬/끔, 릴리스 `m26111600`) 중 32건과 일치한다. 나머지 2건은
  `GetGearPropString` 이 null 인 속성
  (`incCriticaldamage`)에서 원본이 `NullReferenceException` 을 내는 케이스다
  (Rust 는 그 줄만 건너뛰고 제목과 `STR` 줄을 낸다. `no_prop_string_skips_only_the_unknown_line` 이 확인). `Option`·파츠 목록은 대조하지 않았다.

### `Clone`

원본은 `MemberwiseClone` 뒤 `Props`(새 딕셔너리), `Options`(새 배열),
`Additions`(새 리스트) 만 새로 만든다. Rust 는 `Clone` 을 손으로 구현해
`props` 를 독립 복제하고 나머지 필드는 값 복제한다. C# 이 참조를 공유하는
`VariableStat`/`AbilityTimeLimited`/`StandardProps`/`ReqSpecJobs`/`Levels`/
`Seals`/아이콘/`AlienStoneSlot`/`LimitedLabel` 은 Rust 값 모델에서 별칭을
표현하지 않으므로 **의도된 차이**다. 필드별 표는 `Gear::clone_memberwise`
문서에 있다.

검증:
- C# `gearupgrade`: 실제 스크롤 12종(`Item/Consume/*.wz` 에서 속성 이름 조합이
  겹치지 않게 고른 실제 스크롤) × 실제 장비 **41,120개** × count 1/2/5 =
  **1,480,320 케이스**. 파일별 `ScrollUp`/`tuc`/전체 `Props` SHA-256 + 샘플 40행.
- C# `gearcombine`: 실제 `Props`/`PropsV5` 41,120개 결합 파일별 SHA-256 +
  합성 34케이스(int 25 / object 9: 모든 조합 키, 값 불일치, 기존 합성 키,
  int 넘침, float 값, 중복 키, int 언박싱 실패).
- C# `gearclone`: 기능별 장비 5개(plain/options/levels/additions/variableStat)의
  Clone 후 프로브. `Props`/추가속성 리스트/Options 슬롯/Star 는 독립,
  `VariableStat`/`StandardProps`/`Levels` 는 C# 이 공유함을 기록.
- fixture: `crates/wz-avatar/tests/fixtures/gear_{upgrade,combine,clone}_expected.json`
- 테스트: `crates/wz-avatar/tests/gear_ops_parity.rs`
- CLI: `wz gear-upgrade <wz> <scroll-wz> <scroll-image> <scroll-id> --count N [--combine]`
- C#: `-- gearupgrade <Data>`, `-- gearcombine <Data>`, `-- gearclone <Data>`

## PluginBase `LoadPlugin` 인스턴스화

원본 `PluginManager.LoadPlugin`은 `GetExportedTypes()`에서 `PluginEntry`
서브클래스(비추상)를 골라 `Activator.CreateInstance(type, context)`로 만든다.
macOS에서도 `PluginContext`를 provider=`null`로 생성할 수 있어 **실행 검증이
가능**했다.

- C# 하네스: `context_created=true`, fixture 플러그인 2종 인스턴스화 성공
- 각 인스턴스의 `Name`(AssemblyTitle), `Author`(AssemblyCompany),
  `Version`(AssemblyName.Version), `FileVersion`(InformationalVersion 우선)
- Rust `wz_db::plugin_entries`가 동일한 2행을 낸다

fixture: `crates/wz-db/tests/fixtures/plugin_entries_activated.json`,
테스트: `plugin_activation_parity`,
C#: `-- pluginactivate <plugin.dll> <PluginBase.dll>`.

남은 것: `OnLoad()`가 호출하는 `Context.AddRibbonBar`(DevComponents/WinForms).

## OpenAPI HTTP 계층 (`NexonOpenAPI` / `MapleStory.OpenAPI`)

원본의 실제 HTTP는 `MapleStory.OpenAPI` 3.8.1 NuGet 패키지가 수행한다.
패키지 DLL에서 상수를 추출해 계약을 고정했다
(`crates/wz-openapi/tests/fixtures/nexon_api_paths.json`).

| 항목 | 값 |
|---|---|
| base URL | `https://open.api.nexon.com` |
| 인증 헤더 | `x-nxopen-api-key` |
| 리전 세그먼트 | `maplestory`(KMS) / `maplestorysea`(MSEA) / `maplestorytw`(TMS) |
| 경로 | 패키지에서 38개 추출, 사용하는 것은 `/v1/id`, `/v1/character/basic` |

구현 (`wz-openapi::http`):
- `OpenApiConfig::url` — `{base}/{segment}{path}?{query}`, 쿼리는 UTF-8 퍼센트 인코딩
- `OpenApiConfig::headers` — `x-nxopen-api-key`
- `Transport` 트레이트 + `TcpTransport`(`http://` 한정, 목 서버/테스트용)
- `ApiError` — `error` 봉투(`OPENAPI00004` 등) / 상태코드 / JSON / 전송 오류
- `CharacterBasic`/`CharacterId` DTO(snake_case 그대로)
- `avatar_code_from_image_url` — `look/<CODE>` 추출(아바타 Unpack 입력)

검증(실제 요청/응답):
- `crates/wz-openapi/tests/http_mock.rs` — 로컬 목 HTTP 서버 2종
  - `GET /maplestory/v1/id?character_name=%ED%99%8D%EA%B8%B8%EB%8F%99`
  - `GET /maplestory/v1/character/basic?ocid=ocid-123`
  - 두 요청 모두 `x-nxopen-api-key` 헤더 포함, 12개 필드 매핑 일치
  - 400 + `OPENAPI00004` 봉투 → `ApiError::Api`로 표면화, MSEA 세그먼트 확인
- `crates/wz-openapi/tests/api_constants.rs` — 경로/헤더/세그먼트가 패키지 상수와 일치
- CLI 데모: 목 서버에 대해 `wz open-api-fetch --base-url http://127.0.0.1:PORT --name 홍길동 --key mock-key --json` 실행,
  서버 로그에 위 두 요청과 헤더가 찍히고 12개 필드가 파싱됨

한계: 실제 엔드포인트 호출은 Nexon API 키가 필요하다. HTTPS 전송은
`Transport` 구현 주입으로 대체하며, 저장소에는 목 서버 검증용 `TcpTransport`만
있다(순수 Rust 원칙상 TLS 클라이언트를 새로 들이지 않았다).

## DB2 BIN 그리드 컨테이너 (`DataGrid.SaveBin`/`LoadBin`)

형식(`BinaryWriter` 기준, `int`는 little-endian, `string`은 7비트 길이 + UTF-8):

```
int32 columns
int32 rows
rows × columns:
  string tag        // "str" | "Bitmap"
  str    -> string value
  Bitmap -> int32 length, byte[length]
```

확인한 원본 특이점:
- `SaveBin`은 `string`/`Bitmap` 셀만 쓰는데 `LoadBin`은 모든 셀의 태그를
  읽는다 → 다른 타입이 섞이면 스트림이 어긋난다.
- `LoadBin`의 루프가 `i <= m - 2`라서 **마지막 행을 버린다**.
- PNG는 `MemoryStream.GetBuffer()`(용량)로 쓰여 0 패딩이 붙는다. 용량은
  GDI+가 스트림에 쓰는 청크 크기에 따라 달라진다(측정: 같은 4097바이트도
  1회 쓰기 4097, 1KB 청크 8192). 재현 불가능한 플랫폼 의존이라 Rust는
  정확한 페이로드 길이를 쓴다(C# 하네스도 동일하게 맞춤).

검증:
- `crates/wz-db/tests/db2_bin_parity.rs` 3종
  - `write_bin()` 결과가 C# `BinaryWriter` 산출 바이트와 **base64까지 동일**
  - `read_bin()`이 C# `LoadBin`과 같은 2행(마지막 행 제외)을 복원
  - `read_bin_all()`은 선언된 3행을 모두 복원
- 단위 테스트 4종(헤더/문자열 7비트/비트맵 길이/오류)
- C# 하네스: `-- db2bin`

## DB2 Familiar 그리드 (`LoadFamiliar`)

`Character/Familiar`가 0개라 실데이터 비교는 불가하고, 노드 규칙만 옮겼다.

- `ID` = 이미지 이름(.img 제거)
- `MobID` = `info/MobID`(7자리 패딩) → 없으면
  `Etc/FamiliarInfo.img/<ID>/mob`(기본 `100100`) → 둘 다 없으면 **이전 값 유지**
  (원본은 `MobID`를 루프 밖에서 선언한다)
- `SkillID` = `info/skill/id`, 이름/설명은
  `String/FamiliarSkill.img/skill/<id>` 우선, 없으면 `String/Familiar.img/skill/<id>`
  → `"{skillID}:{name}"`
- `CardID` = `FamiliarInfo.img/<ID>/consume`(있으면) 아니면 `info/monsterCardID`
- 카드 아이콘 = `Item/Consume/0287.img/0<CardID>/info/icon` 또는
  `0238.img/0<CardID>/info/iconRaw`
- `CardName` = `String/Consume.img/<CardID>/name`

검증: 합성 노드 fixture 단위 테스트 2종
(`info/MobID` 우선순위, FamiliarInfo 기본값, 이전 MobID 유지).

### CharaSim `Familiar.CreateFromNode`

DB2 그리드 행과 별개로 이미지 모델 자체도 옮겼다
(`crates/wz-avatar/src/familiar.rs`). `stand/0` UOL 체인, `info` UOL,
`FamiliarAttribute`/`FCategory`/`MobID`/`monsterCardID`/`range`/
`skill{id,effectAfter}`/`portrait` 덮어쓰기, 잘못된 이름과 `Int32` 오버플로를
합성 11개 루트로 검증하고 C# `familiarmodels` 와 전 필드를 비교한다
(`familiar_models_parity`). 커버는 GDI 비트맵 대신 UOL 해석 후
PNG 존재/크기/origin 만 담는다 (`BitmapOriginRef`).

검증: 모델 6개 + null 5개, C# `Familiar.CreateFromNode` 일치
(`crates/wz-avatar/tests/fixtures/familiar_{input,expected}.json`).

## ItemTooltip 텍스트 레이아웃 (`TextRenderer.DrawPlainText`)

`GearGraphics.DrawString`은 `FormattedTextRenderer`(= `TextRenderer<Font>`의
파생)에 위임하고, `WordWrapEnabled = false`로 `DrawRunsInner`를 호출한다.
그 코어(`SplitWords` → `MeasureRuns` → `LayoutRuns` → `Flush`)를 그대로 옮겼다.

- 측정 함수를 **주입**받아 순수 계산만 수행(`measure(&str) -> i32`)
- 인덱스는 원본과 같이 UTF-16 코드 유닛 기준
- `PrepareRuns`(StringReader.ReadLine 의미), `SplitWords`(공백/탭/
/
),
  `MeasureRuns`, `MeasureChars`, 정렬 보정(`Center`/`Right`), 줄 끝 `,.` 병합
  규칙까지 이식

검증 방법이 이전 슬라이스와 다르다: C# 하네스가
**`WzComparerR2.Text.TextRenderer<string>`를 직접 상속**해 추상 메서드
(`MeasureRuns`/`MeasureChars`/`Flush`)만 결정적 측정(`7 × UTF-16 길이`)으로
바꾸고 `DrawPlainText`를 호출한다. 즉 **줄바꿈/오프셋 누적/정렬은 원본 코드
그 자체**이며 전사(transcription)가 아니다.

검증: 12개 케이스(줄바꿈, 문자 단위 분할, 명시적 `
`/`
`/`
`,
Center/Right 정렬, 줄 끝 `,.` 병합, 공백만, 빈 문자열)에서 `(start,len,x,y)`
목록과 최종 `y`가 완전 일치.

fixture: `crates/wz-db/tests/fixtures/text_layout.json`,
테스트: `crates/wz-db/tests/text_layout_parity.rs`,
C#: `-- textlayout`.

### Windows 측정 기준값 (`TextRenderer.MeasureText` baseline)

원본이 실제로 사용하는 측정(GDI+ `MeasureCharacterRanges` 잉크 상자) 폭을
Windows 호스트에서 직접 캡처했다. macOS에서는 GDI+가 없어 이 측정이
불가능하다.

- 하네스: `tools/csharp-windows measuretext` (net8.0-windows)
- fixture: `crates/wz-db/tests/fixtures/measuretext_windows.json` (280 케이스)
- 테스트: `crates/wz-db/tests/measuretext_parity.rs` (SHA/반올림/잉크-상자/CJK advance)
- 상세: `docs/windows-capture.md`

잡힌 계약:
- 반올림은 은행가 `Math.Round` 다 (280×3엔진 전수 `int == RoundHalfEven(float)`).
- `ranges_total`(잉크 상자)은 `graphics_typographic`(advance+줄높이)과 다르며,
  라틴/혼합 텍스트에서 최대 ~10px 작다. `\n` 은 ranges 가 한 줄로 잘린다.
- 전각/CJK advance = 폰트 크기. `宋体` → `SimSun` 은 정식 매핑이다.
- 글리프 픽셀 래스터(fontdue vs GDI+)는 이 범위가 아니다.

### Windows GDI+ 툴팁/컨트롤 캡처 (items 01/03/04/05/06)

`tools/csharp-windows` 로 Windows에서 직접 실행한 결과도 fixture로 고정했다.
상세는 `docs/windows-capture.md` 참조.

- ItemTooltip GDI+ (01): 300×235 캔버스 7케이스
  (`gditooltip_windows.json` + `gditooltip_parity.rs`). 9-patch 대신 solid
  배경, premultiplied≠straight 알파 차이(반투명 2케이스)를 문서화한다.
  픽셀 동등은 주장하지 않는다.
- WinForms 컨트롤 덤프 (03): 9케이스 (`winformdump_windows.json` +
  `winformdump_parity.rs`). 트리 순서 / Invalidate→Paint / SuspendLayout,
  Dock, Anchor, AutoSize, 이벤트 순서, DPI 키.
- WinForms 결합 텍스처 (04): 320×240 12케이스 (`controlbitmap_windows.json` +
  `controlbitmap_parity.rs`). 보이는 폼으로 캡처하고, premultiplied 차이를
  alpha_stats 로 문서화한다.
- 플러그인 Ribbon 주입 (05): 실제 DevComponents + `PluginContext.AddRibbonBar`
  (`pluginribbonlive_windows.json` + `pluginribbonlive_parity.rs`). 바 순서,
  `max(1,0)=1px`, 빈 패널 예외, OnLoad 예외 부분 상태를 잠금한다.
- LuaConsole 에디터 (06): `TextEditorControl` 세그먼트 5 스크립트 + CLRPackage
  (`luaeditor_windows.json` + `luaeditor_parity.rs`). NLua 델리게이트 프로브
  (`RegisterLuaDelegateType`), 자동완성은 unavailable 로 기록한다.

이식 중 잡은 실제 버그: `flush()`가 `start = end = -1`로 인덱스를 초기화하는
줄을 빠뜨려 다음 줄 조각이 이전 줄 시작 인덱스를 물고 늘어졌다. 원본과
비교하면서 수정했다.

범위 한계(정직하게):
- 픽셀 비교는 여전히 불가능하다. 실제 `GearGraphics`는 폰트 메트릭을
  `Graphics.MeasureString`에서 얻고, macOS에는 GDI+가 없다. Windows에서는
  `tools/csharp-windows measuretext` 로 폭/높이 지상 진실을 캡처해
  `crates/wz-db/tests/fixtures/measuretext_windows.json` (280 케이스)에
  고정했고 `measuretext_parity` 가 SHA/반올림/잉크-상자 관계를 검증한다.
  글리프 픽셀 래스터 동등은 그 범위가 아니다 (`docs/windows-capture.md`).
- 색상 태그 파서(`Parser.Parse`, `#c`/`#fc`/`#t`/이미지 토큰)는 이번 슬라이스에
  포함하지 않았다. `DrawFormatString` 경로도 같은 `LayoutRuns` 코어를 쓰므로
  줄바꿈/오프셋 계산은 공유되지만, 태그별 run 분할은 미검증이다.

## ItemTooltip 아이콘 픽셀 (`GearGraphics.EnlargeBitmap`)

`ItemTooltipRender22`/`GearTooltipRender2`는 아이템 아이콘을 `EnlargeBitmap`으로
2배 확대해 `DrawImage` 한다. 이 함수는 `Bitmap.LockBits`(32bpp → stride ==
width*4) + `Marshal.Copy`로 바이트 배열을 만든 뒤 다음 두 단계만 수행한다.

1. 원본 `(j, i)` 픽셀을 목적지 `(2j, 2i)`와 `(2j+1, 2i)`에 복사
2. 목적지 행 `2i`를 행 `2i+1`로 통째로 복사

색 공간/알파 합성과 무관한 **순수 바이트 변환**이라 GDI+ 없이 픽셀 단위로
비교할 수 있다.

검증:
- 입력은 실제 클라이언트 캔버스다. 아이템 아이콘은 `_outlink`로 분할
  `_Canvas` 파일에 있으므로 `Item/Consume/_Canvas/_Canvas_000.wz`에서
  `0200.img/0200000N/info/icon`(27×30), `iconRaw`(27×27) 6개를 디코드했다.
- C# 하네스는 원본 바이트 루프를 그대로 옮긴 참조 구현으로 확대해 SHA-256을 낸다.
- `crates/wz-db/tests/pixel_ops_parity.rs` — 6개 아이콘의 출력 길이/크기/SHA-256
  완전 일치(`wz-db::pixel_ops::enlarge_2x`).

fixture: `crates/wz-db/tests/fixtures/pixel_ops_input.json`(입력 RGBA),
`pixel_ops.json`(C# 출력 해시), C#: `-- pixelops <fixture.json>`,
CLI: `wz pixel-fixture <canvas.wz> --limit N`.

### 아이콘 블록 합성 (불투명 blit)

`ItemTooltipRender22`는 확대 아이콘을 다음 좌표에 그린다.

```
x = iconX + 6 + (1 - originX) * 2
y = picH  + 6 + (33 - originY) * 2
```

이 배치와 **알파 255 픽셀만** 복사하는 blit을 `wz-db::pixel_ops::compose_icon_block`
으로 구현했다(120×120 투명 ARGB 캔버스, `iconX=15`, `picH=7`).

- 입력: 실제 캔버스 6개 + 원본 아이템 파일의 `origin`
  (`origin`은 분할 `_Canvas`가 아니라 원본 `Consume_000.wz`의
  `PngRef.sub_property`에 들어 있어 경로로 대조한다)
- C# 하네스가 같은 좌표식/같은 불투명 blit을 수행
- `crates/wz-db/tests/icon_block_parity.rs` — 6개 모두 `(dx,dy)`와 캔버스
  SHA-256 완전 일치(예: `dx=29, dy=19`, `eef9db66…5da3`)

fixture: `icon_block.json`, C#: `-- iconblock <fixture.json>`.

### 알파 source-over 합성

반투명 아이콘을 배경 위에 얹는 경로를 **정수 straight-alpha** 규칙으로
구현하고 고정했다(`wz-db::pixel_ops::blend_pixel`).

```text
outA = srcA + round(dstA * (255 - srcA) / 255)
outC = round((srcC*srcA + dstC*dstA*(255-srcA)/255) / outA)
```

반올림은 각 나눗셈에서 `+d/2` 후 정수 나눗셈(양수 전용)으로 명시했다.

검증:
- 배경은 fixture에 담긴 결정적 반투명 패턴(120×120, alpha 64..191)
- 실제 아이콘 6개를 확대·배치 후 전 픽셀 source-over
- C# 하네스가 **같은 정수 수식**으로 합성한 결과와 SHA-256 완전 일치
  (`crates/wz-db/tests/icon_blend_parity.rs`, 예: `5501fcce…d2c6`)
- 단위 테스트로 규칙 고정: 불투명 위 반투명(`[0,0,255,128]` over
  `[255,0,0,255]` → `[127,0,128,255]`), 투명 소스/투명 배경 경계

남는 한계(명시적 분리):
- 실제 `Graphics.DrawImage`는 **premultiplied alpha + 감마**를 쓰므로 위
  정수식과 픽셀 값이 다를 수 있다. macOS에는 GDI+가 없어 그 경로는 실행
  비교가 불가능하다. 즉 "원본과 동일한 합성식"이 아니라 "GDI+ 없이 재현
  가능한 결정적 합성식"을 검증한 것이다.
- 텍스트 래스터라이제이션(폰트 힌팅/안티에일리어싱)도 GDI+ 의존이라 미검증이다.

## Common/Controls 마우스 히트테스트/드래그/휠 (`AnimationControl`)

WinForms 이벤트 객체 대신 좌표/델타를 입력으로 받는 순수 계산으로 옮겼다.
C# 의미론에 의존하는 지점이 있어 그대로 재현했다.

| 원본 | Rust | 주의점 |
|---|---|---|
| `GetItemAt`/`GetItemsAt` 사각형 | `item_rect` | `Math.Round(float)` = **은행가 반올림**(0.5→짝수) |
| `Rectangle.Contains` | `rect_contains` | 오른쪽/아래 경계 제외(`x <= px < x+w`) |
| 히트 순서 | `hit_items` | 뒤에서부터(위 레이어 먼저) |
| `MouseMove` 드래그 | `drag_position` | `cur - mouseDown + start` |
| 드래그 저장 박스 | `outside_drag_box` | `(mouseDown, dragSize)` 밖이면 저장 |
| `MouseWheel` + `GlobalScale` | `wheel_scale` | `e.Delta / 120`이 **정수 나눗셈**(<120은 0틱), 100% 횡단 시 1 고정, 0.1~10 클램프 |

검증: C# 하네스가 실제 `Math.Round`/`System.Drawing.Rectangle`로 계산한
**115케이스**(rects 18, hits 60, ties 6, drags 4, drag boxes 8, wheels 9)와
완전 일치.
- 은행가 반올림 확인: `3*0.5→2`, `5*0.5→2`, `7*0.5→4`, `1*1.5→2`,
  `3*1.5→4`, `5*1.5→8`
- 휠: `(0.95, +120) → 1.0`(100% 횡단 고정), `(9.9, +240) → 10.0`(클램프),
  `(1.0, +60) → 1.0`(정수 나눗셈 0틱)

fixture: `crates/wz-db/tests/fixtures/controls_input.json`,
테스트: `crates/wz-db/tests/controls_input_parity.rs`,
C#: `-- controlsinput`.

범위: WinForms 컨트롤 인스턴스화/이벤트 구독/`Invalidate` 호출은 여전히
호스트 의존이다. 여기서는 이벤트가 전달하는 좌표/델타로부터의 계산만 다룬다.

## GDI 비의존 드로잉 계산 (`wz-db::draw_math`)

툴팁/애니메이션 렌더링에서 **GDI 없이 계산 가능한 기하**만 옮겼다.

| 원본 | Rust | 규칙 |
|---|---|---|
| `GearGraphics.DrawGearDetailNumber` | `gear_detail_number_glyphs` | 숫자 `x += w+1`, `-`는 `y+3`에 그리고 `x += w+1`, `%`는 `x+1`에 그리고 `x += w+2`, 그 외 문자는 전진하지 않음(원본 switch에 default 없음) |
| `AnimationGraphics.Draw` | `sprite_destination` | `SpriteBatch.Draw(position: Zero, origin: frame.Origin, scale: 1)` + 아이템 `Position` 평행이동 → `(pos - origin, source_size)` |
| `SpriteBatchEx.DrawPath` | `path_rects` | 폴리라인 → 1px 사각형, 역방향은 `+1` 보정, 닫힌 경로는 마지막 점 사각형 생략, 0 이하 크기는 버림 |
| `GearGraphics.GetBorderPath`/`GetIconBorderPath` | `border_path`/`icon_border_path` | 13점/5점 고정 경로 |

검증: C# 하네스가 같은 루프를 옮기고 사각형 판정에 실제
`System.Drawing.Rectangle`을 사용해 4개 그룹 **31케이스**
(글리프 18, 목적 사각형 4, 경로 6, 보더 3+3)를 계산했고 모두 일치
(`crates/wz-db/tests/draw_math_parity.rs`).

폭은 실제 리소스 비트맵(`ToolTip_Equip_Can_*`)이 없어 fixture 값
(`0-9=7`, `-=6`, `%=9`, cannot은 +2)으로 고정했다.

남는 한계: 텍스트 래스터라이제이션과 GDI+ `DrawImage`의 premultiplied/감마
합성은 여전히 macOS에서 실행 불가다.

## OpenAPI 실제 엔드포인트 (오류 경로)

`https://open.api.nexon.com`에 **실제로 요청**해 응답을 캡처했다
(2026-11-06).

```text
GET /maplestory/v1/id?character_name=test
  -> 400 {"error":{"name":"OPENAPI00004","message":"Please input valid parameter"}}

GET /maplestory/v1/id?character_name=test   (x-nxopen-api-key: test-invalid-key)
  -> 400 {"error":{"name":"OPENAPI00005","message":"The apikey is not valid."}}
```

- 우리 클라이언트가 만드는 URL(`OpenApiConfig::url`)과 헤더
  (`x-nxopen-api-key`)가 위 호출과 **문자열 단위로 동일**함을 테스트로 고정
- `wz_openapi::parse_api_error`가 두 실측 본문을 `ApiErrorBody`로 정확히 해석
- 400 응답이 `ApiError::Api`로 승격되는 경로 확인

fixture: `crates/wz-openapi/tests/fixtures/nexon_error_no_key.json`,
`nexon_error_bad_key.json`;
테스트: `crates/wz-openapi/tests/real_endpoint_errors.rs` (5종).

남는 한계: **성공(200) 경로는 Nexon API 키가 필요**해 호출하지 못했다.
요청/파싱 계층 자체는 목 서버(`http_mock.rs`)로 이미 검증되어 있다.

## 데이터 부재 재스캔 (범위 확대)

이전 스캔은 WorldMap/String 등 일부 경로만 봤다. 이번에 범위를 넓혀
다시 확인했다.

| 항목 | 스캔 범위 | 결과 |
|---|---|---|
| `QuestLimit` / WorldMap `Fog` | `Data/Map` 전체 137 WZ / 28,490 이미지 | `QuestLimit` 0. `fog` 4건은 `Effect3.img/BossLucid/fog`, `ForestTraining.img/obj/fog` 같은 **무관한 스프라이트 이름** |
| `Recipe.img` | `Data` 전체 792 WZ 이미지 엔트리 | 0 |
| Familiar 이미지 | `Data` 전체 이미지 엔트리 | 0 |
| weather 이미지 | `Data` 전체 이미지 엔트리 | 0 (원본 C#에도 기능 없음) |

즉 `#cosmetic_EULO#` 때와 달리, 이 항목들은 스캔 범위를 넓혀도 데이터가 없다.

## LuaConsole 델리게이트 마샬링 (`RegisterLuaDelegateType`)

원본 `LuaConsole`는 WzLib 노드 조회를 Lua 함수로 넘기기 위해
`lua.RegisterLuaDelegateType(typeof(GlobalFindNodeFunction), typeof(LuaGlobalFindNodeFunctionHandler))`
를 쓴다. macOS에서 NLua **1.7.3**(원본과 동일 버전)이 동작하므로 실제로
등록·호출해 계약을 확인했다.

### 확인된 바인딩 규칙

핸들러의 `CallFunction` 시그니처는 **델리게이트 시그니처와 정확히 같아야**
NLua가 바인딩한다.

| 케이스 | 결과 |
|---|---|
| `GlobalFindNodeFunction`(=`(string, Wz_File=null)`) + **1-파라미터** 핸들러(원본 형태) | `System.ArgumentException: Cannot bind to the target method because its signature is not compatible with that of the delegate type.` |
| 같은 델리게이트 + **2-파라미터** 핸들러 | 정상 호출, `nil` 반환 시 `(null)` |
| `delegate string TwoArg(string, int)` + 동일 시그니처 핸들러 | `x:7`, `:-3` |
| 같지만 Lua 함수가 3-파라미터인 경우 | `x7nil` (세 번째는 `nil`) |
| `delegate int Calc(int a, out int b)` | **프로세스 abort(exit 134)** — try/catch 불가 |

즉 **원본 `LuaGlobalFindNodeFunctionHandler`(1-파라미터)는 NLua 1.7.3에서
바인딩되지 않는다**. 실제로 동작시키려면 핸들러가 `(string, Wz_File)`을 받아야
한다. 이 사실은 코드만 보고는 알 수 없고 실행으로만 확인된다.

### Rust 재현

`wz-lua`에 호스트가 Lua 콜백을 호출하고 **첫 반환값만** 쓰는 계약을 넣었다.

- `Sandbox::call_first_return(callback, args)` — `MultiValue` 중 첫 값만 반환
- 전역 `host_call(callback, ...)` — 같은 규칙의 Lua 노출 함수

검증: fixture(`crates/wz-lua/tests/fixtures/lua_delegate.json`)의 실행 가능한
4케이스(`(null)`, `x:7`, `:-3`, `x7nil`)가 완전 일치하고, 1-파라미터 핸들러
바인딩 실패 메시지와 out-param abort(134)를 fixture로 고정했다
(`crates/wz-lua/tests/host_callback.rs`, 3 테스트).

C# 하네스: `-- luadelegate <case>` (케이스별 프로세스 분리 — abort를 기록하기 위해).

남는 한계: 실제 WzLib `Wz_Node` 반환 마샬링은 이 저장소에 노드 어셈블리
의존이 커서 값(`nil`/문자열) 수준에서만 확인했다. WinForms 콘솔/에디터 UI와
문법 강조는 여전히 호스트 의존이다.

## ItemTooltip 세로 배치 (`RenderItem`의 picH/splitterH)

텍스트 높이는 `Graphics.MeasureString`(GDI+)에서 나오므로 실행할 수 없다.
그래서 **높이를 주입**하고 원본의 누적 규칙만 그대로 옮겼다
(`wz-db::item_tooltip_layout`).

| 원본 | 규칙 |
|---|---|
| 시작 | `picH = 0` → `+= 10` → `+= 20` |
| 라벨 | `wonderGrade`가 1/4/5/6이면 `+= 15`, 그 외 양수는 `-= 15` 후 `+= 15`(순증 0). 없으면 BTS → BLACKPINK `else-if` |
| 상단 속성 | 각 줄 높이만큼 |
| 유효기간/생명의 물 | 각 18 |
| 1차 splitter | `splitterH.Add(picH - 1)` |
| 아이콘 | `picH += 7`, `iconY = picH`, `picH += 3` |
| 본문 블록 | 요구레벨/펫스탯/설명/성향/레시피/정액제 각각 `+= 높이` 후 `+= 3` |
| 하단 속성 | 있으면 `picH = max(picH, iconY + 88)`, splitter, `+= 10`, 각 높이 |
| 마무리 | `picH = max(iconY + 92, picH + 2)` |

검증:
- 입력은 실제 `Data/Item/Consume` **18,376개**에서 기능별로 뽑은 **320개**
  (하단 속성 100, 사용기간 113, 레시피 60, 설명만 60)
- 텍스트 높이는 결정적 규칙(`wrapped_lines`: `\n` 분리 후 40칸 접기, 높이 18/줄)으로
  양쪽에 동일하게 주입
- C# 하네스(`-- itemlayout <fixture.json>`)가 같은 누적 루프를 실행
- `crates/wz-db/tests/item_layout_parity.rs` — 320개 모두 `pic_h`, `icon_y`,
  `splitter_h` 완전 일치

fixture: `item_layout_input.json`(실데이터 유래 입력),
`item_layout_expected.json`(C# 출력),
CLI: `wz item-layout-fixture <Data> --string <String_000.wz> --dir Consume`.

남는 한계: 폰트 래스터라이제이션과 GDI+의 premultiplied/감마는 여전히 실행
불가다. 상단 속성(`GetItemTopAttributeString`)은 spec 기반이라 이번 비교에서는
0으로 두었다(하단 `desc_leftalign` 1,126건은 포함).

## Network 실서버 접속 시도 (2026-11-06)

제공된 `100.115.176.120`에 원본 기본 포트(2100)를 포함한 16개 포트를
프로브했다.

```text
80, 443, 2100, 2101, 2102, 3306, 5000, 6379, 7575, 8000,
8080, 8484, 8888, 9000, 21000, 21001
-> 전부 ConnectionRefusedError (Errno 61)
```

호스트는 응답하지만(거부 응답) 어떤 포트에서도 서비스가 열려 있지 않다.
실서버 검증은 **올바른 주소/포트**가 있어야 진행할 수 있다.

## 서식 문자열 파서 (`Text.Parser.Parse`)

툴팁/스킬 설명의 `#c`, `#fcAARRGGBB#`, `#$r`, `#$^f`/`#$$`, `#k`,
`#@id/w/h@`, `\n` 토큰을 run 목록으로 분해한다. GDI와 무관하므로 C# **원본
`Parser.Parse`를 직접 실행**해 비교했다(`WzComparerR2.Common`은 macOS에서 로드
가능).

| 토큰 | 원본 동작(그대로 유지) |
|---|---|
| `#c` | flush 후 색 스택에 `c` push(이미 `c`면 push 안 함) |
| `#fc…` | `0x`는 건너뛰고 `8자리 + #`일 때만 색 push. 형식이 틀리면 `break`만 하고 **strPos를 되돌리지 않아 토큰 글자가 본문에 남는다** |
| `#k` | 색 pop |
| `#$xx` | 색 스택 push(`$x` 등) |
| `#$^f` / `#$$` | 폰트 스택 push/pop |
| `#@id/w/h@` | `id`/`w`/`h` 중 파싱되는 값만 사용, 실패 시 이미지 버림 |
| `#` (그 외) | 스택이 1개면 `c` push, 아니면 pop |
| `\r` | **무시**(개행 아님) |
| `\n` | `LineBreak` 요소 |
| `\` + 그 외 | 문자 자체를 버림(`\0`) |
| 끝의 단독 `\` | `#`로 바뀌어 색 토글로 처리 |
| 빈 run | 만들지 않음(`sb.Length > offset`일 때만) |

검증:
- 입력은 `Data/String/String_000.wz`에서 `#`가 있는 실제 문자열 **151개**
  (`#t` 12, `#fc` 12, `#$` 4, `#@` 1, `#k` 12, `#c` 90, 무작위 20)
- C# 하네스가 원본 `Parser.Parse`를 호출해 **882개 run**을 덤프
- `crates/wz-db/tests/format_parser_parity.rs` — run 종류/텍스트/색/폰트/
  이미지 id·크기/개행이 모두 일치
- 단위 테스트 7종으로 위 표의 특이점 고정

fixture: `format_parser_input.json`, `format_parser_expected.json`;
C#: `-- formatparse <fixture.json>`.

이로써 ItemTooltip 파이프라인에서 **남은 미검증部分是 글리프 래스터라이제이션과
GDI+ premultiplied/감마 합성뿐**이다(파서 → run → 레이아웃 기하 → 아이콘
확대/배치/불투명 blit/정수 source-over → 세로 배치가 모두 실행 비교됨).

## LuaConsole 문법 강조 (`Resources/Lua.xshd`)

원본 에디터(`FrmLuaEditor`)는 `AppSyntaxModeProvider` → `Lua.xshd`로 강조한다.
ICSharpCode.TextEditor는 WinForms라 로드할 수 없으므로, **설정 파일이 정의한
토큰 경계**를 `wz-lua::highlight`로 옮겼다(색/굵기는 UI 몫).

| 규칙 | 처리 |
|---|---|
| `--[[ … ]]` / `--` | 블록/줄 주석(우선순위 최상) |
| `"…"`, `'…'`(줄 끝에서 중단), `[[ … ]]` | 문자열 |
| `LanguageKeywords` 21개 | 키워드 |
| `AccessKeywords` `self` | 접근 키워드 |
| `Punctuation` 25종(중복 `/` 제거 후) | 구두점 |
| 숫자 | `\d+(\.\d+)?` — xshd에 정규식이 없어(구형 `<Digits>` 기본값) 이 규칙으로 고정 |
| 그 외 | 식별자/공백/기타 |

검증:
- C# 하네스가 **원본 `Lua.xshd`를 실제로 파싱**해 키워드/구두점 목록을 추출하고,
  같은 규칙으로 원본 예제 5개를 토큰화
- Rust 토큰 스트림이 5개 파일에서 **토큰 수와 SHA-256까지 완전 일치**
  (`DumpAnimations` 915, `DumpImages` 659, `DumpSounds` 494, `DumpXml` 324,
  `Helper` 233)
- 원본 예제 파일은 저장소에 넣지 않으므로, 원본 체크아웃이 없으면 규칙 집합
  검사만 수행하고 실제 비교는 건너뛴다(`WZ_C2_EXAMPLES`로 경로 지정 가능)
- BOM은 `strip_bom`으로 제거한다(.NET `ReadAllText`와 동일)

fixture: `crates/wz-lua/tests/fixtures/lua_syntax.json`,
테스트: `crates/wz-lua/tests/lua_syntax_parity.rs`, 단위 테스트 6종,
C#: `-- luasyntax <Lua.xshd> <file.lua>…`.

남는 것: 에디터 UI(콘솔/에디터 창), 색상/폰트 렌더링, `MarkPrevious`
(직전 토큰을 메서드 호출색으로 바꾸는 규칙)는 UI 계층이라 미구현이다.

## ItemTooltip 오프스크린 렌더 (`wz-avatar::item_tooltip_canvas`)

검증된 부품을 실제 RGBA 캔버스로 합친다.

1. `wz_db::format_parser` — `#c`/`#t`/`#fc`/`#@` 토큰 제거(원본 Parser와 일치)
2. `wz_db::item_tooltip_layout` — `picH`/`splitterH`/`iconY`
3. `wz_db::pixel_ops` — 아이콘 2배 확대 + 배치식 + straight-alpha source-over
4. 게임 폰트 래스터(`draw_game_text`, GUI와 동일 경로)

출력: 300×`picH` RGBA. 배경/테두리/구분선은 고정 색, 텍스트는 게임 폰트.

검증:
- 입력은 **실제** 클라이언트 아이콘(`0200.img/02000000/info/icon` 27×30,
  origin `-3,30`)과 실제 `String_000.wz` 서식 문자열
- 300×153, SHA-256 `76cffc4d2e1609536bc2fe2d467011824a54baf35f250cb2cd90b0339eaee526`
  를 fixture로 고정
- `crates/wz-avatar/tests/item_tooltip_canvas_render.rs` 2종(해시 고정,
  아이콘 없이 렌더) 통과
- CLI `wz item-tooltip-render <Data> <fixture.json> [--out out.ppm]`로 같은 해시 출력
- GUI 인스펙터의 아이템 툴팁 경로가 이 렌더러를 사용한다(egui 텍스처 업로드)

남는 한계: 게임 폰트는 GDI+가 아니므로 **원본 픽셀과 동일하지 않다**. GDI+
premultiplied/감마와 글리프 힌팅은 macOS에서 실행할 수 없어 여전히 미검증이며,
이 렌더는 "결정적 회귀 기준"이지 "원본과의 픽셀 동일성" 주장이 아니다.

## `ModelBound` (`Common/Animation/ModelBound.cs`)

정점 배열에서 경계 상자를 계산하는 82줄 struct를 `wz-db::model_bound`로
옮겼다. `Update(vertices, count)`는 원본과 같이 `count % 4 != 0`이면 첫 두
값을 먼저 처리하고 이후 4개씩(사각형 두 점) min/max를 갱신한다.
`GetBound()`는 C# `Math.Round`의 banker's rounding(짝수 반올림)을 사용한다.

검증: C# 하네스 `modelbound`가 원본 `ModelBound.Update`/`GetBound`를 직접
호출한 9케이스(빈 배열, count 2/4/6/8, 음수, `.5` 경계)와 Rust 결과가
f32 비트 단위로 일치한다 (`crates/wz-db/tests/model_bound_parity.rs`).

한계: 원본은 `count % 4 == 3` 같은 잘못된 count에서 `IndexOutOfRangeException`
을 던지지만, Rust는 배열 범위를 넘는 접근을 무시한다(정상 호출자는 4의 배수
또는 2를 넘긴다).

## 스프라이트 호출 기하 (`AnimationGraphics.Draw` / `FrameAnimationData`)

`AnimationGraphics.Draw`는 프레임마다 `SpriteBatch.Draw`를 한 번 호출한다.
회전 0, 배율 1, `SpriteEffects.None`, `Color.White * A0`,
`StateEx.NonPremultipled_Hidef`이며, 위치는 `animator.Position` 평행이동이다.
`FrameAnimationData`의 `ApplyFlip`/`ApplyRotation`은 **텍스처를 구워** origin을
바꾼다.

| 함수 | 규칙 |
|---|---|
| `sprite_destination_scaled` | `(position - origin*scale, size*scale)`, 은행가 반올림 |
| `frame_sprite_call` | source/destination/origin/alpha + 회전 0·배율 1·flip 없음·NonPremultiplied |
| `flipped_origin` | `flipX → w - originX`, `flipY → h - originY` |
| `rotation_bound` | 네 모서리를 회전해 min/max → `ceil` 크기·origin (`Math.Sin/Cos` double 정밀도) |
| 블렌드 상태 | `NonPremultiplied_Hidef`, `Opaque`, `SrcAlphaMask`, `MultiplyRGB` 인자 |

검증:
- 입력은 실제 `Data/Character` 캔버스 **120개**(width/height/origin)
- C# 하네스가 같은 공식을 double로 계산해 5개 위치 × 4개 배율 = 20 목적 사각형,
  flip 4조합, 회전 6각도(0/30/90/180/270/45)를 덤프
- `crates/wz-db/tests/sprite_geometry_parity.rs` 2종이 **모든 값과 4개 블렌드
  상태**를 완전 일치로 확인
- 부동소수 주의: `MathHelper.ToRadians(90)`의 cos가 0이 아니라 `-4.37e-8`이라
  회전 경계가 1px 밀린다(원본도 동일). Rust도 같은 float 상수·double 삼각함수를
  써서 일치시켰다.

fixture: `sprite_frames_input.json`, `sprite_geometry.json`,
CLI: `wz frame-geometry-fixture <Data> --dir Character`,
C#: `-- spritegeometry <fixture.json>`.

남는 것: 실제 GPU 드로우(텍스처 업로드/샘플러/블렌드 적용)는 wgpu 호스트
의존이며, 여기서는 **호출 인자**만 검증했다.

## CPU 스프라이트 샘플링/합성 (`SpriteBatch.Draw` 등가)

`AnimationGraphics.Draw`가 만든 호출 인자를 **실제 픽셀**에 적용한다.

- `extract_rect` — `AtlasRect` 만큼 소스에서 잘라낸다(경계 검사 포함)
- `compose_sprite` — 목적 사각형으로 이동, 크기가 다르면 최근접 샘플링,
  `flip_h`/`flip_v`, `frame.A0` 알파 스케일
- 블렌드
  - `NonPremultiplied_Hidef`: straight-alpha source-over
    (`outC=(Cs*As+Cd*Ad*(255-As)/255)/outA`, `outA=As+Ad*(255-As)/255`,
    각 나눗셈 `+d/2` 반올림)
  - `Opaque`: 소스 복사
  - 그 외(`MultiplyRGB` 등): `ComposeError::UnsupportedBlend`

검증:
- 입력은 실제 `Data/Character` 캔버스 **6개**의 RGBA 픽셀
- 케이스는 AtlasRect 3종(전체/1·4분면/중앙) × flip 2조합 = **36개**
  (블렌드는 케이스 인덱스로 교대, 알파 200/255 혼합)
- C# 하네스가 같은 추출/합성을 120×120 투명 캔버스에 수행
- `crates/wz-db/tests/sprite_compose_parity.rs` — 36개 SHA-256 완전 일치
- 단위 테스트 5종(추출/불투명 flip/클리핑/알파/미지원 블렌드)

fixture: `sprite_compose_input.json`, `sprite_compose.json`,
CLI: `wz sprite-compose-fixture <Data> --dir Character --limit 6`,
C#: `-- spritecompose <fixture.json>`.

남는 것: 실제 GPU 텍스처 업로드/샘플러(선형 보간)·sRGB 변환은 호스트 의존이며,
여기서는 최근접 샘플링 + straight-alpha 규칙만 검증했다.

## LuaConsole 에디터 패널 (egui 색상 렌더)

원본 `FrmLuaEditor`는 ICSharpCode.TextEditor(WinForms)를 쓴다. 여기서는 검증된
토크나이저 결과를 **egui `LayoutJob`**으로 옮겨, 같은 `Lua.xshd` 색으로
표시한다(`wz-gui::panels::lua_editor`).

색 매핑(`Resources/Lua.xshd`):

| 토큰 | 색 |
|---|---|
| Comment | Green `#008000` |
| String/Char/긴 문자열 | Red `#FF0000` |
| Digits | DarkBlue `#00008B` |
| Punctuation | DarkGreen `#006400` |
| LanguageKeywords / AccessKeywords | Blue `#0000FF` |

검증:
- `crates/wz-lua/tests/fixtures/lua_syntax_colors.json` + `lua_syntax_colors`
  테스트로 매핑 고정
- GUI 단위 테스트 2종: 합성 스크립트(토큰 125, 색 5종)와 텍스트 왕복
- 스모크 출력: `SMOKE OK: lua highlight tokens=125 colored=57 colors=5`

패널은 소스 편집 + 강조 미리보기를 제공하며, 기본 소스는 모든 토큰 종류를
포함하는 합성 스크립트다(원본 예제 파일은 저장소에 넣지 않는다).

남는 것: 실제 에디터 위젯(줄 번호, 커서 단위 토큰 재계산, 스크롤 동기화)과
GDI+/TextEditor의 글꼴 힌팅은 UI 의존이라 미구현이다.

### 에디터 거터·커서 재토큰화

- `gutter_text` — `1..=줄수` 거터(줄 수는 `\n`+1)
- `token_at_char` — 문자 오프셋 → 토큰 종류(끝 경계는 다음 토큰)
- `cursor_status` — `줄 L, 열 C · 토큰 Kind`
- `selection_kinds` — 선택 구간과 겹치는 토큰 종류(중복 제거)
- 소스가 바뀔 때만 재토큰화(egui temp 캐시), 선택이 있으면 종류를 함께 표시

검증: GUI 테스트 3종(거터/커서·토큰/선택) + 스모크
`SMOKE OK: lua editor lines=18 cursor=줄 1, 열 9 · 토큰 Comment`.

## OpenAPI 성공(200) 경로 파싱

실제 200 응답은 Nexon API 키가 필요해 캡처하지 못했다. 공식 스키마를 따른
fixture로 파싱을 고정했다.

- `parse_character_basic_json` / `parse_character_id_json` 공개
- fixture `nexon_character_basic_200.json`(12필드)로 값·`look/<CODE>` 추출 확인
- malformed 본문은 `ApiError::Json`
- 목 서버 200 왕복(`http_mock.rs`)과 함께 성공 경로 파싱이 검증됨

테스트: `crates/wz-openapi/tests/success_fixture.rs` (3종).

## 플러그인 리본 주입 모델 (`PluginContext.AddRibbonBar`)

원본은 DevComponents `RibbonBar`를 만들어 패널에 넣는다. 컨트롤을 만들 수 없어
**배치 규칙**을 `wz-db::plugin_ribbon`으로 옮겼다.

1. 탭 이름을 `OrdinalIgnoreCase`로 찾는다(없으면 `无法找到RibbonPanel。`)
2. 기준은 `ribbonPanel.Controls[0]`(가장 최근 추가된 바)
3. 새 바 `Location = (last.X + last.Width, last.Y)`,
   `Size = (max(1, width), last.Height)`
4. `Controls.Add` 후 `SetChildIndex(bar, 0)` → 새 바가 인덱스 0

따라서 같은 탭에 연속 추가하면 오른쪽으로 이어 붙고, 폭 0/음수는 1로
클램프되어 다음 바 위치에 영향을 준다.

검증:
- C# 하네스가 실제 `PluginContext`(provider=null)를 생성해 사용 가능함을
  확인(`context_created=true`)하고, 같은 규칙으로 6개 호출을 계산
- 탭 3개(초기 바 포함), 호출 6개(대소문자 혼용·폭 0·음수·없는 탭·빈 패널)
- `crates/wz-db/tests/plugin_ribbon_parity.rs` — 호출별 좌표/오류와 최종
  패널 바 순서가 완전 일치(예: 폭 0→1이라 다음 바 x가 211)
- 단위 테스트 4종

fixture: `plugin_ribbon_input.json`, `plugin_ribbon.json`,
C#: `-- pluginribbon <PluginBase.dll> <fixture.json>`.

남는 것: 실제 `RibbonBar`/`RibbonPanel` 위젯 생성과 `OnLoad()` 안에서의
호출 순서(플러그인별)는 WinForms 호스트 의존이다.

## 오프스크린 wgpu 업로드/샘플링/블렌드 (`wz-gui::offscreen`)

GUI가 쓰는 것과 같은 `wgpu` 30으로, CPU에서 만든 RGBA 스프라이트를 텍스처로
업로드하고 화면 크기 쿼드에 그린 뒤 readback 한다. 창/서피스가 필요 없다.

- 업로드: `Rgba8Unorm`, `TEXTURE_BINDING | COPY_DST`
- 샘플러: `Nearest` / `Linear`(ClampToEdge)
- 블렌드: straight-alpha source-over
  (`color: SrcAlpha/OneMinusSrcAlpha`, `alpha: One/OneMinusSrcAlpha`)
- 렌더 타깃: `Rgba8Unorm` + `COPY_SRC`, row padding 256 정렬
- readback SHA-256 고정

검증(실제 GPU 실행):
- 2×2 스프라이트(불투명 빨강/초록, 반투명 파랑, 투명) → 4×4·8×8 렌더
- `nearest_4x4` `6231e73b…d891`, `nearest_8x8` `9b503e6e…302c`,
  `linear_8x8` `42a03bc3…2644`를 fixture로 고정
- Nearest와 Linear 해시가 다름을 확인
- **premultiplied 관찰**: 반투명 파랑 `(0,0,255,128)`이 GPU 블렌드 후
  `(0,0,128,128)`로 기록된다. 즉 이 경로는 GDI+의 premultiplied와 같은
  계열이며, CPU `sprite_compose`(straight-alpha)와 값이 다르다.
- GPU 어댑터가 없으면 테스트는 skip

fixture: `crates/wz-gui/tests/fixtures/offscreen_sprite.json`,
테스트: `offscreen::tests`, `offscreen_hash_tests` (GUI 68개에 포함),
스모크: `SMOKE OK: gpu sprite nearest 8x8 sha256=…` / `linear 8x8 …`.

## 플러그인 이벤트/무효화 모델 (`PluginContext` 이벤트, `Invalidate`)

WinForms 없이 관찰 가능한 규칙만 옮겼다(`wz-db::plugin_events`).

- **이벤트**: `SelectedNode1/2/3Changed`, `WzOpened`, `WzClosing`,
  `MainStyleChanged`. 구독 순서대로 호출되고, `-=`는 **마지막 일치 핸들러**를
  제거한다(`Delegate.Remove`). 없는 핸들러 제거는 무시.
- **무효화**: `Invalidate(rect)`는 대기 영역과 **합집합**, `Invalidate()`는
  전체 무효화로 부분 영역을 흡수한다. `Update()`가 대기 영역을 **한 번의
  페인트**로 소비하며, 무효 영역이 없으면 Paint를 발생시키지 않는다.
  `Refresh()` = Invalidate + Update.

검증:
- C# 하네스가 **실제 .NET 멀티캐스트 델리게이트**와
  `System.Drawing.Rectangle.Union`으로 같은 시나리오를 실행
- 구독 7건(중복 포함)/해제 3건/발생 5건, 무효화 10단계
- `SelectedNode1Changed`는 `[1,2,1]` → `-=1` 후 `[1,2]`
- `MainStyleChanged` `[5,5]` → `-=5` 후 `[5]` (마지막만 제거)
- Paint: `(0,0,15,15)`, `Whole`, `Whole` (전체 무효화가 이후 부분 무효화를 흡수)
- `crates/wz-db/tests/plugin_model_parity.rs` 완전 일치, 단위 테스트 5종

fixture: `plugin_model_input.json`, `plugin_model.json`,
C#: `-- pluginmodel <fixture.json>`.

남는 것: 실제 컨트롤의 WM_PAINT 큐/스레드 선점과 `BeginInvoke` 순서는
WinForms 메시지 루프 의존이라 모델링하지 않았다.

## 프레임 텍스처 베이킹 (`ApplyFlip` / `ApplyRotation`)

원본은 `RenderTarget2D` + `SpriteBatch.Draw`로 텍스처를 구워 origin을 바꾼다.
GPU 없이 **역방향 최근접 샘플링**으로 같은 결과를 만든다
(`wz-avatar::frame_bake`).

- **flip**: 같은 크기에서 픽셀을 좌우/상하 반전하고
  `origin = flipped_origin(w, h, origin, fx, fy)`
- **rotation**: `((angle+360)%360)` 정규화(0이면 항등),
  `rotation_bound`(f64 삼각함수, `MathHelper.ToRadians` float 상수)로
  새 크기/origin, `q = dest - newOrigin`, `v = R(-θ)q`,
  `src = Math.Round(origin + v)`(은행가 반올림)

검증:
- 입력은 실제 `Data/Character` 캔버스 6개의 픽셀/origin
- 케이스: flip 4조합 × 6 + 회전 5각도(30/45/90/180/270) × 6 = **54개**
- C# 참조 구현과 `width/height/origin` 및 픽셀 **SHA-256 완전 일치**
- `crates/wz-avatar/tests/frame_bake_parity.rs` 1종 + 단위 테스트 4종
  (예: 44×43 → 90°에서 60×60, origin `[16,16] → [28,22]`)

fixture: `frame_bake_input.json`, `frame_bake_expected.json`,
C#: `-- framebake <fixture.json>`.

한계: XNA `SpriteBatch` 기본 샘플러는 **선형**이지만 결정적 비교를 위해
최근접으로 고정했다. 실제 GPU 베이킹(선형/감마)은 wgpu 오프스크린 경로로는
가능하지만 C# `GraphicsDevice` 실행이 macOS에서 불가해 대조하지 못했다.

## 메인 윈도우 탭/명령 수명주기

WinForms/DevComponents 컨트롤 없이 관찰 가능한 상태 전이만 옮겼다
(`wz-db::main_window`).

- **탭**: `AddTab`은 끝에 추가하고 선택을 바꾸지 않는다. 첫 탭은 자동 선택
  (컨트롤 전제). `select(index)`는 범위 밖이면 상태를 바꾸지 않는다.
- **명령**: 등록 순서가 표시/디스패치 순서. `requires_selection` 명령은 선택
  노드 유무에 따라 `Enabled`가 재계산되고, 비활성/미등록 디스패치는 실행되지
  않는다(`MainForm.cs:1388`의 버튼 토글 패턴).
- **OnLoad**: `loadedPlugins` 순서대로 호출하고, 예외는 플러그인별로 기록한 뒤
  다음 플러그인으로 계속한다(`PluginManager.PluginOnLoad`).

검증:
- C# 하네스가 **실제 `PluginContext` + fixture 플러그인 어셈블리**를 로드해
  활성화 순서 `[AlphaPlugin, DerivedPlugin]`을 얻음 (기존
  `plugin_entries_activated.json`과 동일)
- 탭 3개/선택 3회(범위 밖 포함), 명령 3개/선택 이벤트 3회/디스패치 4회,
  OnLoad 3건(중간 실패 포함)이 완전 일치
- `crates/wz-db/tests/main_window_parity.rs` 1종 + 단위 테스트 3종

fixture: `main_window_input.json`, `main_window.json`,
C#: `-- mainwindow <PluginBase.dll> <plugin.dll> <fixture.json>`.

가정: 첫 탭 자동 선택과 부분 선택 해제 시의 재선택은 컨트롤 없이 확인할 수
없어 모델에서 명시한 규칙을 따른다(문서화).

## LuaConsole 콘솔 패널 (실행 이력/입력/Run)

원본 `FrmConsole`은 WinForms 콘솔이다. egui 패널로 출력 이력/입력/Run을
재현하고, 실행은 **검증된 `wz_lua::Sandbox`**에 위임한다
(`wz-gui::panels::lua_console`).

- `ExecutionOutcome::{Values, Error}` — 청크 반환값(문자열화) 또는 오류
- `ConsoleModel::submit` — 명령 이력 + 반환값별 출력(없으면 `(반환값 없음)`),
  오류는 오류 항목, 제출 후 입력 비움. 빈 입력은 무시
- `thread_local` 샌드박스로 프레임 간 전역 상태 유지
- 반환값/오류/명령/시스템 항목을 모노스페이스 + 색으로 렌더

검증(GUI 73개 테스트):
- `return 1+2, 'lua'` → `["3","lua"]`
- `error('boom')` → 오류 메시지에 `boom`
- 이력 순서(Command→Output)/입력 초기화/빈 입력 무시/오류 기록
- `host_call`이 콘솔 샌드박스에서도 동작
- 스모크: `SMOKE OK: lua console values=2 [3, lua]`

남는 것: 원본 콘솔의 `print` 리다이렉트, 명령 히스토리(↑/↓), 자동완성,
`DoStringAsync` 취소 훅은 UI 의존이라 미구현이다.

## LuaConsole 출력/명령 이력 (`LuaEnvironment`, `ConsoleModel`)

원본 `FrmConsole.LuaEnvironment`는 `env:Write/WriteLine`으로 콘솔에 출력하고,
2개 이상 인자는 C# `string.Format`으로 포맷한다. 예:
`env:WriteLine('"{0}" not loaded.', topWzPath)`.

- `wz_lua::format_dotnet` — `{n}`/`{{`/`}}` 지원, 잘못된 인덱스/괄호는
  `FormatException` 오류(원본과 같이 Lua 오류로 전파)
- `Sandbox`가 `env.Write/WriteLine`(+소문자 `write/write_line`)을 등록하고
  출력 버퍼에 누적. `drain_output()`으로 회수
- `env:Write(...)`의 self 인자는 제거해 JSON 필드(`env.tag`)와 공존
- GUI `ConsoleModel`은 제출 시 `commands`에 명령을 쌓고, `env` 출력 →
  반환값 순으로 이력에 남긴다. ↑/↓로 명령 이력 탐색

검증:
- fixture `crates/wz-lua/tests/fixtures/lua_env_output.json`:
  포맷 4건(`"{0}" not loaded.`, `{0} + {1} = {2}`, `{{literal}}`, 인자 없음),
  오류 4건, `env` 스크립트 6건(대소문자 메서드, nil, 빈 인자, 개행)
- `crates/wz-lua/tests/lua_env_output.rs` 4종 통과
- GUI 콘솔 테스트 2종(이력 ↑/↓, env 출력→반환값 순서) 추가(총 75)
- 스모크: `SMOKE OK: lua env output=hi lua`

남는 것: 원본의 `print` 전역 리다이렉트는 소스에 없어(스크립트는 `env:` 사용)
구현하지 않았고, `DoStringAsync` 취소 토큰/디버그 훅도 미구현이다.

## LuaConsole 취소 계약 (`DoStringAsync`)

원본 `LuaSandbox.DoStringAsync`는 `CancellationToken` 등록 시
`SetDebugHook(Count, 1)`을 걸고, 취소되면 `Lua.State.Error("Operation cancelled.")`로
청크를 중단한 뒤 훅을 제거한다.

`wz-lua` 구현:
- `do_string_with_cancel(chunk, &Arc<AtomicBool>)` — 매 명령어 훅에서 플래그 확인
- `do_string_interruptible(chunk, should_cancel)` — 판정 클로저(테스트/호스트 훅)
- 오류 메시지는 원본과 같은 `Operation cancelled.`, 종료 후 `remove_hook()`

검증(fixture `lua_cancel.json` + `lua_cancel.rs` 2종):
- `while true do end` + 즉시 취소 → 오류에 `Operation cancelled.`
- `for i=1,1000` 100만 훅 제한 → `500500` 정상 반환
- 같은 루프 10훅 제한 → 취소(중단 지점 결정적)
- 사전 취소 플래그 → 실행 즉시 취소
- 취소 후 **같은 샌드박스 재사용**: `return 'alive'` 성공, 전역(`x=41`) 유지

차이: 원본은 `Task.Run`(별도 스레드)에서 실행하지만, 여기서는 동기 실행 +
훅 중단이다(관찰 결과는 동일한 오류/중단).

## macOS에서 실행 불가로 남는 항목 (근거)

- **GDI+ 비교 불가**: macOS에 `System.Drawing` GDI+ 백엔드가 없어
  `Graphics.MeasureString`/`DrawString`/`DrawImage`의 premultiplied·감마·
  힌팅을 실행할 수 없다. 현재 근거는 (a) 게임 폰트 기반 오프스크린 렌더 해시,
  (b) wgpu에서 관찰한 premultiplied readback(`(0,0,255,128)→(0,0,128,128)`),
  (c) CPU straight-alpha 합성이며, GDI+ 자체와의 픽셀 동일성은 주장하지 않는다.
- **WinForms 컨트롤 인스턴스화**: `System.Windows.Forms`/DevComponents
  `RibbonBar`/`SuperTabControl`은 Windows 전용이라 macOS에서 로드/생성할 수
  없다. 그래서 리본 배치·이벤트/무효화·탭/명령 수명주기는 **모델 + C# 참조
  하네스**로 검증했고, 실제 컨트롤 인스턴스화/`Invalidate()` 호출은 미실행이다.

## ItemTooltip `#t` 링크 치환 (`ReplaceDescTags`)

원본은 `Regex.Replace(@$"#(t)\s*(\d{{1,9}}).*?#", ...)`로 `#t<id>…#`를
아이템/장비 이름으로 바꾼다.

- `#t` 뒤 공백 허용, 숫자는 **최대 9자리**만 id로 사용(나머지는 닫는 `#`까지 폐기)
- 닫는 `#`이 없으면 매치하지 않아 원문 유지
- 이름 조회: `StringItem` → `StringEqp` → `id.toString()`
- `replace_desc_tags_full`은 `#cosmetic_EULO#` 치환 후 `#t`를 처리

이 과정에서 기존 포팅의 **버그를 발견·수정**했다: 이전 구현은 숫자를 전부 읽고
`len <= 9`일 때만 치환해서, 10자리 이상이면 원본과 달리 치환하지 않았다.

검증:
- 입력은 실제 `String/Item.img`에서 `#t`가 있는 40개(desc/desc_leftalign)
  + 경계 4개(10자리 id, 공백 변형, 닫는 `#` 없음, 링크 아님)
- C# 하네스가 **실제 `StringLinker`와 .NET `Regex`**로 같은 치환 수행
- `crates/wz-db/tests/desc_tag_parity.rs` 44케이스 완전 일치
- 단위 테스트 8종(item_tooltip_extra) 통과

fixture: `desc_tag_cases.json`, `desc_tag_expected.json`,
C#: `-- desctags <String_000.wz> <fixture.json>`.

## ItemTooltip 공통 속성 문자열 (`GetItemPropString`)

`ItemStringHelper.GetItemPropString`을 `wz-avatar::gear_tooltip`에 옮겼다.
`GetGearPropString` 위임 항목은 기존 `gear_prop_line`을 그대로 쓴다.

| 키 | 규칙 |
|---|---|
| `tradeBlock` / `tradeAvailable` / `only` / `accountSharable` / `sharableOnce` / `accountSharableAfterExchange` / `mintable` | `gear_prop_line` 위임 |
| `useTradeBlock` | 0이면 없음, 아니면 `사용시 교환 불가` |
| `exchangeableOnce` | 0이면 없음, 아니면 `1회 교환가능 (사용 또는 거래 후 교환불가)` |
| `quest` / `pquest` | 0이면 없음 |
| `multiPet` | 0/1 **모두** 문자열(일반펫/멀티펫) |
| `permanent` | 0이면 없음, 아니면 `마법의 시간이 끝나지 않는 미라클 펫입니다.` |

추가로 `GetItemTopAttributeString`의 순서/분기(501·502·516 특례,
`exp_minLev`+`accountSharable`, `sharableOnce` 우선, 펫 기본 `multiPet 0`,
`mintable`은 키 존재 여부)를 `item_top_attribute_lines`로 옮겼다.

검증:
- 입력은 실제 아이템 `info`에서 뽑은 **300개**(tradeBlock 277, accountSharable 11,
  quest 9, only 2, pquest 1) + 경계 3개(`multiPet` 0/1, `permanent` 1)
- C# 하네스가 **실제 `ItemStringHelper.GetItemPropString`** 을 호출
- `crates/wz-avatar/tests/item_prop_parity.rs` 303케이스 완전 일치

fixture: `item_prop_cases.json`, `item_prop_expected.json`,
CLI: `wz item-prop-cases <Data> --limit N`,
C#: `-- itemprops <fixture.json>`.

`RenderHelper.DrawV6SkillDotline`은 `Resource.UIToolTip*_img_Skill_Frame_dotline_c`
비트맵을 `TextureBrush`로 타일링하는 GDI+ 코드라 **미이식**이다(리소스 비트맵
부재 + 브러시 타일링이 GDI+ 의존).

## `GetGearPropString` signFlag 변형

`gear_prop_line`은 signFlag=0으로 고정돼 있었다. 원본은 signFlag를 받아
부호 처리를 바꾼다.

| signFlag | 부호 |
|---|---|
| 0 (기본) | `value > 0`일 때만 `+` |
| 1 | **항상 `+`** — 음수면 `STR : +-5`처럼 된다(원본 그대로) |
| 2 | 항상 없음 |

`gear_prop_line_with_sign(key, value, sign_flag)`로 분리했고, 기존
`gear_prop_line`은 0으로 위임한다.

검증:
- 입력은 실제 `Data/Character` 장비 `info`의 서로 다른 (키, 값) 33개 +
  경계 24개(6키 × 값 -5/0/5/12), GearPropType이 아닌 3키(`notSale`/`pieced`/`price`) 제외
- C# 하네스가 **실제 `ItemStringHelper.GetGearPropString(..., signFlag)`** 를
  0/1/2로 호출
- `crates/wz-avatar/tests/gear_prop_parity.rs` — 54케이스 × 3 flag = **162행**
  완전 일치 (예: `incSTR -5` → `STR : -5` / `STR : +-5` / `STR : -5`)

fixture: `gear_prop_cases.json`, `gear_prop_expected.json`,
C#: `-- gearpropsigns <fixture.json>`.

남는 것: `GetGearPropString22`(2열 포맷)는 별도 함수라 미이식이다.

## `GetGearPropString22` (2열 라벨/값)

`(라벨, 값)` 2열 포맷을 `gear_prop_pair(key, value, sign_flag)`로 옮겼다.

- 반환은 `Option<(Option<String>, Option<String>)>`
  - 각 원소는 `null` 가능(예: `only`는 값이 0이면 라벨 null)
  - 원본 22 버전의 `default:`(GearPropType이지만 표시 문자열 없음, 예 `cash`)는
    **null 배열이 아니라 null 원소 2개짜리 배열**이므로 `Some((None, None))`
- `signFlag` 0/1/2 규칙은 `GetGearPropString`과 동일
- `attackSpeed`는 원본에서 **주석 처리**되어 있어 포함하지 않았다
- `tradeAvailable`/`accountShareTag`는 값별 중첩 switch를 그대로 옮겨
  1/2 이외 값은 `(None, None)`
- 단일 문자열 케이스(`knockback`, `Etuc`, `CuttableCount`, `inc*_inc*` 조합 등)는
  라벨만 채우고 값은 null

검증:
- 입력은 실제 장비 (키, 값) 54케이스 × signFlag 3 = **162행**
- C# 하네스가 **실제 `ItemStringHelper.GetGearPropString22`** 를 호출해
  `pair_null`/`label`/`value_text`를 덤프
- `crates/wz-avatar/tests/gear_prop_pairs_parity.rs` 완전 일치
  (예: `notExtend 1 → (" (연장 불가)", null)`, `only 0 → (null, null)`)

fixture: `gear_prop_cases.json`, `gear_prop_pairs_expected.json`,
C#: `-- gearproppairs <fixture.json>`.

## 스킬 점선 타일 기하 (`RenderHelper.DrawV6SkillDotline`)

원본은 `TextureBrush(picCenter)`를 `(x1, y)`로 이동한 뒤
`FillRectangle(x1, y, x2 - x1, picCenter.Height)`를 채운다. 즉 점선은 `x1`에서
비트맵 폭 간격으로 타일링되고 오른쪽은 `x2`에서 잘린다.

`skill_dotline_tiles(x1, x2, y, dot_width, dot_height)`가 타일 사각형 목록을
돌려준다. 점 비트맵은 GDI+ 리소스라 폭/높이는 호출자가 준다(이번 검증은
`4×1`, `4×2`, `3×2` 등 fixture 값).

검증:
- 케이스 7개(부분 타일, 정확히 나누어떨어짐, `x2 <= x1`, 폭/높이 0, 음수 x1)
- C# 참조 구현(타일링 전사)과 **모든 사각형 완전 일치**
- 단위 테스트 3종

fixture: `dotline_cases.json`, `dotline_expected.json`,
C#: `-- dotline <fixture.json>`.

한계: 브러시 자체(비트맵 픽셀·보간)는 GDI+ 의존이라 미이식이다.

## 아이템 분류명 (`GetItemCategoryName`)

`item_category_name(kind)` — `Consume`/`Install`/`Etc`/`Cash`/`Pet` →
소비/설치/기타/캐시/펫, 그 외(`Unknown`)는 `None`.

검증: C# 하네스가 **실제 `ItemStringHelper.GetItemCategoryName`** 을
`Item.ItemType` 6개 값에 대해 호출해 완전 일치
(`item_category_cases.json`, `item_category_expected.json`).

## 스킬 요구량 라벨 (`GetSkillReqAmount`)

`item_category_name`에 이어 `GetSkillReqAmount(skillID, reqAmount)`을 옮겼다.
`skillID / 10000`으로 동물 계열을 고른다.

| `skillID / 10000` | 라벨 |
|---|---|
| 11200 | 巨熊 |
| 11210 | 雪豹 |
| 11211 | 猛禽 |
| 11212 | 猫咪 |
| 그 외 | ？？ |

형식: `[需要{동물}技能点: {N}]`

검증:
- 실제 C# `ItemStringHelper.GetSkillReqAmount` 호출
- 케이스 13개 × reqAmount 7/1 = 26행
  (경계 111999999/112000000/112099999/112100000, 미지원 112130000, 음수/0 포함)
- `crates/wz-db/tests/skill_req_parity.rs` 완전 일치
- 단위 테스트: 소형 ID `11200`은 `/10000 == 1`이라 매칭되지 않음을 고정

fixture: `skill_req_cases.json`, `skill_req_expected.json`,
C#: `-- skillreqamount <fixture.json>`.

## 가격/수치 표기 (`ToCJKNumberExpr`)

`to_cjk_number_expr(value, detailed)`로 두 모드를 옮겼다.

- `detailed = false`: `경/조/억/만` 블록을 공백으로 구분
  (`123456789 → "1억 2345만 6789"`, 음수는 `-` 접두)
- `detailed = true`: 자리마다 `십/백/천`, 블록마다 `만/억/조/경`.
  0은 **1~3개 연속일 때만 하나로** 압축(`10001 → "1만01"`)
- 0은 `"0"`, 음수는 절댓값으로 변환 후 계산

검증:
- 입력은 실제 아이템 `info/price` 값 120여 개 + 경계 15개 = **130케이스**
  (0/1/9999/10000/10001/1e8/1e12/1e16/`i64::MAX`/음수 포함)
- C# 하네스가 **실제 `ItemStringHelper.ToCJKNumberExpr(value)` 와
  `(value, true)`** 를 호출
- `crates/wz-db/tests/cjk_number_parity.rs` — plain/detailed **260문자열** 완전 일치
  (예: `i64::MAX` → plain `922경 3372조 368억 5477만 5807`,
  detailed `9백2십2경3천3백7십2조03백6십8억…`)
- 단위 테스트 2종

fixture: `cjk_number_cases.json`, `cjk_number_expected.json`,
C#: `-- cjknumber <fixture.json>`.

## 가격 축약 표기 (`ToThousandsNumberExpr`) 와 몹 스킬명

### `to_thousands_number_expr(value, is_msea)`

- KMS(기본): 1e9/1e6/1e3 이상을 **소수 1자리 반올림** 후 `B`/`M`/`K`
  (`Math.Round(x,1)` = banker's rounding). 1000 미만은 그대로
- MSEA: `Q/T/B/M/K` 블록을 공백으로 구분(내림 나눗셈)
- 0은 `"0"`, 음수는 `-` 접두. `i64::MIN`은 C# unchecked 부정으로 `"-"`만 남는다

### `get_mob_skill_name(id)`

`GetMobSkillName`의 51개 ID → 한글명, 그 외 `None`.

검증(실제 C# 실행):
- 가격/경계 **142케이스** × 두 모드 = 284문자열 완전 일치
  (실제 아이템 `info/price` + 999/1000/1500/1e9/1.5e9/1234567890/`i64::MAX`/`i64::MIN` 등)
- 몹 스킬 ID **63개**(스위치 전체 + 인접/미지원) 완전 일치
- 단위 테스트 3종

fixture: `thousands_cases.json`, `thousands_expected.json`,
`mob_skill_cases.json`, `mob_skill_expected.json`,
C#: `-- thousands <fixture.json>`, `-- mobskill <fixture.json>`.

## 소형 포맷터 (`GetMobCategoryName`/`GetAttackSpeedString`/`GetGearGradeString`/`GetGearPropDiffString`)

| 함수 | 규칙 |
|---|---|
| `get_mob_category_name` | 0→无形态, 1~8 동물/식물/어류/파충류/정령/악마/불사/무형, 그 외 None |
| `get_attack_speed_string` | 2·3 매우빠름, 4·5 빠름, 6 보통, 7·8 느림, 9 매우느림, 그 외 숫자 |
| `get_gear_grade_string` | B/A/S/SS/Special 라벨, `C`는 원본 주석이라 None |
| `gear_prop_diff_string` | 값 > 기준이면 `#$y{문자열}# ({기준} #$e+N#)`(또는 `%` 변형), 목록에 없는 속성은 공백 접미사 |

검증(실제 C# 실행):
- 몹 분류 12케이스(-1~10), 공격속도 13케이스(0~12), 등급 7케이스
- 비교 문자열 **45케이스**(9키 × 값/기준 5조합)
- `crates/wz-avatar/tests/small_formatters_parity.rs` 완전 일치, 단위 테스트 3종

fixture: `mob_category_cases.json`, `attack_speed_cases.json`,
`gear_grade_cases.json`, `gear_diff_cases.json`, `small_formatters_expected.json`,
C#: `-- smallformatters <fixture-dir>`.

## 3열 비교 문자열과 직업 제한 (`GetGearPropDiffString22`, `GetExtraJobReqString*`)

- `gear_prop_diff_pair(key, value, standard)` → `(라벨, 값, 접미사)`.
  값 > 기준일 때만 접미사가 붙고, 접미사 목록에 없는 속성은 `null`.
  (`#$e` 색 토큰은 22 버전에서 `$e`, 1열 버전에서 `$y`)
- `extra_job_req_string(spec_job)` — 31개 직업 코드 → `… 착용 가능`
- `extra_job_req_string_list(spec_jobs, is_msn_mode)`
  - 일반 모드: 1→히어로/팔라딘, 2→아크메이지 3종, 4/11/12/22/32/172 이름, 그 외 숫자
  - MSN 모드: `11,12,13,14,15,51` 특례(시그너스), 아니면 `job/10` 평균으로 계열
    (0 모험가, 1 시그너스, 2 영웅, 3 레지스탕스, 4 새벽의 진, 6 노바,
    15 레프, 16 아니마, 17 강호, 18 샤인, 19 마족)
  - 결과가 비면 `None`(원본 `null`)
  - **원본은 빈 목록 MSN 모드에서 `DivideByZeroException`** — Rust는 `None`으로
    안전하게 처리한다(문서화된 차이).

검증(실제 C# 실행):
- 비교 45케이스(9키 × 값/기준 5조합), 직업 ID 35개, 목록 12개
- `crates/wz-avatar/tests/diff22_jobreq_parity.rs` 완전 일치, 단위 테스트 2종

fixture: `gear_diff_cases.json`, `job_req_cases.json`, `job_req_lists.json`,
`diff22_jobreq_expected.json`,
C#: `-- diff22jobreq <fixture-dir> <gear_diff_cases.json> <job_ids> <job_lists>`.

## 장비 타입명 (`GetGearTypeString`)

`gear_type_string(name)` — `GearType` 이름 → 한글 라벨. 원본 switch의 139개
그룹(156개 이름)을 그대로 옮겼고, 그 외는 `None`이다. `body`는 원본에서
주석 처리되어 `None`이다.

검증: C# 하네스가 `Enum.GetNames(typeof(GearType))` **161개 전체**에 대해 실제
`ItemStringHelper.GetGearTypeString` 을 호출한 결과와 완전 일치
(`crates/wz-db/tests/gear_type_names_parity.rs`), 단위 테스트 1종.

fixture: `gear_type_names_expected.json`,
C#: `-- geartypenames`.

## 장비 직업 제한 (`GetExtraJobReqString(GearType, …)`, `GetAstraExtraJobReqString`)

- `extra_job_req_string_for_gear(gear_type, has_req_spec_jobs, astra, id)`
  - 51개 그룹: 고정 문자열(예 `desperado`), `GetExtraJobReqString(specJob)` 위임
    (예 `aranPendulum` → 21), `shield`/`cygnusGem` 아스트라 특례
  - `shield`: `hasReqSpecJobs`가 아니고 아스트라 표에 id가 있으면 그 직업명,
    아니면 `None`
  - `cygnusGem`: 아스트라가 있으면 그 직업명, 없으면 `시그너스 기사단 착용 가능`
- `get_astra_extra_job_req_string(table, id)` — `JobName`의 끝 `(N차)`를 제거해
  `"{직업} 착용 가능"` (`Regex.Replace` 규칙)

검증:
- GearType **161개 이름** × 4시나리오(아스트라 없음 / id=0 표(job 114) /
  id=7 표(job 112) / `hasReqSpecJobs=true`) = **644행**
- C# 하네스가 실제 `GetExtraJobReqString`/`GetAstraExtraJobReqString` 호출
- `crates/wz-avatar/tests/astra_job_parity.rs` 완전 일치, 단위 테스트 2종

fixture: `astra_job_names.json`, `astra_job_expected.json`,
C#: `-- astrajob <names.json>`.

## 아이템 분류 판정 (`Item.GetItemType`)

`item_type(code)` — ID의 백만 단위로 분류한다.

| `code / 1000000` | 결과 |
|---|---|
| 2 | Consume |
| 3 | Install |
| 4 | Etc |
| 5 | `code / 10000 == 500`이면 Pet, 아니면 Cash |
| 그 외 | Unknown |

`ItemType::name()`은 C# `ToString()`과 같은 이름을 돌려주고,
`item_category_name`과 조합하면 툴팁 분류명이 된다.

검증: 실제 `Data/Item`의 아이템 ID **598개** + 경계 18개(0/1/1e6/1_999_999/
2e6/5e6/5_009_999/5_010_000/6e6/-1/`i32::MAX` 등) = **616행**을 실제 C#
`Item.GetItemType` + `GetItemCategoryName` 결과와 비교
(`crates/wz-db/tests/item_type_parity.rs`). 단위 테스트 1종.

fixture: `item_type_cases.json`, `item_type_expected.json`,
C#: `-- itemtypes <ids.json>`.

## 잠재능력 (`Potential` 요약/옵션타입/레벨)

`Item/ItemOption.img`의 문자열 요약을 GDI 없이 계산하는 부분을 옮겼다
(`wz-db::potential`).

- `convert_summary(summary, props, props_f)` — `stringSummary`의 `#<GearPropType>`를
  값으로 치환. 원본은 **이름 길이 내림차순**으로 정렬해 접두 관계
  (`incSTR`/`incSTRr`)에서 긴 이름이 먼저 바뀌게 한다. 같은 길이는 접두 관계가
  될 수 없어 정렬 불안정성이 결과에 영향이 없다.
- `potential_level(reqLevel)` — `<=0 → 1`, `>=200 → 20`, 그 외 `(req+9)/10`
- `check_option_type(optionType, gearType)` — `GearType` 숫자 값 기반
  (0/10/11/20/40/51~55), `Gear.IsWeapon`/`IsSubWeapon` 포함
- `is_potential_ex(code)` — `code / 1000 % 10 == 2`
- `potential_to_string(code, summary, weight)` — `d6 + " " + summary(+ " - weight")`
- `gear_type_value(name)` — `GearType` 161개 이름 → enum 값

검증(실제 C# 실행):
- 입력은 실제 `ItemOption.img`의 `(code, level)` **600개**(코드당 2레벨,
  300코드) + 옵션타입 7종 × GearType 161개 = 1,127 판정 + 레벨 215개
- C# 하네스가 실제 `Potential.CreateFromNode`/`ConvertSummary`/`ToString`/
  `IsPotentialEx`/`CheckOptionType`/`GetPotentialLevel` 호출
- `crates/wz-db/tests/potential_parity.rs` 완전 일치
  (예: `1/level1 → "STR +1"`, `"000001 STR +1"`)
- 단위 테스트 5종

fixture: `potential_cases.json`, `potential_expected.json`,
CLI: `wz potential-cases <Data> --levels-per-code 2`,
C#: `-- potcases <Item_000.wz> <fixture.json>`.

한계: `PotentialTooltipRender`의 GDI+ 래스터/색상은 여전히 미검증이다(문자열만).

## 세트 아이템 (`SetItem.CreateFromNode`)

GDI와 무관한 세트 데이터 파싱/그룹 결합을 `wz-avatar::set_item`으로 옮겼다.

- `ItemID` 파트: 단일 값이면 그 ID 하나, 자식이 있으면 `representName`/`typeName`/
  `byGender` + 숫자 키(0부터 가능) → ID 집합
- `Effect`: 단계별 `GearPropType` 값, `Option`(잠재능력 참조 → `Potential.CreateFromNode`),
  `OptionToMob`(1..N, `mob`/`mobName`/속성), `activeSkill`(0..N, `id`/`level`),
  `bonusByTime`(0..N, `termStart`/속성)
- `Desc`: `weapon`/`subweapon`/`pocket`/`emblem` 그룹을 `CombinePart`로 병합.
  병합 파트 ID는 **전체 파트의 최대 ID + 1**, 병합된 기존 파트는 제거,
  `RepresentName`은 Desc 값, `TypeName`은 `GetGearTypeString(weapon|subWeapon|pocket|emblem)`.
- `Potential` 노드 파싱(`wz-db::potential::from_node`)도 추가: `info`의
  optionType/reqLevel/weight/string과 `level/<pLevel>` 속성 → `ConvertSummary()`

검증(실제 C# 실행):
- 입력은 실제 `Etc/SetItemInfo.img` **644개 세트** + `Item/ItemOption.img`
- C# 하네스가 실제 `SetItem.CreateFromNode` + `Potential.CreateFromNode`를 실행해
  파트/이펙트/옵션/몹/액티브스킬/시간보너스 구조 전체를 덤프
- `crates/wz-avatar/tests/set_item_parity.rs` — 644개 구조 **완전 일치**
  (예: 6번 세트의 무기 파트 13개 ID 병합, `Option` 30291/10241 요약)
- 단위 테스트 4종(파트/이펙트/Desc 병합/Option 참조)

fixture: `crates/wz-avatar/tests/fixtures/set_items_expected.json`,
C#: `-- setitems <Etc_000.wz> <Item_000.wz>`.

한계: 세트 툴팁의 GDI+ 그리기/색상은 미검증이다(구조/문자열까지).

### 색상 run 렌더 (`item22ColorTable`)

`ItemTooltipRender22`의 색 테이블을 그대로 쓴다.

| 토큰 | 색 |
|---|---|
| `c` | `#FFCC00` (Equip22BrushEmphasis) |
| `$r` | `#FF8A18` (Equip22BrushRed) |
| `$g` | `#CCFF00` (Equip22BrushLegendary) |
| `$S` | `#77CCFF` (ItemPriceBrush) |
| `#fcAARRGGBB#` | 8자리 중 RGB |

렌더러는 이제 상단 속성/유효기간/하단 속성도 `format_parser` run으로 그려
색을 적용하고, `item_tooltip_layout`의 `splitterH`/`iconY` 위치를 사용한다.

- 캔버스: 300×235, SHA-256 `ab3775eb…2384`
- 테스트: 해시 고정, 아이콘 없이 렌더, **색 토큰이 픽셀을 바꾸는지** 확인
- CLI `wz item-tooltip-render`도 같은 fixture 필드를 읽는다

여전히 GDI+의 premultiplied/감마·글리프 힌팅과의 픽셀 동일성은 주장하지
않는다(게임 폰트 래스터 사용).

## 스킬 수식 계산기 (`Calculator.Parse`)

원본 `WzComparerR2.Common/Calculator.cs`(372줄)는 **`System.Decimal`** 로
수식을 평가한다. f64 로 옮기면 `0.1 + 0.2` 가 `0.30000000000000004` 가 되고
`1/3` 의 반올림 자리도 달라진다. 그래서 `rust_decimal` 로 10진 의미론을
재현하고, shunting-yard/후위 표기 알고리즘을 원본 그대로 옮겼다
(`crates/wz-db/src/calc.rs`).

원본에서 그대로 가져온 동작:

- `x`/`X` 는 첫 인자, `y`/`z`/`w` 는 **소문자만** 인자 (대문자 `Y`/`U` 는 ID 오류)
- 단항 `+`/`-` 는 앞 토큰이 없거나 `(`/연산자일 때만 성립, 우선순위 4
- 함수는 `u`(ceil)·`d`(floor)·`min`·`logN` 뿐이며 `max` 는 없다
- `logN` 은 `(decimal)Math.Floor(Math.Log(x, N))`; `x <= 0` 은 0,
  `N == 1` 또는 (`N == 0` && `x != 1`) 은 NaN → decimal 캐스팅 실패
- 식 끝의 불필요한 `)` 는 무시하지만, 끝이 아닌 `)` 는 괄호 오류
- `%` 와 공백은 렉서가 버린다; `,` 는 인자 구분자일 뿐 후위 표기에는 남지 않는다
- `.` 는 멤버 접근 연산자로, `0.5` 처럼 숫자 없이 시작하면 `NotSupportedException`

검증(실제 C# 실행):

- C# 하네스 `tools/csharp-worldmap` 에 `expr <expr> [args]` 모드를 추가해
  원본 `Calculator.Parse` 를 직접 호출, **83케이스** 결과를 캡처
  (`crates/wz-db/tests/fixtures/calculator_cases.json`)
- `crates/wz-db/tests/calculator_parity.rs` — 성공 케이스는
  `decimal.ToString(InvariantCulture)` 문자열을 **정확히** 비교하고,
  실패 케이스는 C# 예외 타입을 `CalcError` 분기로 매핑해 대조한다
- 대표 근거:
  - `0.1+0.2 → 0.3`, `1.10+2.20 → 3.30`, `1.0*2.0 → 2.00` (scale 보존)
  - `1/3 → 0.3333333333333333333333333333`, `1/3*3 → 0.9999999999999999999999999999`
  - `1/7*7 → 1.0000000000000000000000000003`
  - `log10(1000) → 2` (`Math.Log(1000,10)` 의 f64 오차를 floor)
  - `min(-1,-2)`, `u(1,2)`, `min(1,2,3)` → 인자 수 불일치
  - `log0(1) → 0` 이지만 `log0(2)` 는 NaN→캐스팅 오류
  - `.5`, `1.2.3`, `1..2` → 지원하지 않는 연산
  - `1))` 만 괄호 오류, `1)`, `(1`, `(1))` 는 1
  - `79228162514264337593543950335 + 1` → decimal 오버플로
- 단위 테스트 7종 (`calc::tests`)

CLI: `wz oracle expr --expr "1/3"` 는 이제 decimal 로 평가한 뒤 기존 JSON
계약(숫자 `value`)을 위해 `(double)decimal` 로 직렬화한다. 인자도 decimal
문자열로 받는다(`--args "20,2"`).

한계: 원본 `Suffix` 의 `Token` 참조 별칭(리스트 원소를 직접 태그)은 Rust
소유권 모델상 `Token` 복제 + 인덱스 갱신으로 대체했지만, 관측되는 동작은
83케이스에서 동일하다.

## WZ 비교 값 규칙 (`WzFileComparer.CompareData`)

원본 `WzComparerR2/Comparer/WzFileComparer.cs` 의 `CompareData` 는 노드 값
종류별로 **일부 필드만** 비교한다. Rust 의 `NodeValue: PartialEq` 를 그대로
쓰면 offset 이 다른 같은 이미지/사운드가 "변경"으로 잘못 보고된다.
`wz-diff::values_equal` 이 원본 규칙을 그대로 옮겼다.

| 값 | 원본 비교 필드 | 무시하는 필드 |
|---|---|---|
| PNG (`Canvas`) | `SizeOnly`: width/height<br>`SizeAndDataLength`(기본): width/height/`DataLength`<br>`Pixel`: width/height/format/scale + 압축 해제된 픽셀 바이트 | offset, pages (`SizeAndDataLength` 이하) |
| `Sound` | `Ms` + `DataLength` | offset |
| `RawData` / `Video` | `Length` | offset |
| `Convex` | 점 개수 + 좌표 | — |
| 그 외(수치/문자열/UOL/벡터/불리언) | 타입 + 값 | — |
| `null` | `null` 과 동일 (디렉터리와 WZ Null 모두) | — |

검증(실제 C# 실행):

- C# 하네스 `tools/csharp-worldmap` 에 `diffdata` 모드를 추가해 원본
  `WzFileComparer.CompareData` 를 3개 PNG 정책으로 직접 호출, **26케이스**를
  캡처 (`crates/wz-diff/tests/fixtures/diffdata_cases.json`)
- `crates/wz-diff/tests/diffdata_parity.rs` — `SizeOnly`/`SizeAndDataLength`
  결과를 `values_equal` 과 전수 대조. offset/format/scale/pages 만 다른 PNG 가
  두 정책 모두에서 동일하다는 케이스도 고정한다.
- 대표 근거:
  - `png_len_diff`: `SizeOnly=true`, `SizeAndDataLength=false`
  - `png_format_diff`/`png_scale_diff`: 두 정책 모두 `true`
  - `sound_same`(offset 만 다름) `true`, `sound_ms_diff`/`sound_len_diff` `false`
  - `raw_same`/`video_same`(offset 만 다름) `true`
  - `int_vs_str` `false` (타입이 다르면 변경)

API: `DiffEngine::diff_core_nodes_with` / `diff_dirtree_with` /
`diff_archives_with` 가 `PngComparison` 을 받는다. 기존 함수는 원본 기본값인
`SizeAndDataLength` 를 유지한다. CLI: `wz diff --png-comparison size|size-and-data`.

`Pixel` 정책도 이식했다. 원본 `Wz_Png.GetRawData()` 와 같은 의미다:

1. `width`/`height`/`format`/`scale` 이 모두 같아야 한다 (`pages` 는 무시 —
   KMST 가 전부 1 로 바꿨다).
2. `PngRef.offset + 1` 부터 `data_len - 1` 바이트의 zlib 스트림을 풀어
   **압축 해제된 원시 픽셀 바이트**를 양쪽에서 비교한다. raw PNG 파일
   페이로드가 아니다.
3. 기대 크기는 `GetUncompressedDataSize(format, ActualScale, w, h) *
   ActualPages`. 모자라면 원본은 예외, 여기서는 `SizeMismatch` 오류다.

`PngRef.offset` 은 `WzArchive::parse_image_at` 이 전체 파일 위에서 파싱하므로
**파일 기준 절대 오프셋**이다. 따라서 `DiffEngine::diff_archives_with` 는 두
아카이브의 `source()` 를 `PngByteSources` 로 넘겨 실제 픽셀을 비교한다.
단일 이미지 CLI 경로도 `diff_core_nodes_with_sources` 로 같은 소스를 넘긴다.

경계(문서화된 동작):

- arena/dirtree 전용 경로(`diff_arena_nodes_with`, `diff_dirtree_with`,
  `diff_core_nodes_with`)에는 바이트 소스가 없다. 이때 `PngComparison::Pixel`
  은 `SizeAndDataLength` 로 **축소**된다. 엄격하게 구분하려면
  `values_equal_with_sources` 가 `PngCompareError::MissingSource` 를 돌려준다.
- `78 9C` 가 아닌 청크 암호화 페이로드는 `EncKeys` 유도가 아직 없어 읽기
  오류가 된다. diff 는 이를 "변경" 으로 접는다(원본은 예외로 비교 중단).
- 바이트를 읽지 못한 캔버스는 보수적으로 변경으로 보고한다.

검증(실제 C# 실행):

- `diffdata` 모드의 26케이스는 그대로 유지하고, PNG 가 아닌 케이스에
  `Pixel` 정책까지 전수 대조한다. 합성 `Wz_Png`(WzImage 없음)의 Pixel 은
  전제 조건이 맞을 때만 `null` 이 된다.
- `tools/csharp-worldmap diffdata-pixel <WZ>` 모드로 실제 `UI/UI_000.wz`
  캔버스 **2,000개**를 스캔해 5케이스를 캡처
  (`crates/wz-diff/tests/fixtures/diffdata_pixel_cases.json`):
  - `real_pixel_self` — 같은 캔버스 → `true`
  - `real_pixel_size_diff` — 크기 다름 → `false`
  - `real_pixel_diff` — 메타데이터 같고 픽셀 다름 → `false`
  - `real_pixel_data_len_same` — `data_len` 까지 같고 픽셀 다름
    (`AllianceUI.img` 1x1 vs `CashShop.img` 1x1, 둘 다 11바이트) → `false`
  - `real_pixel_duplicate_equal` — 서로 다른 오프셋의 동일 픽셀 → `true`
- `crates/wz-diff/tests/diffdata_parity.rs` 는 `WZ_DATA_ROOT` 가 있을 때만
  실제 파일 대조를 수행하고, 없으면 skip 한다.

## 캐시샵/패키지/배타장비 모델 (`Commodity`, `CashPackage`, `ExclusiveEquip`)

원본 `WzComparerR2.Common/CharaSim` 의 세 모델은 `Wz_Node` 순회만 하는
순수 데이터 파서다(GDI/호스트 의존 없음). `wz-db::commodity` 로 옮겼다.

- `Commodity::from_node` — `Commodity.cs` 그대로
  - `Int32.TryParse(Convert.ToString(value), out v)` 실패는 0
  - `gameWorld` 문자열을 `/` 로 쪼개 정수만 `gameWorlds` 에 넣는다
  - `termEnd` 는 값이 0이 아니면 `"{value/100:D8}/{value%100:D2}0000"`,
    아니면 원문 문자열
  - `PriceInfo`: `Meso = SN/10000000 == 8`,
    `Reboot = gameWorlds.Contains(45) && (!Contains(1) || !Contains(0))`
  - `CompareTo` 순서: Reboot → Count → Meso → Price
- `CashPackage::from_node` — 아이템 텍스트에서 ID 파싱(`.img` 접미 허용),
  `name`/`desc`/`onlyCash`, `CashPackage.img/<ID>/SN` 목록,
  `icon` 이 UOL 이면 부모 기준 상대 경로로 해석해 PNG 인지 확인
- `ExclusiveEquip::from_node` — `info`/`item`/`msg`
- 적재 규칙은 `CharaSimLoader.LoadCommodities`/`LoadExclusiveEquips` 와
  동일하게 **숫자 이름 노드만** 사용한다.

검증(실제 C# 실행, 실제 데이터):

- C# 하네스 `tools/csharp-worldmap` 에 `commodities` / `cashpackages` /
  `exclusiveequips` 모드를 추가
- `crates/wz-db/tests/commodity_parity.rs` 가 **전 필드**를 JSON 으로 대조
  - `Commodity.img` **19,585행**
  - `0910.img` + `CashPackage.img` **1,659행**
  - `ExclusiveEquip.img` **19행**
- C# 쪽 `has_icon` 은 macOS 에서 `System.Drawing.Bitmap` 생성이 불가능해
  `BitmapOrigin.CreateFromNode` 의 **해석 경로**(HandleFullUol →
  GetLinkedSourceNode → `Wz_Png` 존재)만 따라 확인했다. 픽셀 디코드는
  비교하지 않는다.

CLI: `wz commodities <Etc_NNN.wz>`, `wz cash-packages <Special_NNN.wz> <Etc_NNN.wz>`,
`wz exclusive-equips <Etc_NNN.wz>` (`--json`, `--limit`).

## CharaSimLoader 통합 적재 (`CharaSimLoader`)

원본 `WzComparerR2/CharaSim/CharaSimLoader.cs` 는 CharaSim 위젯이 참조하는
전역 사전을 한 곳에서 채운다. Rust 는 `wz-avatar::chara_loader` 의
`CharaSimLoader` 로 옮겼다.

- 컬렉션: `set_items`(SetItemInfo.img + ItemOption.img),
  `astra_sub_weapons`(SubWeaponTransferData.img/Job),
  `destiny_weapons`(UIWeaponQuest.img), `exclusive_equips`(ExclusiveEquip.img),
  `commodities_by_sn`/`commodities_by_item_id`/`commodity_prices_by_item_id`(Commodity.img).
- `load_set_items`/`load_astra_sub_weapons`/`load_destiny_weapons`/
  `load_exclusive_equips`/`load_commodities(slot)`/`load_all(slot)`,
  `load_set_item(set_id)`, `clear_all()`, `get_action_delay(action)`,
  `action_names()`.
- 적재 규칙은 원본 그대로다. 숫자 이름 노드만 사용하고, 나중 항목이 앞 항목을
  덮어쓰며, 상품은 `ItemId/10000 == 910` 만 아이템 ID 사전에 넣고,
  `OnSale > 0` 이면 `PriceInfo`를 모아 `Reboot → Count → Meso → Price` 로
  정렬한다. `GetActionDelay`는 `Character/00002000.img/<action>` 프레임의
  `delay` 절댓값 합이다.

### `PluginManager.FindWz` 대체 (의도된 차이)

원본은 `PluginManager.FindWz(Wz_Type…)`/`FindWz("Character/00002000.img/…")` 로
**이미 열린** WZ 를 찾는다. 그 검색기는 WinForms 호스트
(`MainForm.CharaSimLoader_WzFileFinding`)가 internal 이벤트로 주입하므로
헤드리스에서 쓸 수 없다. 대신 `CharaSimLoader::new(data_root)` 가 데이터
루트를 받아 `Data/<그룹>/*.wz` 를 직접 읽는다.

- 그룹 폴더의 모든 `*.wz`(엔트리 + 분할)를 이름순으로 스캔해
  이미지 이름 → (파일, 오프셋) 인덱스를 만든다.
- 같은 이미지 이름이 여러 파일에 있으면 **이름순 마지막 파일**이 이긴다.
  원본 `Wz_Structure.LoadWzFolder` 의 `MergeWzFile` + `Wz_Node.Nodes[name]`
  마지막 중복 규칙과 같다.
- 이미지는 그룹/이미지 단위로 한 번만 파싱해 `RefCell` 캐시에 둔다.
  `clear_all()` 은 원본처럼 사전만 비우고 캐시는 유지한다(관측 가능한 상태가
  아니다).
- 사전은 `Dictionary` 대신 `BTreeMap` 이다. 값/중복 규칙은 같고, 키 순서가
  결정적이어서 아래 다이제스트가 재현된다.
- `load_commodities(slot)` 의 `slot` 이 0/1 밖이면 원본은
  `IndexOutOfRangeException` 이다. Rust 는 그 슬롯 적재를 건너뛰고 나머지는
  그대로 둔다(문서화된 차이).

### 대조 (실제 C# 실행)

C# 하네스 `charaloader <Data>` 는 `Wz_Structure.LoadWzFolder` 로
`Character/Etc/Item/UI` 를 열고, `MainForm.CharaSimLoader_WzFileFinding` 을
축자 전사한 핸들러를 **리플렉션으로** `PluginManager.WzFileFinding` 에 붙인 뒤
실제 `CharaSimLoader.Load*`/`LoadSetItem`/`GetActionDelay` 를 호출한다.

| 컬렉션 | 개수 | 요약 |
|---|---:|---|
| `set_items` | 644 | id/이름/완성수/parts/expand/효과수/파트수 SHA-256 |
| `astra_sub_weapons` | 147 | id/index/job |
| `destiny_weapons` | 2 | 단계별 ID 목록(제로 무기 포함) |
| `exclusive_equips` | 19 | id/info/items/msg |
| `commodities_by_sn` | 19,585 | SN/ItemId/Count/Price/OnSale/PriceInfo |
| `commodities_by_item_id` | 1,224 | ItemId/SN |
| `commodity_prices_by_item_id[0]` | 1,782 | 정렬된 Count/Price/Meso/Reboot |
| `commodity_prices_by_item_id[1]` | 0 | — |

- 다이제스트는 컬렉션별 `count`, `keys_sha256`(키 10진수 오름차순 `\n` 결합),
  `summary_sha256`(요약 라인 `\n` 결합)이다. 빈 컬렉션은 빈 문자열 해시
  (`e3b0c442…b855`).
- `LoadSetItem` 샘플: -1(결속의 반지), 352, 578, 677, 1172, 존재하지 않는
  999999999(→ `None`). 전체 구조(`set_item_json`)가 C# `SetItemRow` 와 일치하고,
  사전 항목과도 같다.
- `GetActionDelay`: `00002000.img` 액션 **3,916개** 전부 + 빈 이름/없는 이름
  프로브(0)가 일치한다.
- fixture: `crates/wz-avatar/tests/fixtures/chara_loader_expected.json`,
  테스트: `crates/wz-avatar/tests/chara_loader_parity.rs` (3 tests),
  CLI: `wz chara-index <Data> [--set ID] [--action NAME] [--json]`.

## 캐시패키지/도움말 툴팁 텍스트 (`CashPackageRender`, `HelpTooltipRender`)

원본 툴팁 렌더러는 `Bitmap`/`Graphics` 로 직접 그리므로 문자열이 중간값으로
남지 않는다. `wz-db::cash_package_tooltip` / `wz-db::help_tooltip` 은
**그리기 직전의 문자열과 순서**만 옮기고, 레이아웃(픽셀 폭, 열 나눔, 아이콘,
점선, GDI 폰트 측정)은 다루지 않는다.

### 캐시패키지 — `wz-db::cash_package_tooltip`

순서(원본 `RenderCashPackage`):
1. 제목 `CashPackage.name`
2. 상단 배너 — 판매기간(`termStart`/`termEnd`), 구매 제한
   (`LimitMax` 1/2/3 → 메이플 ID/월드/넥슨 ID, `Limit` 2/3/4 →
   없음/넥슨 ID/캐릭터)
3. 설명 — `desc` + `onlyCash`/`onlyCashTrade` 분기(기본/22 스타일)
4. 아이템별 — 이름, `N개`, 원가/현재가/보너스, `N일동안 사용 가능`,
   `-N%`
5. 합계 — 원가 합계/현재가 합계/할인율

원본의 **상태 부수효과**도 옮겼다. `originalPrice == 0` 이면
`LoadedCommoditiesBySN` 전체에서 같은 아이템/수량/기간/월드의 더 비싼 가격을
찾아 상품 객체에 기록하고, 그 값이 이후 패키지에도 남는다.
`CommodityCatalog` 가 `Commodity.img` 의 삽입 순서와 참조 공유를 유지하며
`&mut` 로 갱신한다. `termEnd` 파싱 실패/없는 SN 은 원본의
`FormatException`/`KeyNotFoundException` 에 대응하는 오류로 돌려준다.

검증:
- C# 하네스 `tools/csharp-worldmap cashpackagetooltips` +
  `CashPackageTooltipReference.cs`.
- 원본 `RenderCashPackage` 는 private + GDI 라 호출할 수 없다. 하네스는
  원본 메서드에서 **문자열 구간만 옮긴 참조 구현**이며, 그 사실을 파일
  머리말에 적었다(같은 오독을 공유할 가능성은 남는다. 소스 줄 대조 병행).
- `crates/wz-db/tests/cash_package_tooltip_parity.rs` 가
  **1,659 패키지 × 2 스타일 = 3,318건**의 제목/배너 순서/설명/아이템
  문자열/합계/할인율을 JSON 으로 완전 일치시킨다. 카탈로그 하나를 전
  패키지에 재사용해 `originalPrice` 상태 공유까지 검증한다.

CLI: `wz cash-package-tooltip <Special_NNN.wz> <Etc_NNN.wz> <String_NNN.wz> <item_id>`
(`--ani22`, `--json`).

### 도움말 — `wz-db::help_tooltip`

로딩 경로는 **`String/ToolTipHelp.img`** 다. 원본 사용처는
`AfrmStat`(`Game/UIWnd/Stat`, `Game/UIWnd/StatDetail`)과
`MapData`(`PortalTooltip/<mapId>`, `Mapobject/<mapId>`)이며, 각 항목의
`lt`/`rb`(Vector)와 `Title`/`Desc`(String)를 읽는다.
`TooltipHelp` 는 `Title`/`Desc`/`FlexibleWidth`/`Empty` 를 모델링하고,
`Desc` 는 `string.Format(Desc, 0)` 를 거친다. `format_desc` 는 `{0}`,
`{{`/`}}`, `D/X/N/F/G` 서식과 정렬을 지원하며 `C`(통화)는 문화권 의존이라
오류로 둔다.

`FlexibleWidth` 는 WZ 에서 오지 않는다 — 코드 생성 항목만 true 이고
(`QuestTooltipRenderer` 의 경험치/메소 보상 줄), 폭 계산은 GDI
`TextRenderer.MeasureText` 라 범위 밖이다. 따라서 플래그/텍스트만 검증하고
픽셀 폭은 다루지 않는다.

검증:
- C# 하네스 `tooltiphelps` + `formatdesc` + `TooltipHelpReference.cs`
  (역시 원본 private `RenderHelp` 의 텍스트 구간 이식).
- `crates/wz-db/tests/help_tooltip_parity.rs`
  - `ToolTipHelp.img` 그룹 **719개**, 단일 `Title`/`Desc` 노드 **2,022개**
    (경로/lt/rb/Title/Desc/치환 결과) 완전 일치
  - `string.Format(desc, 0)` 실제 .NET 결과 **12건** 일치
  - `FlexibleWidth` 합성 케이스

CLI: `wz help-tooltip <String_NNN.wz> [--path Game/UIWnd/Stat] [--json]`.
## 아이템 모델 (`Item`, `ItemPropType`/`ItemSpecType`/`ItemCoreSpecType`)

원본 `WzComparerR2.Common/CharaSim/Item.cs`(408줄)·`ItemBase.cs` 와 세 enum 을
옮겼다. GDI `BitmapOrigin` 은 UOL/`_inlink` 해석 후 `PngRef` 존재·크기·origin
만 담는 `BitmapOriginRef` 로 대체했다.

- `Item::create_from_node(image_root, base, node)` — `CreateFromNode` 순서 유지
  - ID 파싱: `"02000012"` / `"02000012.img"` (`Int32.TryParse` + `.img` 접두)
  - 아이템 노드 자체 UOL 해석 (msn), 실패 시 ID 만 담은 item
  - `info`(UOL 해석) 순회: `icon`/`iconRaw`/`sample`, `lv`, `damageSkinID`,
    `familiarID`, `grade`(숫자/`normal..legendary`), `consumableFrom`,
    `endUseDate`, `samplePath`, `exp_*`, `level`(`GearLevelInfo`), `addTooltip`
    (단일 값/자식 목록 두 형태), 그 외 `ItemPropType`
  - icon ↔ iconRaw 대체는 **PngRef 존재 여부**로 같은 규칙
  - `info/customChair/self/tamingMob` → `Props[tamingMob]`
  - `spec`: `recipe`(단일/목록) → `Recipes`, 나머지는 `ItemSpecType`
  - `corespec`: `Props.Remove(tradeBlock)`, enum 별 **노드 요약**
    (`value`/`text`/`children`/`desc`/`mobID`/첫 숫자 이름 자식),
    `Ctrl_addMission` 이 있으면 나머지 제거
  - `type = GetItemType(ItemID)`, `base_type = ItemID / 1000000`
- `wz-db::item_prop` — C# 선언 이름/값 표 55/8/17 과
  `Enum.TryParse`(대소문자 구분)/`Enum.Parse(..., true)`(무시)/숫자 문자열.
- 아이콘은 픽셀이 아니라 `{has_png,width,height,origin_x,origin_y}` 로 비교한다.
  GDI 디코드 차이는 의도된 것이며, 하네스도 icon/iconRaw/sample 값을 잠시
  비워 `BitmapOrigin.CreateFromNode` 만 건너뛴다.

검증(실제 C# 실행, 실제 데이터):

- `itemenums` — `ItemPropType` 55 + `ItemSpecType` 8 + `ItemCoreSpecType` 17
- `itemmodels` — 그룹별 1개 이미지의 **모든 아이템 455개**(Consume 0221,
  Etc 0422, Install 0360, Cash 0504, Pet 5000000, Special 0900)와 기능
  커버리지 13개(level/spec/recipe/addTooltip/consumableFrom/damageSkinID/
  samplePath/tamingMob/corespec)를 전 필드 대조
- `itemhash` — 6개 그룹 WZ **33,334개** 아이템의 파일별 SHA-256 일치.
  `wz parity-scan` 의 기존 `Item: 71,249 items` 는 `_Canvas`/`ItemOption` 등
  숫자 이름 노드를 모두 센 값이고, 모델 기준 실제 아이템은 33,334개다
  (`ItemModels:` 줄).
- fixture: `crates/wz-avatar/tests/fixtures/item_enums_expected.json`,
  `item_models_expected.json`, `item_models_hash.json`

CLI: `wz items-model <wz> [--image NAME] [--limit N]` (항상 JSON).
`wz item-tooltip`(이름/설명/속성 태그)과 다른 명령이다.

## Config 계층 (`Setting.config`)

원본 `System.Configuration` 직렬화를 `crates/wz-config` 로 옮겼다.
상세: `docs/config-parity.md`.

| 원본 | Rust | 상태 | 검증 |
|---|---|---|---|
| `Common/Config/ConfigManager.cs` | `wz-config` 문서 로더 | ✅ | 열기/저장/기본값 생성 |
| `ConfigItem<T>` / `ConfigArrayList<T>` / `ConfigItemCollectionBase<T>` | `document.rs`, `schema.rs` | ✅ | C# fixture JSON 완전 일치 |
| `ConfigSectionBase<T>` / `SectionNameAttribute` | `schema.rs` 섹션 메타데이터 | ✅ | 7섹션 이름/타입 |
| `WcR2Config` (+`PatcherSetting`, `PatcherSettingCollection`) | `schema.rs` | ✅ | `recentDocuments`/`patcherSettings` 포함 |
| CharaSim 10개 하위 설정 | `schema.rs` | ✅ | 47속성, `DefaultState` clamp |
| `CustomCSSConfig` | `schema.rs` | ✅ | 섹션 속성 9색 |
| `UIStateConfig` / `ImageHandlerConfig` / `MosaicInfo` | `schema.rs` | ✅ | WinForms 값은 값 모델 |
| `MapRenderConfig` | `schema.rs` | ✅ | 속성 이름의 `.` 파싱 |
| `LuaConsoleConfig` | `schema.rs` | ✅ | `recentDocuments` |

검증(실제 C# `ConfigurationManager`):

- macOS .NET 10 에서 `OpenMappedMachineConfiguration` 동작 확인.
- 원본 DLL Config 타입은 DevComponents/WinForms 때문에 로드 불가 →
  `tools/csharp-worldmap/ConfigReference.cs` 참조 구현 + `ConfigHarness.cs`.
- `config defaults|write|read|roundtrip` 모드.
- C#→Rust: `setting.default.config`, `setting.sample.config` + expected JSON
  2건 완전 일치 (`crates/wz-config/tests/roundtrip.rs`).
- Rust→C#: Rust 가 저장한 파일을 C# 이 읽은 JSON 이 Rust `to_json` 과 완전 일치
  (기본값/샘플 양쪽).
- 왕복 테스트 35개: 특수문자/탭/개행, 누락 섹션, 빈 컬렉션, 알 수 없는
  요소(엄격/lenient), 폐기 항목 skip, 중복/필수 속성 오류, 잘못된
  enum/bool/int/color, `int?` 생략, 색 이름/CSV 구분, hash 보존, get/set/clamp.

CLI: `wz config show|get|set`. 파일이 없으면 기본값으로 생성.

한계: 실제 WinForms 앱의 저장 경로를 end-to-end 로 실행할 수는 없다
(macOS 에서 Config 타입 로딩 불가). XML/값 수준은 양방향으로 검증했다.

## Updater 파일 로직 (`WzComparerR2.Updater`)

원본 `Program.cs` 에서 Windows 전용 `KillProcess`/`MessageBox`/
`Process.Start` 를 제외한 파일 로직만 옮겼다. 상세: `docs/updater.md`.

| 원본 | Rust | 검증 |
|---|---|---|
| `GetTargetSubFolder` 4/6/8 | `wz-db::updater::target_sub_folder` | 3 매핑 + 미지원 2 |
| `ZipFile.ExtractToDirectory` | `build_plan` 경로 검증 + `Extract` 단계 | 같은 zip 을 C# `ZipFile` 로 적용한 트리와 SHA-256 일치 |
| `Lib`/`Plugin`/`runtimes` `*.dll`/`*.json` 삭제 | `deletions`/`Delete` | 7건 |
| 루트 `WzComparerR2.*` 삭제 | `deletions`/`Delete` | 대소문자 무시 2건 포함 |
| `<target>/` 파일/디렉터리 Move | `installs`/`Install` | 6건, 최종 10 파일 |
| 백업/롤백 | `backups`/`rollback_steps` | 원본에는 없음. 삭제 7 + 덮어쓰기 2 = 9 |
| `../evil.txt` | `UpdaterError::UnsafeEntry` | .NET `IOException` 과 동시 거부 |

CLI: `wz updater-plan <zip> <dest> [--dotnet-version 4|6|8] [--json]`.
계획만 출력하며 설치 루트를 변경하지 않는다.

## CharaSim `Mob`/`Npc`/`Skill`/`Recipe` 모델

원본 `CreateFromNode` 순서를 그대로 옮기고, 아이콘/프레임은 GDI
`BitmapOrigin` 대신 UOL/`_inlink`/`_outlink` 해석 후 `PngRef` 존재/크기/
origin 만 담는다. `_outlink` 는 `DataRootLookup` 이 분할 WZ 이미지 인덱스를
만들어 해석한다 (`Npc/_Canvas/<id>.img/...`).

C# 하네스(모두 macOS 에서 GDI 픽셀 없이 실행):

```
dotnet run -c Release ... -- mobmodels   <Data> [<file> <image>]
dotnet run -c Release ... -- npcmodels   <Data> [<file> <image>]
dotnet run -c Release ... -- skillmodels <Data> [<file> <image>]
dotnet run -c Release ... -- recipemodels <fixture.json>
dotnet run -c Release ... -- mobfixture  <fixture.json>
dotnet run -c Release ... -- skillfixture <fixture.json>
dotnet run -c Release ... -- npcall <Data>          # 진단용
```

검증 수치(2026-11-09, `Data`):

| 모델 | 범위 | C# 대조 |
|---|---|---|
| Mob | `Mob/**/*_NNN.wz` 139 파일 | **3,488**개 전 필드 SHA-256, 샘플 1행 + 기능 2행, 오류 0. 7자리 이름이 아닌 BossPattern 36개는 원본 정규식에서 제외 |
| Npc | `Npc/Npc_000.wz` | **12,188**개 전 필드 SHA-256, 샘플 1행 + 기능 12행, `_outlink`/`link` 256개 포함, 오류 0 |
| Skill | `Skill/**/*_NNN.wz` 128 파일 | **7,055**개 전 필드 SHA-256, 샘플 1 이미지 전체 + 기능 6행. `common` 0/`level` 3 이 원본 기본값 경로 |
| Recipe | 실데이터 `Recipe_*.img` 0건 | 합성 5케이스 (`recipe_input.json`) 전 필드 + SHA-256 |
| Mob 합성 | `mob_input.json` 2행 | `info` 30필드/elemAttr/revive/avatarLook 전 필드 |
| Skill 합성 | `skill_input.json` 2행 | common/level/attackInfo/lt/rb/req/action/relation/hyper/vSkill 등 |

Rust 테스트: `crates/wz-avatar/tests/mob_npc_models_parity.rs` (9 tests).
CLI: `wz mob-model`, `wz npc-model`, `wz skill-model`, `wz recipe-model`.

의도된 차이: GDI `Bitmap`/`System.Drawing` 픽셀은 만들지 않고 `PngRef`
디스크립터로 비교한다. `Skill` 의 `forceCon` 아이콘 오버레이는 이 클라이언트에
`common` 0건이라 분기가 없어 구현하지 않았고(데이터가 생기면 재검토),
`Recipe` 는 실데이터 자체가 없다.
