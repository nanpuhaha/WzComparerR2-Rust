---
type: root
status: tentative
last-updated: 2026-11-29
---

## Active Context (recent ~7 days)
- wz-map: Phase 8 (2D 맵 시뮬레이터 및 월드 렌더링 엔진) complete 2026-11-20 (9d). Map.wz 타일/배경/오브젝트/발판/포탈/사다리/BGM, CPU RGBA 래스터라이저, GUI MapViewer 탭, `wzd map-info`/`map-render` CLI.
- wz-i18n: Phase 11 (Apple xcstrings 다국어 i18n 엔진) complete 2026-11-20 (9d). 한/영/중간/중번/일 5개국어, 82 keys, `I18nManager`, t! 매크로, GUI 언어 셀렉터 + Storage 영속화.
- wz-model: Phase 13 (Mob/Npc/Quest 엔티티 + SkillFormulaEvaluator) complete 2026-11-20 (9d). 재귀 하강 수식 파서, WZ 함수 u/d/round/sqr/min/max/abs, 템플릿 치환, GUI 인스펙터 탭.
- wz-charasim: Phase 6 (실데이터 파이프라인 + 9-slice 툴팁 렌더러) complete 2026-11-19 (10d), commit `174e422`.
- 모든 단계: cargo test 100%, clippy 0 warnings, fmt clean, MSRV 1.85, 헤드리스/크로스플랫폼 원칙 준수.

## Recent Patterns

### 독립 오라클 기반 검증 (differential oracle)
- 포팅 시 참조 디코더의 테스트 벡터가 실제 레퍼런스를 재현하는지 먼저 확인한 뒤 실패를 판단. 실패를 구조적 필드(mode/rotation/selector)별로 그룹화해 원인을 좁힘. `bcdec.h` 원본을 직접 읽고, 추측 기반 수정은 콘포먼스가 나빠지면 되돌림. → `crates/wz-core/tests/verify_oracle.py`

### Facade 계층의 투명한 링크 해석
- `_inlink`, `_outlink`, `source`, `UOL` 링크를 호출자가 아닌 코어 접근자(`Structure::canvas_page`)에서 직접 해석. 사이클 방지 + 재귀 깊이 제한(16).

### 얕은 헬퍼에서 깊은 모듈로 통합
- 컨테이너 스니핑/샤드 발견/컴패니언 팩 병합을 `container.rs` 한 곳으로. 헤더·트리를 한 번만 읽고 이미 열린 슬라이스에서 이어서 처리. `merge_tree_nodes`가 루트 `NodeId(0)`을 덮어쓰지 않도록 주의.

### 순수 Rust CPU 래스터라이저 / 헤드리스 설계
- GUI·OS API 의존 없이 CLI/WASM/서버에서 동일하게 동작하는 도메인·렌더 엔진. `include_str!`로 로케일 내장, `eframe::Storage`로 설정 영속화.

### FFI 경계 (pyo3 / wasm)
- `py.allow_threads`를 넘는 객체는 `Send`여야 함(`Arc<Mutex<Structure>>`). 메모리 내 포맷팅(`image_xml`, `image_json`)이 WASM/Python 더미 FS 옵션을 제거. Cargo lib-name 충돌(`wz_wasm` vs `wz_core`)은 실제 에러.

## Historical Summary
- 2026-10: WZ-Dumper Rust 포트 완성. BC7/RGBA32Float 디코딩(728/728 벡터), PyO3·WASM 바인딩, 인메모리 Source/Slice, `image_xml`/`image_json` 분리, 투명 캔버스 링크 해석(#23), 이슈 #24 종료, 컨테이너 통합/KMST1125 샤드 발견/트리 병합(#25). 107 테스트.
- 2026-11-19~20: Phase 6/8/11/13 완료 — wz-charasim 실데이터·툴팁, wz-map 2D 렌더러, wz-i18n 5개국어, wz-model 엔티티·스킬 수식.

## Topics Index
<!-- topic: keywords, references -->
- wz-dumper-rust [project, 9d]: wz-core, wz-cli (`wzd`), wz-gui, wz-python, wz-wasm, wz-map, wz-i18n, wz-model, cross-platform WZ dumper → `crates/`, README.md
- wz-charasim / tooltip-renderer [project, 10d]: WzCatalog, ZMapRegistry, WeaponActionMapper(28종), TooltipVisualRenderer(9-slice, Star Force), arboard clipboard → `crates/wz-charasim/`, `crates/wz-gui/src/charasim_*.rs`
- wz-map / map-simulator [project, 9d]: MapInfo/Back/Tile/Obj/Foothold/Portal/Ladder, BGM, CPU RGBA 래스터라이저, GUI MapViewer, `wzd map-info`/`map-render` → `crates/wz-map/`, `crates/wz-gui/src/map_*.rs`
- wz-i18n / xcstrings [project, 9d]: Apple .xcstrings v1.0, 5개국어 82 keys, I18nManager(RwLock), t! 매크로, GUI 언어 셀렉터, Storage 영속화 → `crates/wz-i18n/`, `Localizable.xcstrings`
- skill-formula-evaluator [project, 9d]: 재귀 하강 파서, u/d/round/sqr/min/max/abs, 암시적 곱셈, `#h1#`/`#damage#%` 치환 → `crates/wz-model/src/formula.rs`, `crates/wz-charasim/src/tooltip/skill.rs`
- Mob/Npc/Quest 도메인 엔티티 [project, 9d]: from_wz_node 파서, StringTable quests 색인, GUI 인스펙터 탭 → `crates/wz-model/src/{mob,npc,quest}.rs`, `crates/wz-gui/src/inspector_view.rs`
- transparent-canvas-links [project, 33d]: canvas_page auto-resolution, resolve_linked_node, UOL preview, 16-step depth limit → `crates/wz-core/src/structure.rs`
- container-ingestion / KMST1125 [project, 33d]: deep module `container.rs`, single-inspection load, merge_tree_nodes companion packs → `crates/wz-core/src/container.rs`
- in-memory serialization [project, 34d]: Structure::image_xml/image_json, format_node_walk → `crates/wz-core/src/{structure.rs,adapter.rs}`
- PyO3 / WASM bindings [project, 49d]: pyo3 0.23.5, allow_threads, Arc<Mutex>, wasm-bindgen, lib name collision → `crates/wz-python/`, `crates/wz-wasm/`
- PKG1 / PKG2 containers [project, 49d]: 64-bit V2 offset, randomized headers, is_pkg1 guard → `crates/wz-core/src/`
- BC7 decoding [project, 49d]: endpoint planes B,G,R,A, mode 0 p-bit per endpoint, rotation = alpha target, 728/728 → `crates/wz-core/src/bc7.rs`
- differential oracle [project, 49d]: verify_oracle.py, group failures by structural field, read bcdec.h → `crates/wz-core/tests/`
- clippy hygiene [project, 9d]: div_ceil normalisation, zero compiler/clippy warnings across workspace
