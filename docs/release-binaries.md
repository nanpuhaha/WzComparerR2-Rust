# 배포 바이너리

`.github/workflows/release-binaries.yml` 이 OS·CPU 마다 두 바이너리를 빌드해 워크플로 산출물로 올리고, `vX.Y.Z` 태그에서는
[GitHub 릴리스](https://github.com/nanpuhaha/WzComparerR2-Rust/releases)에도 붙인다(#26).

| 파일 | 내용 |
| --- | --- |
| `wz` (`wz.exe`) | CLI, MCP 서버(`wz mcp`, stdio), 데몬(`wz daemon …`) |
| `wz-gui` (`wz-gui.exe`) | 데스크톱 창. 데몬이 떠 있으면 붙고, 없으면 띄우거나 프로세스 안에서 연산한다 |

묶음 이름은 `wzcr-<버전>-<타깃>` 이고, 안에 `README.md`·`LICENSE`·`THIRD-PARTY-NOTICES.md`·`docs/release-binaries.md`(이 문서)가 함께 든다.
게임 데이터(WZ·Unity)는 들어 있지 않다. 데이터 위치는 `WZ_DATA_ROOT` 나 각 명령의 경로 인자로 준다.

| 타깃 | 러너 | 묶음 | 실행 시험 |
| --- | --- | --- | --- |
| `x86_64-pc-windows-msvc` | `windows-latest` | `.zip` | `wz version` |
| `x86_64-unknown-linux-gnu` | `ubuntu-22.04` | `.tar.gz` | `wz version`, glibc 검사 |
| `aarch64-unknown-linux-gnu` | `ubuntu-22.04-arm` | `.tar.gz` | `wz version`, glibc 검사 |
| `aarch64-apple-darwin` | `macos-latest` | `.tar.gz` | `wz version` |
| `x86_64-apple-darwin` | `macos-15-intel` | `.tar.gz` | `wz version` |

실행 시험은 올릴 묶음을 빈 폴더에 풀어 든 파일·경로를 보고, 거기서 꺼낸 `wz` 를 실행한다. GUI 는 러너에서
창을 띄울 수 없어 파일이 있는지만 본다. 묶음마다 `.sha256` 이 함께 올라간다.

### 지원 범위

- Linux: glibc 2.35 이상(Ubuntu 22.04, Debian 12 이상 등). Ubuntu 22.04 에서 빌드하고, 워크플로가 두 바이너리가
  요구하는 가장 높은 glibc 버전이 2.35 를 넘지 않는지 `objdump` 로 확인한다. musl(Alpine)은 지원하지 않는다.
- macOS: Rust 기본 최소 버전(Apple Silicon 11, Intel 10.12)을 따른다. 실제 실행은 러너의 macOS 에서만 확인했다.
- Windows: 64비트 Windows 10 이상.

## 받는 법

1. [Releases](https://github.com/nanpuhaha/WzComparerR2-Rust/releases) 에서 버전을 골라 자기 OS 의 `wzcr-…`
   묶음과 같은 이름의 `.sha256` 을 받는다. 로그인 없이 받을 수 있다.
2. 체크섬을 확인한다. macOS·Linux 는 `shasum -a 256 -c wzcr-….tar.gz.sha256`(또는 `sha256sum -c`), Windows
   PowerShell 은 `Get-FileHash wzcr-….zip` 의 값을 `.sha256` 파일의 값과 비교한다.
3. 압축을 푼 폴더에서 확인한다. Windows PowerShell 은 `.\wz.exe version`, macOS·Linux 는 `./wz version`.

릴리스가 아닌 `main` 의 빌드가 필요하면 Actions → `release-binaries` 에서 `main` 을 손으로 돌린
(`workflow_dispatch`) 성공 실행의 Artifacts 에서 받는다. 로그인한 읽기 권한 사용자만 받을 수 있고 90일 뒤
지워진다. 손으로 돌리기는 저장소 쓰기 권한이 필요하다. PR 에서 돈 실행의 산출물은 PR 검증용이다.

## 릴리스 내는 법

1. 워크스페이스 버전(`Cargo.toml` 의 `version`, `crates/wz-gui/Cargo.toml`)을 올리는 PR 을 병합한다.
2. `main` 의 그 커밋에 `vX.Y.Z` 태그를 단다. 태그는 Cargo 버전과 같아야 한다(다르면 빌드가 멈춘다).
3. 태그 푸시로 돈 `release-binaries` 가 다섯 묶음을 빌드·시험하고, publish 작업이 체크섬을 다시 확인해 그 태그의
   초안 릴리스에 붙인다. 태그가 빌드한 커밋을 더 가리키지 않거나 릴리스가 이미 공개돼 있으면 아무것도
   붙이지 않는다(다시 돌리기는 초안에만 쓴다).
4. 초안에 릴리스 노트를 쓰고 공개한다.

## 알려진 제약

- 서명·공증하지 않았다. macOS 는 처음 열 때 Gatekeeper 가 막을 수 있다. 여는 방법은 Apple 의 안내
  ([Mac 에서 앱을 안전하게 열기](https://support.apple.com/en-us/102445))를 따른다. Windows 는 SmartScreen
  경고가 뜰 수 있다.
- macOS GUI 는 `.app` 묶음이 아니라 실행 파일 하나다.
- Linux GUI 는 Vulkan(또는 GL) 드라이버와 X11·Wayland 라이브러리(`libxkbcommon` 등)가 있는 데스크톱을 기대한다.
- `spine` 기능(공식 Spine 런타임, 기본 꺼짐)은 넣지 않았다(docs/spine.md).

## 아직 하지 않은 것

- 코드 서명·공증(macOS notarization), 설치 프로그램, 패키지 관리자(Homebrew·winget·cargo-binstall).
