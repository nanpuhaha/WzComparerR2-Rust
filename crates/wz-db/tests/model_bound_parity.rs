//! `ModelBound`(Common/Animation/ModelBound.cs)를 실제 C# 결과와 비교한다.
//!
//! fixture 는 `tools/csharp-worldmap` 의 `modelbound` 모드로 원본
//! `ModelBound.Update`/`GetBound`를 호출해 캡처했다. JSON 숫자는 `f32`로
//! 역직렬화해 C#의 단정밀도 연산과 같은 비트로 비교한다.

use serde::Deserialize;
use wz_db::model_bound::{BoundRect, ModelBound};

#[derive(Deserialize)]
struct Case {
    vertices: Vec<f32>,
    count: usize,
    is_empty: bool,
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
    rect: BoundRect,
}

#[test]
fn model_bound_matches_csharp() {
    let raw = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/model_bound_expected.json"
    ))
    .expect("model_bound_expected.json");
    let cases: Vec<Case> = serde_json::from_str(&raw).expect("fixture 파싱");

    let mut failures = Vec::new();
    for (index, case) in cases.iter().enumerate() {
        let mut bound = ModelBound::empty();
        bound.update(&case.vertices, case.count);
        if bound.is_empty() != case.is_empty {
            failures.push(format!(
                "[{index}] is_empty: C# {} vs Rust {}",
                case.is_empty,
                bound.is_empty()
            ));
        }
        let got = [
            ("min_x", bound.min_x, case.min_x),
            ("min_y", bound.min_y, case.min_y),
            ("max_x", bound.max_x, case.max_x),
            ("max_y", bound.max_y, case.max_y),
        ];
        for (name, rust, csharp) in got {
            if rust.to_bits() != csharp.to_bits() {
                failures.push(format!(
                    "[{index}] {name}: C# {csharp} vs Rust {rust} (bits {:#x} vs {:#x})",
                    csharp.to_bits(),
                    rust.to_bits()
                ));
            }
        }
        if bound.get_bound() != case.rect {
            failures.push(format!(
                "[{index}] rect: C# {:?} vs Rust {:?}",
                case.rect,
                bound.get_bound()
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "ModelBound 파리티 실패 {}건:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
