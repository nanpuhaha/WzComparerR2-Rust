//! `Calculator.Parse` 파리티 — C# 실행 결과 fixture 대조.
//!
//! `crates/wz-db/tests/fixtures/calculator_cases.json` 은 원본 C#
//! `WzComparerR2.Calculator.Parse` 를 `tools/csharp-worldmap` 의 `expr` 모드로
//! 실행해 캡처한 결과다. 값은 `decimal.ToString(InvariantCulture)` 문자열을
//! **정확히** 비교하고, 예외 케이스는 원본 예외 타입을 [`CalcError`] 로 매핑해
//! 같은 분기로 떨어지는지 확인한다.
//!
//! 원본 결과 요약:
//! - `1/3` 은 `0.3333333333333333333333333333` (f64 였다면 다르다)
//! - `1/3*3` 은 `0.9999999999999999999999999999`
//! - `min(-1,-2)` 는 `TargetParameterCountException` (`,` 뒤 단항 부호를
//!   별도 인자로 세지 않기 때문)
//! - `log0(2)`/`log1(1)` 은 `Math.Log` 의 NaN → decimal 캐스팅 실패
//! - `.5`/`1.2.3` 은 `NotSupportedException` ('.' 멤버 연산자)

use rust_decimal::Decimal;
use std::str::FromStr;
use wz_db::calc::{evaluate_expression_decimal, CalcError};

fn fixture() -> Vec<serde_json::Value> {
    let raw = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/calculator_cases.json"
    ))
    .expect("calculator_cases.json 을 읽을 수 없습니다");
    serde_json::from_str(&raw).expect("calculator_cases.json 파싱 실패")
}

fn args_of(text: &str) -> Vec<Decimal> {
    let text = text.trim();
    if text.is_empty() {
        return Vec::new();
    }
    text.split(',')
        .map(|s| Decimal::from_str(s.trim()).expect("fixture 인자는 decimal 이어야 합니다"))
        .collect()
}

/// 원본 예외 타입 → 기대하는 [`CalcError`] 분기.
fn matches_csharp_error(expr: &str, exception: &str, message: &str, error: &CalcError) -> bool {
    match exception {
        "DivideByZeroException" => matches!(error, CalcError::DivisionByZero),
        "NotSupportedException" => matches!(error, CalcError::Unsupported(_)),
        "ArgumentException" => matches!(error, CalcError::MissingBracket),
        "OverflowException" => matches!(error, CalcError::EvaluationError(_)),
        "InvalidOperationException" => matches!(error, CalcError::EvaluationError(_)),
        "TargetParameterCountException" => match error {
            CalcError::EvaluationError(msg) => msg.contains("인자"),
            _ => false,
        },
        "TargetInvocationException" => matches!(error, CalcError::EvaluationError(_)),
        // 원본 `Exception("ID 'x' not found.")` — 함수/변수 조회 실패.
        "Exception" if message.contains("not found") => {
            matches!(error, CalcError::UndefinedIdentifier(_))
        }
        "Exception" => matches!(error, CalcError::EvaluationError(_)),
        other => panic!("알 수 없는 C# 예외 타입: {other} (expr={expr})"),
    }
}

#[test]
fn calculator_matches_csharp_fixture() {
    let rows = fixture();
    assert!(rows.len() >= 80, "fixture 가 너무 작다: {}", rows.len());

    let mut failures = Vec::new();
    for row in &rows {
        let expr = row["expr"].as_str().unwrap();
        let args = args_of(row["args"].as_str().unwrap());
        let cs = &row["csharp"];
        let got = evaluate_expression_decimal(expr, &args);

        if cs["ok"].as_bool().unwrap() {
            let expected = cs["value"].as_str().unwrap();
            match &got {
                Ok(value) => {
                    if value.to_string() != expected {
                        failures.push(format!("{expr:?}: C# `{expected}` vs Rust `{value}`"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{expr:?}: C# `{expected}` vs Rust 오류 `{err:?}`"))
                }
            }
        } else {
            let exception = cs["exception"].as_str().unwrap();
            let message = cs["message"].as_str().unwrap_or("");
            match &got {
                Ok(value) => failures.push(format!(
                    "{expr:?}: C# {exception} vs Rust `{value}` (오류여야 함)"
                )),
                Err(err) => {
                    if !matches_csharp_error(expr, exception, message, err) {
                        failures.push(format!(
                            "{expr:?}: C# {exception} ({message}) vs Rust `{err:?}`"
                        ));
                    }
                }
            }
        }
    }

    if !failures.is_empty() {
        panic!(
            "Calculator 파리티 실패 {}건:\n{}",
            failures.len(),
            failures.join("\n")
        );
    }
}

#[test]
fn fixture_covers_the_interesting_quirks() {
    let rows = fixture();
    let has = |expr: &str| rows.iter().any(|r| r["expr"] == expr);
    for expr in [
        "0.1+0.2",
        "1/3",
        "1/3*3",
        "1/7*7",
        "min(-1,-2)",
        "log0(2)",
        "log1(1)",
        ".5",
        "1))",
        "u(1,2)",
        "79228162514264337593543950335+1",
    ] {
        assert!(has(expr), "fixture 에 {expr:?} 케이스가 없다");
    }
}
