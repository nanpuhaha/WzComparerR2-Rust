//! `wz ops --json` 스냅샷. 연산 이름·입력/출력 스키마는 MCP 도구 계약이라 바뀌면 리뷰에서 보여야 한다.
//!
//! 의도한 변경이면 `WZ_UPDATE_GOLDEN=1 cargo test -p wz-app --test ops_golden` 으로 다시 쓴다.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

#[test]
fn ops_schema_snapshot() {
    let described = wz_app::Registry::builtin().describe().unwrap();
    let actual = serde_json::to_string_pretty(&described).unwrap() + "\n";
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../golden/ops.json");
    if std::env::var_os("WZ_UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("{}: {err} (WZ_UPDATE_GOLDEN=1 로 만든다)", path.display()))
        .replace("\r\n", "\n");
    assert!(
        expected == actual,
        "golden/ops.json 이 연산 레지스트리와 다르다. 의도한 변경이면 WZ_UPDATE_GOLDEN=1 로 다시 쓴다."
    );
}
