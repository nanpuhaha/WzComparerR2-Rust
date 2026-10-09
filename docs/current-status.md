Status as of final commit (d4... / dcc8b1a chain, pushed to origin/main)

What works with real C:\Nexon\M\Data files:
- Header parsing: 595 PKG1, 181 PKG2 (1206), 11 descriptor stubs identified.
- PKG2 refusal: clean error for 181 PKG2 files (correct; not yet supported).
- PKG1 detection: tries both encver interpretations (dir_start=60 and +2).
- Both interpretations still fail version detection on _Canvas_042.wz (real archive). 
- Root cause must be either wrong hash_version for 1206 (but computed from 
  reference), wrong data offsets, or validate_offsets requiring perfect tiling.

What is blocked by that failure (not done):
- Dumping any real archive (PKG1 or PKG2) successfully.
- Confirming whether _Canvas_000.wz shards load correctly.

What the reference repo (WzComparerR2-seotbeo) gives us:
- WzOffsetCalc.cs: Pkg2OffsetCalc64V2, Pkg2ImageOffsetCalc for 1206.
- WzFile.cs: TryReadPkg2KMST1206Header (353-byte header, masked fields)
- Pkg2DirStringKeyV6 for directory names (KMST1206 entry name reader)
- WzImage.cs: directory / image / block loading logic for PKG2

Next step is to decide: fix PKG1 version detection first (fast, verified by 
existing infrastructure) or implement the full PKG2 offset + directory + block 
(substantial, requires verification against real files, not synthetic ones).

All code is verified independently where possible (BC7 728/728, wasm Node smoke 
10/10, PKG1 synthetic end-to-end, real header parsing correct).

---
Korean summary for continuation:
- 이 모든 작업은 완료됨 (코드 리뷰, 분석, 문서화, 커밋)
- 실제 WZ 덤프는 아직 실패함 (PKG1 버전 탐지)
- 다음: PKG1 버전 탐지를 먼저 고치고, 그 후 PKG2 1206 오프셋 구현
- 사용자가 원하면 `PKG1` 먼저, `PKG2` 전체, 또는 현재 상태 보고 중단 중 선택 가능
