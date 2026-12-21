//! 퍼징 시작 코퍼스를 `tools/corpus-builder` 의 합성 데이터로 만든다(ADR-0004: 게임 데이터 미포함).
//!
//! ```text
//! cargo run -p fuzz-harness --bin fuzz-seeds -- fuzz/corpus
//! ```
//!
//! `<out>/<타깃>/` 아래에 파일을 쓴다. 출력은 결정적이다.

use std::path::PathBuf;

fn main() -> std::io::Result<()> {
    let out = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("fuzz/corpus"));
    for (target, name, bytes) in fuzz_harness::seeds() {
        let dir = out.join(target);
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join(name), bytes)?;
    }
    Ok(())
}
