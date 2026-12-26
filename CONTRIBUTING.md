# 기여 가이드

버그 제보와 PR 을 환영합니다. 이 문서는 이슈를 열고, 빌드·시험하고, PR 을 병합하기까지 필요한
것을 정리합니다. 프로젝트 소개와 사용법은 [`README.md`](README.md)에 있습니다.

## 올리면 안 되는 것

- **게임 데이터**: WZ·MS 파일과 거기서 꺼낸 그림·소리·글꼴은 커밋하지 않습니다
  ([ADR-0004](docs/adr/0004-game-data-not-bundled.md)). 이슈나 PR 에도 WZ·MS 파일을 첨부하지 말고 노드
  경로로 알려 주세요.
- **원본 C# 소스**: 로컬에서 참고할 때는 `.gitignore` 에 있는 `/upstream/` 에 둡니다.
- **비밀값과 개인 경로**: API 키, 토큰, 사용자 이름이 든 절대 경로. 시험 기대값이나 로그를 붙이기
  전에도 확인해 주세요.

`cargo xtask verify-arch` 는 커밋된 `.wz`·`.ms` 파일과 `upstream/` 만 잡습니다. 나머지는 직접
확인해야 합니다.

## 이슈

이미 열린 [이슈](https://github.com/nanpuhaha/WzComparerR2-Rust/issues)가 있는지 먼저 봐 주세요.
버그라면 아래를 적어 주시면 재현하기 쉽습니다.

- `wz version` 출력(직접 빌드했다면 커밋), OS
- 실행한 명령이나 GUI 에서 누른 순서, 기대한 결과와 실제 결과
- 게임 데이터가 필요한 문제라면 클라이언트 지역·버전과 노드 경로(예: `Character/Weapon/01302000.img`)
- 원본과 다르게 나온다면 비교한 원본과 릴리스 태그([Kagamia](https://github.com/Kagamia/WzComparerR2)
  또는 [seotbeo](https://github.com/seotbeo/WzComparerR2))

원본의 버그를 일부러 고친 곳도 있으니 [`docs/known-bugs.md`](docs/known-bugs.md)를 함께 확인해 주세요.
취약점은 공개 이슈로 올리지 말고 [`SECURITY.md`](SECURITY.md)를 따라 주세요.

구조를 바꾸거나 큰 기능을 넣고 싶다면 코드를 쓰기 전에 이슈로 먼저 이야기해 주세요.

## 개발 환경

- [rustup](https://rustup.rs/)으로 설치한 Rust. `rust-toolchain.toml` 이 stable 과 `rustfmt`·`clippy` 를
  고릅니다.
- 지원하는 최소 Rust 버전(MSRV)은 워크스페이스 **1.90**, `wz-gui` **1.95** 입니다.
- `wz-gui` 는 워크스페이스 밖의 독립 패키지입니다([ADR-0003](docs/adr/0003-wz-gui-excluded-from-workspace.md)).
  `cargo build --workspace` 에 들어가지 않고 `Cargo.lock` 도 따로 있으므로 `--manifest-path` 로 빌드합니다.

```bash
cargo build --workspace
cargo build --manifest-path crates/wz-gui/Cargo.toml
```

코드를 고치기 전에 읽으면 좋은 문서:

- [`GLOSSARY.md`](GLOSSARY.md): 이름을 지을 때 쓰는 도메인 용어
- [`docs/adr/`](docs/adr/): 구조를 정한 이유
- [`docs/service-architecture.md`](docs/service-architecture.md): CLI·MCP·데몬·GUI 가 연산을 함께 쓰는 방법
- [`docs/parity-inventory.md`](docs/parity-inventory.md): 원본 기능별 Rust 위치와 검증 상태

## 검증

PR 을 올리기 전에 이 명령이 통과해야 합니다. CI 도 Windows·Linux·macOS 에서 같은 명령을 돌립니다.

```bash
cargo xtask gate
```

크레이트 경계, `cargo fmt`, `cargo clippy -D warnings`, 패닉·출력 린트 수(`lint-ratchet`),
`cargo test`, `cargo doc`, `wz-gui` 검사를 차례로 돌리고 처음 실패한 곳에서 멈춥니다.
gate 가 다 보지 않는 것이 있어, 해당하면 따로 돌립니다.

| 바꾼 것 | 더 돌릴 것 |
|---|---|
| 의존성, `deny.toml`, `crates/wz-gui/deny.toml`, `xtask/src/arch.rs` | `cargo xtask verify-deny-cases` ([cargo-deny](https://github.com/EmbarkStudios/cargo-deny) 필요) |
| Linux 에서 고친 `wz-gui` | `cargo clippy --manifest-path crates/wz-gui/Cargo.toml --no-default-features --all-targets -- -D warnings` |
| GUI 의 시작·종료, 데몬 띄우기 | 실제 창을 닫아 보는 시험(CI 는 Windows 에서 돌립니다). 명령은 [`gui_window_close.rs`](crates/wz-cli/tests/gui_window_close.rs) 머리말 |
| Spine 관련 코드(`spine` 기능) | 아래 [Spine 기능](#spine-기능) |

- cargo-deny 가 없으면 gate 는 의존성 금지 검사를 알리고 건너뜁니다. CI 의 `crate-boundaries` 가 이 검사와
  `verify-deny-cases` 를 돌립니다.
- `verify-deny-cases` 는 `HEAD` 로 만든 임시 worktree 에서 돌기 때문에, 바꾼 매니페스트를 먼저 커밋해야
  반영됩니다.
- `wz-gui` 시험은 Windows 의 gate 에서만 돌고, Linux 의 gate 는 `wz-gui` 시험 코드를 린트하지 않습니다.
- MSRV 는 CI 의 `test (ubuntu-latest)` 가 잠금 파일 그대로 확인합니다.

### Spine 기능

공식 Spine 런타임을 쓰는 `spine` 기능은 기본으로 꺼져 있어([`docs/spine.md`](docs/spine.md)) gate 가 보지
않습니다. CI 의 `test (ubuntu-latest)` 가 기능을 켜고 따로 돌리는 아래 검사를 로컬에서도 확인해 주세요.

```bash
export WZ_DAEMON=off   # 떠 있는 데몬을 거치지 않게
features=wz-spine/runtime,wz-app/spine,wz-cli/spine
cargo +1.90 check -p wz-spine -p wz-app -p wz-cli --all-targets --features "$features" --locked
cargo clippy -p wz-spine -p wz-app -p wz-cli --all-targets --features "$features" -- -D warnings
cargo test -p wz-spine -p wz-app -p wz-cli --features "$features" --lib --test spine_ops --test spine_cli
```

첫 번째 `cargo +1.90` 검사에는 `rustup toolchain install 1.90 --profile minimal` 로 받은 툴체인이 필요합니다.

### 골든 파일

CLI·MCP 연산의 스키마나 응답을 바꾸면 `golden/` 비교 시험이 실패합니다. 의도한 변경일 때만 다시 쓰고,
`git diff golden/` 을 확인한 뒤 함께 커밋해 주세요. 예를 들어 연산 목록은 이렇게 다시 씁니다.

```bash
WZ_UPDATE_GOLDEN=1 cargo test -p wz-app --test ops_golden
```

PowerShell 에서는 `$env:WZ_UPDATE_GOLDEN = '1'` 로 켜고, 끝나면
`Remove-Item Env:WZ_UPDATE_GOLDEN` 으로 지웁니다.

### 실데이터 시험

게임 데이터가 없어도 기여할 수 있습니다. PR 의 CI 에는 게임 데이터가 없고, 실제 WZ 가 필요한
시험은 `WZ_DATA_ROOT` 가 없으면 건너뜁니다. 건너뛴 시험도 통과로 세므로, 실데이터로 확인하지 못했다면
PR 에 그렇게 적어 주세요.

게임 클라이언트를 정당하게 설치한 컴퓨터가 있다면 `Data` 폴더를 지정해 바꾼 크레이트를 돌려 주세요.

```powershell
$env:WZ_DATA_ROOT = 'C:\path\to\Maple\Data'
cargo test -p wz-avatar --no-fail-fast
```

기대값은 특정 게임 버전에서 뽑은 것이라, 게임이 패치되면 고치지 않은 코드에서도 실패할 수 있습니다.
같은 데이터로 `main` 에서도 돌려 보고, 새로 생긴 실패만 PR 의 문제로 봅니다. 기대값은 손으로 고치지 않고
C# 하네스([`tools/csharp-worldmap/README.md`](tools/csharp-worldmap/README.md))로 다시 뽑습니다.

## 코드 규칙

- **크레이트 경계**: 직접 의존성과 소스 경로는 `xtask/src/arch.rs` 의 `RULES` 가 정합니다. 전이 의존성은
  워크스페이스가 루트 `deny.toml`, 독립 패키지인 `wz-gui` 가 `crates/wz-gui/deny.toml` 을 따로 씁니다.
  검사를 통과시키려고 규칙을 넓히지 말고, 꼭 필요하면 PR 에 이유를 적어 주세요.
- **패닉과 출력**: 시험 밖의 코드에 `unwrap`·`expect`·`panic!` 을 늘리지 않고 오류를 돌려줍니다. 라이브러리
  크레이트에는 `println!`·`eprintln!` 도 넣지 않습니다(`wz` 같은 바이너리는 예외). 개수를 줄였다면
  `cargo xtask lint-ratchet --update` 로 기준선을 낮춰 주세요.
- **파서**: 신뢰할 수 없는 파일을 읽는 경로는 퍼징 대상입니다. 돌리는 법과 찾은 입력을 회귀 시험으로 남기는
  법은 [`fuzz/README.md`](fuzz/README.md)에 있습니다.
- **원본 호환**: 원본 동작을 옮길 때는 C# 출력에서 온 기대값으로 시험합니다. C# 과 대조하지 못했다면
  PR 에 적어 주세요. 일부러 다르게 만든 동작은 `docs/known-bugs.md` 에 남깁니다.

## PR

1. `main` 에서 `feat/225-combine-properties` 처럼 `종류/이슈번호-짧은-설명` 브랜치를 만듭니다.
2. 제목과 커밋은 `fix(cli): …` 처럼 `종류(범위): 요약` 으로 씁니다. 종류는 `feat`·`fix`·`test`·`docs`·
   `ci`·`chore` 를 주로 씁니다. 한국어와 영어 모두 괜찮습니다.
3. PR 하나에는 한 가지 변경만 담고, 본문은 [템플릿](.github/pull_request_template.md)을 채웁니다.
   - **Why**: 어떤 동작이나 규칙이 왜 바뀌는지, 관련 이슈
   - **Verification**: 실제로 돌린 명령과 결과, 돌리지 못한 검사
   - **Compatibility and review**: 형식 처리나 사용자에게 보이는 출력이 바뀌면 Kagamia·seotbeo 와 각각
     비교한 결과, 경계 규칙을 넓혔다면 그 이유
4. base 는 `main` 으로 둡니다. 다른 브랜치를 base 로 둔 PR 에서는 `ci` 가 돌지 않습니다.

병합하려면 필수 검사 `crate-boundaries`, `test (windows-latest)`, `test (ubuntu-latest)` 가 통과하고 리뷰
대화가 모두 해결돼야 합니다. `test (macos-latest)` 는 필수가 아니지만, 실패하면 원인을 확인해 주세요.
