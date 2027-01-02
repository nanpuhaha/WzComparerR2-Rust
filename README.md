# WzComparerR2-Rust

MapleStory WZ 아카이브를 읽고, 비교하고, 렌더링하는 Rust 워크스페이스입니다.
C# 원본 [WzComparerR2](https://github.com/Kagamia/WzComparerR2)의 동작을
Rust 로 재구현하는 것을 목표로 합니다.

> **게임 에셋은 포함되어 있지 않습니다.** 이 저장소는 파서/렌더러 코드만
> 배포합니다. 실행하려면 사용자가 정당하게 보유한 게임 클라이언트의 `Data`
> 디렉터리가 필요합니다. MapleStory 및 관련 상표/저작권은 Nexon 에 있습니다.

## 구성

| 크레이트 | 역할 |
|---|---|
| `wz-core` | WZ 아카이브, 암호(AES/SNOW2/ChaCha20), 이미지 트리, 버전 감지 |
| `wz-image` | PNG/DXBC/BMP 디코딩, BC7 언팩 |
| `wz-db` | 노드 아레나, 문자열 링커, 캐릭터 스탯, 맵 데이터 |
| `wz-avatar` | 아바타 파트 로드, zmap, 프리즘, 프레임 합성 |
| `wz-render` | wgpu 기반 스프라이트/맵 렌더러 |
| `wz-diff` | 두 WZ 트리의 구조적 비교 |
| `wz-config` | `Setting.config` (System.Configuration XML) 읽기/쓰기 |
| `wz-cli` (`wz`) | 헤드리스 CLI — 모든 기능의 기준 구현 |
| `wz-gui` | egui/eframe 데스크톱 GUI |
| `tools/*` | 합성 코퍼스 빌더, C# 오라클 차분 하네스 |

## 요구 사항

- Rust **1.90+**, `wz-gui` 는 **1.95+** (`rust-toolchain.toml` 참고)
- Linux/macOS/Windows. GUI는 wgpu 백엔드(Vulkan/Metal/DX12)를 사용합니다.

## 빌드 및 테스트

```bash
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

GUI:

```bash
cargo build --manifest-path crates/wz-gui/Cargo.toml
```

미리 빌드한 `wz`·`wz-gui`(Windows·Linux·macOS)는
[Releases](https://github.com/nanpuhaha/WzComparerR2-Rust/releases) 에서 받을 수 있다
([docs/release-binaries.md](docs/release-binaries.md)).

## 게임 데이터 설정

소스에 절대 경로를 하드코딩하지 않습니다. 실제 WZ 파일을 읽는 테스트와 GUI
아바타 기능은 다음 환경 변수를 사용합니다.

```bash
export WZ_DATA_ROOT="/path/to/Nexon/Maple/Data"
```

- 미설정 시 실제 데이터가 필요한 테스트는 자동으로 skip 됩니다.
- GUI는 `WZ_DATA_ROOT` 가 없으면 상태 표시줄에 설정 안내를 출력합니다.

## 사용 예시

```bash
# 포맷/버전 감지
cargo run -p wz-cli -- detect "$WZ_DATA_ROOT/Base/Base_000.wz"

# 디렉터리 트리
cargo run -p wz-cli -- tree "$WZ_DATA_ROOT/Character/Character_000.wz"

# 이미지 추출
cargo run -p wz-cli -- image "$WZ_DATA_ROOT/Character/Character_000.wz" --out out.png

# 두 아카이브 비교
cargo run -p wz-cli -- diff old.wz new.wz
```

전체 명령은 `cargo run -p wz-cli -- --help` 로 확인하세요.

## AI 에이전트에서 쓰기 (MCP)

`wz mcp` 는 stdio MCP 서버입니다. 도구 목록은 `wz ops` 와 같고(이름은 `node.list` → `wz_node_list`), 모두 읽기 전용입니다. `--data-root` 를 주면 도구 입력의 `root` 를 생략할 수 있고 `wz://node/{path}` 리소스를 읽을 수 있습니다. 데몬이 떠 있으면 도구 호출을 데몬에 맡겨 열린 아카이브·캐시를 함께 씁니다(`--daemon`/`WZ_DAEMON` 으로 고름, 아래 데몬 절).

```bash
cargo install --path crates/wz-cli   # `wz` 바이너리
wz mcp --data-root "$WZ_DATA_ROOT"
```

Claude Code:

```bash
claude mcp add wz -- wz mcp --data-root /path/to/MapleStory/Data
```

Codex (`~/.codex/config.toml`):

```toml
[mcp_servers.wz]
command = "wz"
args = ["mcp", "--data-root", "/path/to/MapleStory/Data"]
```

큰 PNG 는 `--artifact-dir`(기본: 임시 디렉터리/wzcr-artifacts)에 내용 해시 이름으로 저장되고 `wz://artifact/{sha256}` 링크로 돌아옵니다. 같은 연산은 `wz call <op> --input '<json>'` 으로도 부를 수 있습니다.

## 데몬 (선택)

`wz daemon` 은 열린 아카이브와 캐시를 프로세스 밖에 살려 두어, 같은 데이터에 `wz call` 을 여러 번 부를 때 다시 열지 않게 합니다. 없어도 모든 명령이 그대로 동작합니다.

```bash
wz daemon start            # 백그라운드로 시작 (로그: 사용자 전용 폴더의 wzd.log, --log-file 로 바꿈)
wz daemon status           # pid·가동 시간·열린 아카이브 수
wz call node.get --input '{"root":"Data","path":"Character/Weapon/01302000.img"}'
wz daemon stop
wz daemon install          # 로그온할 때 자동으로 뜨게 등록 (systemd·launchd·HKCU Run 키, 관리자 권한 불필요)
wz daemon install --print  # 쓸 파일과 명령만 보기
```

`--daemon` 이나 `WZ_DAEMON` 으로 고릅니다. `auto`(기본)는 데몬이 떠 있으면 쓰고 없으면 프로세스 안에서 돌고, `require` 는 데몬을 쓸 수 없으면 종료 코드 4 로 끝나며, `off` 는 연결하지 않습니다. 데몬을 거치는 명령은 `call`·`mcp`·`gui` 와, 연산과 결과가 같은 `detect`·`tree`·`character`·`export-png`·`export-anim`·`export-xml`·`sound`·`item-tooltip-image`·`tooltip-images`·`avatar-render`·`map-render`·`map-minimap`·`spine-info`·`spine-render`·`chat-balloon-ring`·`overlay`(`--format frames` 제외)·`unity-info`·`unity-ls`·`unity-image`·`unity-sound`·`unity-compare`·`diff`·`query`·`mob-model`·`npc-model`·`map-model`·`skill-model`·`items-model`·`gear-model` 입니다. 그 밖의 데이터 명령(`quest-model`·`gear-levels`·`easy-compare` 등)은 늘 프로세스 안에서 돌므로 `require` 면 실행하지 않고 종료 코드 4 로 끝납니다(데몬으로 돌리려면 `wz call <연산>`). 소켓은 현재 사용자만 열 수 있습니다(Unix 0700 폴더, Windows 소유자 전용 파이프). 설정은 `daemon.toml`(`wz daemon config` 가 위치와 실제 값을 보여 줌)이나 명령줄 인자로 바꿉니다. 로그는 시작·종료와 호출마다 한 줄(연산·걸린 시간·실패 코드)이며, `--log-file`/`log_file` 이 없으면 stderr 로 갑니다. 로그 파일은 10 MiB 를 넘으면 `<파일>.1` 로 옮기고 새로 씁니다(`--log-level`/`log_level`: off·error·warn·info·debug·trace). 데몬은 5분 동안 연결·호출이 없으면 열린 WZ 파일을 닫아(`--idle-release <초>`, 0 은 끄기) 게임 패처가 파일을 바꿀 수 있게 합니다. 게임 패처가 WZ 파일을 제자리에서 덮어쓴 뒤에는 데몬을 다시 시작합니다.

## GUI

처음 켜면 도감에서 "데이터 폴더 고르기"를 눌러 게임 데이터 폴더(메이플스토리가 설치된 폴더의 `Data`)를 고릅니다. 그러면 몬스터·맵·스킬·장비·아이템·NPC 를 이름으로 찾아 그림과 값을 보고(도감), 맵 위에 올려 보고(무대), 이전 버전의 폴더와 견주고(패치 읽기), 원본 마디를 봅니다(작업대). 설정의 "화면 방식"에서 네 화면을 오가는 방식을 고릅니다.

- **무대 곁에 두기**(처음 값): 왼쪽에서 찾고, 오른쪽 무대에서 봅니다.
- **탭으로 바꿔 보기**: 고른 것 하나를 네 화면이 창 전체에서 번갈아 보여 줍니다.
- **길로 이어 보기**: 여는 것마다 오른쪽에 한 장씩 붙어 지나온 길이 남습니다.
- **예전 화면**: 기능이 한 줄로 모두 늘어서 있습니다.

`wz gui` 는 `wz` 와 같은 폴더의 `wz-gui` 를 띄웁니다(다른 곳에 있으면 `WZ_GUI` 로 경로를 줍니다). GUI 는 데몬 없이 CLI·MCP 와 같은 `wz-app` 연산을 프로세스 안에서 쓰므로, 트리의 자식 목록과 "Canvas PNG 저장" 결과가 `wz call node.list`·`wz export-png` 와 같습니다.

```bash
cargo build --release --manifest-path crates/wz-gui/Cargo.toml   # wz-gui 만들기
wz gui                       # 띄우고 바로 돌아온다
wz gui --wait -- --smoke Data/Map.wz   # `--` 뒤는 GUI 인자, --wait 은 GUI 종료 코드로 끝난다
```

## 문서

- [`GLOSSARY.md`](GLOSSARY.md) — WZ/문자열/아바타/맵/검증 도메인 용어
- [`docs/adr/`](docs/adr/) — 아키텍처 결정 기록 (ADR 0001~0007)
- [`docs/service-architecture.md`](docs/service-architecture.md) — CLI·MCP·데몬·GUI 공유 서비스 구조
- [`docs/known-bugs.md`](docs/known-bugs.md) — 원본 C# 버그와 포팅 시 수정 사항
- [`docs/oracle-spec.md`](docs/oracle-spec.md) — C# 오라클 차분 검증 스펙
- [`docs/differential.md`](docs/differential.md) — 차분 스크립트 사용법
- [`docs/gui-architecture.md`](docs/gui-architecture.md) — GUI 설계
- [`docs/architecture-audit.md`](docs/architecture-audit.md) — 모듈 구조 감사
- [`docs/avatar-parity.md`](docs/avatar-parity.md) — 아바타 앵커/프리즘/zmap 현황
- [`docs/release-checklist.md`](docs/release-checklist.md) — 공개 릴리스 체크리스트

## 기여하기

이슈와 PR 을 올리는 방법, 빌드·검증 규칙은 [`CONTRIBUTING.md`](CONTRIBUTING.md)를 참고하세요.

## 보안

취약점 제보는 공개 이슈 대신 저장소 소유자에게 비공개로 연락해 주세요.
[`SECURITY.md`](SECURITY.md) 를 참고하세요.

## 라이선스

MIT. 원본 WzComparerR2 의 저작권 고지를 포함합니다. 자세한 내용은
[`LICENSE`](LICENSE) 와 [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md) 를
참고하세요.
