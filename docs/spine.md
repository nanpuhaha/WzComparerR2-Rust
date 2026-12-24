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
| 포즈 계산 (뼈·애니메이션·스킨) | `wz-spine::runtime` → `rusty_spine` 0.7 (Spine 4.1 C 런타임을 Rust 로 옮긴 것) | **Spine Runtimes License** | **꺼짐** (`spine` 기능) |

* `cargo build -p wz-cli --features spine` 로 켠다. `wz-app` 의 `spine` 기능이 `wz-spine/runtime` 을 켠다.
* `deny.toml` 은 `rusty_spine` 을 `wz-spine` 안에만 두고(bans), 라이선스 예외를 이 크레이트 하나로 적는다.
* Spine Runtimes License 는 런타임을 소프트웨어에 넣은 제품을 쓰는 사람마다 Spine Editor 라이선스를
  요구한다. 도구라고 예외는 아니다. 그래서 공개 배포 빌드에는 기능을 켜지 않고, 켠 빌드는 라이선스가
  있는 사람이 직접 만들어 쓴다. (법률 자문이 아니다.)

## 지원 범위

* `spine.info`·`wz spine-info`: 버전과 상관없이 짝·버전·페이지를 알린다. 런타임이 있으면 애니메이션과
  스킨 목록도 준다.
* `spine.render`·`wz spine-render`: 4.x 만 그린다. 바이너리 스켈레톤은 런타임과 같은 **4.1** 만 넘긴다.
  옮긴 C 런타임은 형식이 다른 바이너리에서 null 포인터를 읽고 프로세스를 멈출(abort) 수 있어서다
  (데몬도 함께 멈춘다). JSON 은 serde 로 먼저 읽고 넘긴다.
* 삼각형은 `rusty_spine` 의 `SimpleDrawer` 대신 `wz-spine::runtime` 의 드로어로 뽑는다. 그 드로어는 월드
  정점 버퍼를 1000 칸으로 고정해, 정점 250 개가 넘는 메시는 패닉하고 500 개가 넘으면 C 런타임이 버퍼
  밖에 써 프로세스(와 데몬)가 죽었다(#218). 같은 순서·색·클리핑으로 뽑되 버퍼를 메시 크기에 맞춘다.
* 시퀀스 부착물(프레임마다 영역을 바꾸는 메시·사각형): 메시는 그리기 전에 `spSequence_apply` 로 지금
  프레임의 영역을 단다(전에는 비어 있는 영역을 읽어 죽었다). 영역은 `rusty_spine` 의 `loadSequence`
  대신 `wz-spine::runtime` 이 찾는다. 그 함수는 경로 버퍼를 `digits` 로만 잡아, 번호가 더 길면
  (`digits` 0 에 10번째 프레임 등) 버퍼 밖에 써 읽기만 해도 힙이 깨졌다(#218). 라이브러리는 고치지
  않고, 읽기 전에 그 로더의 `createAttachment` 만 감싼다.
* 2.1 데이터: 감지만 한다. 그리기는 나중에 직접 구현한다(공식 코드를 쓰지 않는 구현).
* 두 색 틴트(dark color), GUI 미리보기, 맵 장면 안 Spine 배경·오브젝트는 아직이다.
* 출력은 모든 프레임을 담는 같은 크기의 RGBA 프레임과 기준점(`origin`, WZ 캔버스와 같은 뜻)이다.
  MCP 는 PNG 를 산출물로만 돌려주고, CLI `--out` 은 폴더에 `frame_000.png`… 와 `frames.json` 을 쓴다.

## 실데이터 확인 (Windows 세션)

클라우드에는 WZ 실데이터를 두지 않는다. 2026-12-22 Windows 세션(#139)이 `Map/Obj`·`Map/Back`·
`Effect`·`UI`·`Skill`·`Mob`·`Npc` 의 `.atlas` 1813개를 `wz spine-info` 로 셌다
(`Effect`·`UI`·`Npc` 는 검색 상한에 걸려 일부만).

| 버전·형식 | 수 |
| --- | --- |
| 4.1 binary | 989 |
| 2.1 json | 819 |
| 2.1 binary | 3 |
| 판별 못 함 | 2 |
| 4.2 | 0 |

그래서 런타임을 `rusty_spine` 0.8(4.2)에서 0.7(4.1)로 바꿨다. 4.2 데이터가 나오면 두 런타임을 함께
쓰는 방안을 다시 본다(같은 C 심볼을 가진 두 판을 한 바이너리에 넣을 수 있는지부터). 2.1 은 데이터의
절반 가까이라 직접 구현의 우선순위가 높다.

Windows 에서 다시 볼 것: `Map/Obj/2023LeafrePicnic.img/spine/flower/0`(4.1.19 바이너리)을
`wz spine-render`·`wz overlay` 의 Spine 층으로 그려 원본과 비교.
