# AI Coding Standards & Architecture Guidelines

This document serves as the central source of truth for architectural principles, coding conventions, and development workflows for this project.

**Agent Instructions:**
- **Implementer Agents:** Use this document as a *Pull* reference. Do not load this entire file into every task context. Query this file only when you need to resolve architectural decisions, establish test boundaries, or verify project-specific conventions.
- **Review Agent / Code Quality Agent:** This document is *Push* context for you. You must evaluate all implemented code against the core principles outlined here. Any deviation without documented justification should result in a failed review or a required refactor.

---

## 1. Core Architecture Principles

### 1.1 Deep Modules over Shallow Modules
Following John Ousterhout's philosophy of software design, this project strictly adheres to a **Deep Module** architecture.

*   **Definition:** A deep module provides a simple, minimal public interface while hiding substantial complexity and implementation details within.
*   **Agent Directive (Implementation):** Do not create "shallow" wrappers or pass-through functions that expose internal state or require the caller to orchestrate complex logic. Encapsulate related state and behavior. 
*   **Agent Directive (Review):** Flag modules that have broad API surfaces but trivial implementations. Ensure that callers are not burdened with implementation details (information hiding).

### 1.2 Vertical Slices (Tracer Bullets)
Development must proceed in **Vertical Slices**, completely avoiding horizontal layer-by-layer development (e.g., building all DB tables, then all APIs, then all UI).

*   **Definition:** A vertical slice implements a single, focused feature from the user interface all the way down to the database/infrastructure layer as an end-to-end unit.
*   **Agent Directive (Implementation):** When assigned a feature, build the *thinnest possible* end-to-end slice first (a "tracer bullet") to prove the integration works, then expand the functionality.
*   **Agent Directive (Review):** Reject PRs or implementations that only introduce horizontal layers without a connected, testable user-facing or API-facing feature.

### 1.3 Consolidated Deep Ingestion & Seam Boundaries
To prevent architectural friction, circular coupling, and leaky abstractions across front ends:

*   **Unified Container Dispatch:** All archive opening and layout resolution must route through [`container::load_path`](crates/wz-core/src/container.rs) or [`container::load_bytes`](crates/wz-core/src/container.rs). Containers must inspect headers and directory trees once in memory, rather than repeatedly reopening and re-reading files on disk.
*   **Transparent Canvas Link Resolution:** Canvas extraction pipelines (`canvas_png`, `canvas_rgba8`) must encapsulate resolution of `_inlink`, `_outlink`, and `UOL` references internally. Front ends (desktop GUI, WebAssembly, Python) must receive valid decoded pixels without manual link bookkeeping or multi-stage choreography.
*   **Decoupled Memory Serialization:** Pure in-memory formatting (XML, JSON) must remain decoupled from filesystem batch dumping (`Dumper`). In-memory consumers must invoke `Structure::image_xml` or `Structure::image_json` directly. The batch dumper is reserved for disk layout, asset writing, error isolation, and deduplication hard/symlink creation.

---

## 2. Development & Testing Workflow

### 2.1 Red-Green-Refactor (TDD)
Test-Driven Development is mandatory to prevent AI agents from "hallucinating" implementations and writing tests after the fact to artificially pass.

*   **The Cycle:**
    1.  **Red:** Write *one* failing test that defines a specific desired behavior. Run the test to confirm it fails.
    2.  **Green:** Write the *minimum* amount of code necessary to make that specific test pass.
    3.  **Refactor:** Clean up the implementation (applying Deep Module principles) while keeping the test suite green.
*   **Agent Directive (Implementation):** You must prove a test fails before implementing the solution. Do not write the entire test suite upfront (horizontal testing); iterate one behavior at a time.
*   **Agent Directive (Review):** Verify that tests cover the required behavior and are not simply mocking out the entire implementation just to achieve coverage.

### 2.2 Automated Feedback Loops
Agents must rely on immediate, automated feedback rather than waiting for human intervention or CI/CD pipelines to catch basic errors.

*   **Mandatory Verification Steps:** After any code modification, the implementing agent MUST execute the following commands before considering the task complete:
    *   **Boundaries and Workspace Lints:** `python3 scripts/check-crate-boundaries.py --self-test`
    *   **Formatting and Clippy:** `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --all-features -- -D warnings`
    *   **Unit and Integration Tests:** `cargo test --workspace --all-features`
    *   **CLI and Verify-Skill Smoke:** `python3 scripts/verify-smoke.py`
*   **Agent Directive (Implementation):** If a command fails, analyze the terminal output, fix the root cause, and re-run until green. Do not leave broken checks for human review.

---

## 3. Usage in the AI Workflow

To keep agent context concise and enforceable:

1.  **Progressive Disclosure:** Do not duplicate enforceable rules in prose. See [AGENTS.md](AGENTS.md) for the rule-to-enforcement table and [.agents/skills/verify/SKILL.md](.agents/skills/verify/SKILL.md) for feature verification journeys.
2.  **Context Loading:**
    *   *Humans/Planners:* Reference this file when defining vertical slices and module boundaries.
    *   *Coders:* Query specific sections when resolving architectural seams.
    *   *Reviewers:* Verify new code against Sections 1 and 2 and check PR evidence against [.github/pull_request_template.md](.github/pull_request_template.md).
