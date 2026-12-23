# 배포 바이너리

`.github/workflows/release-binaries.yml` 이 OS·CPU 마다 두 바이너리를 빌드해 워크플로 산출물로 올린다(#26).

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

1. GitHub 의 Actions → `release-binaries` 에서 `main` 브랜치를 손으로 돌린(`workflow_dispatch`) 성공 실행을
   고른다. PR 에서 돈 실행도 같은 이름의 산출물을 올리지만 그것은 PR 검증용이다. `main` 실행이 없으면 저장소
   쓰기 권한이 있는 사람이 `Run workflow` 로 돌려야 한다(손으로 돌리기는 쓰기 권한이 필요하다).
2. 아래 Artifacts 에서 자기 OS 의 `wzcr-…` 를 받는다. GitHub 에 로그인한 읽기 권한 사용자면 받을 수 있고,
   90일 뒤 지워진다.
3. 압축을 푼 폴더에서 확인한다. Windows PowerShell 은 `.\wz.exe version`, macOS·Linux 는 `./wz version`.

## 알려진 제약

- 서명·공증하지 않았다. macOS 는 처음 열 때 Gatekeeper 가 막을 수 있다. 여는 방법은 Apple 의 안내
  ([Mac 에서 앱을 안전하게 열기](https://support.apple.com/en-us/102445))를 따른다. Windows 는 SmartScreen
  경고가 뜰 수 있다.
- macOS GUI 는 `.app` 묶음이 아니라 실행 파일 하나다.
- Linux GUI 는 Vulkan(또는 GL) 드라이버와 X11·Wayland 라이브러리(`libxkbcommon` 등)가 있는 데스크톱을 기대한다.
- `spine` 기능(공식 Spine 런타임, 기본 꺼짐)은 넣지 않았다(docs/spine.md).

## 아직 하지 않은 것

- 버전 태그(`v0.2.0` 등)와 GitHub 릴리스. 태그를 푸시하면 이 산출물을 릴리스에 붙이는 단계는 태그 정책을
  정한 뒤 더한다.
- 코드 서명·공증(macOS notarization), 설치 프로그램, 패키지 관리자(Homebrew·winget·cargo-binstall).
