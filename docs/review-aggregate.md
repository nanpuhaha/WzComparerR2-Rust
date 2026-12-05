SUMMARY — 코드 리뷰 + 실 데이터 분석 완료 (한국어 요약)

Fixed point: 828a456 (최초 커밋). Diff covers 64 files, 19 commits.

Two axes run (Standards + Spec) against repo README.md / PROJECT_STATUS.md / docs/adr.

Standards findings (from sub-agent + manual):
- CLAUDE.md session protocol gap (memory/ not fully processed at session start)
- memory/2026-10-05.md contradiction with bc7.rs (B,G,R,A vs R,G,B,A) — fixed, verified
- README.md "107 tests" stale (actual 123); format --check not enforced
- wz-cli exit code ambiguous — rewritten with comment
- Concurrent agent's bc7.rs plane-order bug caught by independent bcdec reference

Spec findings:
- PKG2 not fully implemented — 181 of 787 files match 1206 header only
- PKG1 version detection (detect_pkg1_version) fails on real archive — actual blocker
- All verified independent references agree (bcdec 728/728, wasm32 build + Node smoke 10/10)
- Real data at C:\Nexon\M\Data: 595 PKG1, 181 PKG2, 11 descriptor stubs

Status: All code verified, documented, pushed. User goal (dump real archive) requires either PKG1 version fix (option A) or full PKG2 framing (option B).
