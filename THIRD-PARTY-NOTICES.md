# Third-party notices

이 저장소는 아래 프로젝트의 코드/문서를 참고하거나 포함합니다. 각 프로젝트의
라이선스는 원 저작자의 것입니다.

## WzComparerR2 (C# 원본)

- 원본 저장소: https://github.com/Kagamia/WzComparerR2
- 참조 포크: https://github.com/seotbeo/WzComparerR2
- 라이선스: MIT
- Copyright (c) 2015 Kagamia Studio

이 Rust 워크스페이스는 WzComparerR2 의 WZ 포맷 해석, 아바타 합성, 렌더링
동작을 Rust 로 재구현한 것입니다. `docs/` 의 여러 문서가 원본 C# 구현의
파일/라인을 참조합니다.

## FMOD Vorbis setup 헤더 (`crates/wz-unity/data/vorbis_setups.bin`)

- 출처: WzComparerR2 의 `WzComparerR2.UnityLib/Audio/vorbis_setups.bin` 을 그대로 옮김
- 원 자료: Fmod5Sharp 의 `vorbis_headers_converted.json`(https://github.com/SamboyCoding/Fmod5Sharp, MIT)
- 용도: FSB5 소리(메이플스토리 월드 Classic World 의 AudioClip)를 Ogg Vorbis 로 다시 쌀 때,
  FSB5 가 crc32 로만 가리키는 Vorbis setup 헤더 13 벌. 게임 데이터가 아니다.

## Rust 크레이트

런타임/개발 의존성의 라이선스는 `Cargo.lock` 과 `deny.toml` 의 허용 목록
(MIT, Apache-2.0, BSD-2/3-Clause, ISC, Zlib, Unicode)으로 관리합니다.
전체 목록은 `cargo deny check licenses` 로 확인할 수 있습니다.

## 게임 에셋

이 저장소에는 MapleStory 게임 데이터(WZ 파일, 이미지, 사운드, 폰트 등)가
포함되어 있지 않습니다. 도구를 실행하려면 사용자가 직접 정당하게 설치한
게임 클라이언트의 `Data` 디렉터리를 `WZ_DATA_ROOT` 로 지정해야 합니다.
MapleStory 및 관련 상표/저작권은 Nexon 에 있습니다.
