# Updater (`WzComparerR2.Updater`)

원본: `WzComparerR2.Updater/Program.cs` (175줄). Windows WinForms 앱이라
macOS 에서 그대로 실행할 수 없다. Rust 쪽은 **파일 시스템에만 닿는 규칙**을
`wz-db::updater` 로 옮기고, CLI `wz updater-plan` 은 **적용하지 않고 계획만**
출력한다.

## 원본 흐름

```
args = [updateZipPath, dotNetVersion]
target = GetTargetSubFolder(dotNetVersion)     // 4|6|8
if target == null: return

KillProcess("WzComparerR2"); KillProcess("WzComparerR2.anycpu")
UpdateTemp 삭제/생성
ZipFile.ExtractToDirectory(zip, UpdateTemp)
Lib/Plugin/runtimes 아래 *.dll, *.json 삭제
설치 루트의 WzComparerR2.{exe,exe.config,dll,dll.config,deps.json,runtimeconfig.json} 삭제
UpdateTemp/<target>/ 루트 파일 → 설치 루트로 Move
UpdateTemp/<target>/ 하위 디렉터리 → 재귀 Move
update zip 삭제, UpdateTemp 삭제
catch: zip/UpdateTemp 정리
finally: Process.Start(WzComparerR2.exe)
```

## Rust 이식 범위

| 원본 | Rust | 비고 |
|---|---|---|
| `GetTargetSubFolder` | `updater::target_sub_folder` | `4`→`net462`, `6`→`net6.0-windows`, `8`→`net8.0-windows`. 그 외 `None` |
| `ZipFile.ExtractToDirectory` | `build_plan` 의 엔트리 검증 + `Extract` 단계 | 경로 탈출/절대/드라이브/심볼릭/암호화/중복을 **먼저** 거부 |
| `Lib/Plugin/runtimes` `*.dll`/`*.json` 삭제 | `deletions` + `Delete` 단계 | 확장자 대소문자 무시, 재귀 |
| 루트 `WzComparerR2.*` 삭제 | `deletions` + `Delete` 단계 | 원본과 같이 `OrdinalIgnoreCase` |
| `<target>/` 파일/디렉터리 Move | `installs` + `Install` 단계 | 설치 루트 기준 상대 경로 |
| 실패 시 zip/UpdateTemp 정리 | 계획에는 없음 (CLI 가 적용하지 않음) | 적용 구현 시 `rollback_steps` 사용 |
| `KillProcess` | — | Windows 전용. 프로세스 이름 `WzComparerR2`, `WzComparerR2.anycpu` |
| `MessageBox.Show` | — | WinForms |
| `Process.Start(WzComparerR2.exe)` | — | Windows 전용 |

## 원본에 없는 안전장치

원본은 삭제 전 **백업이 없고**, 중간에 실패하면 설치 트리가 반쯤 갱신된 채
남는다. Rust 계획은 다음을 추가로 계산한다.

- 삭제/교체 대상의 `size`/`SHA-256` (`backups`)
- `steps` 순서: `validate` → `extract` → `backup*` → `delete*` → `install*` → `cleanup`
- `rollback_steps`: 설치 파일 `remove` → 백업 `restore` (역순)

`wz updater-plan` 은 이 계획을 출력할 뿐 `UpdateTemp`/`UpdateBackup` 을 만들지
않고 어떤 파일도 지우거나 옮기지 않는다.

## 경로 탈출 방어

`normalize_entry` 는 다음을 거부한다.

- 빈 이름, NUL
- `/etc/passwd` 같은 절대 경로
- `C:/...`, `C:evil` 같은 Windows 드라이브
- `..` 컴포넌트 (`../evil`, `a/../../evil`, `..\evil`)
- `\\` 는 `/` 로 취급해 검사한다

추가로 zip 엔트리의 Unix mode 가 심볼릭 링크(`0o120000`)면 거부하고,
암호화 엔트리와 대소문자 무시 중복 경로도 거부한다.

## 검증

C# 참조 구현은 `tools/csharp-worldmap` 의 `updaterfixture` 모드다
(`UpdaterReference.cs`). 원본 `Program.cs` 에서 프로세스 종료/`MessageBox`/
`Process.Start` 만 뺀 같은 파일 로직을 실행한다. macOS 의 `System.IO.Compression.ZipFile`
은 정상 동작한다.

`crates/wz-db/tests/updater_parity.rs` 는 같은 fixture 로 초기 트리를 만들고:

| 항목 | 값 |
|---|---:|
| zip 파일 엔트리 | 8 (설치 6, 무시 2) |
| 삭제 대상 | 7 |
| 백업 대상 (삭제 7 + 덮어쓰기 2) | 9 |
| 최종 파일 | 10 |
| 결과 트리 SHA-256 | C# 실제 적용 결과와 완전 일치 |

`updater_unsafe.zip`(`../evil.txt`)은 양쪽 모두 거부한다. .NET 은
`IOException: Extracting Zip entry would have resulted in a file outside the
specified destination directory.`, Rust 는 `UpdaterError::UnsafeEntry` 다.

## CLI

```
wz updater-plan <zip> <dest> [--dotnet-version 4|6|8] [--json]
```

`<dest>` 는 현재 설치 디렉터리다. 스캔만 하고 쓰지 않는다.
