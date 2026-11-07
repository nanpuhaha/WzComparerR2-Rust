//! 메이플스토리 스킬 수식 계산기 엔진 (`Calculator.cs` 포트).
//!
//! 원본 `WzComparerR2.Common/Calculator.cs` 대응.
//!
//! 원본은 `decimal`(System.Decimal, 28~29자리, banker's rounding)으로 계산한다.
//! f64로 계산하면 `0.1 + 0.2`가 `0.30000000000000004`가 되고 `1/3`의 반올림
//! 자리도 달라진다. 그래서 여기서는 `rust_decimal`로 원본과 같은 10진 연산을
//! 수행하고, **원본과 같은 shunting-yard 알고리즘**을 그대로 옮긴다:
//!
//! - `x`/`X`는 첫 번째 인자, `y`/`z`/`w`는 소문자만 인자로 인식
//! - 단항 연산자는 앞 토큰이 없거나 `(`/연산자일 때만 성립
//! - 함수 호출은 `ID` 뒤의 `(`를 Call로 표시하고 `CallStart`/`CallEnd`로 실행
//! - 식 끝의 불필요한 `)`는 무시(스킬 80003671/80003672/80003677 우회)
//! - 함수는 `u`(ceil), `d`(floor), `min`, `logN`만 존재(`max` 없음)
//! - `logN`은 `Math.Log(double, N)`을 `floor`한 뒤 decimal로 캐스팅

use rust_decimal::Decimal;
use std::str::FromStr;

/// 수식 평가 오류.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalcError {
    EmptyExpression,
    InvalidToken(String),
    MissingBracket,
    UndefinedIdentifier(String),
    EvaluationError(String),
    /// `decimal` 나눗셈의 0 나누기(원본 `DivideByZeroException`).
    DivisionByZero,
    /// 원본이 `NotSupportedException`을 던지는 경로(멤버 접근 `.`).
    Unsupported(String),
}

impl std::fmt::Display for CalcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyExpression => write!(f, "수식이 비어 있습니다"),
            Self::InvalidToken(tok) => write!(f, "유효하지 않은 토큰: {tok}"),
            Self::MissingBracket => write!(f, "괄호 쌍이 맞지 않습니다"),
            Self::UndefinedIdentifier(id) => write!(f, "정의되지 않은 식별자: {id}"),
            Self::EvaluationError(msg) => write!(f, "수식 평가 오류: {msg}"),
            Self::DivisionByZero => write!(f, "0으로 나눌 수 없습니다"),
            Self::Unsupported(what) => write!(f, "지원하지 않는 연산: {what}"),
        }
    }
}

impl std::error::Error for CalcError {}

/// 수학 표현식을 평가한다 (`Calculator.Parse` 대응).
///
/// 인자는 원본과 호환되도록 `f64`를 받지만, 내부 계산은 `decimal`이다.
/// 정확한 10진 인자가 필요하면 [`evaluate_expression_decimal`]을 쓴다.
pub fn evaluate_expression(expr: &str, args: &[f64]) -> Result<f64, CalcError> {
    let args: Vec<Decimal> = args
        .iter()
        .map(|v| {
            // `f64`의 최단 표현(예: `0.1`)을 10진수로 읽는다.
            Decimal::from_str(&v.to_string()).map_err(|_| {
                CalcError::EvaluationError(format!("인자를 decimal로 변환할 수 없습니다: {v}"))
            })
        })
        .collect::<Result<_, _>>()?;
    let value = evaluate_expression_decimal(expr, &args)?;
    value.to_string().parse::<f64>().map_err(|_| {
        CalcError::EvaluationError(format!("decimal 결과를 f64로 변환할 수 없습니다: {value}"))
    })
}

/// CLI/오라클 편의용: 쉼표로 구분된 10진 인자 텍스트를 받아 10진 결과 문자열을
/// 돌려준다. 인자가 비어 있으면 인자 없이 평가한다.
///
/// 결과를 문자열로 돌려주므로 호출자가 `decimal` 타입에 의존하지 않아도 된다.
pub fn evaluate_expression_text(expr: &str, args_text: &str) -> Result<String, CalcError> {
    let text = args_text.trim();
    let args: Vec<Decimal> = if text.is_empty() {
        Vec::new()
    } else {
        text.split(',')
            .map(|s| {
                let s = s.trim();
                Decimal::from_str(s).map_err(|_| {
                    CalcError::EvaluationError(format!("인자를 decimal로 변환할 수 없습니다: {s}"))
                })
            })
            .collect::<Result<_, _>>()?
    };
    Ok(evaluate_expression_decimal(expr, &args)?.to_string())
}

/// `decimal` 인자로 수식을 평가한다 (`Calculator.Parse(string, params decimal[])`).
pub fn evaluate_expression_decimal(expr: &str, args: &[Decimal]) -> Result<Decimal, CalcError> {
    let mut tokens = lexer(expr)?;
    let inst = suffix(&mut tokens)?;
    execute(&inst, args)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TokenType {
    Id,
    Number,
    BracketStart,
    BracketEnd,
    Dot,
    Operator,
    Comma,
    CallStart,
    CallEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tag {
    None,
    Call,
    Unary,
}

#[derive(Debug, Clone)]
struct Token {
    ty: TokenType,
    value: String,
    tag: Tag,
}

impl Token {
    fn new(ty: TokenType, value: impl Into<String>) -> Self {
        Self {
            ty,
            value: value.into(),
            tag: Tag::None,
        }
    }
}

fn lexer(expr: &str) -> Result<Vec<Token>, CalcError> {
    let chars: Vec<char> = expr.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '+' | '-' | '*' | '/' => tokens.push(Token::new(TokenType::Operator, c.to_string())),
            '.' => tokens.push(Token::new(TokenType::Dot, String::new())),
            '(' => tokens.push(Token::new(TokenType::BracketStart, String::new())),
            ')' => tokens.push(Token::new(TokenType::BracketEnd, String::new())),
            ',' => tokens.push(Token::new(TokenType::Comma, String::new())),
            // 원본은 공백과 `%`를 무시한다.
            ' ' | '%' => {}
            _ if c.is_ascii_digit() => {
                let begin = i;
                let mut dot = false;
                i += 1;
                while i < chars.len() {
                    if chars[i].is_ascii_digit() {
                        i += 1;
                    } else if chars[i] == '.' && !dot {
                        dot = true;
                        i += 1;
                    } else {
                        break;
                    }
                }
                let value: String = chars[begin..i].iter().collect();
                tokens.push(Token::new(TokenType::Number, value));
                // `i`는 이미 다음 토큰의 시작을 가리킨다.
                continue;
            }
            _ if c.is_alphabetic() => {
                let begin = i;
                i += 1;
                while i < chars.len() && chars[i].is_alphanumeric() {
                    i += 1;
                }
                let value: String = chars[begin..i].iter().collect();
                tokens.push(Token::new(TokenType::Id, value));
                continue;
            }
            _ if c.is_whitespace() => {}
            _ => return Err(CalcError::InvalidToken(c.to_string())),
        }
        i += 1;
    }
    Ok(tokens)
}

fn priority(token: &Token) -> i32 {
    if token.tag == Tag::Unary {
        return 4;
    }
    match token.value.as_str() {
        "+" | "-" => 1,
        "*" | "/" => 2,
        "." => 3,
        _ => 0,
    }
}

/// 중위 → 후위(shunting-yard). 원본 `Calculator.Suffix`의 동작을 그대로 옮긴다.
fn suffix(tokens: &mut [Token]) -> Result<Vec<Token>, CalcError> {
    let mut value = Vec::new();
    let mut stack: Vec<Token> = Vec::new();

    for i in 0..tokens.len() {
        let mut token = tokens[i].clone();
        match token.ty {
            TokenType::BracketStart => {
                stack.push(token);
                if tokens[i].tag == Tag::Call {
                    value.push(Token::new(TokenType::CallStart, String::new()));
                }
            }
            TokenType::BracketEnd => {
                let mut found = false;
                while let Some(t) = stack.pop() {
                    if t.ty != TokenType::BracketStart {
                        value.push(t);
                    } else {
                        if t.tag == Tag::Call {
                            value.push(Token::new(TokenType::CallEnd, String::new()));
                        }
                        found = true;
                        break;
                    }
                }
                // 식 끝의 불필요한 `)`는 무시한다(원본의 스킬 수식 우회).
                if !found && i != tokens.len() - 1 {
                    return Err(CalcError::MissingBracket);
                }
            }
            TokenType::Operator => {
                if i == 0
                    || tokens[i - 1].ty == TokenType::BracketStart
                    || tokens[i - 1].ty == TokenType::Operator
                {
                    token.tag = Tag::Unary;
                }
                // fallthrough: Dot과 같은 우선순위 처리
                while let Some(t) = stack.last() {
                    if priority(&token) > priority(t)
                        || (token.tag == Tag::Unary && t.tag == Tag::Unary)
                    {
                        break;
                    }
                    value.push(stack.pop().expect("stack is non-empty"));
                }
                stack.push(token);
            }
            TokenType::Dot => {
                while let Some(t) = stack.last() {
                    if priority(&token) > priority(t) {
                        break;
                    }
                    value.push(stack.pop().expect("stack is non-empty"));
                }
                stack.push(token);
            }
            TokenType::Id => {
                value.push(token);
                if i + 1 < tokens.len() && tokens[i + 1].ty == TokenType::BracketStart {
                    while let Some(t) = stack.last() {
                        if t.ty == TokenType::Dot {
                            value.push(stack.pop().expect("stack is non-empty"));
                        } else {
                            break;
                        }
                    }
                    tokens[i + 1].tag = Tag::Call;
                }
            }
            TokenType::Number => value.push(token),
            TokenType::Comma => {}
            TokenType::CallStart | TokenType::CallEnd => {}
        }
    }

    // 원본 `value.AddRange(stack)` — Stack 열거는 top → bottom.
    while let Some(t) = stack.pop() {
        value.push(t);
    }
    Ok(value)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Func {
    Ceil,
    Floor,
    Min,
    Log(i32),
}

#[derive(Debug, Clone, Copy)]
enum Val {
    Dec(Decimal),
    Marker,
    Func(Func),
}

fn lookup_var(name: &str, args: &[Decimal]) -> Option<Decimal> {
    match name {
        "x" | "X" => args.first().copied(),
        "y" => args.get(1).copied(),
        "z" => args.get(2).copied(),
        "w" => args.get(3).copied(),
        _ => None,
    }
}

fn lookup_func(name: &str) -> Option<Func> {
    match name {
        "u" => Some(Func::Ceil),
        "d" => Some(Func::Floor),
        "min" => Some(Func::Min),
        _ => {
            let digits = name.strip_prefix("log")?;
            if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            digits.parse::<i32>().ok().map(Func::Log)
        }
    }
}

fn pop_decimal(stack: &mut Vec<Val>) -> Result<Decimal, CalcError> {
    match stack.pop() {
        Some(Val::Dec(v)) => Ok(v),
        Some(_) => Err(CalcError::EvaluationError(
            "스택 최상단이 숫자가 아닙니다".to_string(),
        )),
        None => Err(CalcError::EvaluationError(
            "스택이 비어 있습니다".to_string(),
        )),
    }
}

fn invoke(func: Func, args: &[Val]) -> Result<Decimal, CalcError> {
    let mut values = Vec::with_capacity(args.len());
    for arg in args {
        match arg {
            Val::Dec(v) => values.push(*v),
            _ => {
                return Err(CalcError::EvaluationError(
                    "함수 인자가 숫자가 아닙니다".to_string(),
                ))
            }
        }
    }
    match func {
        Func::Ceil => {
            let [x] = values.as_slice() else {
                return Err(CalcError::EvaluationError(
                    "u()는 인자 1개가 필요합니다".to_string(),
                ));
            };
            Ok(x.ceil())
        }
        Func::Floor => {
            let [x] = values.as_slice() else {
                return Err(CalcError::EvaluationError(
                    "d()는 인자 1개가 필요합니다".to_string(),
                ));
            };
            Ok(x.floor())
        }
        Func::Min => {
            let [a, b] = values.as_slice() else {
                return Err(CalcError::EvaluationError(
                    "min()은 인자 2개가 필요합니다".to_string(),
                ));
            };
            Ok((*a).min(*b))
        }
        Func::Log(base) => {
            let [x] = values.as_slice() else {
                return Err(CalcError::EvaluationError(
                    "logN()은 인자 1개가 필요합니다".to_string(),
                ));
            };
            if *x <= Decimal::ZERO {
                return Ok(Decimal::ZERO);
            }
            let xf = x.to_string().parse::<f64>().map_err(|_| {
                CalcError::EvaluationError("log 인자를 f64로 변환할 수 없습니다".into())
            })?;
            // .NET `Math.Log(double, double)`의 특수 케이스를 그대로 옮긴다.
            // (`Calculator.cs`: `(decimal)Math.Floor(Math.Log(x, logBase))`)
            //
            //   base == 1                       → NaN (항상)
            //   base == 0 && x != 1             → NaN
            //   base == 0 && x == 1             → Log(1)/Log(0) = -0
            //   base == +Inf && x != 1          → NaN
            //
            // NaN/Inf 를 decimal 로 캐스팅하면 오버플로 예외가 난다
            // (원본은 DynamicInvoke 를 거쳐 TargetInvocationException 으로 감싼다).
            let new_base = f64::from(base);
            let logged =
                if new_base == 1.0 || (xf != 1.0 && (new_base == 0.0 || new_base.is_infinite())) {
                    f64::NAN
                } else {
                    xf.ln() / new_base.ln()
                };
            let floored = logged.floor();
            Decimal::from_str(&floored.to_string()).map_err(|_| {
                CalcError::EvaluationError(format!(
                    "log 결과를 decimal로 변환할 수 없습니다: {floored}"
                ))
            })
        }
    }
}

fn execute(inst: &[Token], args: &[Decimal]) -> Result<Decimal, CalcError> {
    let mut stack: Vec<Val> = Vec::new();

    for token in inst {
        match token.ty {
            TokenType::Number => {
                let value = Decimal::from_str(&token.value)
                    .map_err(|_| CalcError::InvalidToken(token.value.clone()))?;
                stack.push(Val::Dec(value));
            }
            TokenType::Id => {
                if let Some(value) = lookup_var(&token.value, args) {
                    stack.push(Val::Dec(value));
                } else if let Some(func) = lookup_func(&token.value) {
                    stack.push(Val::Func(func));
                } else {
                    return Err(CalcError::UndefinedIdentifier(token.value.clone()));
                }
            }
            TokenType::Operator => {
                if token.tag == Tag::Unary {
                    let d = pop_decimal(&mut stack)?;
                    match token.value.as_str() {
                        "+" => stack.push(Val::Dec(d)),
                        "-" => stack.push(Val::Dec(-d)),
                        _ => {
                            return Err(CalcError::EvaluationError(
                                "알 수 없는 단항 연산자".to_string(),
                            ))
                        }
                    }
                } else {
                    let d2 = pop_decimal(&mut stack)?;
                    let d1 = pop_decimal(&mut stack)?;
                    let computed = match token.value.as_str() {
                        "+" => d1.checked_add(d2),
                        "-" => d1.checked_sub(d2),
                        "*" => d1.checked_mul(d2),
                        "/" => {
                            if d2.is_zero() {
                                return Err(CalcError::DivisionByZero);
                            }
                            d1.checked_div(d2)
                        }
                        _ => {
                            return Err(CalcError::EvaluationError(
                                "알 수 없는 이항 연산자".to_string(),
                            ))
                        }
                    };
                    let value = computed.ok_or_else(|| {
                        CalcError::EvaluationError("decimal 연산이 넘쳤습니다".to_string())
                    })?;
                    stack.push(Val::Dec(value));
                }
            }
            TokenType::Dot => {
                return Err(CalcError::Unsupported("멤버 접근('.')".to_string()));
            }
            TokenType::CallStart => stack.push(Val::Marker),
            TokenType::CallEnd => {
                let mut params = Vec::new();
                loop {
                    match stack.pop() {
                        Some(Val::Marker) => break,
                        Some(v) => params.push(v),
                        None => {
                            return Err(CalcError::EvaluationError(
                                "함수 호출 시작 표시가 없습니다".to_string(),
                            ))
                        }
                    }
                }
                // pop은 역순이므로 원래 인자 순서로 되돌린다.
                params.reverse();
                let func = match stack.pop() {
                    Some(Val::Func(f)) => f,
                    _ => {
                        return Err(CalcError::EvaluationError(
                            "함수 참조가 없습니다".to_string(),
                        ))
                    }
                };
                stack.push(Val::Dec(invoke(func, &params)?));
            }
            TokenType::BracketStart | TokenType::BracketEnd | TokenType::Comma => {}
        }
    }

    match stack.pop() {
        None => Ok(Decimal::ZERO),
        Some(Val::Dec(value)) => Ok(value),
        Some(_) => Err(CalcError::EvaluationError(
            "스택 최상단이 숫자가 아닙니다".to_string(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    #[test]
    fn arithmetic_uses_decimal_semantics() {
        assert_eq!(
            evaluate_expression_decimal("0.1+0.2", &[]).unwrap(),
            d("0.3")
        );
        assert_eq!(evaluate_expression_decimal("0.1*3", &[]).unwrap(), d("0.3"));
        assert_eq!(
            evaluate_expression_decimal("1/3", &[]).unwrap().to_string(),
            "0.3333333333333333333333333333"
        );
        assert_eq!(
            evaluate_expression_decimal("1/3*3", &[])
                .unwrap()
                .to_string(),
            "0.9999999999999999999999999999"
        );
    }

    #[test]
    fn precedence_and_unary_match_csharp() {
        assert_eq!(evaluate_expression_decimal("1+2*3", &[]).unwrap(), d("7"));
        assert_eq!(evaluate_expression_decimal("(1+2)*3", &[]).unwrap(), d("9"));
        assert_eq!(evaluate_expression_decimal("--5", &[]).unwrap(), d("5"));
        assert_eq!(evaluate_expression_decimal("2*-3", &[]).unwrap(), d("-6"));
        assert_eq!(
            evaluate_expression_decimal("2/-3", &[]).unwrap(),
            d("-0.6666666666666666666666666667")
        );
    }

    #[test]
    fn variables_are_case_sensitive_except_upper_x() {
        let args = [d("20"), d("2"), d("3"), d("4")];
        assert_eq!(
            evaluate_expression_decimal("x*2+10", &args).unwrap(),
            d("50")
        );
        assert_eq!(evaluate_expression_decimal("X*2", &args).unwrap(), d("40"));
        assert_eq!(evaluate_expression_decimal("y+z+w", &args).unwrap(), d("9"));
        assert_eq!(
            evaluate_expression_decimal("Y+1", &args),
            Err(CalcError::UndefinedIdentifier("Y".to_string()))
        );
    }

    #[test]
    fn functions_match_csharp() {
        let args = [d("20")];
        assert_eq!(
            evaluate_expression_decimal("u(x/3)", &args).unwrap(),
            d("7")
        );
        assert_eq!(
            evaluate_expression_decimal("d(x/3)", &args).unwrap(),
            d("6")
        );
        assert_eq!(
            evaluate_expression_decimal("min(x,15)", &args).unwrap(),
            d("15")
        );
        assert_eq!(
            evaluate_expression_decimal("log10(100)", &[]).unwrap(),
            d("2")
        );
        assert_eq!(evaluate_expression_decimal("log2(8)", &[]).unwrap(), d("3"));
        // `Math.Log(1000, 10)`는 2.9999999999999996이라 floor가 2다.
        assert_eq!(
            evaluate_expression_decimal("log10(1000)", &[]).unwrap(),
            d("2")
        );
        assert_eq!(
            evaluate_expression_decimal("max(1,2)", &[]),
            Err(CalcError::UndefinedIdentifier("max".to_string()))
        );
    }

    #[test]
    fn malformed_input_matches_csharp_quirks() {
        assert_eq!(evaluate_expression_decimal("1)", &[]).unwrap(), d("1"));
        assert_eq!(evaluate_expression_decimal("(1))", &[]).unwrap(), d("1"));
        assert_eq!(evaluate_expression_decimal("(1", &[]).unwrap(), d("1"));
        assert_eq!(evaluate_expression_decimal("", &[]).unwrap(), d("0"));
        assert_eq!(evaluate_expression_decimal("   ", &[]).unwrap(), d("0"));
        assert_eq!(evaluate_expression_decimal("()", &[]).unwrap(), d("0"));
        assert_eq!(evaluate_expression_decimal("5%", &[]).unwrap(), d("5"));
        assert_eq!(evaluate_expression_decimal("1,2", &[]).unwrap(), d("2"));
        assert_eq!(
            evaluate_expression_decimal("1))", &[]),
            Err(CalcError::MissingBracket)
        );
        assert_eq!(
            evaluate_expression_decimal(".5", &[]),
            Err(CalcError::Unsupported("멤버 접근('.')".to_string()))
        );
    }

    #[test]
    fn division_and_overflow_are_errors() {
        assert_eq!(
            evaluate_expression_decimal("1/0", &[]),
            Err(CalcError::DivisionByZero)
        );
        assert_eq!(
            evaluate_expression_decimal("1/(2-2)", &[]),
            Err(CalcError::DivisionByZero)
        );
        assert_eq!(
            evaluate_expression_decimal("79228162514264337593543950335+1", &[]),
            Err(CalcError::EvaluationError(
                "decimal 연산이 넘쳤습니다".to_string()
            ))
        );
        assert_eq!(
            evaluate_expression_decimal("1234567890123456789*9876543210987654321", &[]),
            Err(CalcError::EvaluationError(
                "decimal 연산이 넘쳤습니다".to_string()
            ))
        );
    }

    #[test]
    fn f64_wrapper_still_works() {
        assert_eq!(evaluate_expression("1 + 2 * 3", &[]).unwrap(), 7.0);
        assert_eq!(evaluate_expression("x * 2 + 10", &[20.0]).unwrap(), 50.0);
        assert_eq!(evaluate_expression("u(x / 3)", &[20.0]).unwrap(), 7.0);
    }
}
