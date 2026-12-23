# 배포 바이너리

`.github/workflows/release-binaries.yml` 이 OS·CPU 마다 두 바이너리를 빌드해 워크플로 산출물로 올린다(#26).

| 파일 | 내용 |
| --- | --- |
| `wz` (`wz.exe`) | CLI, MCP 서버(`wz mcp`, stdio), 데몬(`wz daemon …`) |
| `wz-gui` (`wz-gui.exe`) | 데스크톱 창. 데몬이 떠 있으면 붙고, 없으면 띄우거나 프로세스 안에서 연산한다 |

묶음 이름은 `wzcr-<버전>-<타깃>` 이고, 안에 `README.md`·`LICENSE`·`THIRD-PARTY-NOTICES.md`·이 문서가 함께 든다.
게임 데이터(WZ·Unity)는 들어 있지 않다. 데이터 위치는 `WZ_DATA_ROOT` 나 각 명령의 경로 인자로 준다.

| 타깃 | 러너 | 묶음 | 실행 시험 |
| --- | --- | --- | --- |
| `x86_64-pc-windows-msvc` | `windows-latest` | `.zip` | `wz version` |
| `x86_64-unknown-linux-gnu` | `ubuntu-latest` | `.tar.gz` | `wz version` |
| `aarch64-unknown-linux-gnu` | `ubuntu-24.04-arm` | `.tar.gz` | `wz version` |
| `aarch64-apple-darwin` | `macos-latest` | `.tar.gz` | `wz version` |
| `x86_64-apple-darwin` | `macos-latest`(교차 빌드) | `.tar.gz` | 없음(Rosetta 없음) |

GUI 는 러너에서 창을 띄울 수 없어 빌드만 확인한다. 묶음마다 `.sha256` 이 함께 올라간다.

## 받는 법

1. GitHub 의 Actions → `release-binaries` 에서 실행 하나를 연다(없으면 `Run workflow` 로 돌린다).
2. 아래 Artifacts 에서 자기 OS 의 `wzcr-…` 를 받는다. GitHub 에 로그인해야 받을 수 있고, 90일 뒤 지워진다.
3. 압축을 풀고 `wz version` 으로 확인한다.

## 알려진 제약

- 서명하지 않았다. macOS 는 처음 열 때 Gatekeeper 가 막으므로 `xattr -d com.apple.quarantine wz wz-gui`
  로 격리 표시를 지우거나 Finder 에서 오른쪽 클릭 → 열기를 쓴다. Windows 는 SmartScreen 경고가 뜰 수 있다.
- macOS GUI 는 `.app` 묶음이 아니라 실행 파일 하나다.
- Linux GUI 는 Vulkan(또는 GL) 드라이버와 X11·Wayland 라이브러리(`libxkbcommon` 등)가 있는 데스크톱을 기대한다.
- `spine` 기능(공식 Spine 런타임, 기본 꺼짐)은 넣지 않았다(docs/spine.md).

## 아직 하지 않은 것

- 버전 태그(`v0.2.0` 등)와 GitHub 릴리스. 태그를 푸시하면 이 산출물을 릴리스에 붙이는 단계는 태그 정책을
  정한 뒤 더한다.
- 코드 서명·공증(macOS notarization), 설치 프로그램, 패키지 관리자(Homebrew·winget·cargo-binstall).
