# 서비스 구조: CLI · MCP · 데몬 · GUI

> 결정 기록: [ADR-0007](adr/0007-in-process-first-optional-daemon.md) · 추적 이슈: #54

`wz` 하나로 사람(CLI)과 AI 에이전트(MCP)가 같은 연산을 쓰고, 상주 데몬이 열린
아카이브와 캐시를 공유하며, 사용자는 `wz-gui`를 직접 실행한다. 데몬은 필수가 아니라
가속기다. 꺼져 있으면 모든 표면이 같은 코드를 자기 프로세스 안에서 실행한다.

## 1. 계층

```text
 AI 에이전트 ──stdio──▶ wz mcp (wz-mcp) ─┐
 원격 에이전트 ─tailscale serve─▶ 127.0.0.1 MCP HTTP (wz-mcp `http`, 데몬 안) ─▶ 데몬 엔진
 터미널·스크립트 ─────▶ wz <명령> (wz-cli)─┤ 실행기: 데몬이 있으면 IPC, 없으면 프로세스 안
                                           ├──────────────▶ wz-app (프로세스 안)
                                           └─ 로컬 소켓 ──▶ wz daemon run (wz-daemon) ─▶ wz-app (상주 캐시)
 사용자 ─────────────▶ wz-gui ───────────────────────────▶ wz-app (프로세스 안, 데몬 비의존)
                                                            │
                     도메인 크레이트 (wz-core, wz-db, wz-image, wz-diff, wz-pool, …) ◀┘
```

## 2. `wz-app`: 공유 서비스 계층

동기 라이브러리다. tokio·clap·stdout을 모른다.

```rust
pub trait Operation: Send + Sync + 'static {
    const NAME: &'static str;                 // "node.get" 같은 안정 이름
    type Input: DeserializeOwned + JsonSchema;
    type Output: Serialize + JsonSchema;
    fn meta() -> OpMeta;                      // 설명, 효과, 비용 등급, 노출 표면, 필요 기능
    fn run(engine: &Engine, input: Self::Input, cx: &OpContext) -> Result<Self::Output, AppError>;
}
```

- 레지스트리는 명시적 목록 `ops::ALL`. `dispatch(engine, name, Value, cx)`가 데몬과 MCP의 유일한 입구다.
- `OpMeta.effect`: `ReadOnly | WritesFiles | Network | ExecutesCode`. MCP에는 `ReadOnly`와 산출물 디렉터리 쓰기만 나간다.
- `OpContext`: 취소 토큰, 진행률 콜백, 산출물 정책. CLI의 Ctrl-C, MCP 취소 알림, IPC 연결 끊김이 같은 토큰을 켠다.
  tokio는 이미 시작한 `spawn_blocking` 작업을 멈출 수 없으므로 취소는 협조적이다. 연산은 반복 단위마다(최소 100 ms 간격)와 산출물·파일을 쓰기 직전에 `cx.check_cancelled()`를 부른다. 취소된 연산은 산출물을 남기지 않는다. 연산마다 "실행 중 취소" 테스트를 둔다.
- `Engine`: `ArchiveCache`, `wz-pool::ByteBudgetLru` 캐시(기본 512 MiB), 데이터 루트별 문자열 색인, `stats()`.
  - 아카이브 키는 정규화 경로 + 크기 + 수정 시각 + 파일 정체성(Unix는 장치·inode·ctime, Windows는 볼륨 일련번호·파일 인덱스)이다. 패처가 새 파일로 교체(rename)하면 정체성이 바뀌어 새로 연다.
  - 데몬은 연산마다 키를 다시 확인한다(파일 메타데이터만 읽으므로 싸다). 열 때 헤더 앞부분(최대 64 KiB) 해시도 저장해 앞부분이 바뀐 덮어쓰기를 잡는다.
  - 같은 파일을 제자리에서 덮어쓰면서 크기·정체성을 유지하고 수정 시각까지 되돌리면, 64 KiB 뒤의 변경은 메타데이터로도 헤더 해시로도 구별할 수 없다. 전체 해시는 매 호출 비용이 너무 커서 하지 않는다. 이 경우는 `wz daemon reload`(또는 데몬 재시작)가 **필수**라고 사용자 문서에 적는다. 패처처럼 새 파일로 교체하는 일반 경로는 정체성이 바뀌어 자동으로 잡힌다. 그 밖에 데몬 결과가 단독 실행 결과와 다르면 버그로 다룬다(CI `daemon-smoke`가 비교).
  - `ByteBudgetLru`의 동시 교체 시 바이트 카운터가 틀어지는 문제(#67)를 데몬(#60) 전에 고친다.
- `Workspace`: 데이터 루트를 `Character/Weapon/01302000.img/info/icon` 같은 가상 경로로 연다. 기존 `--offset` 인자는 유지한다. 폴더 안의 단독 `.img` 파일(이미지 본문만 있는 파일, 원본 `Wz_Structure.LoadImg`)은 그 폴더의 이미지이고, `.img` 파일 하나를 루트로 열어도 된다(#104). `.img` 라는 이름만 같은 다른 파일은 폴더 목록을 막지 않게 건너뛴다. 데이터 루트의 `Packs/*.ms`·`*.mn` 은 원본이 `Base.wz` 와 함께 여는 것처럼 루트에 합치고, 같은 이미지가 있으면 팩의 것을 쓴다. 읽지 못한 팩은 그 폴더(`Mob_00003.ms` 면 `Mob`)를 읽을 때만 오류다(그 폴더는 목록에 나오고, 루트 전체를 찾는 연산은 거기서 오류로 끝난다). `Engine` 은 `Packs` 의 디렉터리 트리를 데이터 루트 둘까지 들고 있고(이미지를 읽느라 연 팩은 다른 아카이브처럼 `max_open_archives` 안에서만), 팩 파일이 바뀌면 다시 읽는다(이름·크기·수정 시각은 늘, 앞부분 해시와 파일 정체성은 1초 간격으로 본다).
- `AppError { code, message, details }`: 안정 코드 하나가 CLI 종료 코드, JSON-RPC 오류, MCP `isError`에 대응한다.
- `Artifact { mime, bytes_len, sha256, location: Inline | File }`: 큰 바이너리는 경로로 넘긴다.
- 패닉 격리: `dispatch`가 연산마다 `catch_unwind`. 지금 릴리스 프로필은 `panic = "abort"`라서 `catch_unwind`가 듣지 않는다. `wz-app`을 들이는 #57에서 `panic = "unwind"`로 바꾸고, 그 전에는 데몬을 내보내지 않는다.
- `wz-app`은 clap을 쓰지 않는다. `wz-cli`가 연산마다 clap 인자 구조체를 두고 `From<Args> for Input`으로 바꾼다. (`wz-app`에 `clap` 기능을 두면 `wz-cli`가 켠 기능이 Cargo의 기능 통합으로 같은 그래프의 `wz-mcp → wz-app`에도 켜져 `wz-mcp`에 clap이 들어온다.) 인자와 입력이 어긋나지 않게 `wz-cli` 테스트가 연산마다 "인자 → 입력 JSON이 입력 스키마를 통과"를 확인한다.

기존 CLI 명령 95개를 전부 옮기지 않는다. MCP P0 연산과 사람이 자주 쓰는 명령부터 옮기고,
`*-fixture`·`oracle`·`corpus`·`probe` 같은 개발용 명령은 CLI에 둔다. 옮길 때 기존 `--json`
출력은 바이트 단위로 유지한다(C# 오라클 차분이 의존).

## 3. CLI

- 전역 옵션 `--daemon auto|require|off` (환경 변수 `WZ_DAEMON`). `auto`는 "데몬이 있으면 쓴다". 데몬을 자동으로 띄우지 않는다. CI와 오라클 차분은 `off`. 이 모드를 따르는 명령은 `call`·`mcp`·`gui`, 연산과 결과가 같은 데이터 명령, 데이터를 읽지 않는 관리 명령(`version`·`ops`·`daemon`·`config`)이다. 그 밖의 데이터 명령은 프로세스 안에서만 돌므로 `require`면 실행하지 않고 종료 코드 4다(#195, 시험 `daemon_smoke.rs`).
  - 데몬으로 돌리는 데이터 명령(#195·#234·#235): `detect`, `tree`, `character`, `export-png`, `export-anim`, `export-xml`, `sound`, `item-tooltip-image`, `tooltip-images`, `avatar-render`, `map-render`, `map-minimap`, `spine-info`, `spine-render`, `chat-balloon-ring`·`overlay`(apng·gif), `unity-info`·`unity-ls`·`unity-image`·`unity-sound`·`unity-compare`, `diff`, `query`, `mob-model`·`npc-model`·`map-model`·`skill-model`·`items-model`·`gear-model`. 목록은 `wz-cli`의 `Command::uses_daemon_mode`가 정한다.
  - 공통 길은 `commands/relay.rs`의 `relay`다. 데몬에 연산을 맡기고, 쓰지 않으면(`off`, 데몬 없음, `auto`의 실패) 같은 `wz-app` 함수를 프로세스 안에서 부른 뒤 한 곳에서 출력한다. 산출물은 `wz_app::read_artifact`로 읽어 `--out`에 쓰고, 큰 산출물이 놓이는 폴더는 호출마다 따로 만들어 읽은 뒤 지운다. UTF-8이 아닌 경로는 JSON에 담지 못하므로 `auto`는 프로세스 안에서 돈다.
  - 데몬에는 절대 경로를 보내므로, 연산이 되돌려 주는 데이터 경로(`unity-info`의 번들 폴더, 오류 문장)는 상대 경로를 줘도 절대 경로로 나온다.
  - `easy-compare`·`unity-easy-compare`는 호출자 폴더에 상한 없이 쓰므로(ADR-0007) 프로세스 안에 둔다.
- 새 명령: `wz ops [--json]`, `wz call <op> --input <json>`, `wz mcp`, `wz daemon run|start|stop|status|install|uninstall`, `wz gui`.
- stdout에는 결과만, 진행률과 경고는 stderr. 종료 코드: 0 성공, 1 기타, 2 입력 오류, 3 찾을 수 없음, 4 데몬 필요.

## 4. MCP (`wz-mcp`, `wz mcp`)

- 전송: stdio(`wz mcp`)와, 데몬 안의 Streamable HTTP(#185, `daemon.toml` 의 `[mcp_http]`, 기본 꺼짐).
  - HTTP 는 `wz-mcp` 의 `http` 기능(`rmcp` `transport-streamable-http-server` + `hyper`)이다. 데몬이 `wz_daemon::run_with` 로 받은 이름 붙은 서비스(`wz_daemon::Service`, 알리기 전에는 `stats.services.<이름> = {"state":"starting"}`)로 같은 tokio 런타임에서 돌고, 도구 호출은 `wz_daemon::Handle::call` 로 데몬 엔진에 바로 간다(IPC 를 거치지 않는다). IPC `call` 과 `Handle::call` 은 데몬 안의 같은 실행 흐름(`Call`: 연산 찾기·진행 중 호출 집계·reload 문·비용 등급 자리·로그)을 쓰고, 진행률·하트비트·응답 형식만 어댑터마다 다르다. 도구 밖 요청(`tools/list`·리소스)도 `Relay::activity` → `Handle::touch` 로 유휴 시간을 다시 잰다. `wz-daemon` 은 MCP 를 모른다: 서비스를 조립하는 것은 `wz-cli` 다.
  - 루프백(`127.0.0.1`, `::1`)에만 묶는다(설정·`wz_mcp::http::bind` 가 함께 거부). tailnet 에 열 때는 `tailscale serve` 가 이 주소로 넘긴다.
  - 모든 요청에 `Authorization: Bearer <토큰>`. 토큰은 `token_file`(기본 설정 폴더의 `mcp-token`, 없으면 데몬이 0600 으로 만든다). 없거나 틀리면 401.
  - `Host` 는 루프백과 `allowed_hosts`(예: tailnet 이름)만 받는다(rmcp DNS 리바인딩 검사).
  - 파일 경로 입력(`wz_app::filesystem_fields`)은 실제 위치로 풀어 `data_roots` 안이어야 한다. 밖이면 도구 오류(`isError`). `root` 를 생략하면 `data_root`(기본 `data_roots` 첫째).
  - `rand` 는 rmcp 경유로만 들어온다(ADR-0005 예외, deny 케이스 `wz-mcp->rand`).
  - `wz daemon status` 와 GUI 상태 표시줄이 주소·토큰 파일·`tailscale serve` 명령을 보인다(`stats.services.mcp_http`, `wz_client::McpHttp`). 설정과 tailnet 공개 방법은 `docs/mcp-http.md`.
- 라이브러리: `rmcp` 3.x, `server`·`macros`·`transport-io`, default-features 끔. 도구는 레지스트리에서 동적으로 등록한다.
- 데몬이 있으면 IPC로 중계하고 없으면 프로세스 안 `Engine`을 쓴다. 로그는 stderr만(stdout은 프로토콜 전용).
  - 구현: `wz-mcp`는 IPC를 모르고 `Config::relay`(`Relay` 트레이트)만 안다. `wz mcp`가 `--daemon`/`WZ_DAEMON` 모드로 `McpRelay`(`wz-cli`의 데몬 클라이언트)를 넘긴다. 도구 호출마다 데몬에 연결하고(연결 하나는 요청 하나씩), MCP 요청 취소는 `Client::call_cancellable`로 데몬의 `cancel`이 된다. `auto`에서 데몬이 없거나 읽기 전용 연산 호출이 실패하면 프로세스 안에서 돌리고, `require`면 도구 오류 결과(`isError`)로 알린다. `wz://engine/stats`도 같은 길이라 중계 중에는 데몬 엔진 통계다.

| 우선순위 | 도구 | 기존 명령 |
| --- | --- | --- |
| P0 | `wz_detect`, `wz_list`, `wz_get_node`, `wz_search`, `wz_lookup`, `wz_export_image`, `wz_diff` | `detect`, `tree`, `image`/`dump`, `query`, `db2-*`, `export-png`, `diff` |
| P1 | `wz_item`, `wz_skill`, `wz_mob`, `wz_map`, `wz_npc`, `wz_tooltip_text`, `wz_export_sound`, `wz_export_xml` | `*-model`, `*-tooltip(s)`, `sound`, `export-xml` |
| P2 | `wz_render_avatar`, `wz_render_tooltip`, `wz_render_map`, `wz_easy_compare` | `avatar --render`, `item-tooltip-render`, `easy-compare` |

내보내지 않는 것: `lua-run`, `open-api-fetch`, `patch`, `updater-plan`, 개발용 명령.

- 목록 응답은 `limit`(기본 200, 최대 5000)·`cursor`·`truncated`.
- `wz-app` 연산 이름: `archive.detect`, `archive.tree`, `node.list`, `node.get`, `node.search`, `node.query`, `string.lookup`, `canvas.export_png`, `canvas.export_anim`, `node.export_xml`, `sound.export`, `mob.model`, `npc.model`, `map.model`, `skill.model`, `item.model`, `gear.model`, `archive.models`, `item.tooltip`, `mob.tooltip`, `map.tooltip`, `skill.tooltip`, `quest.tooltip`, `item.tooltip_image`, `tooltip.image`, `avatar.render`, `map.render`, `map.minimap`, `spine.info`, `spine.render`, `chat_balloon.ring`, `anim.overlay`, `character.stats`, `archive.diff`, `archive.easy_compare`. `wz export-xml`·`wz sound`는 `node.export_xml`·`sound.export`와 같은 함수(`wz_app::ops::export_xml`·`export_sound`)를, `wz mob-model`·`npc-model`·`map-model`·`skill-model`·`items-model`·`gear-model`은 파일 하나의 이미지를 차례로 도는 `archive.models`(#235)와 같은 `wz_app::ops::archive_models`를 쓰고, 이것은 `mob.model` 등과 같은 `image_model`·`skill_models`·`item_models`·`gear_model`을 부른다(#64). 기본 200개까지이고 `all`이면 끝까지다. 링크·장비 표를 찾는 데이터 루트는 WZ 파일의 절대 경로에서 위로 찾는다. `item.tooltip`은 `wz item-tooltip --json`과 같은 `wz_db::build_item_tooltip`을 `string.lookup`이 쓰는 캐시된 문자열 표와 함께 부른다. `mob.tooltip`·`map.tooltip`은 같은 표와 `wz_app::ops::mob_tooltip_json`·`map_tooltip_json`을 쓰고, `wz mob-tooltip`·`wz map-tooltips --json`도 이 두 함수를 쓴다. `skill.tooltip`(스킬 노드 경로)과 `wz skill-tooltips --json`은 `skill_tooltip_json`을 함께 쓴다. `quest.tooltip`(퀘스트 이미지 경로)과 `wz quest-tooltips --json`은 `quest_tooltip_json`을 함께 쓴다. `node.query`는 `wz query`의 `wz-db` 질의 규칙(`--prop info/reqLevel>=100`)을 가상 경로 범위에 적용한다. 범위를 `Arena`로 옮길 때 폴더 링크 순환은 `node.search`처럼 끊고 이미지 수는 `max_images`로 제한한다. 캔버스·원시 데이터·비디오의 메타데이터 속성(`origin` 등)도 자식으로 넣어(`Arena::ingest_image_with_metadata`) `node.list`·원본 `Wz_Node` 트리와 같은 노드를 본다. 같은 이름의 이미지는 엔트리마다 따로 넣고, 질의 중에도 취소를 본다(`wz_db::execute_query_until`). `wz query`도 `wz_app::ops::query_nodes`를 쓴다(이미지 상한 없이, 출력은 그대로); `all_images`를 주면 연산도 상한이 없다(#235). `item.tooltip_image`(#97)와 `wz item-tooltip-image`는 같은 `wz_app::ops::item_tooltip_image`로 원본 `ItemTooltipRender2.RenderItem`이 그리는 문자열(제목·`GetItemAttributeString`·`ReplaceDescTags`한 설명과 `autodesc`·기간·교환/포인트/캐시 안내·생명의 물)을 모으고(`item_tooltip_text`), 아이콘(`info/icon`, 없으면 `iconRaw`)을 캔버스 링크를 따라 풀어 `wz_avatar::render_item_tooltip`(CPU 합성, GPU 불필요)으로 그린다. 게임 폰트(`Etc/*.wz`의 `Font.img/NotoSansMP-Medium`)가 데이터 루트에 없으면 `not_found`다. 폰트는 게임 자산이라 MCP 골든은 오류 경로만 고정하고, 그리는 경로는 운영체제 폰트를 담은 합성 `Etc` 팩으로 시험한다. `tooltip.image`(#108)와 `wz tooltip-images --kind <mob|map|skill|quest|gear> --out <폴더>`는 같은 `wz_app::ops::tooltip_images`로 같은 종류의 경로 1..=50개를 한 번에 그린다(원본 `MainForm`의 "모든 툴팁 저장"). 몬스터·맵·스킬·퀘스트 문자열은 텍스트 연산(`mob.tooltip` 등)과 같은 모델 함수에서 오고(`wz_avatar::mob_tooltip_lines`·`map_tooltip_lines`), 장비는 `gear_stat_lines`와 최대 스타포스를 쓴다. 경로 하나가 실패하면 그 항목에 `error`를 담고 나머지는 그린다. 게임 폰트가 없거나 취소되면 연산 전체가 실패한다. CLI는 경로의 `/`를 `_`로 바꾼 이름(`Mob_8800000.img.png`)으로 쓰고, 실패한 경로가 있으면 저장을 마친 뒤 0이 아닌 코드로 끝낸다. 효과는 `read_only`이고 PNG는 산출물로만 돌려준다(ADR-0007). `archive.easy_compare`(#97)는 원본 `EasyComparer`의 HTML 보고서(`index.html`·`style.css`·타입 페이지)를 산출물로만 돌려준다. 호출자가 고른 경로에 쓰지 않으므로(ADR-0007) 효과는 `read_only`이고 MCP 주석도 읽기 전용이며, 데몬 호출이 실패하면 CLI가 프로세스 안에서 다시 돌린다. 보고서의 `현재시각` 칸은 두 입력 파일 중 늦은 수정 시각(UTC)이라 같은 입력이면 같은 바이트·같은 산출물 이름이 나오고, 256 KiB 를 넘어 파일로 저장되는 페이지가 호출마다 쌓이지 않는다. MCP 리소스로 읽을 때도 `text/html`·`text/css` 형식을 유지한다. 보고서는 연산마다 임시 폴더에 만들고 지운다. `output_png`(원본 `-OutputPng`)를 켜면 바뀐 캔버스·사운드를 원본 `OutputNodeValue` 규칙대로 `<타입>_files/`(이름에 `_Canvas`가 들어가면 그 아래 `_Canvas/`)에 PNG·MP3로 쓰고 보고서가 링크한다(#107). `output_added_img`·`output_removed_img`는 더해지거나 빠진 이미지를 펼치고, `hash_png_file_name`은 노드 경로의 MD5를 파일 이름으로 쓴다. 픽셀은 `wz_app::ops::EasyAssetWriter`가 비교한 두 파일을 다시 열어 풀고(`AssetSink`), CLI·GUI·연산이 함께 쓴다. 연산은 파일을 1000개·128 MiB까지만 쓰고 나머지는 `assets.skipped`로 센다(보고서의 링크는 남는다). 풀지 못한 파일은 원본처럼 건너뛰고 `assets.failed`로 센다. CLI `--out`에는 상한이 없다. `wz easy-compare --out`은 같은 `wz_app::ops::easy_compare`로 호출자 폴더에 쓴다. 에이전트용 구조화 차이는 `archive.diff`다. `all`을 주면 쪽 없이 차이를 모두 돌려주고 `wz diff`가 이것을 쓴다(#235). `avatar.render`(#97)와 `wz avatar-render`는 같은 `wz_app::ops::render_avatar`로 GUI 아바타와 같은 로더(`wz_avatar::load_avatar_with_equipment_and_mix`)가 고른 부위를 원본 `AvatarCanvas`의 zmap 순서(`wz_avatar::draw_order`)로 CPU 합성하고(`wz_avatar::compose`, GPU 불필요) PNG 용으로 straight alpha 로 되돌린다. 동작·프레임은 몸과 장비에 같게 쓰고, 동작 없이 프레임만 주면 `stand1` 이다. 피부(기본 2000)·아이템 ID(슬롯 생략 시 얼굴 2/5xxxx·헤어 3/4/6xxxxx·나머지 `item_id_to_slot`)·동작·프레임을 받고, PNG와 함께 원점과 부위별 위치를 돌려준다. `map.render`(#101)와 `wz map-render`는 같은 `wz_app::ops::render_map`으로 맵 이미지(`Map/Map/…/<id>.img`)의 배경·오브젝트·타일을 CPU 합성한다(GPU 불필요). 그리는 목록은 `wz_db::map_scene`이 원본 `MapScene` 노드 순서(뒤 배경 → 레이어 0..7 의 오브젝트·타일 → 앞 배경)와 `MeshItem` 정렬(배경 `index`, 오브젝트 `(z, index)`, 타일 `(캔버스 z, index)`)로 만들고, 배경 시차·타일 반복은 `wz_db::map_background`(`GetMeshBack` 포트)를 시각 0 으로 쓴다. GUI 맵 뷰어도 오브젝트·타일 순서에 같은 `layer_order`를 쓴다. 범위는 `rect`, 없으면 맵의 VR, 그것도 없으면 오브젝트·타일이 차지하는 범위이고 한 변 16384·64M 픽셀을 넘으면 `invalid_input`이다. `screenMode`가 0이 아닌 배경, 스파인 배경(`ani` 2), 생명체·포털·반응체·파티클은 아직 그리지 않는다. `map.minimap`(#114)과 `wz map-minimap`은 같은 `wz_app::ops::render_minimap`으로 원본 `UIMinimap2` 창(데이터의 `UI/UIWindow2.img/MiniMap/MaxMap` 9-patch 프레임, 반투명 맵 영역, 미니맵 캔버스, `wz_db::minimap_icons` 아이콘, 지도 마크, 게임 폰트 제목)을 CPU 합성한다. 프레임이 없으면 `not_found`, 게임 폰트나 `String`이 없으면 제목 없이 그린다. `spine.info`·`spine.render`(#111)와 `wz spine-info`·`wz spine-render`는 같은 `wz_app::ops::spine_info`·`render_spine`으로 원본 `SpineLoader.Detect`처럼 아틀라스·스켈레톤 짝과 버전을 찾는다. 그리기는 `spine` 기능(공식 런타임 `rusty_spine` 0.7, Spine 4.1)을 켠 빌드에서만 하고, 아니면 `unsupported_format`이다(`docs/spine.md`). `chat_balloon.ring`(#129)과 `wz chat-balloon-ring`은 같은 `wz_app::ops::chat_balloon_ring`으로 원본 `ShowChatBalloonRingOverlay`처럼 번호 프레임의 `nw`…`se` 조각(`MultiFrameAnimationData.CreateFromNode`, 프레임 UOL 은 따라간다)을 14px 자리표 순서대로 겹치고, 연산은 APNG·GIF 를 산출물로 돌려준다. `anim.overlay`(#134)와 `wz overlay`는 같은 `wz_app::ops::render_overlay`로 층마다 가상 경로의 캔버스 한 장이나 번호 프레임(`0`, `1`, …, UOL 은 따라가고 캔버스가 아니면 멈춘다, 원본 `FrameAnimationData.CreateFromNode`)을 읽거나 범위 도형(`AddHitboxOverlay`, 기본 Cyan·60%)을 만들고, 원본 `OverlayAnimator` 설정(시작 시각·프레임 범위·위치·이동·회전·크기·알파·색·마스크)을 얹어 `wz_image::overlay`로 CPU 합성한다. 프레임 시각은 원본 `GetGifTimeLine`(기본 30ms), 캔버스는 모든 시각의 층 자리를 합친 범위이고, 같은 그림이 이어지면 합친다. 시간줄 2만 프레임·캔버스 4096px/16M 픽셀·출력 512 MiB·층 64개를 넘으면 `invalid_input`이다. 연산은 APNG·GIF 를 산출물로 돌려준다. `character.stats`(#110)와 `wz character --json`은 같은 `wz_app::ops::simulate_character`·`character_stats_json`으로 장비를 인벤토리에 넣고 차례로 착용해(`Character.ChangeGear`) 능력치·공격력·슬롯·세트 효과를 돌려주며, 착용하지 못한 장비는 `failures`에 이유를 적는다. `archive.tree`는 디렉터리 블록 원본(종류·이름·오프셋·길이·`cs32`)이고 `wz tree --json`이 같은 `tree_file`을 쓴다(출력 바이트 동일). `with_version`을 주면 읽을 때 쓴 버전과 헤더 길이도 돌려주고 `wz tree` 텍스트가 이것을 쓴다(#235). `canvas.export_anim`(#195)은 `wz export-anim`과 같은 `anim_frames`로 번호 프레임을 풀고 `wz_app::ops::encode_anim`(origin 맞춤, `chat_balloon.ring`과 같은 캔버스 한도)으로 APNG·GIF 산출물을 만든다. GUI 인스펙터의 "GIF 저장"·"APNG 저장"과 같은 결과다. `clip`(구간·사각형·크기·배경), `format`의 `index_gif`·`frames`, `capture_ms`를 주면 `wz export-anim`과 같은 `wz_app::ops::export_anim`으로 만든다(#235). `clip`을 주면 빈 객체라도 지연이 0인 프레임을 빼고 한 캔버스에 그리므로, 주지 않은 결과와 투명 픽셀의 색·프레임 수가 다를 수 있다. 캔버스가 4096px·16M픽셀을 넘으면 `details.over_limit`가 참인 `invalid_input`이고, 이때 CLI는 `auto`면 프로세스 안에서(한 변 8192까지) 돌린다. `ffmpeg`는 외부 실행이라 CLI가 프레임을 받아 직접 부른다. `canvas.export_png`·`canvas.export_anim`·`wz export-png`·`wz export-anim`은 캔버스 링크를 원본 `GetLinkedSourceNode` 순서(`source` → `_inlink` → `_outlink`)로 따라가 픽셀을 찾는다(`wz_app::ops::CanvasPixels`, #52). KMST 이후 데이터처럼 본 팩의 캔버스가 1x1에 `_outlink`(`Mob/_Canvas/…`)를 달고 있으면 그 경로의 첫 조각(`Mob`)을 가진 폴더를 루트와 그 상위 폴더에서 찾아 데이터 루트로 쓴다. 링크를 찾지 못하면 원본처럼 캔버스 자신을 쓴다. origin·delay는 원래 프레임에서 읽는다(`wz_image::collect_anim_frames_with`). 몬스터 등장 위치는 작업 공간 가상 경로 `Etc/MobLocation.img/<id>`로 읽어 나뉜 `Etc/*.wz`와 예전 `Etc.wz`를 모두 받는다. `gear.model`은 호출마다 데이터 루트의 `ItemOption.img` 등을 읽는다(`GearContext`). 데몬에서 이 표를 캐시하는 일은 따로 한다. 모델은 `wz-avatar`에 있으므로 `wz-app`은 `wz-avatar`를 `default-features = false`로 쓴다: `wz-avatar`의 `render` 기능(`wz-render`·`wgpu`)은 꺼져 있어 `wz-app`·`wz-mcp`·`wz-daemon` 그래프에 렌더러가 들어오지 않는다(deny 케이스 `wz-app->wz-render`). `string.lookup`은 지금 `String.wz` 이미지만 읽는다(아이템·장비·스킬·맵·몬스터·NPC). 퀘스트·리액터·세트 아이템처럼 `Quest.wz`·`Etc.wz`가 필요한 표는 P1에서 붙인다. 만든 표는 `Engine`이 4벌까지 들고 있다가 `reload`(`close_all`) 때 버린다.
- PNG는 1 MiB 이하면 이미지 콘텐츠, 넘으면 `wz://artifact/{sha256}` 리소스 링크와 파일 경로. 산출물은 사용자 캐시 디렉터리 아래 내용 해시 이름으로 저장한다.
- 리소스: `wz://node/{path}`, `wz://artifact/{sha256}`, `wz://engine/stats`.
- 연산은 `spawn_blocking` + 비용 등급별 세마포어. 취소는 위 `OpContext`의 협조적 규칙을 따른다.

## 5. 데몬 (`wz-ipc`, `wz-daemon`, `wz-client`)

- 사용자당 하나. 단일 인스턴스는 `std::fs::File::try_lock`.
- IPC: `interprocess` 로컬 소켓 + 줄 단위 JSON-RPC 2.0. Linux 추상 네임스페이스는 권한으로 막을 수 없어 쓰지 않는다.
  - Linux `$XDG_RUNTIME_DIR/wzcr/wzd.sock` (없으면 `/tmp/wzcr-<uid>/`, 0700)
  - macOS `$TMPDIR/wzcr/wzd.sock`
  - Windows `\\.\pipe\wzcr-<user>` + 현재 사용자 전용 보안 기술자
- 메서드: `hello`(프로토콜 버전·레지스트리 해시 확인. 다르면 아래 모드별 규칙을 따른다), `call`, `cancel`, `$/progress`, `stats`, `reload`, `shutdown`.
- 프레임 상한: 한 줄(요청·응답)은 최대 8 MiB다. 수신기는 줄을 끝까지 버퍼링하기 전에 길이를 세고, 넘으면 JSON을 파싱하지 않고 `frame_too_large` 오류를 보낸 뒤 연결을 닫는다. 큰 결과는 IPC로 보내지 않고 산출물 파일 경로로 넘긴다.
- 기한: 연결 1초, `hello` 응답 2초. `call` 진행 중에는 데몬이 5초마다 `$/progress`(하트비트)를 보내고, 클라이언트는 30초 동안 아무 메시지도 받지 못하면 `cancel`을 보내고 `daemon_unresponsive` 오류로 끝낸다.
- 연결 실패·`hello` 실패(버전 불일치 포함)·기한 초과일 때 모드별 규칙: `auto`는 stderr에 경고하고 프로세스 안 실행으로 넘어간다. `require`는 실행하지 않고 종료 코드 4(데몬 필요)로 끝난다. `off`는 처음부터 연결하지 않는다.
- `auto`에서 `call` 도중 실패는 `ReadOnly` 연산만 프로세스 안에서 다시 실행하고, 파일을 쓰는 연산은 결과가 불확실하므로 다시 실행하지 않고 오류로 알린다.
- 클라이언트 쪽(연결·`hello`·모드별 규칙·중계)은 동기 크레이트 `wz-client`에 있다(#182). CLI(`wz call`·`wz mcp`)와 GUI(#183, 트리 목록·PNG)가 같은 코드로 데몬에 붙는다. 데몬은 작업 디렉터리가 달라 파일·폴더 경로 입력은 호출한 프로세스 기준 절대 경로로 바꿔 보낸다. 어느 필드가 파일 경로인지는 `wz_app::filesystem_fields`가 정한다(연산을 더할 때 빠뜨리면 시험 `every_filesystem_input_is_listed`가 실패한다).
- 설정 `daemon.toml`(사용자 설정 디렉터리, `WZ_DAEMON_CONFIG`로 바꿈): `artifact_dir`, `idle_exit_secs`, `idle_release_secs`, `max_open_archives`, `log_file`, `log_level`. Linux `$XDG_CONFIG_HOME/wzcr/daemon.toml`(없으면 `~/.config/…`), macOS `~/Library/Application Support/wzcr/daemon.toml`, Windows `%APPDATA%\wzcr\daemon.toml`. 명령줄 인자 > 파일 > 기본값, 초 값 0은 끔. 모르는 키는 오류다. `wz daemon config [--json]`이 위치와 실제 값을 보여 준다. 데이터 루트 기본값은 두지 않는다(데몬은 호출마다 `root`를 받는다).
- 로그: `wz-daemon`은 `tracing`으로 내고, `wz daemon run`이 받는 쪽을 정한다. `log_file`(`--log-file`)이 없으면 stderr(systemd journal·launchd `StandardErrorPath`가 모은다), 있으면 그 파일에 덧붙이고 10 MiB를 넘으면 `<파일>.1`로 옮긴다(옛 파일 하나만). 수준 `log_level`(`--log-level`, 기본 `info`): `info`는 시작·종료·유휴 동작과 호출마다 한 줄(`op`, `ms`: 자리를 얻은 뒤 실행한 시간, `wait_ms`: reload 문·비용 등급 자리를 기다린 시간. IPC·MCP HTTP 가 같다), 실패는 `warn`(`code`만. 오류 메시지는 입력 경로·커서를 담을 수 있어 남기지 않는다), 취소는 `info`. 입력·결과 내용은 남기지 않는다. 패닉도 로그에 남긴다. `wz daemon start`는 로그 파일(인자 > `log_file` > 사용자 전용 폴더의 `wzd.log`)을 `--log-file`로 넘기고, 로그를 켜기 전 오류를 잃지 않게 stderr도 같은 파일로 보낸다.
- Windows에서 열린 아카이브가 게임 패처를 막지 않도록 유휴 핸들을 해제하고 `reload`를 둔다. 구현: `DaemonConfig::idle_release`(기본 300초, `wz daemon run|start --idle-release <초>`, 0이면 끔). 연결·호출이 없는 시간이 넘으면 `reload`처럼 `reload_gate`를 잡고(`try_write`, 진행 중 호출이 있으면 다음 틱) `Engine::close_all`을 부른다. 다음 활동 뒤 다시 유휴가 되기 전에는 반복하지 않는다. 횟수는 `stats.idle_releases`. 모든 OS에서 같게 동작한다.

### 서비스 등록 (사용자 수준)

| OS | 방식 |
| --- | --- |
| Linux | `~/.config/systemd/user/wzcr.service` + `systemctl --user enable --now wzcr` |
| macOS | `~/Library/LaunchAgents/io.github.nanpuhaha.wzcr.plist` + `launchctl bootstrap gui/<uid>` |
| Windows | HKCU `Run` 레지스트리 값(로그온 때, 관리자 권한 불필요) → `wz daemon start`가 `CREATE_NO_WINDOW`로 `daemon run` 실행 |

`--print`는 파일 내용과 명령만 보여 준다. Windows 서비스(SCM)는 관리자 권한과 세션 0 문제로 쓰지 않는다.

## 6. GUI (`wz-gui`)

- 사용자가 직접 실행하는 독립 바이너리로 유지한다(ADR-0003). `wz gui`는 같은 폴더의 `wz-gui`를 찾아 띄우기만 한다.
- GUI는 데몬에 붙는 창이다(#181·#183). 켜질 때 `wz_client::ensure_running`으로 데몬에 붙고, 없으면 `wz daemon start`로 띄운다. 띄울 `wz`는 `wz gui`가 넘긴 자기 경로(`WZ_CLI_PATH`), 없으면 GUI와 같은 폴더, 그것도 없으면 `PATH`다(#192). 기존 워커 스레드 구조는 그대로 두고, 워커가 부르는 연산(트리 자식 목록 `node.list`, PNG `canvas.export_png`)을 `wz_client::relay_op`로 데몬에 맡겨 에이전트와 같은 열린 아카이브·캐시를 쓴다. PNG는 데몬이 산출물(응답 안 Base64나 산출물 폴더의 파일)로 돌려주고 GUI가 `wz_app::read_artifact`로 읽는다. IPC로 바이너리를 보내지 않는다. 내보내기마다 전용 임시 폴더를 쓰고 읽은 뒤 지운다. 데몬이 산출물 파일을 쓰지 못했거나(오류의 `details.artifact_io`, `AppError::is_artifact_io`) GUI가 그 파일을 읽지 못하면 그 PNG만 프로세스 안에서 만들고, 변환 오류(없는 경로 등)와 원본 읽기 같은 다른 내부 오류는 그대로 알린다(#198). 자식 목록을 받다 데몬이 끊기거나 쪽 사이에 데몬이 바뀌면(다른 pid) 받은 쪽을 버리고 프로세스 안에서 전체를 읽고, 그것도 실패하면 빈 목록으로 저장하지 않아 접었다 펴면 다시 읽는다. 상태 표시줄의 pid 는 요청에 쓴 연결이 `hello` 로 받은 값(`wz_client::relay_op_traced`)이라 데몬이 바뀌면 다음 요청에서 고쳐진다. 요청마다 보내기 전에 관측 순번을 받고, 상태는 가장 늦게 보낸 요청의 관측으로만 고쳐 늦게 끝난 옛 요청이 상태를 되돌리지 않는다. MCP HTTP 가 "시작 중"이면 같은 데몬이어도 정해질 때까지 0.5초마다(약 1분) 다시 묻는다. 데몬을 띄울 수 없거나 다른 빌드이거나 `WZ_DAEMON=off`(`wz --daemon off gui`도 GUI 에 이것을 넘긴다)이면 같은 연산을 프로세스 안에서 돌리고, 상태 표시줄에 데몬 연결 상태와 까닭을 보인다. GUI를 닫아도 데몬은 끄지 않는다(시험 `wz-cli/tests/gui_daemon.rs`, 실제 창은 `gui_window_close.rs`). 스모크 모드는 데몬에 붙지 않는다. GUI가 데몬으로 보내는 것은 트리 자식 목록, 트리의 "Canvas PNG 저장", 인스펙터의 "Canvas PNG 저장"·"GIF 저장"·"APNG 저장"(#195)이다. 인스펙터 저장은 고른 이미지가 든 파일과 그 안 가상 경로로 `canvas.export_png`·`canvas.export_anim`을 부르고, 데몬을 쓰지 못하면 들고 있는 파싱된 노드에 같은 함수(`export_png_in`, `anim_frames_in` + `encode_anim`)를 써서 같은 바이트를 만든다. Unity 패널은 폴더 열기·목록·미리보기·PNG·Ogg 저장을 `unity.info`·`unity.list`·`unity.image`·`unity.sound`로 데몬에 맡기고, 모두 뒤 스레드에서 부른다(UI 스레드에서 IPC 하지 않는다). 미리보기는 데몬이 돌려준 PNG 산출물을 `wz_image::decode_png_rgba8`로 풀어 그린다. `unity.image`는 실패하면(프레임 없음 `not_found`, 시트를 읽지 못함 등) 오류의 `details.regions`로 이 마디의 지역판을 알려 준다. 패널은 그림이 없거나 읽지 못해도 지역판 고르기를 보이고, 다른 항목에서 고른 지역판이 이 마디에 없다고 확인될 때만 원본 우선순위로 다시 읽는다(있는 지역판의 읽기 오류는 그대로 보인다). 다른 폴더를 열거나, 하위 폴더로 옮기거나, 메인 트리에서 마디를 찾을 때는 결과가 오기 전에 앞의 고른 항목·미리보기·지역판을 놓는다. 패널은 마지막 요청의 결과만 반영하며, 미리보기가 없는 항목(소리·값)을 고를 때도 기다리던 결과를 버린다. 뒤 연산의 `root`는 고른 폴더 그대로다(데몬의 `bundle_dir`은 표시용 문자열이라 UTF-8 이 아닌 하위 경로를 잃는다). 데몬을 쓰지 못하면 같은 함수를 프로세스 안에서 부른다. 아직 프로세스 안에서 도는 것은 CharaSim·오버레이·맵 뷰어와 트리 검색이 쓰는 Classic World 경로 목록(`unity_paths`)이다.
- `wz gui`는 `WZ_GUI`가 있으면 그 경로, 없으면 `wz`와 같은 폴더의 `wz-gui`(Windows `wz-gui.exe`)를 띄운다. `--wait`이면 GUI 종료 코드로 끝나고, `--` 뒤 인자는 GUI에 그대로 넘긴다.
- 연산은 `crates/wz-gui/src/app_ops.rs`(`AppOps`)를 거친다. 1단계(#62)로 트리 패널의 이미지 자식 목록은 `node.list`, "Canvas PNG 저장"은 `canvas.export_png`와 같은 `wz_app::ops::export_png`를 쓴다. 인스펙터의 "Canvas PNG 저장"·"GIF 저장"·"APNG 저장"은 데몬에 붙어 있으면 `canvas.export_png`·`canvas.export_anim`을 맡기고, 아니면 파싱해 둔 이미지에 같은 링크 해석을 쓰는 `export_png_in`·`anim_frames_in`을 워커에서 부른다(#52·#195). 검색 패널·인스펙터는 맞는 연산이 생기면 옮긴다(#64). 맵 로딩은 대응 연산이 없어 그대로 둔다.
- 화면 표시는 지금처럼 `wz-gui`가 wgpu를 직접 쓴다.

## 7. 크레이트 경계

| 크레이트 | 의존해도 되는 것 | 의존하면 안 되는 것 |
| --- | --- | --- |
| 도메인 (`wz-core` 등) | 지금 규칙 그대로 | `wz-app` 이상, `tokio` |
| `wz-app` | 도메인, `serde`, `serde_json`, `schemars`; 기능 `render`·`lua`·`network` | `tokio`, `rmcp`, `interprocess`, `clap`, `wz-ipc`, `wz-client`, `wz-mcp`, `wz-daemon` |
| `wz-ipc` | `serde`, `serde_json`, `interprocess`, `tokio`(`server` 기능) | 모든 `wz-*` |
| `wz-mcp` | `wz-app`, `rmcp`, `tokio`, `serde_json`; `http` 기능은 `hyper`, `hyper-util`, `http-body-util`, `tokio-util`, `tower-service`, `uuid` | `wz-ipc`, `wz-daemon`, `clap` |
| `wz-daemon` | `wz-app`, `wz-ipc`, `tokio`, `tracing`; 서비스(`run_with`)는 `wz-cli` 가 넘긴다 | `rmcp`, `wz-mcp`, `clap` |
| `wz-client` | `wz-app`, `wz-ipc` | `tokio`, `rmcp`, `clap`, `wz-mcp`, `wz-daemon`, 도메인 |
| `wz-cli` | 위 전부 | — |
| `wz-gui` | `wz-client`, `wz-app` 및 기존 의존성 | `wz-ipc`(직접), `wz-mcp`, `wz-daemon`, `tokio` |

`cargo deny`(전이 의존성 그래프)와 `cargo xtask verify-arch`(직접 의존성·소스 `use` 경로)가 함께 강제한다. 지금 `deny.toml`이 강제하는 것은 기존 경계(wgpu·렌더러·Lua)뿐이다. `verify-arch`는 #56에서 들어오고, 새 크레이트의 `deny.toml` 규칙은 각 크레이트를 추가하는 PR(#57·#59·#60)에서 같이 넣는다. 규칙 없이 크레이트를 추가하면 `verify-arch`가 실패한다.
rmcp `server` 기능의 `uuid` v4는 `getrandom` wrappers에 추가한다(세션 ID 전용, 결정성 무관).

## 8. 검사

WzComparerR2-rs의 `xtask`(의존성 0개)를 옮긴다.

- `verify-arch`: 크레이트별 직접 의존성 허용 목록 + 소스 금지 경로, 추적 금지 파일(`.wz`, `.ms`, `upstream/`).
- `gate`: verify-arch → fmt → clippy `-D warnings` → test → doc → cargo deny bans → wz-gui. CI는 `cargo xtask gate`를 Linux·Windows·macOS에서 실행.
- 새 크레이트는 `[workspace.lints]`(`unwrap_used`·`expect_used`·`panic`·`print_stdout` 등 deny)를 처음부터 쓴다. 기존 크레이트는 `lint-ratchet`으로 늘지 않게만 한다.
- 경계 위반 사례 재현은 `cargo xtask verify-deny-cases`다(예전 `scripts/check-crate-boundaries.py`를 옮겼다). `cargo deny`가 못 잡는 직접 의존성(`wz-app -> tokio`)은 `verify-arch`가 막는지 같이 본다.
- 골든: `wz ops --json` 스키마, MCP 스모크, 서비스 템플릿, 데몬/단독 실행 출력 동일성.

## 9. 단계

| 단계 | 이슈 | 관문 |
| --- | --- | --- |
| 0 | #55 문서, #56 xtask 이식 | 3 OS에서 `cargo xtask gate` 통과 |
| 1 | #57 `wz-app` 골격, #58 P0 연산·가상 경로 | 기존 `--json` 출력 불변, `wz ops` 스키마 골든 |
| 2 | #59 MCP stdio | MCP 스모크 골든 |
| 3 | #60 데몬, #61 서비스 등록, #63 래칫·deny 사례 | 데몬/단독 출력 바이트 동일 |
| 4 | #62 GUI를 `wz-app` 위로, #64 P1·P2 도구 | `wz-gui --smoke`, 도구별 스모크 |
