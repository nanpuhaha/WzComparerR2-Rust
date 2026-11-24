# 현재 상태 및 인수인계

갱신일: 2026-10-31

## 디렉터리 입력과 파싱 실패 복구

- CLI 미리보기와 core 디렉터리 로딩은 깊이 5까지 `.wz`, `.img`, `.ms`, `.mn`을
  찾는 동일한 입력 목록을 사용한다. 숫자 Shard와 `Packs/` 파일은 독립 작업으로
  세지 않고 소유 WZ의 연결 후보로 표시한다. WZ 로더는 기존 KMST1125 조건에 따라
  실제 연결 여부를 결정한다.
- 폴더에서 XML/JSON만 출력하는 실행은 파일별 병렬 처리와 오류 격리를 유지한다.
  에셋 출력은 전체 폴더를 하나의 Structure로 합쳐 교차 아카이브 링크를 해석한다.
- 이미지 파싱 중 오류가 나면 root와 Tree arena를 파싱 전 상태로 되돌린다. 잘못된
  key 재시도와 반복 추출에서도 부분 노드가 남지 않으며, 성공한 기존 NodeId는 유지한다.
- 디렉터리 병합은 각 파일 handle의 root를 병합 결과에서 해당 파일 내용이 배치된
  소유 노드로 remap한다. 기존 트리 경로, 대소문자 무시 폴더 합치기, 중복 이름 규칙은
  유지한다.

## MS 번들

- `.ms`와 `.mn`의 v2/SNOW 2.0 및 v4/ChaCha20 형식을 직접 읽는다.
- v4 표 판독기는 64바이트 단위로 읽은 뒤 물리 스트림 위치를 다음 1024바이트
  경계에 맞춘다. 이를 반영해 `Mob_00000.ms`와 `Skill_00002.ms`의 이미지 시작
  위치 오류를 수정했다.
- 이미지 파서는 바이너리 형식과 텍스트 형식 `#Property`, `Root <Property>`를 지원한다.
  후자는 BossPattern에서 사용하는 `I4`, `I8`, `R4`, `R8`, `Vector`, `Empty`,
  `String`, `<Multi-Line/>` 값을 트리로 만든다.
- 독립 참고 구현은 WzComparerR2의 [`Ms_FileV2`](https://github.com/Kagamia/WzComparerR2/blob/master/WzComparerR2.WzLib/Ms_FileV2.cs)
  와 [`Ms_ImageV2`](https://github.com/Kagamia/WzComparerR2/blob/master/WzComparerR2.WzLib/Ms_ImageV2.cs)다.
  기존 PR #347은 v2 지원이므로 v4 근거 링크에서 제외했다.
- 설치 데이터 전수 검사와 재현 조건은 아래에 기록했다. 대상은 현재 설치본의
  `/Users/jwseo/Library/Application Support/MapleStory/Bottles/maplestory/drive_c/Nexon/Maple/Data`다.
- `wzd dump`의 XML 경로로 `Mob_00001.ms`와 `Mob_00002.ms`를 확인했다. 두 파일의 20개
  이미지가 모두 덤프됐고 오류와 경고는 0건이었다.
- PNG 에셋은 폴더 입력에서 전체 구조를 함께 읽어 `Mob/BossPattern/_Canvas/...` 같은
  교차 아카이브 `_outlink`를 해석한다. 단일 WZ/MS 파일 입력에는 외부 대상 아카이브가
  없으므로 해당 링크를 해석할 수 없다.
- 실설치 `Data/Mob` 폴더에서 BossBellona 이미지만 선택해 `--assets`로 확인했다. 이미지
  3개, PNG 3,437개 저장, 오류·경고 0건이었다.
- RFC 8439 ChaCha20 벡터와 합성 v4 파일도 확인했다. `cargo test --offline -p wz-core`,
  `cargo clippy --offline -p wz-core --all-targets -- -D warnings`,
  `cargo build --offline --release -p wz-cli`가 통과했다.
- Rust `wzd`는 설치 파일을 직접 읽으므로 `WzExtract` 실행 파일이나 `WZEXTRACT`
  환경 변수 없이 동작한다. 검증 데이터는 이 macOS 설치 경로의 스냅샷이다.
- 처음 `145`로 보였던 숫자는 실제 형식 버전이 아니었다. 설치본의 헤더는 v4로 읽히며,
  전수 파싱을 막던 문제는 일부 v4 파일의 항목 표 경계 계산이었다.

## 설치 데이터 전수 검사 재현

`crates/wz-core/examples/audit_installed_data.rs`는 대상 디렉터리 아래 `.wz`, `.ms`,
`.mn`을 개별 로드하고 모든 이미지를 트리로 파싱한다. `.ms`와 `.mn`은 복호화된
이미지 원문 SHA-256도 TSV로 출력한다. 파일·이미지 오류가 있으면 종료 코드가 0이
아니다.

```sh
DATA='/Users/jwseo/Library/Application Support/MapleStory/Bottles/maplestory/drive_c/Nexon/Maple/Data'
cargo run --offline --release -p wz-core --example audit_installed_data -- "$DATA" > /private/tmp/wzd-rust-audit.tsv
```

독립 비교기는 `tools/ms-v4-reference/`에 있다. WzComparerR2의 `Ms_FileV2`와
`Ms_ImageV2`를 호출해 같은 `.ms` 이미지 원문의 SHA-256을 만든다. 비교 기준 소스는
로컬 `seotbeo/WzComparerR2` 커밋 `ab4dbb1b83002e7fb024fe8354ee552aefc978c9`의
`.NET 8` WzLib 빌드다. 비교기는 `.NET 8`을 대상으로 하며 최신 주 버전 런타임까지
롤포워드한다.

```sh
WZCOMPARERR2_ROOT='/Users/jwseo/GitHub/WzComparerR2-seotbeo'
dotnet build "$WZCOMPARERR2_ROOT/WzComparerR2.WzLib/WzComparerR2.WzLib.csproj" \
  --configuration Release --framework net8.0 \
  --artifacts-path /private/tmp/wzd-wzcomparerr2-source-build --verbosity quiet
WZCOMPARERR2_WZLIB='/private/tmp/wzd-wzcomparerr2-source-build/bin/WzComparerR2.WzLib/release_net8.0/WzComparerR2.WzLib.dll'
dotnet restore tools/ms-v4-reference/MsV4Reference.csproj --verbosity quiet
dotnet build tools/ms-v4-reference/MsV4Reference.csproj --no-restore --verbosity quiet \
  -p:WzComparerR2WzLib="$WZCOMPARERR2_WZLIB"
dotnet run --no-build --no-restore --verbosity quiet \
  --project tools/ms-v4-reference/MsV4Reference.csproj \
  -p:WzComparerR2WzLib="$WZCOMPARERR2_WZLIB" -- "$DATA" \
  > /private/tmp/wzd-wzcomparerr2-reference.tsv
LC_ALL=C sort /private/tmp/wzd-rust-audit.tsv > /private/tmp/wzd-rust-audit.sorted.tsv
LC_ALL=C sort /private/tmp/wzd-wzcomparerr2-reference.tsv > /private/tmp/wzd-wzcomparerr2-reference.sorted.tsv
diff -u /private/tmp/wzd-rust-audit.sorted.tsv /private/tmp/wzd-wzcomparerr2-reference.sorted.tsv
```

2026-10-31 검사 결과: `.ms` 11개·이미지 9,579개, `.wz` 792개·이미지 309,059개 등
803개 파일의 318,638개 이미지를 모두 파싱했고 오류는 0건이었다. `.ms` 9,579개
원문 SHA-256이 독립 구현과 모두 일치했다. 정렬된 두 매니페스트의 SHA-256은
`fe54ec32527718ebfaf87ca560aceb7604d064cc738fa19a204d99f1a8127f20`다. 종전 문서의
WZ 이미지 수 149,740개는 과소 집계여서 이 검사 결과로 수정했다.

## 현재 검증 범위

- 저장소에는 PKG1·PKG2, MS 번들, 이미지·Canvas 처리를 위한 구현과 합성 fixture가 있다.
- 설치본 검증은 전체 `.wz` 이미지 파싱, 전체 `.ms` 이미지 파싱, 핵심 라이브러리
  테스트, 린트, 릴리스 CLI 빌드를 포함한다.

## 이전 현황 문서에 대한 메모

이 문서는 초기 실데이터 조사 시점에 PKG1/PKG2 파싱이 막혀 있다고 기록했던 이전
인수인계 내용을 현재 상태로 갱신한다. [review-aggregate.md](review-aggregate.md)는
그 당시 코드 리뷰 결과의 기록으로 보존한다.
