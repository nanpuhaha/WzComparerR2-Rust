---
type: root
status: tentative
last-updated: 2026-10-04
---

## Active Context (recent ~7 days)
<!-- Current work and priorities -->

## Recent Patterns

### Verifying a decoder against an independent implementation
- When a port has test vectors from a reference decoder, check the vectors
  reproduce the *live* reference before believing a failure. See
  `2026-10-05-bc7.md` and `crates/wz-core/tests/verify_oracle.py`.
- Group failures by a structural field (mode, rotation, selector) rather than
  reading an aggregate count. Clustering on one field's value localises the bug
  in one step; the BC7 rotation bug was invisible until failures were grouped
  that way.
- Probe the reference empirically - prime one field, observe which output slot
  moves - when the spec and the reference disagree or are ambiguous. Do not infer
  channel order from a passing subset: a red/blue transposition leaves green and
  alpha matching exactly.
- Fetch and read the upstream source the port was based on. Two of the four BC7
  bugs were settled by reading bcdec.h directly instead of reasoning.
- If a change makes conformance worse, revert it. Two spec-recalled "fixes" here
  did; the passing modes disproved them.

## Historical Summary
- 2026-10-05: BC7 and RGBA32Float canvases decoded (previously unimplemented);
  wz-wasm lib name collision fixed. 107 tests, clippy clean.

## Topics Index
<!-- topic: keywords, references -->
- BC7, RGBA32Float, canvas decoding: 2026-10-05-bc7.md
- conformance testing, differential oracles: 2026-10-05-bc7.md
- wasm, cargo lib-name collisions: 2026-10-05-bc7.md
