# 미니맵 / 월드맵 UI 파리티 (`MapRender/UI`)

- 작성: 2026-11-08
- 범위: `WzComparerR2.MapRender/UI/UIMinimap2.cs`, `UI/UIMiniMap.cs`,
  `UI/UIWorldMap.cs`, `FrmMapRender2.SceneManager.AfterLoadMap`,
  `FrmMapRender2.SceneRendering.UpdateMinimapIcons`
- 이 문서는 **계산/데이터** 파리티만 다룬다. WinForms/EmptyKeys 컨트롤,
  GDI+/비트맵 폰트 렌더는 범위 밖이다.

## 1. 왜 순수 함수로 분리했나

원본 미니맵/월드맵은 `EmptyKeys.UserInterface`(SharpDX/Windows) 컨트롤이다.
macOS에서는 컨트롤을 인스턴스화할 수 없으므로, `OnDraw`/`CalcControlSize`
안의 **좌표 계산과 상태 기계**를 `wz-db::map_ui` 로 옮기고, 같은 계산 블록을
`tools/csharp-worldmap mapui` 에 전사해 실제 .NET `Math.Round`/`Math.Min`/
`Math.Max` 로 실행한 결과와 비교한다.

| 계산 | Rust | C# |
|---|---|---|
| 캔버스 스케일/왕복 변환 | `minimap_scale`, `world_to_canvas`, `canvas_to_world` | `MapArea.OnDraw` transform |
| 캔버스 스크롤(카메라 추종/클램프) | `minimap_canvas_offset` | `canvasPosCache` |
| 아이콘 사각형 | `minimap_icon_rect` | `drawIconFunc` |
| 카메라 영역 사각형 | `minimap_camera_rect` | `cameraPos`/`cameraSize` |
| 월드맵 base 원점(넘침 보정) | `worldmap_base_origin` | `baseOrigin` + CMS WorldMap177 |
| 스팟 원점/화면 위치 | `worldmap_item_origin`, `worldmap_draw_pos` | `TextureItem.Origin` |
| 퀘스트 제한 누적 상태 | `worldmap_spot_states`, `worldmap_resolved_spot_type` | `SpotState[]` |
| 베이스 이미지 오버라이드 | `worldmap_base_override` | `baseImg` 덮어쓰기 |
| Fog 그리기 개수 | `worldmap_fog_draw_count` | `SelectedFogIndex` 루프 |
| 현재 위치 스팟 | `worldmap_current_spot` | `curSpot` |
| 월드맵 점프(가장 깊은 parent) | `worldmap_jump_target` | `JumpToCurrentMap` |
| 히트테스트(위에서부터) | `hit_test_topmost` | `HitTest` 역순 |
| `HitMap` 알파 판정 | `alpha_hit` | `UIHelper.CreateHitMap` |

C# 의미론에서 그대로 유지한 것:

- `Math.Round(float)` = **은행가 반올림** (`round_half_even`).
- `texture.Width / 2` = **정수 나눗셈** (홀수 아이콘에서 0.5px 차이).
- `MathHelper.Clamp(v, lo, hi)` = `min(max(v, lo), hi)`.
- `Rect.Contains`(부동소수)는 오른쪽/아래 경계 포함, `Rectangle.Contains`(정수)는 제외.
- 미니맵 캔버스는 **스케일하지 않는다.** 맵 영역이 캔버스보다 작으면 카메라를
  따라 스크롤하고 캔버스 끝에서 클램프한다. `MiniMap.mag` 는 UI 코드가 읽지
  않으므로 쓰지 않는다.

## 2. C# 대조 결과

`tools/csharp-worldmap mapui` 는 아래 케이스를 실행해
`crates/wz-db/tests/fixtures/map_ui_math.json` 으로 고정했다.

```
layouts 7, offsets 7, icons 6, camera_rects 3, base_origins 6,
item_origins 4, quests 5, fogs 5, currents 3, jumps 3, hits 5
```

Rust `crates/wz-db/tests/map_ui_parity.rs` 가 12개 테스트로 전부 비교한다.
실제 데이터(WorldMap000)에서도 `base=640x470 origin=(320,235)
base_origin=(320,240)`, 스팟 7개, `mapImage` 50종, `curPos` 존재를 확인한다.

### 실데이터 검증 (macOS)

- `Data/Map/WorldMap/WorldMap_000.wz`
  - `WorldMap000.img`: `BaseImg/0` 640x470, origin (320,235), MapList 인덱스
    0,1,3,4,5,6,7 (KMST 1125 비연속).
  - `WorldMap010.img`: `MapLink` + `linkMap` + `linkImg` 실데이터.
  - `UI/UI_000.wz UIWindow2.img/WorldMap/combo:*` 표시 이름 사전
    (`WorldMap082` → `아케인리버`).
- `Map0_000.wz 000030001.img`: 포탈 2 + NPC 5 → 미니맵 마커 7개.
- 몹 미니맵 아이콘은 이 클라이언트에 `Mob/<id>.img/info/minimap` 이 없어 0개다
  (원본 C# 도 같은 데이터에서 0개).

## 3. GUI에서 구현한 것

- 미니맵: 9-patch 인셋/최소·최대 크기 → 맵 영역 크기, 1:1 캔버스 + 카메라 추종
  스크롤/클램프, 카메라 영역 사각형, 아이콘 11종(몹 타입 포함) 텍스처, 툴팁
  히트테스트(역순), 표시 중 아이콘만 그리기(컬링).
- 월드맵: base 원점/넘침 보정, 스팟 이미지 z 정렬, pre-BB 원점 보정,
  퀘스트 상태(숨김/닫힘/이미지 교체/베이스 교체), Fog, 현재 위치 마커,
  링크 알파 호버 + 이동, 툴팁/클릭, `parentMap` 뒤로 가기, 현재 맵으로 점프,
  휠 줌/Ctrl 없이 휠 줌·드래그 팬(기본값 = 원본 고정 뷰).
- 스모크: `SMOKE OK: minimap ...`, `SMOKE OK: worldmap ...` 라인 추가.

## 4. 원본과 다른 점 (문서화)

| 항목 | 차이 | 이유 |
|---|---|---|
| 9-patch 프레임/제목 라벨 | 데이터의 `UI/UIWindow2.img/MiniMap/MaxMap` 을 `layout_nine_patch` 로 늘려 그린다(#114). 원본은 실행 파일 리소스의 같은 그림을 쓴다. 프레임이 없는 데이터면 맵 영역만 그린다 | 원본 리소스를 배포하지 않는다 |
| 폰트 | GUI 는 egui 폰트, 헤드리스 `map.minimap` 은 게임 폰트(`Etc/Font.img`), 굵게 아님 | 폰트 리소스/래스터가 Windows GDI+ 기반(ADR-0008) |
| 미니맵 표시 최대 크기 | 폭은 패널 폭, 높이는 420px (원본 1000) | egui 인스펙터 세로 공간. 스크롤/클램프 계산은 동일 |
| 월드맵 표시 크기 | 논리 640x480 고정, 패널 폭에 맞춰 **표시만** 축소 | 좌표/히트테스트는 640x480 그대로 |
| 링크/스팟 클릭 이동 | 현재 연 아카이브 안의 맵만 로드 | GUI 는 한 WZ 아카이브 뷰어 (다른 Map*.wz 자동 탐색 없음) |
| 월드맵 줌/팬 | 추가 기능 | 기본값(1.0/0)이면 원본과 동일 |
| 플레이어 마커 | 없음 | 원본 MapRender 에도 없다. 카메라 영역이 그 역할 |
| `MiniMap.mag`, `ExtraCanvas` | 미사용 | 원본 UI 코드가 읽지 않음 |

## 5. 남은 블로커

- **GDI+/비트맵 폰트**: 미니맵 제목, 월드맵 툴팁의 원본 픽셀 재현은 Windows
  호스트가 필요하다 (`docs/known-bugs.md`/Windows parity map 참조).
- **다중 아카이브 맵 점프**: 원본은 `Map/Map/Map*` 전체에서 대상 맵을 찾는다.
  GUI 는 열린 아카이브만 검색하므로, 다른 `Map*.wz` 에 있는 맵 클릭은
  `엔트리 없음` 으로 끝난다.
- **실제 QuestLimit/Fog 데이터**: 이 클라이언트에는 노드가 없다. 상태 기계는
  합성 fixture + C# 하네스로만 검증한다.
- **월드맵 전체 목록 표시 이름**: 85개 월드맵의 `DisplayName` 을 사전에서
  미리 읽지 않고, 선택해 로드했을 때만 표시한다 (콤보박스는 이미지 이름).

## 5. 미니맵 창 그리기 (#114)

- 9-patch 배치: `wz_db::map_ui::layout_nine_patch`(`UIGraphics.LayoutNinePatch`), `layout_lcr`,
  `layout_tcb`. 변이 모서리보다 얇으면 남는 띠를 `C` 로 채우고, 두꺼우면 그 변을 건너뛰는 원본
  분기와 `PreserveBottomCornerWidths` 를 그대로 옮겼다(`map_ui` 단위 시험). 여백·최소 크기는
  조각 크기에서 구한다(`NinePatchSizes::insets`, `min_size`).
- 미니맵 프레임 조각은 `UIMinimapResource` 처럼 `nw`(지도 마크가 있을 때)·`nw2`, `n`, `ne`, `w`,
  `e`, `sw`, `s`, `se` 이고 `c` 는 원본도 읽지 않는다. `Mirror` 면 `MaxMapMirror`.
- 맵 영역 배경 `SolidColorBrush(0,0,0,0.6)` 은 알파 153, 지도 마크는 `(7,17)`, 제목은 `(48,20)`·
  `(48,34)`, 라벨 오른쪽 여백 6(`Padding`), 글꼴 크기 12(`DefaultFontSize`).
- 헤드리스: `map.minimap` 연산과 `wz map-minimap` 이 같은 `wz_app::ops::render_minimap` 으로 프레임 →
  맵 영역(캔버스·아이콘) → 마크·제목 순으로 CPU 합성한다(`wz_image::{stretch_over, fill_over}`, 최근접
  늘이기). 아이콘 분류는 GUI 와 같은 `wz_db::minimap_icons`(GUI `minimap.rs` 에서 옮김)다. 카메라가 없으므로
  캔버스가 맵 영역보다 크면 `center`(생략하면 미니맵 가운데)를 맵 영역 가운데에 둔다(캔버스 끝은 넘지 않는다).
- GUI: 프레임이 있으면 창 전체를 그리고 그 안에 기존 맵 영역을 둔다.
- 월드맵 창: 원본은 9-patch 가 아니라 `UIWindow2.img/WorldMap/Border/0` 한 장을 늘리지 않고 깔고 맵 영역을
  `(7, 44)` 에 둔다(`WORLDMAP_AREA_POS`). GUI 월드맵도 데이터에 이 그림이 있으면 같은 자리로 그린다. 콤보박스·버튼은 egui 위젯이다.
- 실데이터(`UI_000.wz` 의 `MaxMap` 조각 크기·위치, 제목 자리)는 Windows 세션에서 확인한다.
