//! MapleStory skill formula expression evaluator and template formatter.
//!
//! Compatible with C# WzComparerR2 formula expressions (e.g. `x*u(slv/2)`, `d(slv/3)`),
//! arithmetic operators, functions (`u`, `d`, `round`, `sqr`, `min`, `max`), implicit multiplication,
//! and tooltip description template tag substitution (`#h1#`, `#damage#%`, `#time#`, etc.).

use std::collections::HashMap;
use std::fmt;

/// Errors that can occur during formula evaluation.
#[derive(Debug, Clone, PartialEq)]
pub enum FormulaError {
    UnexpectedToken { pos: usize, found: char },
    UnexpectedEof,
    UnmatchedParen { pos: usize },
    UnknownVariable(String),
    UnknownFunction(String),
    DivisionByZero,
    EmptyExpression,
}

impl fmt::Display for FormulaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedToken { pos, found } => {
                write!(f, "Unexpected token '{found}' at position {pos}")
            }
            Self::UnexpectedEof => write!(f, "Unexpected end of expression"),
            Self::UnmatchedParen { pos } => write!(f, "Unmatched parenthesis at position {pos}"),
            Self::UnknownVariable(var) => write!(f, "Unknown formula variable: {var}"),
            Self::UnknownFunction(func) => write!(f, "Unknown formula function: {func}"),
            Self::DivisionByZero => write!(f, "Division by zero in formula"),
            Self::EmptyExpression => write!(f, "Empty formula expression"),
        }
    }
}

impl std::error::Error for FormulaError {}

/// Token types recognized by the formula tokenizer.
#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
    Comma,
}

/// Tokenizer that splits a formula string into a stream of tokens.
struct Tokenizer<'a> {
    chars: std::iter::Peekable<std::str::CharIndices<'a>>,
}

impl<'a> Tokenizer<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            chars: input.char_indices().peekable(),
        }
    }

    fn tokenize(&mut self) -> Result<Vec<(usize, Token)>, FormulaError> {
        let mut tokens = Vec::new();

        while let Some(&(pos, ch)) = self.chars.peek() {
            if ch.is_whitespace() {
                self.chars.next();
                continue;
            }

            match ch {
                '+' => {
                    self.chars.next();
                    tokens.push((pos, Token::Plus));
                }
                '-' => {
                    self.chars.next();
                    tokens.push((pos, Token::Minus));
                }
                '*' => {
                    self.chars.next();
                    tokens.push((pos, Token::Star));
                }
                '/' => {
                    self.chars.next();
                    tokens.push((pos, Token::Slash));
                }
                '%' => {
                    self.chars.next();
                    tokens.push((pos, Token::Percent));
                }
                '^' => {
                    self.chars.next();
                    tokens.push((pos, Token::Caret));
                }
                '(' => {
                    self.chars.next();
                    tokens.push((pos, Token::LParen));
                }
                ')' => {
                    self.chars.next();
                    tokens.push((pos, Token::RParen));
                }
                ',' => {
                    self.chars.next();
                    tokens.push((pos, Token::Comma));
                }
                '0'..='9' | '.' => {
                    let num = self.read_number()?;
                    tokens.push((pos, Token::Number(num)));
                }
                'a'..='z' | 'A'..='Z' | '_' => {
                    let ident = self.read_ident();
                    tokens.push((pos, Token::Ident(ident)));
                }
                _ => {
                    return Err(FormulaError::UnexpectedToken { pos, found: ch });
                }
            }
        }

        // Implicit multiplication expansion: e.g. Number Ident -> Number * Ident
        // e.g. 2slv -> 2 * slv, x(slv) -> x * (slv) if x is not a function
        let tokens = Self::expand_implicit_multiplication(tokens);

        Ok(tokens)
    }

    fn read_number(&mut self) -> Result<f64, FormulaError> {
        let mut num_str = String::new();
        let mut has_dot = false;

        while let Some(&(_, ch)) = self.chars.peek() {
            if ch.is_ascii_digit() {
                num_str.push(ch);
                self.chars.next();
            } else if ch == '.' && !has_dot {
                has_dot = true;
                num_str.push(ch);
                self.chars.next();
            } else {
                break;
            }
        }

        num_str
            .parse::<f64>()
            .map_err(|_| FormulaError::UnexpectedEof)
    }

    fn read_ident(&mut self) -> String {
        let mut ident = String::new();
        while let Some(&(_, ch)) = self.chars.peek() {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                ident.push(ch);
                self.chars.next();
            } else {
                break;
            }
        }
        ident
    }

    fn expand_implicit_multiplication(tokens: Vec<(usize, Token)>) -> Vec<(usize, Token)> {
        let mut expanded = Vec::with_capacity(tokens.len() * 2);

        for (i, item) in tokens.iter().enumerate() {
            expanded.push(item.clone());

            if i + 1 < tokens.len() {
                let curr = &item.1;
                let next = &tokens[i + 1].1;
                let next_pos = tokens[i + 1].0;

                let needs_mul = match (curr, next) {
                    // 2slv -> 2 * slv
                    (Token::Number(_), Token::Ident(_)) => true,
                    // 2(...) -> 2 * (...)
                    (Token::Number(_), Token::LParen) => true,
                    // (...) (...) -> (...) * (...)
                    (Token::RParen, Token::LParen) => true,
                    // (...) ident -> (...) * ident
                    (Token::RParen, Token::Ident(_)) => true,
                    // ident ident (when first ident is not a known 1-arg function)
                    (Token::Ident(name), Token::Ident(_)) if !Self::is_function_name(name) => true,
                    // ident (...) when ident is not a function name -> x*(...)
                    (Token::Ident(name), Token::LParen) if !Self::is_function_name(name) => true,
                    _ => false,
                };

                if needs_mul {
                    expanded.push((next_pos, Token::Star));
                }
            }
        }

        expanded
    }

    fn is_function_name(name: &str) -> bool {
        matches!(
            name.to_ascii_lowercase().as_str(),
            "u" | "d" | "round" | "r" | "sqr" | "sqrt" | "min" | "max" | "floor" | "ceil" | "abs"
        )
    }
}

/// Recursive descent parser that parses and evaluates formula tokens.
struct Parser<'a> {
    tokens: Vec<(usize, Token)>,
    pos: usize,
    slv: u32,
    variables: &'a HashMap<String, f64>,
}

impl<'a> Parser<'a> {
    fn new(tokens: Vec<(usize, Token)>, slv: u32, variables: &'a HashMap<String, f64>) -> Self {
        Self {
            tokens,
            pos: 0,
            slv,
            variables,
        }
    }

    fn parse_expression(&mut self) -> Result<f64, FormulaError> {
        self.parse_addition()
    }

    fn parse_addition(&mut self) -> Result<f64, FormulaError> {
        let mut left = self.parse_multiplication()?;

        while let Some((_, token)) = self.peek() {
            match token {
                Token::Plus => {
                    self.consume();
                    let right = self.parse_multiplication()?;
                    left += right;
                }
                Token::Minus => {
                    self.consume();
                    let right = self.parse_multiplication()?;
                    left -= right;
                }
                _ => break,
            }
        }

        Ok(left)
    }

    fn parse_multiplication(&mut self) -> Result<f64, FormulaError> {
        let mut left = self.parse_power()?;

        while let Some((_, token)) = self.peek() {
            match token {
                Token::Star => {
                    self.consume();
                    let right = self.parse_power()?;
                    left *= right;
                }
                Token::Slash => {
                    self.consume();
                    let right = self.parse_power()?;
                    if right == 0.0 {
                        // MapleStory / WzComparerR2 safe division: return 0.0 on div by zero
                        left = 0.0;
                    } else {
                        left /= right;
                    }
                }
                Token::Percent => {
                    self.consume();
                    let right = self.parse_power()?;
                    if right != 0.0 {
                        left %= right;
                    } else {
                        left = 0.0;
                    }
                }
                _ => break,
            }
        }

        Ok(left)
    }

    fn parse_power(&mut self) -> Result<f64, FormulaError> {
        let left = self.parse_unary()?;

        if let Some((_, Token::Caret)) = self.peek() {
            self.consume();
            let right = self.parse_power()?;
            return Ok(left.powf(right));
        }

        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<f64, FormulaError> {
        if let Some((_, Token::Minus)) = self.peek() {
            self.consume();
            let val = self.parse_unary()?;
            return Ok(-val);
        }
        if let Some((_, Token::Plus)) = self.peek() {
            self.consume();
            return self.parse_unary();
        }

        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<f64, FormulaError> {
        let (pos, token) = self.peek().ok_or(FormulaError::UnexpectedEof)?;
        let pos = *pos;

        match token.clone() {
            Token::Number(n) => {
                self.consume();
                Ok(n)
            }
            Token::LParen => {
                self.consume();
                let val = self.parse_expression()?;
                match self.peek() {
                    Some((_, Token::RParen)) => {
                        self.consume();
                        Ok(val)
                    }
                    _ => Err(FormulaError::UnmatchedParen { pos }),
                }
            }
            Token::Ident(name) => {
                self.consume();
                if let Some((_, Token::LParen)) = self.peek() {
                    // Function call: u(...), d(...), min(...), max(...)
                    self.consume();
                    self.evaluate_function(&name, pos)
                } else {
                    // Variable lookup
                    self.resolve_variable(&name)
                }
            }
            _ => Err(FormulaError::UnexpectedToken { pos, found: '?' }),
        }
    }

    fn evaluate_function(&mut self, name: &str, pos: usize) -> Result<f64, FormulaError> {
        let arg1 = self.parse_expression()?;

        let mut args = vec![arg1];
        while let Some((_, Token::Comma)) = self.peek() {
            self.consume();
            args.push(self.parse_expression()?);
        }

        match self.peek() {
            Some((_, Token::RParen)) => self.consume(),
            _ => return Err(FormulaError::UnmatchedParen { pos }),
        };

        match name.to_ascii_lowercase().as_str() {
            // Ceiling (u = up)
            "u" | "ceil" => Ok(args[0].ceil()),
            // Floor (d = down)
            "d" | "floor" => Ok(args[0].floor()),
            // Round
            "round" | "r" => Ok(args[0].round()),
            // Square root or square
            "sqr" | "sqrt" => {
                if args[0] >= 0.0 {
                    Ok(args[0].sqrt())
                } else {
                    Ok(0.0)
                }
            }
            // Absolute value
            "abs" => Ok(args[0].abs()),
            // Min
            "min" => {
                if args.len() >= 2 {
                    Ok(args[0].min(args[1]))
                } else {
                    Ok(args[0])
                }
            }
            // Max
            "max" => {
                if args.len() >= 2 {
                    Ok(args[0].max(args[1]))
                } else {
                    Ok(args[0])
                }
            }
            _ => Err(FormulaError::UnknownFunction(name.to_string())),
        }
    }

    fn resolve_variable(&self, name: &str) -> Result<f64, FormulaError> {
        let lower = name.to_ascii_lowercase();
        if lower == "slv" {
            return Ok(self.slv as f64);
        }

        if let Some(&val) = self.variables.get(name) {
            return Ok(val);
        }
        if let Some(&val) = self.variables.get(&lower) {
            return Ok(val);
        }

        // Return 0.0 for unknown variables (robustness for WZ formulas)
        Ok(0.0)
    }

    fn peek(&self) -> Option<&(usize, Token)> {
        self.tokens.get(self.pos)
    }

    fn consume(&mut self) {
        if self.pos < self.tokens.len() {
            self.pos += 1;
        }
    }
}

/// Skill formula evaluator compatible with C# WzComparerR2.
#[derive(Debug, Default, Clone)]
pub struct SkillFormulaEvaluator;

impl SkillFormulaEvaluator {
    /// Create a new formula evaluator instance.
    pub fn new() -> Self {
        Self
    }

    /// Evaluate an arithmetic formula string given a skill level `slv` and variable context.
    ///
    /// Examples:
    /// - `"x*u(slv/2)"` with `slv=5, x=10` -> `10 * ceil(2.5) = 30.0`
    /// - `"d(slv/3)"` with `slv=5` -> `floor(5/3) = 1.0`
    /// - `"10+2*slv"` with `slv=10` -> `30.0`
    pub fn eval(
        &self,
        expr: &str,
        slv: u32,
        variables: &HashMap<String, f64>,
    ) -> Result<f64, FormulaError> {
        let trimmed = expr.trim();
        if trimmed.is_empty() {
            return Err(FormulaError::EmptyExpression);
        }

        let mut tokenizer = Tokenizer::new(trimmed);
        let tokens = tokenizer.tokenize()?;
        if tokens.is_empty() {
            return Err(FormulaError::EmptyExpression);
        }

        let mut parser = Parser::new(tokens, slv, variables);
        parser.parse_expression()
    }

    /// Evaluate a formula string to an integer (`i64`), rounding to nearest.
    pub fn eval_int(
        &self,
        expr: &str,
        slv: u32,
        variables: &HashMap<String, f64>,
    ) -> Result<i64, FormulaError> {
        let val = self.eval(expr, slv, variables)?;
        Ok(val.round() as i64)
    }

    /// Format a skill description template string with dynamic formula values and tag substitutions.
    ///
    /// Supports:
    /// - `#h1#` header/highlight tag unwrapping
    /// - `#damage#%` or `#damage%` formula replacement
    /// - `#param#` or `#param` token substitution
    /// - Variable lookups and formula evaluations
    pub fn format_description(
        &self,
        template: &str,
        slv: u32,
        formulas: &HashMap<String, String>,
        variables: &HashMap<String, f64>,
    ) -> String {
        let mut result = template.to_string();

        // 1. Process `#h1#` tags: in WzComparerR2, `#h1#` is a section header marker.
        // If closed like `#h1#Title#`, we preserve Title. If solitary `#h1#`, remove or space.
        result = result.replace("#h1#", "");

        // 2. Pre-evaluate formulas for this skill level
        let mut evaluated_values: HashMap<String, String> = HashMap::new();

        // Insert direct variables
        for (k, &v) in variables {
            let int_val = v.round() as i64;
            evaluated_values.insert(k.clone(), int_val.to_string());
        }

        // Evaluate formula expressions
        for (prop_name, expr) in formulas {
            if let Ok(num) = self.eval_int(expr, slv, variables) {
                evaluated_values.insert(prop_name.clone(), num.to_string());
            }
        }

        // 3. Replace `#param#%` patterns first (e.g. `#damage#%` -> `150%`)
        for (name, val) in &evaluated_values {
            let token_pct_hash = format!("#{name}#%");
            let token_pct = format!("#{name}%");
            let token_hash = format!("#{name}#");
            let token_plain = format!("#{name}");

            if result.contains(&token_pct_hash) {
                result = result.replace(&token_pct_hash, &format!("{val}%"));
            }
            if result.contains(&token_pct) {
                result = result.replace(&token_pct, &format!("{val}%"));
            }
            if result.contains(&token_hash) {
                result = result.replace(&token_hash, val);
            }
            if result.contains(&token_plain) {
                result = result.replace(&token_plain, val);
            }
        }

        // Also clean up any lingering empty trailing hash marks (like `#c#`)
        result = result.replace("#c#", "");

        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_eval_basic_arithmetic() {
        let eval = SkillFormulaEvaluator::new();
        let vars = HashMap::new();

        assert_eq!(eval.eval("10 + 20", 1, &vars).unwrap(), 30.0);
        assert_eq!(eval.eval("5 * 4 - 3", 1, &vars).unwrap(), 17.0);
        assert_eq!(eval.eval("2 ^ 3", 1, &vars).unwrap(), 8.0);
        assert_eq!(eval.eval("-5 + 10", 1, &vars).unwrap(), 5.0);
    }

    #[test]
    fn test_eval_slv_and_functions() {
        let eval = SkillFormulaEvaluator::new();
        let mut vars = HashMap::new();
        vars.insert("x".to_string(), 10.0);

        // x * u(slv / 2) with slv = 5 -> 10 * ceil(2.5) = 10 * 3 = 30
        assert_eq!(eval.eval("x*u(slv/2)", 5, &vars).unwrap(), 30.0);

        // d(slv / 3) with slv = 5 -> floor(5 / 3) = 1
        assert_eq!(eval.eval("d(slv/3)", 5, &vars).unwrap(), 1.0);

        // d(slv / 3) with slv = 6 -> floor(6 / 3) = 2
        assert_eq!(eval.eval("d(slv/3)", 6, &vars).unwrap(), 2.0);

        // round
        assert_eq!(eval.eval("round(slv / 2)", 5, &vars).unwrap(), 3.0);
    }

    #[test]
    fn test_eval_implicit_multiplication() {
        let eval = SkillFormulaEvaluator::new();
        let mut vars = HashMap::new();
        vars.insert("x".to_string(), 4.0);

        // 2slv -> 2 * slv
        assert_eq!(eval.eval("2slv", 10, &vars).unwrap(), 20.0);

        // x u(slv/2) -> x * u(slv/2)
        assert_eq!(eval.eval("x u(slv/2)", 3, &vars).unwrap(), 8.0);
    }

    #[test]
    fn test_format_description_template() {
        let eval = SkillFormulaEvaluator::new();
        let mut formulas = HashMap::new();
        formulas.insert("damage".to_string(), "100+10*slv".to_string());
        formulas.insert("mpCon".to_string(), "10+d(slv/2)".to_string());
        formulas.insert("mobCount".to_string(), "4+u(slv/5)".to_string());

        let mut vars = HashMap::new();
        vars.insert("attackCount".to_string(), 4.0);

        let template =
            "#h1#MP #mpCon 소비, #mobCount명의 적에게 #damage#% 데미지로 #attackCount번 공격";
        let formatted = eval.format_description(template, 5, &formulas, &vars);

        // slv=5:
        // damage = 100 + 50 = 150 -> 150%
        // mpCon = 10 + floor(2.5) = 12
        // mobCount = 4 + ceil(1) = 5
        // attackCount = 4
        assert_eq!(formatted, "MP 12 소비, 5명의 적에게 150% 데미지로 4번 공격");
    }

    #[test]
    fn test_eval_division_by_zero_safety() {
        let eval = SkillFormulaEvaluator::new();
        let mut vars = HashMap::new();
        vars.insert("x".to_string(), 5.0);

        // MapleStory / WzComparerR2 safe division specification:
        // Returns 0.0 on division or modulo by zero rather than crashing or failing with error.
        let res = eval.eval("100 / 0", 1, &vars).unwrap();
        assert_eq!(res, 0.0);

        // Variable subtraction resulting in zero
        let res2 = eval.eval("100 / (x - 5)", 1, &vars).unwrap();
        assert_eq!(res2, 0.0);

        // Modulo by zero safe handling
        let res3 = eval.eval("100 % 0", 1, &vars).unwrap();
        assert_eq!(res3, 0.0);
    }

    #[test]
    fn test_eval_deeply_nested_and_operator_precedence() {
        let eval = SkillFormulaEvaluator::new();
        let mut vars = HashMap::new();
        vars.insert("x".to_string(), 10.0);
        vars.insert("y".to_string(), 2.0);

        // Precedence: * and / before + and -
        assert_eq!(eval.eval("2 + 3 * 4", 1, &vars).unwrap(), 14.0);
        assert_eq!(eval.eval("(2 + 3) * 4", 1, &vars).unwrap(), 20.0);

        // Power operator (right-associative)
        assert_eq!(eval.eval("2 ^ 3 ^ 2", 1, &vars).unwrap(), 512.0);

        // Deeply nested floor and ceiling: u(d(x / 4) + slv * y)
        // x = 10 -> x / 4 = 2.5 -> d(2.5) = 2.0
        // slv = 3, y = 2 -> 3 * 2 = 6.0
        // 2.0 + 6.0 = 8.0 -> u(8.0) = 8.0
        assert_eq!(eval.eval("u(d(x / 4) + slv * y)", 3, &vars).unwrap(), 8.0);

        // Fractional float rounding
        assert_eq!(eval.eval_int("10.4", 1, &vars).unwrap(), 10);
        assert_eq!(eval.eval_int("10.5", 1, &vars).unwrap(), 11);
        assert_eq!(eval.eval_int("10.6", 1, &vars).unwrap(), 11);
    }

    #[test]
    fn test_eval_malformed_syntax_zero_panic_guarantee() {
        let eval = SkillFormulaEvaluator::new();
        let vars = HashMap::new();

        let malicious_inputs = [
            "",
            "   ",
            "(",
            ")",
            "((((((",
            "1 + * 2",
            "///",
            "u(",
            "d(slv /",
            "unknown_func(1, 2, 3)",
            "10 + (20 * 3",
            ")+-(*&^%$#@",
            "한글수식 * 2",
            "99999999999999999999999999999999999999999999999999999999999999999999999999999999",
        ];

        for input in malicious_inputs {
            let res = eval.eval(input, 1, &vars);
            // Must return Ok or Err, NEVER PANIC
            assert!(
                res.is_err() || res.is_ok(),
                "Evaluation of '{input}' crashed or behaved unexpectedly"
            );
        }
    }

    #[test]
    fn test_format_description_complex_tags_and_edge_cases() {
        let eval = SkillFormulaEvaluator::new();
        let mut formulas = HashMap::new();
        formulas.insert("damage".to_string(), "250+15*slv".to_string());
        formulas.insert("prop".to_string(), "50+u(slv/2)".to_string());
        formulas.insert("cooltime".to_string(), "120-2*slv".to_string());

        let vars = HashMap::new();

        // 1. Unclosed tags should remain preserved as literal text rather than crashing
        let unclosed = "MP #damage 소비하고 #prop 미완성 태그";
        let res_unclosed = eval.format_description(unclosed, 10, &formulas, &vars);
        assert_eq!(res_unclosed, "MP 400 소비하고 55 미완성 태그");

        // 2. Trailing percent variations (#damage#% and #damage%)
        let template_pct = "#damage#% 및 #damage% 추가 데미지";
        let res_pct = eval.format_description(template_pct, 10, &formulas, &vars);
        assert_eq!(res_pct, "400% 및 400% 추가 데미지");

        // 3. Color tags (#c...#) stripping or retention
        let template_color = "#c#스킬 사용 시 #damage#% 공격#";
        let res_color = eval.format_description(template_color, 10, &formulas, &vars);
        assert!(res_color.contains("400% 공격"));
    }
}
