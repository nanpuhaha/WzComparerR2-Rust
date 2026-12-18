# 신뢰도 레이어 1~5 도입 계획

WzComparerR2-Rust의 기존 crate 경계를 검사하고 Kagamia·seotbeo 호환성 증거를 남긴다. 적용 범위는 이 저장소의 정책, CI, 검증 도구, 리뷰 양식이다. 각 PR은 제품 소스, 런타임 의존성·feature, 두 Cargo.lock, CLI·GUI 동작과 출력 형식을 보존한다. 기존 C# 차분 CI는 수동 실행을 유지한다.

기준은 조사한 로컬 `6aa6e47`이다. 로컬 `main`과 `origin/legacy-poc`가 이 커밋을 가리킨다. 요청에 나온 수동 차분 CI, `AGENTS.md`, 독립 GUI manifest가 이 계열에 있다. 원격 기본 브랜치인 `origin/main`의 로컬 추적 ref는 `9e312bf`이며 GUI가 workspace에 속한다. 그 계열에 적용할 때는 해당 그래프와 CI로 다시 검증한다. 기존 `codex/crate-boundaries`는 그 계열의 후보이므로 이 계획의 검증 결과를 공유하지 않는다.

## 레이어와 PR 순서

레이어는 1 코드·아키텍처, 2 정적 검사·테스트·CI, 3 런타임·형식 검증, 4 문서·스킬, 5 사람 리뷰 순서다. 여기서 crate 분리와 `GpuKey`는 레이어 1이고, 그 의존성 방향을 확인하는 `cargo deny`는 레이어 2다. [Lauren Tan의 발표](https://www.youtube.com/watch?v=O_zcc6Xl12g&t=122s)

| 순서 | PR | 선행 PR | 변경 파일 |
|---|---|---|---|
| 1 | Workspace 경계 · L1–2 | 없음 | `deny.toml`, `scripts/check-crate-boundaries.py` |
| 2 | Rust 경계 자동 검사 · L2 | 1 | `.github/workflows/crate-boundaries.yml` |
| 3 | 독립 GUI 경계 · L1–2 | 2 | `crates/wz-gui/deny.toml`, 경계 스크립트와 워크플로 |
| 4 | 릴리스 호환성 검증 · L3 | 없음 | `scripts/test-release-parity.ps1`, `tools/release-parity/`, `crates/wz-core/examples/release_ms_inventory.rs`, `docs/release-parity-testing.md` |
| 5 | 저장소 검증 안내 · L4 | 3, 4 | `AGENTS.md`, `.gitignore`, `.agents/skills/verify/` |
| 6 | 호환성 리뷰 · L5 | 5 | `.github/pull_request_template.md` |

PR 1과 4는 기준 브랜치에서 독립적으로 시작할 수 있다. 각 PR의 파일 목록과 검증 로그를 리뷰에서 확인한다. PR 2는 실제 GitHub 실행 결과를, PR 3은 GUI 의존성 예외를, PR 4는 양쪽 릴리스와의 비교 범위를 확인받는다.

## 조사 근거

- [Cargo.toml](../../Cargo.toml)의 workspace에서 `wz-core`는 파싱을, `wz-image`와 `wz-db`는 데이터 처리를 담당한다. `wz-render`는 `wgpu`를 소유하고 `wz-avatar`와 앱 계층이 사용한다. [렌더러의 계층 규칙](../../crates/wz-render/src/lib.rs)은 `GpuKey`를 리소스 핸들로 사용한다. `wz-lua`의 vendored Lua FFI는 명시된 예외다. [GUI manifest](../../crates/wz-gui/Cargo.toml)는 별도 lockfile과 `eframe`, `wgpu`를 사용한다.
- [차분 워크플로](../../.github/workflows/differential-ci.yml)는 `workflow_dispatch` 전용이다. `rust-gates`에서 fmt, test, Clippy, deny 등을 실행한다. C# 차분 job은 `csharp_repository`를 받았을 때만 실행한다. 합성 코퍼스에서 `tree`, `image`, `stats`, `expr`를 비교한다. Advisory와 비교 불가 항목은 기존 종료 코드 정책을 따른다. [차분 CI 문서](../differential.md)
- [AGENTS.md](../../AGENTS.md)는 이슈, 분류 라벨, 도메인 문서로 연결한다. 현재 작업 트리에는 별도의 pstack 모델 설정 변경이 있다. PR 5의 변경은 검증 안내에 한정한다.
- 로컬 `verify`는 Launch, Doctor, Drive, Evidence 순서로 실제 CLI·GUI를 검증한다. `wz-offset-arithmetic`은 운영 offset 코드의 양방향 역함수 성질과 KMST1208 회전값 변이의 거부를 검사한다. 이 성질만으로 C# 포맷 일치를 판정할 수 없다. 두 스킬은 현재 `.gitignore`의 `.agents/` 항목에 걸린다. offset 검사는 `6aa6e47`에 없는 KMST1208 구현을 참조한다. 해당 구현이 병합된 뒤 스킬과 역함수 검사 및 변이 검사를 같은 커밋에서 재검증한다.

## PR 1. Workspace crate 경계

- [ ] 기존 구조를 `deny.toml`에 반영한다. `wgpu`의 직접 소비자는 `wz-render`, `wz-render`의 직접 소비자는 `wz-avatar`와 `wz-cli`, `wz-avatar`의 직접 소비자는 `wz-cli`, `mlua`의 직접 소비자는 `wz-lua`로 제한한다. `wrappers`는 금지 crate의 바로 위 부모를 검사한다. 공개 API의 타입 노출은 레이어 1의 계약으로 리뷰한다.
- [ ] 로컬 후보 `a8460d2`의 `deny.toml`과 재현 스크립트를 검토해 사용한다. Python 3과 `cargo-deny 0.20.2`로 PR 커밋의 루트에서 아래 명령을 실행한다. 스크립트는 사례마다 임시 Git worktree에 manifest를 수정하고 종료 후 정리한다. 후보의 정책과 도구 버전을 로그에 남긴다.

```powershell
cargo deny --color never check bans
python scripts/check-crate-boundaries.py
```

| 임시 변경 | 실제 검사에서 요구하는 결과 |
|---|---|
| 기준 manifest | 종료 0, `bans ok` |
| `wz-diff`에 `regex.workspace = true` | 종료 0, `bans ok` |
| `wz-core`에 `wz-render.workspace = true` | 비정상 종료, `error[banned]`의 대상이 `wz-render` |
| `wz-db`에 `wgpu.workspace = true` | 비정상 종료, 대상이 `wgpu` |
| `wz-diff`에 `wz-avatar.workspace = true` | 비정상 종료, 대상이 `wz-avatar` |
| `wz-core`에 `mlua.workspace = true` | 비정상 종료, 대상이 `mlua` |
| `wz-db`에 `eframe = { version = "0.37", default-features = false, features = ["wgpu"] }` | 비정상 종료, 대상이 전이 의존성 `wgpu` |

- [ ] 스크립트는 일곱 사례에서 기대한 판정을 얻으면 종료 0을 반환한다. 도구 누락, manifest 오류, 의존성 해결 실패에는 해당 crate의 `error[banned]`가 없으므로 금지 사례를 통과시킬 수 없다. 별도 임시 worktree에서 `wz-render` 금지 항목을 제거하고 다시 실행한다. 이때 해당 사례가 실패하고 스크립트가 종료 1을 반환해야 한다.
- [ ] `git diff --name-only <base>...HEAD`에서 두 파일만 바뀌었는지 확인한다. 임시 manifest 및 lockfile과 작업 브랜치를 비교한다. 검사의 전체 실행 시간은 기록하고 동일 러너에서 PR 2 실행 시간의 기준으로 사용한다.

**이번 조사에서 재현한 결과.** 기존 후보 `a8460d2`의 스크립트를 Windows, Python 3.15.2, cargo-deny 0.20.2에서 실행했다. 기준과 정상 변경 두 건이 통과했고, 금지 변경 다섯 건이 지정한 crate의 진단으로 거부됐다. 스크립트는 `PASS` 일곱 줄과 종료 0을 반환했다. 별도 임시 worktree에서 정상 변경은 종료 0, `wz-core → wz-render`는 종료 2였다. `wz-render` 규칙을 제거하자 같은 금지 변경이 종료 0으로 바뀌었고 스크립트의 해당 사례 판정이 실패했다.

## PR 2. PR마다 Rust 경계 검사

> 2026-12-18: `legacy-poc` 브랜치는 폐기됐고 `main`이 그 계열을 이어받았다. 워크플로 `crate-boundaries.yml`은 이제 `main`(과 `trust/**`) 대상 PR에서 실행된다. 아래 `legacy-poc` 표기는 당시 기준이다.

- [x] `legacy-poc` 대상 PR에 전용 워크플로를 연결한다. GitHub 호스팅 러너에서 PR 1과 동일한 검사와 재현 스크립트를 실행한다. PR의 fork 코드에는 읽기 권한만 사용한다. 기존 `differential-ci.yml`의 트리거, Rust 게이트, C# 입력과 비교 판정은 그대로 사용한다.
- [ ] GitHub PR 실행에서 정상 그래프는 초록이어야 한다. 격리된 금지 의존성 변경은 `cargo deny`의 지목된 진단으로 실패해야 한다. 수동 차분 작업이 PR 이벤트에 연결되지 않았는지 워크플로 실행 내역을 확인한다. 새 job의 소요 시간과 PR 1의 동일 러너 기준을 기록한다.

## PR 3. 독립 GUI 그래프 검사

- [ ] `--manifest-path crates/wz-gui/Cargo.toml --config crates/wz-gui/deny.toml`로 GUI 그래프를 따로 검사한다. GUI와 `eframe` 계열이 쓰는 기존 렌더링 경로를 허용한다. 루트 정책은 PR 1의 예외 집합을 유지한다. `1dc96fc`에서 GUI 설정과 사례를 가져올 수 있다.
- [ ] `wrappers`는 바로 위 부모만 검사하므로 GUI 정책에서 `eframe` 허용 경로를 사용한 우회를 따로 검증한다. 앱 계층에서만 `eframe`를 소비하도록 정책을 좁히고, 실제 GUI 그래프의 기존 부모와 대조한다. 정상 GUI 그래프와 일반 의존성 추가가 통과해야 한다. GUI 그래프에서도 `wz-core → wz-render`, `wz-db → eframe` 변경이 각각 금지 사유로 실패해야 한다. 런타임 crate나 feature를 바꿔 기준 그래프를 맞추는 변경은 범위 밖이다.

## PR 4. 두 릴리스와의 런타임 비교

- [ ] `1fe06c8`의 PowerShell 스크립트와 .NET 8 프로브를 재사용하고 기준 커밋에서 호출 가능한 비교 항목부터 추린다. `wz --help`와 GUI CLI를 확인한다. 로컬 작업 트리에만 있는 명령은 해당 기능을 병합한 뒤 비교 대상으로 추가한다.
- [ ] Windows에서 두 릴리스의 태그와 사용 DLL의 SHA-256, 읽기 전용 WZ/MS fixture 해시, Rust 기준 및 후보 SHA를 기록한다. [릴리스 검증 절차](../release-parity-testing.md)가 정한 빌드와 실행 명령으로 기준과 후보를 비교한다. 검증 도구는 두 checkout에서 동일한 버전으로 쓴다. 빌드는 lockfile을 고정한다. `target/verify/<run-id>/`에 양쪽 프로브 결과, Rust 결과, 실행 시간과 종료 코드를 남긴다. GUI 동작을 바꾸는 PR은 스크린샷을 포함한다.
- [ ] 첫 비교는 대표 WZ와 MS를 각각 읽어 얻은 항목 이름과 개수를 정규화해 두 릴리스와 개별 대조한다. 기준과 후보 사이에 새 불일치가 없어야 한다. 기존 불일치는 `docs/known-bugs.md`와 비교해 릴리스별로 기록한다. GUI는 지도 로드와 EasyCompare 결과를 확인한다. GUI smoke는 실행 증거로 기록한다. 기존 스크립트의 파일 존재 검사와 자체 비교는 호환성 일치 건수에 포함하지 않는다.
- [ ] 기대 필드 하나를 바꾼 임시 프로브 결과가 의미 비교에서 실패하는지 확인한다. fixture나 릴리스가 빠진 실행은 누락 항목을 표시한다. 기반 소스 차분 CI와 배포된 릴리스 비교는 각각 결과를 남긴다.

## PR 5. 저장소에 검증 절차 제공

- [ ] `AGENTS.md`에 변경 경로별 검사 진입점과 수동 차분 실행 조건을 링크한다. 기존 이슈 트래커·도메인 안내와 pstack 블록을 보존한다. 경계 규칙은 PR 1·3의 정책 파일을 참조한다. ignore 예외는 검증 스킬과 그 파일에만 적용한다.
- [ ] 기존 `verify`와 기능별 절차를 기준 브랜치에 맞추고 저장소 상대 링크를 쓴다. 깨끗한 checkout에서 링크를 따라 경계 검사와 Launch·Doctor를 실행한다. 다른 로컬 스킬과 사용자 설정이 Git에 포함되지 않았는지 파일 목록을 확인한다.

## PR 6. 사람 리뷰에서 필요한 판단

- [ ] PR 템플릿에 영향받은 사용자 동작, 재현 명령과 증거, 두 릴리스에서 새로 발생한 차이 또는 검증하지 못한 범위를 적는다. 리뷰어는 새 의존성 예외와 기존 불일치의 변경을 판단한다.
- [ ] 두 릴리스의 판단이 다른 사례를 템플릿에 작성해 어떤 출력과 근거로 승인할지 추적할 수 있는지 확인한다. 반복해서 지적되는 경계 위반은 PR 체크로 옮긴다.

## 실행 기록

- PR 1은 [#31](https://github.com/nanpuhaha/WzComparerR2-Rust/pull/31)에서 로컬 재현 결과를 기록한다.
- PR 2와 3은 [#32](https://github.com/nanpuhaha/WzComparerR2-Rust/pull/32), [#33](https://github.com/nanpuhaha/WzComparerR2-Rust/pull/33)의 GitHub 검사에서 통과했다.
- 릴리스 비교 도구는 [#36](https://github.com/nanpuhaha/WzComparerR2-Rust/pull/36)에 있다. 고정한 두 릴리스는 대표 WZ·MS를 읽었고 `6aa6e47`은 두 입력에서 읽기 오류를 냈다. 엄격 비교는 실패했고, 기록된 기준 결과와의 재실행 대조는 통과했다. 기준의 MS 종료 코드를 바꾼 재현은 예상대로 실패했다.
- Windows GUI 릴리스 빌드를 완료했다. `WGPU_BACKEND=dx12`에서 Map0과 Map1의 지도·미니맵·뷰포트·월드맵 스모크와 EasyCompare 자체 비교가 통과했다. 기본 설정은 Intel Vulkan 드라이버 `igvk64.dll`의 접근 위반으로 종료됐다. 오프스크린 GPU 회귀 테스트는 선형 8×8 샘플링 해시 불일치로 실패했다.
- 검증 안내와 리뷰 양식은 [#34](https://github.com/nanpuhaha/WzComparerR2-Rust/pull/34), [#35](https://github.com/nanpuhaha/WzComparerR2-Rust/pull/35)에 있다.
