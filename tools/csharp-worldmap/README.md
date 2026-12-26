# C# WzLib comparison harness

Runs the original C# `WzComparerR2.WzLib` parser against the same inputs as Rust.

## Run

```
dotnet run -c Release \
  -p:WzLibPath=/path/to/WzComparerR2.WzLib/bin/Debug/net8.0/WzComparerR2.WzLib.dll \
  -- fixture ../../crates/wz-gui/tests/fixtures/worldmap_quest_fog.json
```

Windows(.NET 8 SDK, 원본 릴리스 폴더의 DLL):

```powershell
dotnet run -c Release `
  -p:HarnessTargetFramework=net8.0-windows -p:RuntimeIdentifier=win-x64 `
  -p:WzLibPath=$rel\WzComparerR2.WzLib.dll -p:CommonPath=$rel\WzComparerR2.Common.dll `
  -p:PluginBasePath=$rel\WzComparerR2.PluginBase.dll `
  -p:NetworkPath=$rel\Plugin\WzComparerR2.Network\WzComparerR2.Network.dll `
  -p:ComparerPath=$rel\WzComparerR2.dll -p:MonoGamePath=$rel\Lib\MonoGame.Framework.dll `
  -- gearproptypes
```

`ComparerPath` 가 없으면 `EasyCompareReference.cs` 가 `WzComparerR2` 를 찾지 못해 빌드가 실패한다.
`$rel` 은 원본 릴리스를 푼 폴더다. 기본값은 macOS 용(`net10.0`, `osx-arm64`, NuGet 의 MonoGame)이다. `StringLinker.Load` 는 원본마다 인자 수가
달라(seotbeo 5개, 예전 빌드 3개) `LinkerCompat.Load` 가 실제 인자 수에 맞춰 부른다.

Commands:
- `settooltip <cases.json>` — 원본 `SetItemTooltipRender22` 가 그리는 세트 효과
  제목·문구를 Harmony 로 가로채 stdout 에 낸다(Windows, 데이터 불필요). 위 인자에
  `-p:HarmonyPath=$rel\Lib\0Harmony.dll` 을 더해 빌드하고, `CharaSimResource.dll`
  을 실행 파일 폴더에 복사한다. 릴리스에 `Lib\` 가 있으면 DLL 경로도 `$rel\Lib\`.
  입력 `crates/wz-avatar/tests/fixtures/set_tooltip_v22_cases.json`, 출력
  `set_tooltip_v22_expected.json`.
- `particlesim <cases.json> <out.json>` — 파티클 시뮬레이션 오라클.
  배포본 `WzComparerR2.MapRender.dll` 의 실제 `Particles.ParticleSystem`/
  `ParticleEmitter` 를 macOS 에서 **직접 인스턴스화**한다(XNA `Vector2`/`Color`
  만 쓰고 `SpriteBatch` 는 `Draw` 에서만 필요). `IRandom` 구현은 internal 인
  원본 `ParticleRandom` 을 그대로 옮긴 것이다. 입력의 desc/시드/dt/프레임으로
  `Update(TimeSpan)` 을 돌리고, 프레임별 파티클 상태와 `DrawGroup` 파생
  색/크기/회전, 시드별 `Random.NextDouble`/`Next`/`NextVar` 수열을 JSON 으로
  덤프한다. 모든 float 는 IEEE 비트(hex)다. 빌드에
  `-p:MapRenderPath=.../WzComparerR2.MapRender.dll
  -p:MonoGamePath=.../Lib/MonoGame.Framework.dll` 이 필요하다.
  Rust 대조: `crates/wz-db/tests/particle_sim_parity.rs`.
- `behavior <cases.json> <out.json>` — `BehaviorController` 상태 머신 오라클.
  배포본 `WzComparerR2.MapRender.dll` 의 실제 `BehaviorController` 를 macOS
  에서 **직접 인스턴스화**한다(`LifeItem`/`FootholdManager`/XNA 수학 타입만
  쓰고 그리기는 하지 않는다). 고정 시드 `IRandom`(=원본 `ParticleRandom`
  전사)으로 상태 전이, 30fps `Update` 프레임, `HasPossibleFoothold` 프로브를
  덤프한다. 입력은 `crates/wz-db/tests/fixtures/behavior_cases.json`,
  출력은 `behavior.json`, 대조는 `crates/wz-db/tests/behavior_parity.rs`.
  빌드에 `-p:MapRenderPath=...` 가 필요하다.
- `easycompare <cases.json> <out_dir>` — `EasyComparer` HTML 생성 참조
  구현(`EasyCompareReference.cs`). 원본 `EasyCompareWzStructures`/`OutputFile`
  본문을 옮겼고, `Wz_File`/`Wz_Image`는 동등 메타 타입으로 대체했다. 원본
  클래스를 직접 호출하지 못하는 이유는 `StrCmpLogicalW` P/Invoke,
  `Wz_File` 생성자의 실제 파일 요구, `DevComponents.MessageBoxEx` 참조 때문이다.
  생성 파일의 SHA-256 매니페스트를 stdout에 JSON으로 출력한다.
- `fixture <json>` — builds a `Wz_Node` tree and runs the C# `UIWorldMap`
  `LoadQuestLimit`/`LoadFog`/MapList field extraction; prints JSON.
- `mapui` — runs the verbatim `UIMinimap2.CalcControlSize`/`MapArea.OnDraw`
  and `UIWorldMap.WorldMapArea.OnDraw` calculation blocks (layouts, canvas
  scroll offsets, icon rects, camera rects, base/spot origins, QuestLimit
  state machine, fog count, jump target, hit order) and prints JSON.
  EmptyKeys/SharpDX controls cannot be instantiated on macOS, so only the
  pure math blocks are executed with real .NET `Math.Round`/`Min`/`Max`.
- `mapmath` — runs the verbatim `MathHelper2.cs` (compiled against the same
  MonoGame `Vector2`/`Matrix`/`Color` the original uses) plus the XNA-free parts
  of `Camera.cs`, `PatchVisibility.cs`, `RenderAnimate.UpdateTimeLine` /
  `RenderPatch.UpdateCurrentFrameIndex`, `BackItem.GetBackTileMode` and the
  `GetMeshBack` coordinate/tile block (`MapMathHarness.cs`). Prints round /
  transform / max / min / lerp_color / hsv / camera / anim / visibility /
  background cases with float results as bit patterns. Committed as
  `crates/wz-db/tests/fixtures/map_math.json` and compared by
  `crates/wz-db/tests/map_math_parity.rs`.
- `skillforce <Data> <fixture.json>` — `Skill.CreateFromNode` 의 `forceCon`
  블록을 **실제 C# 메서드로** 실행한다. `FindNode` 를 감싸 `UIWindow2.img`의
  Force 경로만 가로채고(존재 여부는 실제 데이터), 경로/예외
  (`KeyNotFoundException`/`FormatException`)를 덤프한다.
  입력 `crates/wz-avatar/tests/fixtures/skill_force_cases.json`.
- `familiartooltip <Data> <fixture.json>` / `mobtooltip <Data> <fixture.json>` /
  `recipetooltip <Data> <fixture.json>` — `FamiliarTooltipRender`/
  `MobTooltipRenderer`/`RecipeTooltipRender` 의 **문자열/정수 배치** 참조
  구현(`TooltipTextReference.cs`). 원본은 GDI `Bitmap`/`Graphics` 를 요구해
  macOS 에서 직접 호출할 수 없으므로 `Render` 본문에서 문자열 구간과 `Crop`
  정수 블록만 옮겼다(파일 머리말에 명시). `Measure` 는 fixture 입력이다.
- `mapmisc <cases.json> <out.json>` — MapRender 의 나머지 순수 로직 오라클.
  `SummonPreset`/`MapEvent`/`CommandParser`/`SceneNode` 는 배포본
  `WzComparerR2.MapRender.dll` 의 **실제 타입**을 호출한다. `FpsCounter` 는
  `DrawableGameComponent` 가 `Game` 을 요구해 `Update`/`Draw` 본문을 전사했고,
  `CoroutineManager` 는 `GameComponent` + internal `Coroutine` 때문에 `Update`
  루프를 전사하되 스크립트는 실제 C# 제너레이터(`yield return`)로 만든다.
  또한 `String.Split(null, RemoveEmptyEntries)`/`int.TryParse`/
  `char.IsWhiteSpace` 의 .NET 규칙을 그대로 덤프한다. 입력은
  `crates/wz-db/tests/fixtures/maprender_misc_cases.json`, 출력은
  `crates/wz-db/tests/fixtures/maprender_misc.json`, 대조는
  `crates/wz-db/tests/maprender_misc_parity.rs` (8 tests).
  빌드에 `-p:MapRenderPath=...` 가 필요하다.
- `real <wz>` — loads a real WZ and counts images / QuestLimit / Fog nodes.
- `mapnodes <wz> <image.img>` — recursively counts parsed image nodes.
- `gear <wz> <image.img>` — emits CharaSim gear tooltip lines for the item
  (same `ItemStringHelper.GetGearPropString` labels as Rust).
- `set <etc.wz> <setId>` — emits SetItem name/completeCount/Effect lines.
- `potential <item.wz> <code> <level>` — emits ItemOption lines.
- `db2 <wz> <image.img>` — emits the DB2 node table rows
  (`path/name/node_type/value/children`).
- `icons <wz> <image.img>` — decodes ARGB4444/ARGB8888 canvases and emits
  `path/width/height/format/RGBA SHA-256`.
- `items <item.wz> <image.img> <String_000.wz>` — emits the DB2 Item grid rows
  (`id/name/desc/has_icon`) using the original `StringLinker`.
- `maps <map.wz> <String_000.wz>` — emits the DB2 Map grid rows
  (`id/street_name/map_name/has_minimap/link`).
- `mobs <mob.wz> <String_000.wz>` — emits the DB2 Mob grid rows
  (`id/name/stand/fly/move/hit/die/thumbnail/link`) using `StringLinker.StringMob`.
- `skills <skill.wz> <String_000.wz>` — emits DB2 Skill book/skill rows
  (`id/row_type/book/name/desc/icon/common/h_count`) using
  `StringLinker.StringSkill/StringSkill2`.
- `npcs <npc.wz> <String_000.wz>` — emits DB2 NPC rows
  (`id/name/stand/default/link`) using `StringLinker.StringNpc`.
- `reactors <reactor.wz>` — emits DB2 Reactor rows
  (`id/has_icon/has_info/has_link/link`).
- `music <sound.wz>` — recursively lists `Bgm*`/`PL_*` `Sound_DX8` paths with
  byte length and duration.
- `damageskins <consume.wz> <String_000.wz>` — emits DB2 DamageSkin rows
  (`id/name/desc/icon_image/has_sample`) using `StringLinker.StringItem`.
- `morphs <consume.wz> <morph.wz> <String_000.wz>` — emits DB2 Morph rows
  (`id/name/desc/morph_id/has_icon/has_morph`).
- `tamingmobs <taming.wz> <String_000.wz>` — emits DB2 TamingMob rows
  (`id/name/desc/h1/icon/reqLevel/reqJob/tuc/islot/tamingMob`).
- `characters <character.wz> <String_000.wz>` — emits DB2 Character equipment
  rows (`id/name/desc/h1/icon/reqLevel/reqJob/tuc/islot/vslot/stat`).
- `skillsummary <String_000.wz> <limit>` — runs the original
  `SummaryParser.GetSkillSummary` on every skill `desc` and `h/h1..hn`.
- `itemtooltip <item.wz> <image.img> <id> <String_000.wz>` — runs
  `ItemTooltipRender2.GetItemAttributeString` + StringLinker name/desc.
- `itemenums` — real `ItemPropType`/`ItemSpecType`/`ItemCoreSpecType`
  name/value tables.
- `itemmodels <dataRoot> <group> <image.img>` — full `Item.CreateFromNode`
  fields for every item in one image. `icon`/`iconRaw`/`sample` values are
  temporarily cleared so the GDI decode is skipped; UOL-resolved `Wz_Png`
  size/origin is dumped separately.
- `itemhash <dataRoot>` — per-WZ item count + SHA-256 of a canonical signature
  for `Cash`/`Consume`/`Etc`/`Install`/`Pet`/`Special` (33,334 items).
- `diffdata` — emits `WzFileComparer.CompareData` results for 26 synthetic
  cases under `SizeOnly` / `SizeAndDataLength` / `Pixel`
  (`crates/wz-diff/tests/fixtures/diffdata_cases.json`).
- `diffdata-pixel <wz>` — scans real canvases (up to 2,000, `GetRawData()`
  required) and emits `Pixel` pairs: self, size diff, pixel diff,
  same-`data_len`/different-pixel, duplicate-equal. If no natural
  same-`data_len` pair exists it appends a crafted stored-zlib case. Use
  `Data/UI/UI_000.wz` for the committed fixture
  (`crates/wz-diff/tests/fixtures/diffdata_pixel_cases.json`).

Verified output (macOS, .NET 10):
- `fixture` output matches `crates/wz-gui/tests/fixtures/worldmap_quest_fog.expected.json`.
- `mapui` output is committed as `crates/wz-db/tests/fixtures/map_ui_math.json`
  and compared by `crates/wz-db/tests/map_ui_parity.rs` (12 tests):
  layouts 7, canvas offsets 7, icon rects 6, camera rects 3, base origins 6,
  item origins 4, quest states 5, fog counts 5, current spots 3, jump targets 3,
  hit orders 5.
- `mapmath` output is committed as `crates/wz-db/tests/fixtures/map_math.json`
  and compared by `crates/wz-db/tests/map_math_parity.rs` (9 tests, float
  results compared as bit patterns):
  round 33, transform 18, max 5, min 5, lerp_color 40, hsv 260, camera 7,
  anim 504, visibility 10, background 3912. Real-map smoke
  (`map_math_real_map.rs`) checks `000010000` vrect clamping, background
  tiling and `PatchVisibility` defaults.
- `mapmisc` output is committed as
  `crates/wz-db/tests/fixtures/maprender_misc.json` (cases in
  `maprender_misc_cases.json`) and compared by `maprender_misc_parity.rs`
  (8 tests): map_event 32, summon tables 23+9, summon resolved 19,
  command_parser 25, scene_node 9 ops, fps 4 cases / 25 calls (bit patterns),
  coroutine 8 scripts / 38 updates, int 27, split 10, whitespace 22.
- `Data/Map/WorldMap/WorldMap_000.wz` → `{"images":85,"quest":0,"fog":0}`.
- `Data/Map/Map/Map0/Map0_000.wz 000010000.img` → C# 4721 nodes.
  Rust oracle reports 4722 because it counts the outer Directory wrapper.
  Per-node path diff after stripping the oracle wrapper matches exactly
  (4721 = 4721; no missing/extra WZ nodes).

Verified gear output (Weapon_000.wz / 01302000.img):
```json
["착용 레벨 : 0", "공격력 : +15", "업그레이드 가능 횟수 : 8"]
```
Rust `gear_tooltip::tests::weapon_tooltip_lines_and_bitmap` compares exactly
against this output and renders the bitmap.

Verified set/potential output:
```
dotnet run ... -- set ../../Data/Etc/Etc_000.wz -1
→ {"name":"결속의 반지","complete":5,"effects":[{"count":1,"lines":["공격력 : +2",...]},...]}
dotnet run ... -- potential ../../Data/Item/Item_000.wz 1 1
→ ["STR : +1"]
```
Rust tests compare these fixtures exactly and append the same set/potential
sections to the gear tooltip bitmap.

Verified DB2 output:
```
dotnet run ... -- db2 ../../Data/Character/Weapon/Weapon_000.wz 01302000.img
→ 270 rows
```
Rust `wz db2 ... --json --limit 1000` produces exactly the same 270 rows.

Verified icon output:
```
dotnet run ... -- icons ../../Data/Character/Weapon/_Canvas/_Canvas_000.wz 01302000.img
→ 18 canvases
```
Rust `wz db2-icons ... --json` matches all 18 RGBA SHA-256 values exactly.

Verified DB2 Item grid output:
```
dotnet run ... -- items ../../Data/Item/Consume/Consume_000.wz 0200.img ../../Data/String/String_000.wz
→ 530 rows
```
Rust `wz db2-items ... --json` matches all 530 rows exactly.
Requires `-p:CommonPath=<WzComparerR2.Common.dll>` (built with
`-p:DotnetEdition=core -p:SystemDrawingCommonVersion=8.0.0`).

Verified DB2 Map grid output:
```
dotnet run ... -- maps ../../Data/Map/Map/Map0/Map0_000.wz ../../Data/String/String_000.wz
→ 87 rows
```
Rust `wz db2-maps ... --json` matches all 87 rows exactly.

Verified DB2 Mob grid output:
```
dotnet run ... -- mobs ../../Data/Mob/_Canvas/_Canvas_011.wz ../../Data/String/String_000.wz
→ 55 rows
```
Rust `wz db2-mobs ... --json` matches all 55 rows exactly.
This client's split `Mob/_Canvas` files mostly contain animation canvases without
the full `info` stat block, so the DB2 stat column is empty for this fixture.

Verified DB2 Skill grid output:
```
dotnet run ... -- skills ../../Data/Skill/_Canvas/_Canvas_000.wz ../../Data/String/String_000.wz
→ 165 rows
```
Rust `wz db2-skills ... --json` matches all 165 rows exactly.

Verified DB2 NPC grid output:
```
dotnet run ... -- npcs ../../Data/Npc/_Canvas/_Canvas_000.wz ../../Data/String/String_000.wz
→ 943 rows
```
Rust `wz db2-npcs ... --json` matches all 943 rows exactly.

Verified DB2 Reactor grid output:
```
dotnet run ... -- reactors ../../Data/Reactor/_Canvas/_Canvas_000.wz
→ 441 rows
```
Rust `wz db2-reactors ... --json` matches all 441 rows exactly.

Verified DB2 Music grid output:
```
dotnet run ... -- music ../../Data/Sound/Sound_000.wz
→ 40 rows
```
Rust `wz db2-music ... --json` matches all 40 rows exactly.

Verified DB2 DamageSkin grid output:
```
dotnet run ... -- damageskins ../../Data/Item/Consume/Consume_000.wz ../../Data/String/String_000.wz
→ 952 rows
```
Rust `wz db2-damage-skins ... --json` matches all 952 rows exactly.

Verified DB2 Morph grid output:
```
dotnet run ... -- morphs ../../Data/Item/Consume/Consume_000.wz ../../Data/Morph/Morph_000.wz ../../Data/String/String_000.wz
→ 234 rows
```
Rust `wz db2-morphs ... --json` matches all 234 rows exactly.

Verified DB2 TamingMob grid output:
```
dotnet run ... -- tamingmobs ../../Data/Character/TamingMob/TamingMob_000.wz ../../Data/String/String_000.wz
→ 1265 rows
```
Rust `wz db2-taming-mobs ... --json` matches all 1265 rows exactly.

Verified DB2 Character grid output (Coat):
```
dotnet run ... -- characters ../../Data/Character/Coat/Coat_000.wz ../../Data/String/String_000.wz
→ 682 rows
```
Rust `wz db2-characters ... --json` matches all 682 rows exactly.

Verified DB2 Character grid output (Cap):
```
dotnet run ... -- characters ../../Data/Character/Cap/Cap_000.wz ../../Data/String/String_000.wz
→ 3166 rows
```
Rust `wz db2-characters ... --json` matches all 3166 rows exactly.

Verified Skill summary output:
```
dotnet run ... -- skillsummary ../../Data/String/String_000.wz 100000
→ 20629 rows (all skill desc + h entries)
```
Rust `wz skill-summary ... --limit 100000 --json` matches all 20629 rows exactly.
The fixture test keeps the first 2000 rows (`skill_summary_2000.expected.json`).

### `{rows, sha256}` 기대값 다시 만들기

`wz-cli` 의 `assert_fixture`(`crates/wz-cli/src/commands/db2.rs`)가 읽는 배열 기대값은 행 배열
그대로이거나 `{rows, sha256}` 객체입니다. 객체의 `sha256` 은 C# 출력 파일 자체의 해시가 아니라,
그 행 배열을 키 정렬·공백 없는 UTF-8 JSON 으로 다시 쓴 값의 해시입니다. 게임 문자열을 저장소에
넣지 않기 위한 형식입니다.

하네스의 C# 출력(행 배열 하나)을 파일로 저장하고 아래를 저장소 루트에서 실행하면 기대값이 나옵니다.

```bash
WZ_FIXTURE_CAPTURE="$PWD/rows.json" cargo test -p wz-cli --bin wz print_digest_of_capture -- --ignored --nocapture
```

```powershell
$env:WZ_FIXTURE_CAPTURE = "$PWD\rows.json"
cargo test -p wz-cli --bin wz print_digest_of_capture -- --ignored --nocapture
```

게임 데이터 없이 확인하려면 `rows.json` 에 합성 행을 넣습니다.

```json
[ {"name": "합성 \"행\"", "id": 1}, {"id": 2, "name": null} ]
```

```json
{
  "rows": 2,
  "sha256": "11d54874c96d13ab6e3015b38638da5cf76a7fd209654e2deecfc7c34d1c8fc6"
}
```

이 규칙은 `assert_fixture` 를 쓰는 배열 기대값에만 맞습니다. `rows`·`sha256` 필드가 있어도
`world_archive.expected.json`·`chara_tooltips.expected.json` 처럼 다른 시험이 읽는 파일은 시험마다
구분자로 이은 레코드 등 다른 바이트를 해시하므로, 그 시험의 코드를 따릅니다.

Verified ItemTooltip output:
```
dotnet run ... -- itemtooltip ../../Data/Item/Consume/Consume_000.wz 0200.img 02000012 ../../Data/String/String_000.wz
→ {"name":"엘릭서","desc":"...","attributes":["교환 불가"]}
```
Rust `wz item-tooltip ... --json` matches exactly.

Verified DB2 Character grid output (Shoes):
```
dotnet run ... -- characters ../../Data/Character/Shoes/Shoes_000.wz ../../Data/String/String_000.wz
→ 1703 rows
```
Rust `wz db2-characters ... --json` matches all 1703 rows exactly.

Verified DB2 Character grid output (Accessory):
```
dotnet run ... -- characters ../../Data/Character/Accessory/Accessory_000.wz ../../Data/String/String_000.wz
→ 2369 rows
```
Rust `wz db2-characters ... --json` matches all 2369 rows exactly.

Verified DB2 Character grid output (Longcoat):
```
dotnet run ... -- characters ../../Data/Character/Longcoat/Longcoat_000.wz ../../Data/String/String_000.wz
→ 2493 rows
```
Rust `wz db2-characters ... --json` matches all 2493 rows exactly.

Verified DB2 Character grid output (Glove):
```
dotnet run ... -- characters ../../Data/Character/Glove/Glove_000.wz ../../Data/String/String_000.wz
→ 661 rows
```
Rust `wz db2-characters ... --json` matches all 661 rows exactly.

Verified DB2 Character grid output (Pants):
```
dotnet run ... -- characters ../../Data/Character/Pants/Pants_000.wz ../../Data/String/String_000.wz
→ 579 rows
```
Rust `wz db2-characters ... --json` matches all 579 rows exactly.

Verified DB2 Character grid output (Shield):
```
dotnet run ... -- characters ../../Data/Character/Shield/Shield_000.wz ../../Data/String/String_000.wz
→ 142 rows
```
Rust `wz db2-characters ... --json` matches all 142 rows exactly.

Verified DB2 Character grid output (Cape):
```
dotnet run ... -- characters ../../Data/Character/Cape/Cape_000.wz ../../Data/String/String_000.wz
→ 1139 rows
```
Rust `wz db2-characters ... --json` matches all 1139 rows exactly.

Verified DB2 Character grid output (PetEquip):
```
dotnet run ... -- characters ../../Data/Character/PetEquip/PetEquip_000.wz ../../Data/String/String_000.wz
→ 511 rows
```
Rust `wz db2-characters ... --json` matches all 511 rows exactly.

Verified DB2 Character grid output (Weapon):
```
dotnet run ... -- characters ../../Data/Character/Weapon/Weapon_000.wz ../../Data/String/String_000.wz
→ 5655 rows
```
Rust `wz db2-characters ... --json` matches all 5655 rows exactly.

Verified DB2 Character grid output (Hair):
```
dotnet run ... -- characters ../../Data/Character/Hair/Hair_000.wz ../../Data/String/String_000.wz
→ 9004 rows
```
Rust `wz db2-characters ... --json` matches all 9004 rows exactly, including
the `default/hairOverHead` icon path.

Verified DB2 Character grid output (Face):
```
dotnet run ... -- characters ../../Data/Character/Face/Face_000.wz ../../Data/String/String_000.wz
→ 7424 rows
```
Rust `wz db2-characters ... --json` matches all 7424 rows exactly, including
the `default/face` icon path.

Verified DB2 Character grid output (Mechanic):
```
dotnet run ... -- characters ../../Data/Character/Mechanic/Mechanic_000.wz ../../Data/String/String_000.wz
→ 23 rows
```
Rust `wz db2-characters ... --json` matches all 23 rows exactly.

Verified DB2 Character grid output (Dragon):
```
dotnet run ... -- characters ../../Data/Character/Dragon/Dragon_000.wz ../../Data/String/String_000.wz
→ 16 rows
```
Rust `wz db2-characters ... --json` matches all 16 rows exactly.

Verified DB2 Character grid output (Ring):
```
dotnet run ... -- characters ../../Data/Character/Ring/Ring_000.wz ../../Data/String/String_000.wz
→ 1127 rows
```
Rust `wz db2-characters ... --json` matches all 1127 rows exactly.
Afterimage returns 0 rows in both because its image names do not start with `0`
(not a Character grid target).

Additional verified Character categories (same `characters` mode):
```
Android 215, ArcaneForce 7, AuthenticForce 8, Bits 79, EquipBag 2
```
All match Rust `wz db2-characters` exactly.

Verified DB2 Item tab grids (`itemtab <Data> <dir> <String_000.wz>`):
```
Cash 3539, Consume 18377, Etc 5238, Install 3851, Pet 614, Special 1224
```
All 32,843 rows match Rust `wz db2-item-tab` exactly. The harness mirrors
`DB2Form.LoadItem`: `IDString()` = `int.Parse(...).ToString()`, `"  "` only when
the String node is missing, Special filtered by `Etc/CashPackage.img`.

Verified `GetGearPropString` output (`gearprops <character.wz>`):
```
Coat 228, Weapon 1262, Cap 965, Accessory 1576, Face 4, Ring 978, TamingMob 89
= 5102 distinct (key,value) pairs
```
All match Rust `wz gear-props` exactly, including nulls for `reqLevel`/`tuc`/
`incACC`/`incEVA`/`incMDD`.

Verified OpenAPI helpers (`openapi <text>`):
```
dotnet run ... -- openapi OBDLADCO...
-> decrypt hex / decrypt_len / check_ver / item_id
```
Rust `wz-openapi` matches 16/32/64-byte vectors exactly, including the
8-char `GetItemID` exception case.

Verified ItemTooltip sweep (`itemtooltips <Data> <dir> <String_000.wz>`):
```
Cash 3539, Consume 18377, Etc 5238, Install 3851, Pet 614, Special 1224
= 32843 items
```
All name/desc/attributes match Rust `wz db2-item-tab-tooltips` exactly.

Verified Network RC4 (`networkrc4 <WzComparerR2.Network.dll> <keyhex> <datahex>`):
```
key 8/16/32 bytes × data 1/8/17/64 bytes = 12 vectors
```
All match Rust `wz-network::Rc4` exactly.

Verified `ItemStringHelper` text helpers:
```
jobnames 60000      -> 417 non-null codes
fifthjobnames       -> 198 (skill, jobId) combos
corespec            -> 408 (kind, value, desc) combos
```
All match Rust (`wz-avatar::get_job_name`, `wz_avatar::get_fifth_job_name`,
`wz_db::item_core_spec_string`) exactly.

Verified AchievementTooltip (`achievements <AchievementData_000.wz>`):
```
1579 achievement rows
```
All name/desc/score/difficulty/uiForm/block/category/prior/missions/rewards
and rendered text lines match Rust `wz achievements` exactly.

Verified WorldArchive tooltip text (`worldarchive <String_000.wz> <Etc_004.wz>`):
```
1845 mob/npc entries (world archive desc + monster book + NPC quotes)
```
All lines match Rust `wz world-archive` exactly.

Verified PluginBase `FindWz` path lookup (`findwz Mob=<wz> ... -- <paths>`):
```
57 paths across Mob/Npc/Skill/Reactor/String
```
found/name/value/children all match Rust `wz find-wz`.

Verified Network packet serialization (`netpack <WzComparerR2.Network.dll>`):
```
heartbeat, loginreq, loginresp, sendchat, sendchat-null, cryptreq, cryptresp
```
JSON + framed bytes match Rust `wz-network::pack` exactly.

Verified all 17 network contracts (`netcontracts <WzComparerR2.Network.dll>`):
```
17 [JsonObject] types (16 packets + UserInfo)
25 cases (null strings, empty arrays, object Message, nested UserInfo $type,
          DateTime ISO 8601, Base64 byte[] round-trip)
```
JSON + framed bytes + decode/re-encode match Rust
`wz-network::pack`/`contracts` exactly. The harness uses the original
`TypeNameBinder`/`ByteArrayConverter` methods; on macOS the binder
constructor cannot call `Assembly.GetCallingAssembly().GetTypes()` because
`System.Windows.Forms` is unavailable, so the harness populates the binder's
two dictionaries with the 17 contract types before running `JsonConvert`.

Verified NPC/Reactor tooltip text (`charatooltips <npc.wz> <reactor.wz> <String_000.wz> <Etc_002.wz>`):
```
12629 rows (12188 NPC + 441 reactor)
```
Lines match Rust `wz chara-tooltips` exactly.

Verified DamageSkin model (`damageskinmodel <Etc_000.wz> DamageSkin.img`):
```
402 skins
```
desc/extractID/customType/sample and per-section keys/spacing/bottomFix match
Rust `wz damage-skin-model` exactly.

Verified OpenAPI avatar unpack (`avatarstructure <v>`, `avatarunpack <v> <packhex>`):
```
19 versions x 2 packs = 38 cases
```
Field lists match Rust `wz_openapi::avatar::unpack` exactly.

Verified Map tooltip text (`maptooltips <Map0_000.wz> <String_000.wz>`):
```
87 maps
```
street/map name/desc/bgm/mobs/npcs match Rust `wz map-tooltips` exactly.

Verified Quest tooltip model (`questtooltips <QuestData_000.wz>`):
```
18964 quests
```
Info/Check/Act1 reward fields match Rust `wz quest-tooltips` exactly.

Verified PluginBase file discovery (`pluginfiles <plugin-dir>`):
```
WzComparerR2*.dll recursive, case-insensitive
```
Matches Rust `wz plugin-files` on a fixture tree (4 files).
Assembly type enumeration (`LoadPlugin`) is not implemented: it requires a
.NET metadata reader.

Verified ItemTooltip recipe lines (`itemextras <Data> Consume`):
```
827 items
```
`recipeValidDay`/`recipeUseCount` lines match Rust `wz item-extras` exactly.

Verified ItemTooltip cash/tag lines (`itemcashlines <Data> Cash`):
```
2503 items
```
All lines match Rust `wz item-cash-lines` exactly.

Verified ItemTooltip text extras (`itemtextextras <Data> <dir> <String_000.wz>`):
```
Cash 91, Consume 1151
```
desc_leftalign(`#t` 치환)/pointCost/cantAccountSharable all match Rust.

Verified ItemTooltip incline/trade lines (`itemincline <Data> <dir>`):
```
Consume 26, Install 23
```
Incline and tradeAvailable lines match Rust `wz item-incline` exactly.

Verified PluginBase reflection (`pluginentries <dll>`):
```
WzComparerR2.FixturePlugin 1.2.3.4
AlphaPlugin, DerivedPlugin (abstract/internal excluded)
```
Matches Rust `wz plugin-metadata` exactly via the minimal PE/CLI reader.

Verified ItemTooltip recipe requirements (`itemrecipereq <Data> Consume <String_000.wz>`):
```
1039 items
```
`< 사용 제한조건 >` skill/level lines match Rust `wz item-recipe-req` exactly.

Verified ItemTooltip expire lines (`itemexpire <Data> <dir>`):
```
Consume 418, Cash 19, Install 2, Etc 10 = 449 rows
```
`consumableFrom`/`endUseDate` formatting matches Rust `wz item-expire` exactly.
72 malformed (<12 digit) field values exist; the original C# throws on them,
so both sides process only valid values.

Verified Common/Controls pure logic (`animtimeline`):
```
timelines 7, probes 30, gif_cases 90, item_times 6, max_length 4,
time_offset 5, reset 5, scale 8
```
The originals (`FrameAnimator`, `AnimationRecoder`, `AnimationControl`) fail to
load on macOS because they reference SharpDX, so the harness compiles the
verbatim C# method bodies as a reference implementation. All cases match Rust
`wz-db::common_controls`.

Verified DB2 partitioned grids:
```
mappart <Data> 1|2|3 <String_000.wz>  -> 4382 / 1946 / 11141 rows
mobpart <Data> 1|2|3 <String_000.wz>  ->  742 / 1160 /  1585 rows
```
`mappart` mirrors `LoadMap(Part)` including the `info/link` minimap second pass;
`mobpart` mirrors the leading-digit partition filter of `LoadMob(Part)`.
Both match Rust `wz db2-map-part` / `wz db2-mob-part` exactly.

Verified Skill tooltip header (`skilltooltips <Data> <String_000.wz>`):
```
7055 skills
```
name/master-level/pre_bb/hyper/req lines all match Rust `wz skill-tooltips`.

Verified LuaConsole `package.path` (`luapath <script> <plugin> <wcr2> <cwd>`):
```
5 input combinations -> entries / joined path
```
`LuaSandbox.InitLuaEnv` needs NLua + WinForms, so the harness compiles the
verbatim path-building block. Rust `wz_lua::package_path` matches all cases;
script execution is verified separately with real Lua fixtures.

Verified ItemTooltip `#cosmetic_EULO#` (`itemcosmetic <Data> <String_000.wz>`):
```
1133 items
```
Uses the real `Gear.GetGender`; `gender/eqp_name/replacement/replaced` match
Rust `wz item-cosmetic-eulo` exactly.

Verified PluginBase instantiation (`pluginactivate <plugin.dll> <PluginBase.dll>`):
```
context_created=true; Fixture.AlphaPlugin, Fixture.DerivedPlugin
```
`PluginContext` is constructed with a null provider, so `LoadPlugin`'s
`Activator.CreateInstance(type, context)` path runs on macOS. Metadata matches
Rust `wz_db::plugin_entries`.

Verified DB2 BIN layout (`db2bin`):
```
3 rows (가/나/다) x 2 columns -> base64 bytes
```
Byte-identical to Rust `Db2BinGrid::write_bin`; `read_bin` reproduces
`LoadBin`'s dropped last row. PNG payload length uses the exact byte count
(the original writes `MemoryStream.GetBuffer()` capacity, which is
platform-dependent).

Verified text layout (`textlayout`):
```
12 cases: wrap, char split, CRLF/CR/LF, Center/Right, trailing punctuation
```
The harness subclasses the real `WzComparerR2.Text.TextRenderer<string>` and
injects a deterministic measure (`7 x UTF-16 length`), so the line-breaking
loop is original code. `(start,len,x,y)` + final y match Rust
`wz_db::text_layout`.

Verified ItemTooltip icon pixels (`pixelops <fixture.json>`):
```
6 canvases (27x30 icon, 27x27 iconRaw) from Item/Consume/_Canvas
```
`EnlargeBitmap`'s byte loop (transcribed; LockBits stride == width*4) produces
SHA-256-identical output to Rust `wz_db::pixel_ops::enlarge_2x`.
Alpha compositing and text rasterization remain GDI+-bound.

Verified ItemTooltip icon block (`iconblock <fixture.json>`):
```
6 canvases -> 120x120 ARGB, dx=29 dy=19, opaque-only blit
```
Composited SHA-256 matches Rust `wz_db::pixel_ops::compose_icon_block`
(enlarge + ItemTooltipRender22 placement + alpha==255 blit).
Alpha source-over compositing is GDI+-bound and intentionally not reproduced.

Verified Common/Controls input math (`controlsinput`):
```
115 cases: 18 rects, 60 hit tests, 6 half-even ties, 4 drags, 8 drag boxes, 9 wheel
```
Uses the real `Math.Round` (banker's rounding) and `System.Drawing.Rectangle`
to match Rust `wz_db::controls_input`.

Verified LuaConsole CLR bridge (`luaclr`, requires NLua 1.7.5 + osx-arm64):
```
List<int>, List<string>, int[], empty list -> each() yields (i, value)
Lua table / nil -> 0 iterator values (original behavior)
env -> userdata (type check)
```
The harness runs the **verbatim** `LuaSandbox.InitLuaEnv` prelude under real
NLua on macOS; Rust `wz-lua` matches the observable contract with userdata
collections.

Verified ItemTooltip icon alpha blend (`iconblend <fixture.json>`):
```
6 canvases over a deterministic translucent 120x120 background
```
Integer straight-alpha source-over matches Rust
`wz_db::pixel_ops::compose_icon_block_alpha` by SHA-256. GDI+'s
premultiplied/gamma compositing is not reproducible on macOS.

Verified GDI-free drawing math (`drawmath`):
```
18 glyph layouts, 4 sprite destinations, 6 path polylines, 3 border + 3 icon-border paths
```
`DrawGearDetailNumber` advance rules, `AnimationGraphics.Draw` destination,
`SpriteBatchEx.DrawPath` rectangles and the baked border paths match Rust
`wz_db::draw_math`.

Verified Lua delegate marshalling (`luadelegate <case>`, NLua 1.7.3):
```
find_null                     -> (null)        (exact 2-param handler)
find_null_original_handler    -> ArgumentException: Cannot bind ...
two_arg                       -> x:7
two_arg_neg                   -> :-3
two_arg_arity                 -> x7nil
out-param delegate            -> process abort (exit 134)
```
Handlers must match the delegate signature exactly; the original 1-parameter
`LuaGlobalFindNodeFunctionHandler` does not bind under NLua 1.7.3.

Verified ItemTooltip vertical layout (`itemlayout <fixture.json>`):
```
320 real Consume items (100 bottom-attr, 113 expire, 60 recipe, 60 desc-only)
```
`pic_h`/`icon_y`/`splitter_h` match Rust `wz_db::item_tooltip_layout`.
Text heights are injected deterministically (18 per wrapped line, 40 cols).

Verified format parser (`formatparse <fixture.json>`):
```
151 real strings from String_000.wz -> 882 runs
```
Calls the **original** `WzComparerR2.Text.Parser.Parse`; run kinds/text/colors/
fonts/image ids/sizes/line breaks match Rust `wz_db::format_parser`.

Verified Lua syntax highlighting (`luasyntax <Lua.xshd> <file.lua>...`):
```
DumpAnimations 915, DumpImages 659, DumpSounds 494, DumpXml 324, Helper 233 tokens
```
The harness parses the original `Resources/Lua.xshd` for keyword/punctuation
lists and scans the example scripts; token counts and SHA-256 match Rust
`wz_lua::highlight`.

ItemTooltip offscreen render is verified in-repo (not via this harness):
```
wz item-tooltip-render <Data> crates/wz-avatar/tests/fixtures/item_tooltip_canvas.json
-> 300x153 sha256=76cffc4d...e526
```
It composes the verified parser/layout/icon-pixel pipeline with the game font;
GDI+ glyph rasterization is not reproducible on macOS.

Verified sprite-call geometry (`spritegeometry <fixture.json>`):
```
120 real Character canvases: 20 destinations each, 4 flips, 6 rotations, 4 blend states
```
Matches Rust `wz_db::draw_math` (`sprite_destination_scaled`, `frame_sprite_call`,
`flipped_origin`, `rotation_bound`). Note `MathHelper.ToRadians(90)` keeps a
tiny cosine, so rotated bounds round up by 1px — the original does the same.

Verified CPU sprite compose (`spritecompose <fixture.json>`):
```
6 real Character canvases, 36 cases (3 atlas rects x 2 flips, opaque/alpha)
```
Atlas-rect extraction, flip, alpha scaling and straight-alpha/opaque blending
match Rust `wz_db::sprite_compose` by SHA-256.

Verified plugin ribbon model (`pluginribbon <PluginBase.dll> <fixture.json>`):
```
context_created=true; 6 AddRibbonBar calls; 3 panels
```
Matches Rust `wz_db::plugin_ribbon` including `max(1, width)` clamping and
`Controls[0]` right-append ordering.

Verified plugin event/invalidate model (`pluginmodel <fixture.json>`):
```
7 subscriptions, 5 emits, 10 invalidate steps -> 3 paints
```
Uses real .NET multicast delegates and `System.Drawing.Rectangle.Union`; matches
Rust `wz_db::plugin_events`.

Verified frame texture baking (`framebake <fixture.json>`):
```
6 real Character canvases -> 54 cases (4 flips + 5 rotations each)
```
`ApplyFlip`/`ApplyRotation` CPU bakes match Rust `wz_avatar::frame_bake` in
size, origin and pixel SHA-256 (nearest inverse sampling, banker's rounding).

Verified animation frame data (`framedata <Data> <cases.json>`):
```
Character(_outlink)/Mob(_Canvas)/Effect -> 1,068 frames + 260 anime frames
  + 459 multi-frame frames
```
`Frame.CreateFromNode(..., loadTexture:false)` / `FrameAnimationData.CreateFromNode`
/ `MultiFrameAnimationData.CreateFromNode` 의 PNG 디스크립터, origin, z,
delay, a0/a1, blend, lt/rb, rect, bound, timeline 이 Rust `wz_db::animation` 과
전 필드 일치한다. 원본 `Frame` 은 `Texture2D` 필드와 `png.ToTexture` 호출
때문에 `loadTexture=false` 여도 macOS JIT 이 SharpDX 를 찾다 실패하므로,
`FrameDataReference.cs` 는 원본 세 메서드 본문을 그대로 옮기고 텍스처 생성만
제거한 참조 구현을 쓴다. 입력은
`crates/wz-db/tests/fixtures/frame_data_cases.json`, 출력은
`frame_data_expected.json`, 대조는 `crates/wz-db/tests/frame_data_parity.rs`.
`framedata` 는 `frame`/`frames`/`multi`/`multilist`/`scan`/`animescan`/
`multiscan`/`props`/`list` 케이스를 지원한다.

Verified main-window lifecycle (`mainwindow <PluginBase.dll> <plugin.dll> <fixture.json>`):
```
context_created=true; activation order [AlphaPlugin, DerivedPlugin]
3 tabs, 3 selections, 3 commands, 4 dispatches, 3 OnLoad entries (one failure)
```
Matches Rust `wz_db::main_window` (TabHost/CommandRegistry/plugin_on_load).

Verified ItemTooltip `#t` links (`desctags <String_000.wz> <fixture.json>`):
```
44 cases (40 real item strings + 4 edge cases)
```
Uses real `StringLinker` + .NET `Regex`; matches Rust
`wz_db::replace_desc_tags` (9-digit id limit, requires closing `#`).

Verified item prop strings (`itemprops <fixture.json>`):
```
303 cases from real item info + multiPet/permanent edges
```
Calls the real `ItemStringHelper.GetItemPropString`; matches Rust
`wz_avatar::item_prop_string`.

Verified gear prop sign flags (`gearpropsigns <fixture.json>`):
```
54 real/edge (key,value) cases x 3 signFlags = 162 rows
```
Calls the real `ItemStringHelper.GetGearPropString(propType, value, signFlag)`;
matches Rust `gear_prop_line_with_sign`.

Verified gear prop 2-column pairs (`gearproppairs <fixture.json>`):
```
54 cases x 3 signFlags = 162 rows
```
Calls the real `ItemStringHelper.GetGearPropString22`; matches Rust
`gear_prop_pair` including null label/value elements and the `default` returning
a 2-null array (not null).

Verified dotline tiles (`dotline <fixture.json>`) and item categories
(`itemcategory <fixture.json>`):
```
7 dotline cases (partial tiles, exact multiples, invalid inputs)
6 Item.ItemType values via real GetItemCategoryName
```
Dotline is a transcription of the GDI+ TextureBrush tiling (bitmap itself is a
GDI+ resource); categories call the real method.

Verified skill requirement labels (`skillreqamount <fixture.json>`):
```
13 skill ids x 2 amounts = 26 rows
```
Calls the real `ItemStringHelper.GetSkillReqAmount`; matches Rust
`skill_req_amount` (ten-thousand digit branch, `？？` fallback).

Verified CJK number expressions (`cjknumber <fixture.json>`):
```
130 real item prices + boundaries -> plain/detailed strings (260 total)
```
Calls the real `ItemStringHelper.ToCJKNumberExpr`; matches Rust
`to_cjk_number_expr`.

Verified price shortening (`thousands <fixture.json>`) and mob skill names
(`mobskill <fixture.json>`):
```
142 values x KMS/MSEA = 284 strings; 63 mob skill ids
```
Both call the real `ItemStringHelper` methods; match Rust
`to_thousands_number_expr` / `get_mob_skill_name`.

Verified small formatters (`smallformatters <fixture-dir>`):
```
12 mob categories, 13 attack speeds, 7 gear grades, 45 diff strings
```
Calls the real `ItemStringHelper` methods; matches Rust
`get_mob_category_name` / `get_attack_speed_string` / `get_gear_grade_string`
and `wz_avatar::gear_prop_diff_string`.

Verified 3-column diff and job requirements (`diff22jobreq ...`):
```
45 diff rows, 35 job ids, 12 job lists (normal + MSN)
```
Calls the real `GetGearPropDiffString22` / `GetExtraJobReqString` /
`GetExtraJobReqStringList`; matches Rust `gear_prop_diff_pair` and
`wz_db::extra_job_req_string*`.

Verified gear type names (`geartypenames`):
```
161 GearType enum names via real GetGearTypeString
```
Matches Rust `wz_db::gear_type_string` (139 switch groups; `body` is commented
out in the original and returns null).

Verified gear job requirements (`astrajob <names.json>`):
```
161 GearType names x 4 scenarios (no astra / astra id0 job114 / id7 job112 / hasReqSpecJobs)
```
Calls the real `GetExtraJobReqString` and `GetAstraExtraJobReqString`; matches
Rust `wz_avatar::extra_job_req_string_for_gear`.

Verified item types (`itemtypes <ids.json>`):
```
616 ids (598 real item ids + boundaries): Item.GetItemType + GetItemCategoryName
```
Matches Rust `wz_db::item_type` / `item_category_name`.

Verified potential core (`potcases <Item_000.wz> <fixture.json>`):
```
600 (code, level) from real ItemOption.img
7 option types x 161 GearType names
215 GetPotentialLevel inputs
```
Calls the real `Potential.CreateFromNode` / `ConvertSummary` / `ToString` /
`IsPotentialEx` / `CheckOptionType` / `GetPotentialLevel`; matches Rust
`wz_db::potential`.

Verified set item model (`setitems <Etc_000.wz> <Item_000.wz>`):
```
644 sets from real Etc/SetItemInfo.img + ItemOption.img
```
Dumps full structure (id parts, effects, Option potentials, OptionToMob,
activeSkill, bonusByTime, Desc-combined weapon/subweapon/pocket/emblem parts);
matches Rust `wz_avatar::set_item` exactly.

Verified CharaSimLoader integration (`charaloader <Data> [--sets ...] [--actions ...]`):
```
set_items 644, astra_sub_weapons 147, destiny_weapons 2,
exclusive_equips 19, commodities_by_sn 19,585,
commodities_by_item_id 1,224, prices[0] 1,782, prices[1] 0
00002000.img actions 3,916 -> GetActionDelay all match
```
Loads `Data/{Character,Etc,Item,UI}` with `Wz_Structure.LoadWzFolder`, then
attaches a verbatim `MainForm.CharaSimLoader_WzFileFinding` handler to the
internal `PluginManager.WzFileFinding` event **by reflection**, so the real
`CharaSimLoader.Load*`/`LoadSetItem`/`GetActionDelay` run on macOS. Emits
per-collection key/summary SHA-256, `LoadSetItem` sample rows and every
action delay. Matches Rust `wz_avatar::chara_loader`
(`crates/wz-avatar/tests/chara_loader_parity.rs`).

Verified item model (`itemenums`, `itemmodels`, `itemhash`):
```
55 ItemPropType + 8 ItemSpecType + 17 ItemCoreSpecType name/value
455 items across 6 groups (Consume 0221/Etc 0422/Install 0360/Cash 0504/
  Pet 5000000/Special 0900) — every field
13 feature items (level, spec, recipe, addTooltip, consumableFrom,
  damageSkinID, samplePath, tamingMob, customChair)
33,334 items across 6 WZ files -> per-file SHA-256
```
`Item.CreateFromNode` runs for real; icon/iconRaw/sample node values are
temporarily cleared to skip `BitmapOrigin.CreateFromNode` (GDI). Icon
existence/size/origin comes from a separate UOL + `_inlink` walk, mirroring
the Rust `BitmapOriginRef`. Inline vs nested `addTooltip`, `Ctrl_addMission`
pruning, `corespec` removing `tradeBlock`, and `exp_*` prop names all match
Rust `wz_avatar::Item` / `wz_db::ITEM_PROP_*` exactly. CLI:
`wz items-model <wz> [--image NAME] [--limit N]` (JSON, distinct from
`wz item-tooltip`).

Verified gear model and methods (`gearfx`, `gearmodels`, `gearhelpers`,
`gearupgrade`, `gearcombine`, `gearcombinev2`, `gearclone`):
```
41,120 gears across 24 Character WZ files -> per-file SHA-256 + 22+46 rows
GetGearType/GetGender/GetCosmeticGender for 0..2,000,000 -> SHA-256
12 real scrolls x 41,120 gears x count 1/2/5 = 1,480,320 Upgrade cases
41,120 real Props/PropsV5 CombineProperties results -> per-file SHA-256
34 synthetic CombineProperties cases (all combined keys, int/float, errors)
24 synthetic CombinePropertiesV2 cases (gearcombinev2, no Data needed)
5 Clone probes (Props/Additions/Options/Star/Levels/VariableStat/StandardProps)
```
`Gear.CreateFromNode` runs for real with icon nodes neutralized so the GDI
decode is skipped; PNG existence/size/origin comes from a UOL walk, matching
Rust `BitmapOriginRef`. `gearupgrade` walks `Gear.Upgrade`, `gearcombine`
walks both `CombineProperties` overloads, `gearcombinev2` walks
`CombinePropertiesV2` (seotbeo `a718a32`, set tooltips; Rust
`crates/wz-avatar/tests/gear_combine_v2.rs`), and `gearclone` records which
fields C# shares between an original and its `Clone()`. Rust comparison:
`crates/wz-avatar/tests/gear_ops_parity.rs`. CLI: `wz gear-upgrade`.

Verified Character/Status/Equip (`charstatus`, `charequip`, `character`):
```
12 synthetic scenarios x 25 CharaProps x all states + ChangeGear flows
288 CalcAttack cases -> double bit patterns
ExpToNextLevel 0..300, CheckJobReq 72 cases
18,387 GetGearSlot combos (types 0..2000 + enum boundaries x index -1..7)
11 GetEmptySlotIndex, 39 AddGear add/replace cases
6 real-WZ scenarios (15 slots, real set 352, level gate, conflicts, options/additions, Chaos)
```
`CharaRef/*.cs` are verbatim copies of `WzComparerR2/CharaSim/{Character,
CharacterStatus,CharaEquip,CharaProp}.cs` + `FormulaVersion.cs` with only the
namespace changed. The shipped `WzComparerR2.dll`'s `Character.UpdateProps`
predates the source `addProp` set, so the source copy is the oracle. Rust
comparison: `crates/wz-avatar/tests/character_parity.rs`.


- `config <defaults|write|read|roundtrip> <path> [out]` — WzComparerR2
  `Setting.config` 검증. `ConfigReference.cs` 는 원본 Config 소스에서
  WinForms/DevComponents 의존성만 제거한 참조 구현이고, `ConfigHarness.cs` 가
  실제 `ConfigurationManager` 로 저장/재로드한다(macOS .NET 10 실측).

  ```
  ./bin/Release/net10.0/osx-arm64/WorldMapHarness config defaults /tmp/Setting.config
  ./bin/Release/net10.0/osx-arm64/WorldMapHarness config write /tmp/Setting.sample.config
  ./bin/Release/net10.0/osx-arm64/WorldMapHarness config read /tmp/Setting.config
  ./bin/Release/net10.0/osx-arm64/WorldMapHarness config roundtrip in.config out.config
  ```

  `read` 는 실제 `WzComparerR2` 어셈블리 이름이 적힌 `configSections` 를
  하네스 타입 이름으로 바꾼 임시 파일을 만들어 읽는다(구조/값 검증 목적).
  JSON 은 Rust `wz-config::ConfigDocument::to_json()` 과 같은 표현이며
  `crates/wz-config/tests/fixtures/*.expected.json` 으로 고정되어 있다.

Verified EasyComparer HTML (`easycompare <cases.json> <out_dir>`):
```
10 cases -> 30 files (HTML/CSS/index)
```
The harness compiles the verbatim `EasyComparer.OutputFile` / `CompareImg` /
`OutputImg` / `OutputNodeValue` / `CreateStyleSheet` bodies and uses `RF`/`RI`
stand-ins for `Wz_File`/`Wz_Image`. Rust `wz-diff::easy_compare` reproduces
every file byte-for-byte on macOS for:
changed/added/removed/not-changed, zero diffs, 1/2/3 files per type,
2-column `OutputImg` and 3-column `CompareImg`, custom colors, `OutputPng`
tags (`<img>`/`<audio>`, `_Canvas`), and Windows long-filename MD5.
Bitmap composition and tooltip PNG output remain GDI-bound and are not ported.


Verified particle simulation (`particlesim`):
```
4 desc (gravity / rotationIsDir+duration / radius / negative radius)
x seeds 12345, 987654321, 42, 7 x 60..120 frames
```
All per-frame particle pos/dir/angle/colors/sizes/spins/life/radius and the
`DrawGroup` color/size/rotation match Rust `wz_db::particle_sim` bit-for-bit.
`Random(seed)` `NextDouble`/`Next(max)`/`Next(min,max)` (including the
`int.MinValue` seed and large-range path) and `ParticleRandom.NextVar`
(including `varRange == 0` short-circuit) match
`wz_db::dotnet_random`/`ParticleRandom` for 5 seeds.
Fixture: `crates/wz-db/tests/fixtures/particle_sim_cases.json` (input) +
`particle_sim.json` (C# output). Test: `crates/wz-db/tests/particle_sim_parity.rs`.

Verified behavior controller (`behavior`):
```
6 cases (state sequence / ground walk / slope / ledge fall / flyer / probes)
x fixed Random(seed) -> 2,340 frames at 33ms + 11 HasPossibleFoothold probes
```
The harness instantiates the real `BehaviorController` from the release
`WzComparerR2.MapRender.dll` (no `SpriteBatch`), drives it through
`InitRandom`/`SetAnimationList`/`SetSpeed`/`InitFlyState` and
reset/idle/hit/attack/chase/die/regen, then dumps every frame's
pos/rel/flip/state/rest/hSpeed/vSpeed/fly state plus private-field internals.
All match Rust `wz_db::behavior` bit-for-bit
(`crates/wz-db/tests/behavior_parity.rs`). Real map `000020000` and mob
`9833307` smoke: `crates/wz-db/tests/behavior_real_map.rs`.
