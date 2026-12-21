# 퍼징 (#46)

신뢰할 수 없는 파일을 직접 파싱하는 경로를 [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz)
(libFuzzer)로 퍼징한다. 시드는 `tools/corpus-builder` 합성 데이터만 쓴다(ADR-0004: 게임 데이터 미포함).

## 구성

| 위치 | 하는 일 |
|---|---|
| `fuzz/` | cargo-fuzz 패키지(워크스페이스 밖, nightly). 타깃 파일은 `fuzz_harness::run_*` 를 부르기만 한다. |
| `tools/fuzz-harness` | 타깃 본문, 합성 시드(`fuzz-seeds`), 회귀 시험. 워크스페이스 멤버라 3 OS 게이트에서 돈다. |
| `fuzz/regressions/<타깃>/` | 퍼징이 찾은 입력. 고친 뒤 여기 넣으면 `tests/regressions.rs` 가 패닉·과할당(한 번에 256MiB 초과)을 막는다. |
| `.github/workflows/fuzz.yml` | 매주·수동 실행. 타깃당 300초(약 25분). |

## 타깃

| 타깃 | 대상 |
|---|---|
| `wz_archive` | WZ 헤더·버전 감지, 디렉터리 트리(PKG1/PKG2), 이미지 트리. 첫 바이트가 홀수면 `.ms` 이름으로 열어 MS 경로도 탄다. |
| `ms_file` | MS v1/v2 헤더·엔트리 테이블과 엔트리 복호화 |
| `patch_file` | `.patch` 헤더(SFX 꼬리 포함)·체크섬·파트 목록 |
| `texture_decode` | `wz-image` 텍스처 디코더(형식·크기·배율·페이지를 입력 앞 14바이트에서 읽음) |
| `sound_format` | `WAVEFORMATEX` |

PKG2(KMST1196+) 의 `hashVersion` 자동 감지는 원본처럼 2³² 전수 탐색이라 입력 하나에 수 초가 걸린다.
설계상 비용이라 `wz_archive` 는 PKG2 입력에서 끝 4바이트를 `hashVersion` 으로 강제해 이 탐색을 건너뛴다.

## 실행

```sh
rustup toolchain install nightly --profile minimal
cargo install cargo-fuzz --version 0.13.2 --locked
cargo run -p fuzz-harness --bin fuzz-seeds -- fuzz/corpus
cd fuzz
cargo +nightly fuzz run wz_archive corpus/wz_archive -- \
  -max_total_time=300 -timeout=10 -rss_limit_mb=2048 -malloc_limit_mb=256 -max_len=262144
```

찾은 입력은 `fuzz/artifacts/<타깃>/` 에 생긴다. 고친 뒤 `fuzz/regressions/<타깃>/` 에 알아보기 쉬운
이름으로 옮기고 `cargo test -p fuzz-harness` 로 확인한다.

## 찾은 것

| 회귀 시드 | 원인 | 수정 |
|---|---|---|
| `wz_archive/canvas-datalen-oom` | 캔버스 `dataLen` 만큼 0 버퍼를 잡고 건너뜀(1.5GB 할당) | `ReadCtx::skip_bytes` 가 범위만 검사 |
| `wz_archive/string-length-oom` | 이미지 문자열 길이(`i32`)만큼 버퍼를 먼저 잡음(300MB) | `read_exact_slice`·`read_range` 가 범위를 먼저 검사 |
| `wz_archive/pkg2-hash-sweep-timeout` | PKG2 `hashVersion` 2³² 전수 탐색(설계상 비용) | 하네스가 PKG2 에서 값을 강제 |
| `texture_decode/bc7-zero-width-slow-*` | 너비 0·높이 약 43억 BC7 이 빈 행 루프를 10억 번 돔(30초 이상) | `decode_to_rgba8` 이 크기 0 이면 바로 빈 결과 |
| `texture_decode/rgb565-scale16-zero-width-slow` | RGB565 배율 16 확대가 너비 0 인 행을 2억 번 복사(60초 이상) | `scale_pixels_rgba8` 도 크기 0 이면 바로 빈 결과 |
