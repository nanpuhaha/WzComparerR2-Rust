# ADR 0002: Bounded Memory LRU Cache & 3-OS Production Release Architecture

- **Status**: Accepted
- **Date**: 2026-11-20
- **Context**: Phase 10 - 대용량 WZ 실데이터 적합성 검증 및 3대 OS 공식 프로덕션 릴리스

## 1. 배경 및 당면 문제 (Context)

1. **50GB+ 대용량 WZ 실데이터 처리와 OOM 문제**:
   - MapleStory 최신 클라이언트(KMS/KMST 1132+)는 수십 GB(총 50GB+)에 달하는 대규모 아카이브(Base, Character, Map, Mob, Skill, Sound, UI, String 등)로 구성되어 있습니다.
   - 단일 프로세스에서 수만 개의 이미지를 연속적으로 디코딩하거나 GUI 뷰어에서 장시간 탐색할 경우, 비트맵/캔버스 객체의 힙 메모리 누적(OOM)으로 인한 크래시 위험이 상존했습니다.
   - 기존 `ReadCache`는 64KB의 단순 선행 읽기 버퍼만 제공하여 비트맵/캔버스에 대한 전역적 상한선(bounded) 캐시가 부재했습니다.

2. **3대 OS 프로덕션 공식 배포 형식의 부재**:
   - 지금까지는 순수 CLI(`wzd`) 및 GUI(`wz-gui`) 단일 실행 바이너리만 빌드하여 제공했으나, 일반 사용자 및 프로덕션 환경에서는 각 운영체제별 표준 인스톨러/패키지(macOS `.dmg`, Linux `.AppImage`, Windows `.msi`)가 필수적입니다.
   - Windows의 경우 WinForms/DirectX/MSI 종속을 탈피하면서도 순수 Rust 빌드 기반의 WiX MSI 인스톨러가 필요합니다.

---

## 2. 결정 사항 (Decision)

### 2.1 바운디드 LRU 메모리 캐시 엔진 (`wz-core::cache`)
- **구조**: 이중 연결 리스트(인덱스 기반 arena)와 `HashMap`을 결합한 O(1) 복잡도의 Least-Recently-Used (LRU) 캐시 `MemoryCache<K, V>` 구현.
- **예산 제약(Budget Constraints)**:
  - 항목 수 상한(`max_entries`) 및 바이트 메모리 상한(`max_bytes`)을 동시 지원.
  - `CacheWeight` 트레이트를 통해 캐시 대상의 실제 메모리 소비량을 추적하며, 상한 초과 시 가장 오래된 항목(LRU)부터 자동 축출(eviction).
- **스레드 안전성**: `SharedMemoryCache<K, V>`를 통해 멀티스레드 환경에서도 락 경합을 최소화하며 안전하게 공유.

### 2.2 대용량 WZ 전수 호환성 감사 파이프라인 (`wz-core::audit`, `wzd audit`)
- **제로 릭 스트리밍(Zero-leak Streaming)**: 각 이미지를 추출하고 검증(트리 노드 순회, Canvas 8개 포맷 디코딩, Sound DX8 디코딩)한 즉시 메모리에서 해제하여 수십만 개의 이미지를 처리해도 상주 메모리(RSS)가 일정 수준으로 억제되도록 보장.
- **다양한 출력 포맷**: `AuditReport`를 마크다운(Markdown) 및 구조화된 JSON으로 생성하여 CI/자동화 파이프라인과 연동.

### 2.3 3대 OS 공식 프로덕션 패키징 사양
- **macOS**: `WzDumper.app` 번들 구조 (`Info.plist`, High DPI 지원) 및 `hdiutil` 기반 `.dmg` 디스크 이미지 자동 생성.
- **Linux**: XDG Desktop 규격을 준수하는 AppDir 구조 (`wz-gui.desktop`, `AppRun`, 아이콘) 및 `appimagetool` 기반 단일 포터블 `.AppImage` 패키징.
- **Windows**: WiX Toolset v3/v4 호환 XML(`wz-gui.wxs`)을 통한 네이티브 `.msi` 인스톨러 패키징 (시작 메뉴/바탕화면 바로가기, 자동 언인스톨 지원).
- **CI 통합**: `.github/workflows/ci.yml`의 `release` 및 `publish-release` 잡을 확장하여 3대 OS 인스톨러를 자동 빌드 및 GitHub Releases에 배포.

---

## 3. 결과 및 검증 (Consequences)

1. **메모리 안정성**: 50GB+ 실데이터 전수 스캔 시에도 메모리 누수 없이 안정적인 힙 사용량 유지.
2. **크로스플랫폼 순수성**: Windows 전용 API(WinForms, DirectX, Win32 P/Invoke) 없이 100% Rust 크로스플랫폼(macOS, Linux, Windows) 빌드 및 패키징 달성.
3. **CI 배포 자동화**: 태그 릴리스 및 메인 브랜치 푸시 시 단일 파이프라인에서 `.dmg`, `.AppImage`, `.msi` 공식 인스톨러가 자동 생성되어 배포됨.
