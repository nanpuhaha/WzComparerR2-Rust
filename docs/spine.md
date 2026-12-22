# Spine 애니메이션 (#111)

## 원본은 어떻게 하나

WzComparerR2 는 `References/spine-monogame.dll`(Esoteric Software 의 공식 Spine 런타임을
MonoGame 용으로 빌드한 것, 2.1 과 4.x 두 판)을 저장소에 넣어 쓴다. README 에는 Spine-Runtime
링크만 있고 Spine Runtimes License 문구는 없다. MonoGame 자체는 NuGet 패키지(MS-PL)다.

## 이 저장소의 처리

| 부분 | 코드 | 라이선스 | 기본 빌드 |
| --- | --- | --- | --- |
| 아틀라스·스켈레톤 짝짓기, 버전 읽기 (`SpineLoader.Detect`) | `wz-spine::detect`, `wz_app::ops::spine` | MIT (이 저장소) | 들어 있음 |
| 텍스처 삼각형 CPU 래스터 | `wz-spine::raster` | MIT (이 저장소) | 들어 있음 |
| 포즈 계산 (뼈·애니메이션·스킨) | `wz-spine::runtime` → `rusty_spine` 0.8 (Spine 4.2 C 런타임을 Rust 로 옮긴 것) | **Spine Runtimes License** | **꺼짐** (`spine` 기능) |

* `cargo build -p wz-cli --features spine` 로 켠다. `wz-app` 의 `spine` 기능이 `wz-spine/runtime` 을 켠다.
* `deny.toml` 은 `rusty_spine` 을 `wz-spine` 안에만 두고(bans), 라이선스 예외를 이 크레이트 하나로 적는다.
* Spine Runtimes License 는 런타임을 소프트웨어에 넣은 제품을 쓰는 사람마다 Spine Editor 라이선스를
  요구한다. 도구라고 예외는 아니다. 그래서 공개 배포 빌드에는 기능을 켜지 않고, 켠 빌드는 라이선스가
  있는 사람이 직접 만들어 쓴다. (법률 자문이 아니다.)

## 지원 범위

* `spine.info`·`wz spine-info`: 버전과 상관없이 짝·버전·페이지를 알린다. 런타임이 있으면 애니메이션과
  스킨 목록도 준다.
* `spine.render`·`wz spine-render`: 4.x 만 그린다. 바이너리 스켈레톤은 런타임과 같은 **4.2** 만 넘긴다.
  옮긴 C 런타임은 형식이 다른 바이너리에서 null 포인터를 읽고 프로세스를 멈출(abort) 수 있어서다
  (데몬도 함께 멈춘다). JSON 은 serde 로 먼저 읽고 넘긴다.
* 2.1 데이터: 감지만 한다. 그리기는 나중에 직접 구현한다(공식 코드를 쓰지 않는 구현).
* 두 색 틴트(dark color), GUI 미리보기, 맵 장면 안 Spine 배경·오브젝트는 아직이다.
* 출력은 모든 프레임을 담는 같은 크기의 RGBA 프레임과 기준점(`origin`, WZ 캔버스와 같은 뜻)이다.
  MCP 는 PNG 를 산출물로만 돌려주고, CLI `--out` 은 폴더에 `frame_000.png`… 와 `frames.json` 을 쓴다.

## 실데이터 확인 (Windows 세션)

클라우드에는 WZ 실데이터를 두지 않는다. Windows(`C:/Nexon/Maple/Data`)에서
`wz spine-info` 로 실제 Spine 노드의 버전(2.1 / 4.0 / 4.1 / 4.2)과 형식(json/binary)을 세고,
4.2 가 아닌 4.x 가 많으면 `rusty_spine` 0.7(4.1)을 함께 쓰는 방안을 정한다.
