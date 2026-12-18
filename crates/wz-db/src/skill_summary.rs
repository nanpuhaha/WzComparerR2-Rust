//! Skill 설명 요약 파서 (`SummaryParser.GetSkillSummary`).
//!
//! SkillTooltip은 `String/Skill.img/<id>/desc`를 `SummaryParser`로 변환해
//! 색상 태그/속성 토큰/이스케이프를 처리한다. 이 클라이언트에는 스킬
//! `common`/`level` 수치가 없어 속성 resolver는 항상 실패하는 경로만
//! 구현한다. 즉 C#과 동일하게 미해결 `#prop#` 토큰은 제거되고, `#c`/`#$g`/
//! `#$x`/`#k`/`#fc`/`\n`/`\r`/`\c` 처리는 그대로 수행한다.

const C_START: &str = "#c";
const C_END: &str = "#";
const G_START: &str = "#$g";
const G_END: &str = "#";
const X_START: &str = "#$x";
const X_END: &str = "#";

fn is_property_start(c: char) -> bool {
    c == '_' || c.is_ascii_lowercase() || c.is_ascii_uppercase()
}

fn read_property_length(chars: &[char], start: usize) -> usize {
    if start >= chars.len() || !is_property_start(chars[start]) {
        return 0;
    }
    let mut end = start + 1;
    while end < chars.len() && (is_property_start(chars[end]) || chars[end].is_ascii_digit()) {
        end += 1;
    }
    end - start
}

fn try_read_skill_reference(chars: &[char], start: usize) -> Option<(usize, usize, String)> {
    if start + 1 >= chars.len() || chars[start + 1] != '[' {
        return None;
    }
    let id_start = start + 2;
    let mut cursor = id_start;
    while cursor < chars.len() && chars[cursor].is_ascii_digit() {
        cursor += 1;
    }
    if cursor == id_start || cursor >= chars.len() || chars[cursor] != ']' {
        return None;
    }
    let skill_id: usize = chars[id_start..cursor]
        .iter()
        .collect::<String>()
        .parse()
        .ok()?;
    let property_start = cursor + 1;
    let property_length = read_property_length(chars, property_start);
    if property_length == 0 {
        return None;
    }
    let property: String = chars[property_start..property_start + property_length]
        .iter()
        .collect();
    Some((property_start + property_length, skill_id, property))
}

fn strip_trailing_line_tokens(mut text: String) -> String {
    loop {
        if text.ends_with("\\r") || text.ends_with("\\n") {
            text.truncate(text.len() - 2);
        } else {
            break;
        }
    }
    text
}

/// `SummaryParser.GetSkillSummary` 옵션 (`SkillSummaryOptions`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SkillSummaryOptions {
    pub convert_cooltime_ms: bool,
    pub convert_per_m: bool,
    pub ignore_eval_error: bool,
    pub end_color_on_new_line: bool,
}

/// 해석된 스킬 속성 (`ResolvedSkillProperty`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedSkillProperty {
    pub expression: String,
    pub evaluation_level: Option<i32>,
}

/// 스킬 속성 리졸버 (`ISkillPropertyResolver`).
pub trait SkillPropertyResolver {
    fn resolve(
        &self,
        property_name: &str,
        skill_id: Option<i32>,
        skill_level: Option<i32>,
    ) -> Option<ResolvedSkillProperty>;
}

impl SkillPropertyResolver for std::collections::HashMap<String, String> {
    fn resolve(
        &self,
        property_name: &str,
        skill_id: Option<i32>,
        _skill_level: Option<i32>,
    ) -> Option<ResolvedSkillProperty> {
        if skill_id.is_some() {
            return None;
        }
        self.iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(property_name))
            .map(|(_, v)| ResolvedSkillProperty {
                expression: v.clone(),
                evaluation_level: None,
            })
    }
}

fn try_resolve_property(
    resolver: &dyn SkillPropertyResolver,
    property_name: &str,
    skill_id: Option<i32>,
    skill_level: Option<i32>,
) -> Option<(String, ResolvedSkillProperty)> {
    // prefix 길이 내림차순으로 매칭 (SummaryParser.TryResolveProperty)
    for len in (1..=property_name.len()).rev() {
        let candidate = &property_name[..len];
        if let Some(resolved) = resolver.resolve(candidate, skill_id, skill_level) {
            return Some((candidate.to_string(), resolved));
        }
        if candidate == "comboConAran" {
            if let Some(resolved) = resolver.resolve("aranComboCon", skill_id, skill_level) {
                return Some((candidate.to_string(), resolved));
            }
        }
    }
    None
}

fn append_property_value(
    out: &mut String,
    expression: &str,
    property_name: &str,
    level: i32,
    options: SkillSummaryOptions,
    apply_formatting: bool,
) {
    let args = [rust_decimal::Decimal::from(level)];
    match crate::calc::evaluate_expression_decimal(expression, &args) {
        Ok(val) => {
            if apply_formatting && options.convert_cooltime_ms && property_name == "cooltimeMS" {
                let f = val.to_string().parse::<f64>().unwrap_or(0.0) / 1000.0;
                out.push_str(&format!("{f:.2}"));
            } else if apply_formatting && options.convert_per_m && property_name.ends_with("PerM") {
                let f = val.to_string().parse::<f64>().unwrap_or(0.0) / 100.0;
                out.push_str(&format!("{f:.1}"));
            } else {
                out.push_str(&val.to_string());
            }
        }
        Err(_) => {
            if options.ignore_eval_error {
                out.push_str("NaN");
            }
        }
    }
}

/// `SummaryParser.GetSkillSummary`의 resolver 실패 경로를 옮긴다.
pub fn parse_skill_summary(text: &str, level: i32) -> String {
    struct NoResolver;
    impl SkillPropertyResolver for NoResolver {
        fn resolve(
            &self,
            _: &str,
            _: Option<i32>,
            _: Option<i32>,
        ) -> Option<ResolvedSkillProperty> {
            None
        }
    }
    parse_skill_summary_with_resolver(text, level, &NoResolver, SkillSummaryOptions::default())
}

/// `SummaryParser.GetSkillSummary(H, Level, ISkillPropertyResolver, ...)` 전체 구현.
pub fn parse_skill_summary_with_resolver(
    text: &str,
    level: i32,
    resolver: &dyn SkillPropertyResolver,
    options: SkillSummaryOptions,
) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut idx = 0usize;
    let mut begin_c = false;
    let mut begin_g = false;
    let mut begin_x = false;

    while idx < chars.len() {
        if chars[idx] == '#' {
            if let Some((ref_end, skill_id, ref_prop)) = try_read_skill_reference(&chars, idx) {
                if let Some((matched_prop, resolved)) =
                    try_resolve_property(resolver, &ref_prop, Some(skill_id as i32), None)
                {
                    append_property_value(
                        &mut out,
                        &resolved.expression,
                        &matched_prop,
                        resolved.evaluation_level.unwrap_or(level),
                        options,
                        true,
                    );
                    let consumed = ref_end - (ref_prop.len() - matched_prop.len());
                    idx = consumed;
                } else {
                    out.extend(&chars[idx..ref_end]);
                    idx = ref_end;
                }
                continue;
            }
            let len = read_property_length(&chars, idx + 1);
            if len > 0 {
                let key: String = chars[idx + 1..idx + 1 + len].iter().collect();
                if let Some((matched, resolved)) = try_resolve_property(resolver, &key, None, None)
                {
                    append_property_value(
                        &mut out,
                        &resolved.expression,
                        &matched,
                        resolved.evaluation_level.unwrap_or(level),
                        options,
                        true,
                    );
                    idx += matched.len() + 1;
                    continue;
                }
            }
            if idx + 1 < chars.len() && chars[idx + 1] == 'c' {
                begin_c = true;
                out.push_str(C_START);
                idx += 2;
            } else if idx + 1 < chars.len() && chars[idx + 1] == '$' {
                if idx + 2 < chars.len() && chars[idx + 2] == 'g' {
                    begin_g = true;
                    out.push_str(G_START);
                    idx += 3;
                } else if idx + 2 < chars.len() && chars[idx + 2] == 'x' {
                    begin_x = true;
                    out.push_str(X_START);
                    idx += 3;
                }
            } else if idx + 2 < chars.len() && chars[idx + 1] == 'f' && chars[idx + 2] == 'c' {
                if idx + 11 < chars.len() && chars[idx + 11] == '#' {
                    out.extend(&chars[idx..idx + 12]);
                    idx += 12;
                } else if idx + 13 < chars.len() && chars[idx + 13] == '#' {
                    out.extend(&chars[idx..idx + 14]);
                    idx += 14;
                } else {
                    idx += 1;
                }
            } else if idx + 1 < chars.len() && chars[idx + 1] == 'k' {
                out.push_str("#k");
                idx += 2;
            } else if begin_x {
                begin_x = false;
                out.push_str(X_END);
                idx += 1;
            } else if begin_g {
                begin_g = false;
                out.push_str(G_END);
                idx += 1;
            } else if begin_c {
                begin_c = false;
                out.push_str(C_END);
                idx += 1;
            } else if idx + 1 < chars.len() && len == 0 {
                begin_c = true;
                out.push_str(C_START);
                idx += 1;
            } else if len > 0 {
                let key: String = chars[idx + 1..idx + 1 + len].iter().collect();
                if key.chars().all(|c| c.is_ascii_digit()) {
                    out.push_str(&key);
                }
                idx += len + 1;
            } else {
                idx += 1;
            }
        } else if chars[idx] == '\\' {
            if idx + 1 < chars.len() {
                match chars[idx + 1] {
                    'c' => {}
                    'r' => out.push_str("\\r"),
                    'n' => {
                        if options.end_color_on_new_line {
                            if begin_c {
                                begin_c = false;
                                out.push_str(C_END);
                            }
                            if begin_g {
                                begin_g = false;
                                out.push_str(G_END);
                            }
                            if begin_x {
                                begin_x = false;
                                out.push_str(X_END);
                            }
                        }
                        out.push_str("\\n");
                    }
                    '\\' => out.push('\\'),
                    other => out.push(other),
                }
                idx += 2;
            } else {
                idx += 1;
            }
        } else {
            out.push(chars[idx]);
            idx += 1;
        }
    }
    strip_trailing_line_tokens(out.replace('\t', ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_unresolved_properties_and_handles_colors() {
        assert_eq!(
            parse_skill_summary("MP #mpCon 소비, #damage% 데미지", 1),
            "MP  소비, % 데미지"
        );
        assert_eq!(parse_skill_summary("#c강조#됩니다", 1), "#c강조#됩니다");
    }

    #[test]
    fn handles_escapes_and_trailing_newlines() {
        assert_eq!(parse_skill_summary("줄1\\n줄2\\r\\n", 1), "줄1\\n줄2");
        assert_eq!(parse_skill_summary("a\\cb\\\\c", 1), "ab\\c");
    }

    #[test]
    fn evaluates_local_and_referenced_skill_properties() {
        struct CrossResolver;
        impl SkillPropertyResolver for CrossResolver {
            fn resolve(
                &self,
                property_name: &str,
                skill_id: Option<i32>,
                _skill_level: Option<i32>,
            ) -> Option<ResolvedSkillProperty> {
                match (skill_id, property_name) {
                    (None, "mpCon") => Some(ResolvedSkillProperty {
                        expression: "10+2*x".into(),
                        evaluation_level: None,
                    }),
                    (Some(1001005), "damage") => Some(ResolvedSkillProperty {
                        expression: "100+5*x".into(),
                        evaluation_level: Some(10),
                    }),
                    (None, "cooltimeMS") => Some(ResolvedSkillProperty {
                        expression: "5500".into(),
                        evaluation_level: None,
                    }),
                    _ => None,
                }
            }
        }

        let opts = SkillSummaryOptions {
            convert_cooltime_ms: true,
            convert_per_m: true,
            ignore_eval_error: true,
            end_color_on_new_line: false,
        };
        let got = parse_skill_summary_with_resolver(
            "MP #mpCon 소비, #[1001005]damage% 데미지, 쿨 #cooltimeMS초",
            3,
            &CrossResolver,
            opts,
        );
        assert_eq!(got, "MP 16 소비, 150% 데미지, 쿨 5.50초");
    }
}
