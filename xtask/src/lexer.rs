//! Rust 소스에서 크레이트 경로 참조를 찾는다.
//!
//! 주석·문자열·문자 리터럴을 지우고 토큰으로 나눈 뒤 본다. 그래서
//!
//! * 설명 주석이나 오류 메시지 문자열 안의 크레이트 이름은 위반이 아니고,
//! * `use wz_render/* c */ as r;`, `r::wgpu /* c */ ::Device`, `use a::{wgpu as g};` 처럼
//!   주석·공백·use 트리로 쪼갠 경로도 잡힌다.

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Ident(String),
    PathSep,
    Punct(char),
}

/// `text` 가 `name` 크레이트를 경로로 참조하면 첫 줄 번호(1부터)를 돌려준다.
///
/// 참조로 보는 경우: `name ::…`, `…:: name`, `use` 문(`;`까지) 안의 `name`, `extern crate name`.
pub(crate) fn references_crate(text: &str, name: &str) -> Option<usize> {
    let tokens = tokenize(text);
    let mut in_use = false;
    for (index, (token, line)) in tokens.iter().enumerate() {
        match token {
            Token::Ident(ident) if ident == "use" => in_use = true,
            Token::Punct(';') => in_use = false,
            Token::Ident(ident) if ident == name => {
                let prev = index
                    .checked_sub(1)
                    .and_then(|i| tokens.get(i))
                    .map(|(t, _)| t);
                let prev2 = index
                    .checked_sub(2)
                    .and_then(|i| tokens.get(i))
                    .map(|(t, _)| t);
                let next = tokens.get(index + 1).map(|(t, _)| t);
                let is_path = prev == Some(&Token::PathSep) || next == Some(&Token::PathSep);
                let is_extern = matches!(prev, Some(Token::Ident(word)) if word == "crate")
                    && matches!(prev2, Some(Token::Ident(word)) if word == "extern");
                if is_path || in_use || is_extern {
                    return Some(*line);
                }
            }
            _ => {}
        }
    }
    None
}

/// 주석·문자열·문자 리터럴을 버리고 (토큰, 줄 번호) 열을 만든다.
fn tokenize(text: &str) -> Vec<(Token, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut line = 1usize;
    let mut i = 0usize;

    let at = |index: usize| chars.get(index).copied();

    while let Some(ch) = at(i) {
        match ch {
            '\n' => {
                line += 1;
                i += 1;
            }
            c if c.is_whitespace() => i += 1,
            '/' if at(i + 1) == Some('/') => {
                while at(i).is_some_and(|c| c != '\n') {
                    i += 1;
                }
            }
            '/' if at(i + 1) == Some('*') => {
                // 블록 주석은 중첩된다.
                let mut depth = 0usize;
                while let Some(c) = at(i) {
                    if c == '/' && at(i + 1) == Some('*') {
                        depth += 1;
                        i += 2;
                    } else if c == '*' && at(i + 1) == Some('/') {
                        depth -= 1;
                        i += 2;
                        if depth == 0 {
                            break;
                        }
                    } else {
                        if c == '\n' {
                            line += 1;
                        }
                        i += 1;
                    }
                }
            }
            '"' => i = skip_string(&chars, i + 1, &mut line),
            'r' | 'b' | 'c' if raw_string_start(&chars, i).is_some() => {
                if let Some((hashes, body_start)) = raw_string_start(&chars, i) {
                    i = skip_raw_string(&chars, body_start, hashes, &mut line);
                }
            }
            'b' | 'c' if at(i + 1) == Some('"') => i = skip_string(&chars, i + 2, &mut line),
            'b' if at(i + 1) == Some('\'') => i = skip_char_literal(&chars, i + 1),
            '\'' => {
                // 문자 리터럴(`'a'`, `'\n'`)과 라이프타임(`'a`)을 구분한다.
                if at(i + 1) == Some('\\') || at(i + 2) == Some('\'') {
                    i = skip_char_literal(&chars, i);
                } else {
                    i += 1;
                }
            }
            ':' if at(i + 1) == Some(':') => {
                tokens.push((Token::PathSep, line));
                i += 2;
            }
            c if c.is_alphanumeric() || c == '_' => {
                let start = i;
                while at(i).is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    i += 1;
                }
                let mut ident: String = chars[start..i].iter().collect();
                // `r#ident` 원시 식별자.
                if ident == "r" && at(i) == Some('#') {
                    let next = i + 1;
                    let mut end = next;
                    while at(end).is_some_and(|c| c.is_alphanumeric() || c == '_') {
                        end += 1;
                    }
                    if end > next {
                        ident = chars[next..end].iter().collect();
                        i = end;
                    }
                }
                tokens.push((Token::Ident(ident), line));
            }
            c => {
                tokens.push((Token::Punct(c), line));
                i += 1;
            }
        }
    }
    tokens
}

/// `"` 다음 위치에서 시작해 닫는 `"` 다음 위치를 돌려준다.
fn skip_string(chars: &[char], mut i: usize, line: &mut usize) -> usize {
    while let Some(&c) = chars.get(i) {
        match c {
            '\\' => i += 2,
            '"' => return i + 1,
            '\n' => {
                *line += 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    i
}

/// `r"`, `r#"`, `br#"`, `cr"` 의 시작이면 (`#` 개수, 본문 시작 위치).
fn raw_string_start(chars: &[char], i: usize) -> Option<(usize, usize)> {
    // 앞 글자가 식별자 글자면 `four"` 같은 식별자의 끝이지 리터럴 접두가 아니다.
    if i > 0
        && chars
            .get(i - 1)
            .is_some_and(|c| c.is_alphanumeric() || *c == '_')
    {
        return None;
    }
    let mut j = i;
    if matches!(chars.get(j), Some('b' | 'c')) {
        j += 1;
    }
    if chars.get(j) != Some(&'r') {
        return None;
    }
    j += 1;
    let mut hashes = 0usize;
    while chars.get(j) == Some(&'#') {
        hashes += 1;
        j += 1;
    }
    (chars.get(j) == Some(&'"')).then_some((hashes, j + 1))
}

fn skip_raw_string(chars: &[char], mut i: usize, hashes: usize, line: &mut usize) -> usize {
    while let Some(&c) = chars.get(i) {
        if c == '\n' {
            *line += 1;
        }
        if c == '"' && (1..=hashes).all(|k| chars.get(i + k) == Some(&'#')) {
            return i + 1 + hashes;
        }
        i += 1;
    }
    i
}

/// `'` 위치에서 시작해 닫는 `'` 다음 위치.
fn skip_char_literal(chars: &[char], i: usize) -> usize {
    let mut j = i + 1;
    while let Some(&c) = chars.get(j) {
        match c {
            '\\' => j += 2,
            '\'' => return j + 1,
            '\n' => return j,
            _ => j += 1,
        }
    }
    j
}

#[cfg(test)]
mod tests {
    use super::references_crate;

    // 이 파일 자신도 검사 대상이다. 테스트 입력은 문자열 안에만 있으므로 검사에 걸리지 않는다.
    const GPU: &str = "wgpu";

    #[test]
    fn finds_paths_use_trees_and_extern() {
        assert_eq!(references_crate("let d: wgpu::Device;", GPU), Some(1));
        assert_eq!(references_crate("\n\nx::wgpu::Device", GPU), Some(3));
        assert_eq!(references_crate("use a::{b, wgpu as g};", GPU), Some(1));
        assert_eq!(references_crate("extern crate wgpu;", GPU), Some(1));
        assert_eq!(references_crate("use wgpu;", GPU), Some(1));
    }

    #[test]
    fn sees_through_comments_and_whitespace() {
        assert_eq!(
            references_crate("use r/* c */::wgpu /* c */ as gpu;", GPU),
            Some(1)
        );
        assert_eq!(
            references_crate("r::wgpu\n  /* c */ ::Device", GPU),
            Some(1)
        );
        assert_eq!(
            references_crate("use wz_render/* c */ as r;", "wz_render"),
            Some(1)
        );
    }

    #[test]
    fn ignores_comments_strings_and_lookalikes() {
        assert_eq!(references_crate("// wgpu::Device", GPU), None);
        assert_eq!(
            references_crate("/* outer /* wgpu:: */ */ fn f() {}", GPU),
            None
        );
        assert_eq!(references_crate("let s = \"wgpu::Device\";", GPU), None);
        assert_eq!(
            references_crate("let s = r#\"wgpu::\"Device\"#;", GPU),
            None
        );
        assert_eq!(references_crate("let s = b\"wgpu::\";", GPU), None);
        assert_eq!(
            references_crate("let c = '\"'; let x = egui_wgpu::X;", GPU),
            None
        );
        assert_eq!(
            references_crate("fn f<'a>(x: &'a str) -> wgpu_like::X {}", GPU),
            None
        );
        assert_eq!(
            references_crate("let wgpu = 1; let y = wgpu + 1;", GPU),
            None
        );
    }

    #[test]
    fn use_statement_ends_at_semicolon() {
        assert_eq!(references_crate("use a::b; let wgpu = 1;", GPU), None);
    }
}
