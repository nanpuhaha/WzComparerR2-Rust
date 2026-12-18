# LoopForge SOP 파이프라인 고도화 설계 및 적용 기록

> 본 문서는 LoopForge 플랫폼의 공용 SOP 템플릿(`generic-backend-delivery`)과 실운영 Rust 프로젝트 SOP(`sop-wzcomparerr2-delivery`)를 고도화하면서 수립한 **설계 의도, 아키텍처 결정 근거, 스킬 배치 전략, Rust 3대 가이드 번들링, 누적 리포트 체계, 실행기·모델 티어링 정책**을 상세히 기록한 기술 문서입니다.

---

## 1. 설계 배경 및 핵심 의도 (Intent & Motivation)

### 1.1 기존 파이프라인의 한계
기존 LoopForge의 공용 템플릿([migrations/seed/001_public_catalog.sql](file:///Users/jwseo/GitHub/LoopForge/migrations/seed/001_public_catalog.sql))과 실행 중이던 `WzComparerR2 크로스플랫폼 전달 SOP`(`sop-wzcomparerr2-delivery`, 초기 5단계)에는 다음과 같은 구조적 한계가 있었습니다.

1. **에이전트 스킬 미연결**: 공용 템플릿의 모든 에이전트 정의에 `skills: []`가 비어 있어, 단계별 전문 엔지니어링 규율 없이 단편 프롬프트에만 의존했습니다.
2. **요구사항 정형화 및 아키텍처 깊이화 부재**: `clarify` 단계에서 최소 인터페이스 경계(Seam) 도출이나 수직 슬라이스 분해 규율이 없었고, `design` 단계에서 얕은 모듈(Shallow Module) 양산을 방지하는 구조적 기준이 부족했습니다.
3. **구현 및 스타일 규율 부족**: TDD(실패 테스트 선작성)와 Rust 특화 안전성 기준(`unwrap()` 금지, `// SAFETY:` 불변식 증명, 최소 가시성 `pub(crate)`)이 자동 강제되지 않았습니다.
4. **보안 검사 및 코드 리뷰 축의 혼재**: 단일 리뷰 노드에서 코드 스타일, 스펙 부합성, 보안 취약점이 뒤섞여 상호 편향(Context Pollution)과 보안 누락 위험이 존재했습니다.
5. **인간 검토 맥락 부족**: `accept`/`node-approval` 단계에서 검토자가 "무엇을, 왜, 어떻게 바꿨고, 어떤 도메인 개념을 알아야 하는지" 빠르게 파악할 수 있는 누적 리포트 체계가 없었습니다.
6. **대화형 스킬의 파이프라인 블로킹 문제**: 외부 오픈소스 스킬(`grilling`, `setup-matt-pocock-skills`, `to-tickets` 등)은 원래 인간과의 질의응답을 전제로 설계되어 있어, 무인 자동화 SOP에 그대로 넣으면 중간에 멈추는 문제가 있었습니다.

### 1.2 5대 핵심 설계 목표
1. **4개 검증된 스킬 생태계 통합**: `mattpocock/skills`, `obra/superpowers`, `addyosmani/agent-skills`, `affaan-m/ECC`의 강점을 각 파이프라인 단계에 비중복·상호보완적으로 배치합니다.
2. **자율 무인 실행(Zero-Prompting Autonomous Mode)**: 파이프라인 중간의 모든 모호성과 대안 선택을 에이전트가 **1순위 추천안(Recommended) 기준으로 자율 결정**하고 근거를 문서화하여, 인간의 개입을 최종 승인 게이트 1곳으로 집중합니다.
3. **원본 문서 기반 Rust 3대 가이드 강제(Source-Driven Grounding)**: LLM의 기억에 의존하지 않고 공식 Rust 가이드 마크다운 원본 27개 파일을 로컬 `references/`에 번들링하여, 조항 ID 인용 기반의 검사·자동 교정을 수행합니다.
4. **Phase별 누적 리포트 및 인간 검토 Dossier**: 매 단계마다 표준 5대 프레임워크(What, Why, How, 핵심 개념, 검토 체크포인트)로 리포트를 축적하고, 승인 직전에 총괄 요약집(`00-human-review-dossier.md`)을 제공합니다.
5. **실행기 통일 및 추론 강도별 모델 이원화**: 사용량이 소진된 `codex`를 제거하고 전체 에이전트를 `agy`로 전환하며, 사고력이 필요한 역할에는 `gemini-4-neon-medium`, 구현·교정·전달 역할에는 `gemini-4-hydrogen-medium`을 배치합니다.

---

## 2. 외부 스킬 저장소 4종 분석 및 역할 분담

| 스킬 저장소 | 핵심 철학 및 강점 | 채택한 주요 스킬/메커니즘 | 주 투입 단계 |
|---|---|---|---|
| **mattpocock/skills** | 아키텍처 깊이화(Deep Modules), 도메인 모델링, 2축 분리 리뷰 | • `setup-matt-pocock-skills` (레포 사전 셋업)<br>• `wayfinder` (대규모 범위 의사결정 지도)<br>• `grilling` (설계 트리 탐색 → 자율형 개조)<br>• `to-spec` (단일 최상위 Seam & 사용자 스토리)<br>• `to-tickets` (의존성 연결 Tracer-bullet 슬라이스)<br>• `improve-codebase-architecture` & `codebase-design`<br>• `code-review` (Standards vs Spec 병렬 2축 + Fowler 12대 스멜)<br>• `pr` & `git-guardrails-claude-code` | `clarify`, `design`, `review`, `mr` |
| **addyosmani/agent-skills** | 엔터프라이즈 엔지니어링 표준, 위협 모델링, 성능 최적화 | • `security-and-hardening` (STRIDE, OWASP Top 10, Three-Tier Boundary)<br>• `spec-driven-development` & `interview-me`<br>• `api-and-interface-design`<br>• `incremental-implementation` & `test-driven-development`<br>• `performance-optimization` | `clarify`, `design`, `implement`, `security`, `test` |
| **obra/superpowers** | AI 에이전트의 성급한 코딩 충동 억제 및 실행 규율 | • `brainstorming` (요구사항 엣지케이스 발굴)<br>• `test-driven-development` (실패 테스트 선작성 강제)<br>• `systematic-debugging` (가설 검증 기반 원인 규명)<br>• `requesting-code-review` / `receiving-code-review`<br>• `finishing-a-development-branch` (클린 머지 프로토콜) | `clarify`, `implement`, `review`, `mr` |
| **affaan-m/ECC** *(Everything Claude Code)* | 자동화 보안 가드레일, 시크릿 차단, 커밋 전 훅 | • `security-review` (입력 스키마 검증, 시크릿 하드코딩 금지, CRITICAL 차단)<br>• `AgentShield` (프롬프트 인젝션 및 권한 유출 방어)<br>• 커밋 전 린트/보안 가드레일 훅 | `security`, `review`, `test`, `mr` |

---

## 3. 선행 셋업 및 자율화 원칙 (Zero-Prompting Architecture)

### 3.1 `setup-matt-pocock-skills` 무인(Zero-Touch) 적용
`mattpocock/skills`의 엔지니어링 스킬들은 이슈 트래커 위치, 트리아지 라벨 어휘, 도메인 문서 레이아웃이 사전 정의되어 있어야 정상 동작합니다. 사용자에게 대화형으로 묻지 않고 가장 범용적인 추천값을 자동 채택하여 아래 4개 파일에 반영했습니다.

| 파일 경로 | 적용된 추천 기본값 | 역할 |
|---|---|---|
| [docs/agents/issue-tracker.md](file:///Users/jwseo/GitHub/LoopForge/docs/agents/issue-tracker.md) | `.scratch/<feature-slug>/` 로컬 마크다운 + LoopForge/Git 이슈 동기화 | `to-spec`, `to-tickets`, `wayfinder`가 외부 토큰 없이도 티켓과 맵을 생성·추적 |
| [docs/agents/triage-labels.md](file:///Users/jwseo/GitHub/LoopForge/docs/agents/triage-labels.md) | 표준 5대 라벨 (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`) | 스킬 간 표준화된 상태 어휘 공유 |
| [docs/agents/domain.md](file:///Users/jwseo/GitHub/LoopForge/docs/agents/domain.md) | Single-Context 레이아웃 (`GLOSSARY.md` + `docs/adr/`) | 도메인 용어 일관성 유지 및 기존 ADR 충돌 시 명시적 플래깅 |
| [AGENTS.md](file:///Users/jwseo/GitHub/LoopForge/AGENTS.md) | `## Agent skills` 색인 블록 + `Autonomous Decision Directive` 추가 | 모든 에이전트 세션이 동일한 규약과 무인 자율 원칙을 상속 |

### 3.2 대화형 스킬의 자율형(Autonomous) 개조 메커니즘
기존의 인간 대기(User-Blocking) 루프를 제거하고 **추천안 즉시 채택 + 근거 문서화(Self-Resolving)** 방식으로 전환했습니다.

```mermaid
flowchart LR
    subgraph Before ["기존 대화형 방식 (블로킹 발생)"]
        B1["대안 도출"] --> B2["사용자에게 질문 (Q1, Q2)"] --> B3["답변 대기 (파이프라인 정지)"]
    end

    subgraph After ["개조된 자율형 방식 (Zero-Wait)"]
        A1["대안 및 트레이드오프 분석"] --> A2["1순위 추천안(Recommended) 자율 채택"] --> A3["Phase 리포트 및 ADR에 근거 기록"] --> A4["다음 단계 즉시 전진"]
    end
```

- **자율 `grilling`**: 질문 라운드로 멈추지 않고 설계 트리의 각 분기에서 추천 옵션을 스스로 선택하고 기각 대안과 사유를 기록합니다.
- **자율 `wayfinder`**: 단일 세션 범위를 넘는 대형 작업일 경우 `.scratch/<effort>/map.md`에 결정 지도를 자동 생성하고 선행 블로커부터 순차 해결합니다.
- **자율 `to-spec` & `to-tickets`**: 별도 인터뷰 없이 코드베이스와 이슈를 분석해 최상위 단일 Seam을 식별하고, 의존성(`Blocked by`)이 명시된 Tracer-bullet 수직 슬라이스로 분해합니다.
- **인간 개입 집중화**: 중간 판단을 모두 자율화하는 대신, 최종 승인 게이트(`accept`/`node-approval`)에서 모든 결정 근거가 담긴 종합 Dossier를 한 번에 검토·승인/반려할 수 있게 설계했습니다.

---

## 4. Rust 3대 가이드 기반 스타일·안전성 교정 체계

### 4.1 원본 문서를 로컬에 번들링한 의도 (Source-Driven Grounding)
단순히 프롬프트에 *"Rust 스타일 가이드를 지켜라"*라고 지시하면 LLM의 기억에 의존하게 되어 세부 체크리스트 누락이나 할루시네이션이 발생합니다. 이를 방지하기 위해 공식 3개 GitHub 저장소의 마크다운 원본 **27개 파일**을 [skills/rust-style-conformance/references/](file:///Users/jwseo/GitHub/LoopForge/skills/rust-style-conformance/references/)에 직접 내려받아 번들링했습니다.

1. **체크리스트 ID 기반 판정**: Rust API Guidelines의 고유 코드(`C-CASE`, `C-CONV`, `C-ERROR`, `C-COMMON-TRAITS` 등)를 1:1 대조합니다.
2. **근거 조항 인용(Citation)**: 리포트(`phase-3b-rust-style.md`)에 *"Google Rust Style Guide 'Error Handling' 조항 위반"*처럼 공식 원문을 인용하여 승인자의 신뢰도를 높입니다.
3. **토큰 효율 및 오프라인 고속 참조**: 외부 웹 검색 없이 로컬 `read_file`로 필요한 섹션만 즉시 조회합니다.

### 4.2 3개 가이드의 상호보완적 역할 분담

| 가이드 | 원본 출처 | 로컬 경로 | 담당 영역 |
|---|---|---|---|
| **The Rust Style Guide** | `rust-lang/rust` (`src/doc/style-guide/src`) | `references/rust-style-guide/` (11개 문서) | 들여쓰기, `match` 식, 아이템/문장/타입 서식 (`cargo fmt` 기준) |
| **Rust API Guidelines** | `rust-lang/api-guidelines` (`src/`) | `references/rust-api-guidelines/` (15개 문서) | 네이밍(`as_`/`to_`/`into_`), 표준 트레이트 구현, `Error + Send + Sync + 'static`, 입력 검증 |
| **Google Rust Style Guide** | `google/styleguide` (`rustguide.md`) | `references/google-rustguide.md` (1개 전문, 60KB) | 프로덕션 `unwrap()` 금지(Panic-Freedom), `unsafe` 블록 최소화 및 `// SAFETY:` 불변식 주석 의무화, 최소 가시성(`pub(crate)`), `# Errors`/`# Panics`/`# Safety` 문서화 |

### 4.3 2단계 실행 구조 및 파이프라인 배치 이유
- **배치 위치**: **`implement` 직후, `test`/`review` 직전**
  - *의도*: 포맷팅, Clippy 경고, 단순 `unwrap()` 등의 기계적·스타일 문제를 리뷰 전에 미리 정리함으로써, 후속 `review` 에이전트가 사소한 지적에 토큰을 낭비하지 않고 아키텍처·스펙·보안 심사에만 집중하도록 합니다.
- **1단계 (결정론적 도구 패스)**: [scripts/run-checks.sh](file:///Users/jwseo/GitHub/LoopForge/skills/rust-style-conformance/scripts/run-checks.sh)로 `cargo fmt --all` 및 `cargo clippy --all-targets --fix --allow-dirty --allow-staged -- -D warnings` 실행.
- **2단계 (LLM 시맨틱 패스)**: [SKILL.md](file:///Users/jwseo/GitHub/LoopForge/skills/rust-style-conformance/SKILL.md) 지침에 따라 3개 가이드 원본을 대조하며 `unwrap()` 제거, `// SAFETY:` 주석 보강, `pub(crate)` 축소, API 독스트링 보강 후 `docs/reports/phase-3b-rust-style.md` 생성.

---

## 5. 보안 검사(Security Audit) 아키텍처 설계

보안 검사를 파이프라인에 편입할 때 두 가지 아키텍처 대안을 비교 검토하고, 각 워크플로우의 성격에 맞게 적용했습니다.

| 구분 | 방안 A: `review` 노드 내 3축 병렬 서브에이전트 | 방안 B: 독립 `security-audit` 전담 노드 신설 |
|---|---|---|
| **구조** | `review` 노드 안에서 Standards / Spec / Security 3축을 분리 심사 | `test`와 `review` 사이에 별도의 `node-security` 에이전트 노드 배치 |
| **장점** | 기존 공용 SOP의 DAG 그래프 및 테스트 계약을 최소 변경으로 유지 | 보안 리포트(`security-report.md`, `phase-5-security-audit.md`)가 공식 아티팩트로 분리 보존되며 Fail-Fast 차단 용이 |
| **실제 적용** | **플랫폼 공용 템플릿 (`generic-backend-delivery`)**에 적용 | **실운영 Rust 프로젝트 (`sop-wzcomparerr2-delivery`)**에 적용 (`agent-wz-security`) |

---

## 6. Phase별 누적 리포트 및 인간 검토 Dossier 체계

### 6.1 설계 의도
무인 자율화(Zero-Prompting)로 파이프라인이 중간에 묻지 않고 끝까지 달리는 만큼, 최종 인간 승인(`accept` / `node-approval`) 단계에서는 검토자가 **짧은 시간 안에 전체 맥락과 기술적 근거를 투명하게 파악**할 수 있어야 합니다.

### 6.2 표준 5대 리포트 프레임워크
모든 Phase 에이전트는 `docs/reports/` 경로에 아래 5개 섹션을 포함한 리포트를 누적 기록합니다.
1. **수행 작업 (What)**: 실제 변경 범위 및 생성/수정 파일 목록
2. **선택 배경 및 결정 이유 (Why)**: 자율 채택된 추천안의 근거, 배제된 대안과 트레이드오프, 인용된 가이드 조항
3. **구현 및 진행 방식 (How)**: 적용된 스킬/패턴(TDD, Seam, 리팩토링 기법 등)
4. **이해를 위한 필수 핵심 개념 (Core Concepts & Prerequisites)**: 검토자가 알아야 할 도메인 용어(`GLOSSARY.md`), 아키텍처 개념(Deep Module, Seam), Rust 안전성 불변식(`SAFETY`, Panic-Freedom), 보안 신뢰 경계(Trust Boundary)
5. **인간 검토자 체크포인트 (Reviewer Checklist)**: 승인/반려 판단을 위한 구체적 확인 항목

### 6.3 최종 종합 브리핑 (`docs/reports/00-human-review-dossier.md`)
승인 노드 직전 단계(`generic-backend-delivery`의 `test`, `sop-wzcomparerr2-delivery`의 `node-review`)에서 이전 모든 Phase 리포트를 취합해 총괄 요약집 `00-human-review-dossier.md`를 생성합니다.
- **실행 요약(Executive Summary)**: 과제 목표, 수정 범위, 보안 CRITICAL 0건 여부, 승인 권고
- **Phase별 리포트 링크 목차**: 상세 확인이 필요한 단계로 즉시 점프
- **Quick Primer**: 변경 사항을 이해하기 위한 최소 핵심 개념 요약
- **반려(Reject) 복귀 가이드**: 설계 문제 시 `design`, 구현/테스트 문제 시 `implement`로 반송 안내

---

## 7. 실제 반영 내역 (이중 반영 구조)

이번 세션에서는 **① Git 코드베이스의 플랫폼 공용 템플릿**과 **② 실행 중인 Docker MySQL DB의 실운영 프로젝트 SOP** 두 영역 모두에 반영을 완료했습니다.

### 7.1 플랫폼 공용 템플릿 반영 (`generic-backend-delivery`, 9단계)

```mermaid
flowchart LR
    C["1. clarify"] --> D["2. design"] --> I["3. implement"] --> RS["4. rust-style"] --> R["5. review (3축)"] --> T["6. test (+Dossier)"] --> A{"7. accept"} --> M["8. mr"] --> DL["9. deliver"]
```

- **수정/생성된 저장소 파일**:
  - [AGENTS.md](file:///Users/jwseo/GitHub/LoopForge/AGENTS.md): `## Agent skills` 및 `Autonomous Decision Directive` 추가
  - [docs/agents/issue-tracker.md](file:///Users/jwseo/GitHub/LoopForge/docs/agents/issue-tracker.md), [triage-labels.md](file:///Users/jwseo/GitHub/LoopForge/docs/agents/triage-labels.md), [domain.md](file:///Users/jwseo/GitHub/LoopForge/docs/agents/domain.md): Matt Pocock 스킬 선행 셋업 문서 생성
  - [skills/rust-style-conformance/](file:///Users/jwseo/GitHub/LoopForge/skills/rust-style-conformance/): `SKILL.md`, `scripts/run-checks.sh`, `references/` (공식 가이드 27개 파일) 생성
  - [internal/repo/generic_workflows.go](file:///Users/jwseo/GitHub/LoopForge/internal/repo/generic_workflows.go): `GenericAgentRustStyle` 및 4개 신규 스킬 상수(`GenericSkillRustStyle`, `GenericSkillCodeReview`, `GenericSkillSecurityHardening`, `GenericSkillTestDrivenDev`) 추가
  - [migrations/seed/001_public_catalog.sql](file:///Users/jwseo/GitHub/LoopForge/migrations/seed/001_public_catalog.sql): `generic-backend-delivery`에 `rust-style` 노드·에이전트·엣지 추가, 6개 노드에 스킬 바인딩, Phase 리포트 및 `00-human-review-dossier.md` 산출물 선언, `Skills` 카탈로그 5건 등록
- **검증 근거**: `go test ./internal/repo` 전체 통과 (`ok agentflow/internal/repo 8.375s`, `TestPublicCatalogPassesRunInputToEveryRole` 및 `TestPublicCodeSOPsOpenMRBeforeDeliver` 포함)

### 7.2 실운영 WzComparerR2 프로젝트 SOP 반영 (`sop-wzcomparerr2-delivery`, 10단계)
실행 중인 `loopforge-mysql-1` 데이터베이스의 `wzcomparerr2-rust` 프로젝트(`sop-wzcomparerr2-delivery`, `revision: 5`)를 초기 5단계에서 **10단계 풀 라이프사이클 파이프라인**으로 전면 개편했습니다.

```mermaid
flowchart LR
    N1["1. node-clarify\n요구사항 & 슬라이스 명세"] --> N2["2. node-design\n아키텍처 & Seam 설계"]
    N2 --> N3["3. node-implement\nTDD Rust 기능 구현"]
    N3 --> N4["4. node-rust-style\nRust 3대 가이드 교정"]
    N4 --> N5["5. node-test\nCargo & Clippy 스크립트"]
    N5 --> N6["6. node-security\n전담 보안 감사"]
    N6 --> N7["7. node-review\n2축 리뷰 & Dossier"]
    N7 --> N8{"8. node-approval\n인간 종합 승인"}
    N8 --> N9["9. node-mr\n브랜치 푸시 & MR 발행"]
    N9 --> N10["10. node-deliver\n최종 납품 & 아카이빙"]
```

| 단계 | 노드 ID | 노드명 | 타입 | 담당 에이전트 | 주요 스킬 | 주요 산출물 |
|---|---|---|---|---|---|---|
| 1 | `node-clarify` | 요구사항 정형화 및 슬라이스 명세 | `agent` | `agent-wz-spec` | `skill-to-spec-and-tickets`, `skill-wayfinder-and-grilling`, `skill-wz-domain-spec` | `requirement.md`, `docs/reports/phase-1-requirement-spec.md` |
| 2 | `node-design` | 크로스플랫폼 아키텍처 및 Seam 설계 | `agent` | `agent-wz-architect` | `skill-improve-architecture`, `skill-security-hardening`, `skill-wz-domain-spec`, `skill-wz-wgpu-pipeline` | `design.md`, `docs/reports/phase-2-architecture-threat.md` |
| 3 | `node-implement` | TDD 기반 Rust 기능 구현 | `agent` | `agent-wz-rust-dev` | `skill-tdd` (+ 기존 WZ 스킬) | `implementation.md`, `docs/reports/phase-3-implementation-tdd.md` |
| 4 | `node-rust-style` | Rust 3대 가이드 서식 및 안전성 교정 | `agent` | `agent-wz-rust-style` | `skill-rust-style-conformance` | `docs/reports/phase-3b-rust-style.md` |
| 5 | `node-test` | Cargo 단위 테스트 및 Clippy 자동 검증 | `script` | *(shell script)* | `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test` | `test-report.md`, `docs/reports/phase-4-test-clippy-report.md` |
| 6 | `node-security` | 전담 보안 감사 및 위협 검증 | `agent` | `agent-wz-security` | `skill-security-hardening` | `security-report.md`, `docs/reports/phase-5-security-audit.md` |
| 7 | `node-review` | Standards & Spec 2축 독립 코드 리뷰 | `agent` | `agent-wz-reviewer` | `skill-code-review`, `skill-security-hardening`, `skill-wz-domain-spec` | `review.md`, `docs/reports/phase-6-3axis-review.md`, **`docs/reports/00-human-review-dossier.md`** |
| 8 | `node-approval` | 사용자 최종 검토 및 종합 승인 | `approval` | *(인간 승인 게이트)* | `00-human-review-dossier.md` 기반 승인/반려 | — |
| 9 | `node-mr` | 작업 브랜치 푸시 및 MR 발행 | `agent` | `agent-wz-mr` | `skill-release-mr` | `mr-body.md` |
| 10 | `node-deliver` | 최종 납품 요약 및 자산 아카이빙 | `agent` | `agent-wz-deliver` | `skill-wz-domain-spec` | `delivery.md` |

- **DB `skills` 테이블 신규 등록 (8종)**: `skill-rust-style-conformance`, `skill-code-review`, `skill-security-hardening`, `skill-improve-architecture`, `skill-tdd`, `skill-to-spec-and-tickets`, `skill-wayfinder-and-grilling`, `skill-release-mr`.

---

## 8. 실행기 통일(`agy`) 및 모델 티어링 전략

### 8.1 변경 의도
- 기존 `agent-wz-tester`에 할당되어 있던 `codex`의 사용량이 소진됨에 따라, `wzcomparerr2-rust` 프로젝트 소속 전체 9개 에이전트의 실행기를 **`agy` (Antigravity)**로 일원화했습니다.
- `agy models` 명령으로 확인한 실제 지원 모델 ID를 기준으로, **비용·속도 효율(기본 실행)**과 **깊은 추론 품질(설계·분석·보안·리뷰)**의 균형을 맞추기 위해 2단계 모델 티어링을 적용했습니다.

### 8.2 에이전트별 실행기 및 모델 배치표 (DB 조회 검증 완료)

| 티어 | 모델 ID (`effort`) | 에이전트 ID | 역할명 | 배치 근거 |
|---|---|---|---|---|
| **고도 추론** | `gemini-4-neon-medium` (`medium`) | `agent-wz-spec` | 요구사항 및 명세 분석가 | 복잡한 도메인 엣지케이스 분석, 최상위 Seam 식별 및 슬라이스 분해 |
| **고도 추론** | `gemini-4-neon-medium` (`medium`) | `agent-wz-architect` | WzComparerR2 수석 설계자 | C# 레거시 분석, Deep Module 구조화, STRIDE 위협 모델링 |
| **고도 추론** | `gemini-4-neon-medium` (`medium`) | `agent-wz-security` | 보안 및 무결성 감사관 | 메모리 안전성, OOM/버퍼 오버플로우 벡터, 침투 경로 심층 추론 |
| **고도 추론** | `gemini-4-neon-medium` (`medium`) | `agent-wz-reviewer` | 크로스플랫폼 코드 리뷰어 | Standards vs Spec 2축 정밀 심사 및 종합 Dossier 작성 |
| **기본 실행** | `gemini-4-hydrogen-medium` (`medium`) | `agent-wz-rust-dev` | Rust 코어 엔지니어 | 확정된 명세와 설계를 따르는 TDD 슬라이스 구현 |
| **기본 실행** | `gemini-4-hydrogen-medium` (`medium`) | `agent-wz-rust-style` | Rust 스타일 및 안전성 교정기 | 3대 가이드 기반 포맷팅, Clippy 수정, `unwrap` 제거, `SAFETY` 주석 |
| **기본 실행** | `gemini-4-hydrogen-medium` (`medium`) | `agent-wz-tester` | WZ 패리티 검증 테스터 *(기존 `codex`)* | `codex` ➔ `agy` 전환, 패리티 검증 테스트 수행 |
| **기본 실행** | `gemini-4-hydrogen-medium` (`medium`) | `agent-wz-mr` | 릴리즈 및 MR 엔지니어 | 워크트리 정리, 원격 푸시 및 `mr-body.md` 작성 |
| **기본 실행** | `gemini-4-hydrogen-medium` (`medium`) | `agent-wz-deliver` | 전달 및 아카이빙 요약관 | 최종 인도 보고서(`delivery.md`) 취합 및 아카이빙 |

---

## 9. 검증 상태, 남은 한계 및 운영 유의 사항

### 9.1 확인 완료된 사항 (Verified)
- `skills/rust-style-conformance/` 내 공식 가이드 27개 문서 다운로드 및 `SKILL.md`, `scripts/run-checks.sh` 생성 확인.
- `go test ./internal/repo` 전체 통과로 공용 템플릿 JSON 스키마 및 MR 게이트 계약 무결성 검증.
- 실행 중인 `loopforge-mysql-1` DB 조회를 통해 `sop-wzcomparerr2-delivery` 10단계 노드·엣지(`revision: 5`), 신규 스킬 8종, 에이전트 9종의 `agy` 실행기 및 `gemini-4-neon-medium` / `gemini-4-hydrogen-medium` 반영 확인.

### 9.2 남은 한계 및 후속 과제 (Unverified / Future Work)
1. **10단계 파이프라인 실전 E2E 완주 검증 미수행**: DB와 템플릿 반영까지 완료되었으며, 실제 이슈 1건을 투입해 `node-clarify`부터 `node-deliver`까지 전 구간을 완주하며 각 `docs/reports/phase-*.md`와 `00-human-review-dossier.md`가 기대대로 생성되는지 1회 실전 실행 검증이 필요합니다.
2. **DB 직접 반영분의 영속화**: `sop-wzcomparerr2-delivery`의 변경 내역은 현재 Docker 볼륨(`mysql-data`)에 저장되어 있습니다. 추후 DB를 초기화하거나 다른 환경으로 이관할 계획이 있다면 `workflows`/`agents`/`skills` 행을 별도 프로젝트 시드 SQL로 백업해 두는 것을 권장합니다.
3. **기타 공용 템플릿 확장 범위**: 현재 코드베이스 공용 템플릿 중 `generic-backend-delivery`만 개편되었으며, `generic-frontend-delivery`와 `issue-fix-production`에는 동일한 스킬·리포트 체계가 아직 미적용 상태입니다.
