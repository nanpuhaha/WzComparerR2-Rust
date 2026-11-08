//! 도움말 툴팁 — 원본 `WzComparerR2.Common/CharaSim/TooltipHelp.cs` 와
//! `WzComparerR2/CharaSimControl/HelpTooltipRender.cs` 의 텍스트 부분.
//!
//! # 로딩 경로
//!
//! `TooltipHelp` 는 코드로 직접 만들 수도 있지만(`QuestTooltipRenderer` 의
//! 보상 줄), WZ 에서 오는 주 경로는 **`String/ToolTipHelp.img`** 다.
//!
//! - `AfrmStat` — `Game/UIWnd/Stat`, `Game/UIWnd/StatDetail`
//!   (`AfrmStat.cs:433`, `:448`)
//! - `MapData` — `PortalTooltip/<mapId>`, `Mapobject/<mapId>`
//!   (`MapData.cs:394`, `:517`)
//!
//! 두 경로 모두 각 항목 서브노드의 `lt`/`rb`(Vector), `Title`/`Desc`(String)
//! 을 읽는다. 여기서는 특정 경로에 묶이지 않도록 "자식들이 모두 오브젝트이고
//! 그중 하나 이상이 `Title`/`Desc` 를 가진 노드"를 **그룹**으로 본다.
//! `Game/UIWnd/Stat` 처럼 번호 매긴 목록이 그룹이 되고,
//! `Game/Button/Shop` 처럼 단일 항목은 [`TooltipHelp::from_node`] 로 읽는다.
//!
//! # `string.Format(Desc, 0)`
//!
//! `HelpTooltipRender` 는 `string.Format(Pair.Desc, 0)` 을 그린다. 즉
//! `{0}` 은 정수 0 으로 치환되고 `{{`/`}}` 는 각각 `{`/`}` 가 된다.
//! [`format_desc`] 가 그 규칙을 옮겼다. 이 데이터에는 중괄호가 없어 실제
//! 치환은 일어나지 않지만, 합성 fixture 로 규칙을 고정한다.
//!
//! `FlexibleWidth` 는 WZ 에서 오지 않는다 — 코드 생성 항목만 true 다
//! (`TooltipHelp.cs:15`, 유일한 사용처는 `QuestTooltipRenderer` 의
//! 경험치/메소 보상 줄). 폭 계산은 GDI `TextRenderer.MeasureText` 라
//! 여기서는 플래그만 모델링하고 픽셀 폭은 다루지 않는다.

use std::fmt;

use serde::{Deserialize, Serialize};

use wz_core::image::{ImageValue, Node};

/// 원본 `TooltipHelp`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TooltipHelp {
    pub title: Option<String>,
    pub desc: Option<String>,
    /// 원본 `FlexibleWidth`. WZ 로더는 항상 false.
    pub flexible_width: bool,
}

impl TooltipHelp {
    pub fn new(title: Option<String>, desc: Option<String>) -> Self {
        Self {
            title,
            desc,
            flexible_width: false,
        }
    }

    pub fn with_flexible_width(
        title: Option<String>,
        desc: Option<String>,
        flexible_width: bool,
    ) -> Self {
        Self {
            title,
            desc,
            flexible_width,
        }
    }

    /// 원본 `TooltipHelp.Empty` — 제목이나 설명 중 하나라도 비면 true.
    pub fn is_empty(&self) -> bool {
        self.title.as_deref().is_none_or(str::is_empty)
            || self.desc.as_deref().is_none_or(str::is_empty)
    }

    /// `Title`/`Desc` 를 읽는다(`GetValueEx<string>(null)`).
    pub fn from_node(node: &Node) -> Self {
        Self {
            title: text_child(node, "Title"),
            desc: text_child(node, "Desc"),
            flexible_width: false,
        }
    }

    /// `HelpTooltipRender.RenderHelp` 가 실제로 그리는 텍스트.
    ///
    /// 제목/설명이 비어 있으면 그리지 않으므로 `None` 이 된다.
    /// `Desc` 는 `string.Format(Desc, 0)` 를 거친다.
    pub fn text(&self) -> Result<HelpTooltipText, FormatDescError> {
        let title = self.title.clone().filter(|title| !title.is_empty());
        let desc = match &self.desc {
            Some(desc) if !desc.is_empty() => Some(format_desc(desc, 0)?),
            _ => None,
        };
        Ok(HelpTooltipText {
            title,
            desc,
            flexible_width: self.flexible_width,
        })
    }
}

/// `HelpTooltipRender` 의 텍스트 결과.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelpTooltipText {
    /// 비어 있으면 그리지 않는다.
    pub title: Option<String>,
    /// `string.Format(Desc, 0)` 결과. 비어 있으면 그리지 않는다.
    pub desc: Option<String>,
    /// `true` 면 제목/설명 폭에 맞춰 툴팁 폭을 줄인다(GDI 측정은 범위 밖).
    pub flexible_width: bool,
}

impl HelpTooltipText {
    /// 그리는 순서대로의 줄 — 제목 다음 설명.
    pub fn lines(&self) -> Vec<&str> {
        let mut lines = Vec::new();
        if let Some(title) = &self.title {
            lines.push(title.as_str());
        }
        if let Some(desc) = &self.desc {
            lines.push(desc.as_str());
        }
        lines
    }
}

/// `lt`/`rb` 로 만든 사각형 (`new Rectangle(lt.X, lt.Y, rb.X-lt.X, rb.Y-lt.Y)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TooltipHelpRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl TooltipHelpRect {
    pub fn width(self) -> i32 {
        self.right - self.left
    }

    pub fn height(self) -> i32 {
        self.bottom - self.top
    }
}

/// 그룹 한 항목 (`AfrmStat.TooltipHelpRect`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TooltipHelpEntry {
    /// 자식 노드 이름 (`0`, `1`, `Shop`, ...).
    pub key: String,
    /// `lt` 벡터. 없으면 `None`.
    pub lt: Option<(i32, i32)>,
    /// `rb` 벡터. 없으면 `None`.
    pub rb: Option<(i32, i32)>,
    pub help: TooltipHelp,
}

impl TooltipHelpEntry {
    /// `new Rectangle(lt.X, lt.Y, rb.X-lt.X, rb.Y-lt.Y)`.
    ///
    /// 원본 `AfrmStat` 은 `lt`/`rb` 가 없으면 `(0,0)` 으로 대체하므로
    /// 히트 테스트용 사각형은 항상 만든다.
    pub fn rect(&self) -> TooltipHelpRect {
        let (lt_x, lt_y) = self.lt.unwrap_or((0, 0));
        let (rb_x, rb_y) = self.rb.unwrap_or((0, 0));
        TooltipHelpRect {
            left: lt_x,
            top: lt_y,
            right: rb_x,
            bottom: rb_y,
        }
    }
}

/// `String/ToolTipHelp.img/<경로>` 그룹.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TooltipHelpGroup {
    /// `Game/UIWnd/Stat` 같은 슬래시 경로.
    pub path: String,
    pub entries: Vec<TooltipHelpEntry>,
}

/// `String/ToolTipHelp.img` 를 훑어 모든 그룹을 경로 순서대로 모은다.
pub fn help_groups_from_image(root: &Node) -> Vec<TooltipHelpGroup> {
    let mut groups = Vec::new();
    walk_groups(root, "", &mut groups);
    groups
}

/// `Title`/`Desc` 를 직접 가진 노드를 전부 경로와 함께 모은다.
///
/// `Game/Button/Shop` 이나 `PortalTooltip/<map>/<portal>` 처럼 그룹이 아닌
/// 단일 도움말 노드를 [`TooltipHelp::from_node`] 로 검증하기 위한 것이다.
/// 깊이 우선 선순회(pre-order)이며 자식 순서를 유지한다.
pub fn help_nodes_from_image(root: &Node) -> Vec<(String, TooltipHelp)> {
    let mut nodes = Vec::new();
    walk_nodes(root, "", &mut nodes);
    nodes
}

fn walk_nodes(node: &Node, path: &str, nodes: &mut Vec<(String, TooltipHelp)>) {
    if text_child(node, "Title").is_some() || text_child(node, "Desc").is_some() {
        nodes.push((path.to_string(), TooltipHelp::from_node(node)));
    }
    for child in node.object_children() {
        let name = child.name.to_string();
        let next = if path.is_empty() {
            name
        } else {
            format!("{path}/{name}")
        };
        walk_nodes(child, &next, nodes);
    }
}

fn walk_groups(node: &Node, path: &str, groups: &mut Vec<TooltipHelpGroup>) {
    let children = node.object_children();
    if children.is_empty() {
        return;
    }

    let all_objects = children.iter().all(|child| {
        matches!(
            child.value,
            None | Some(ImageValue::Property(_)) | Some(ImageValue::Null)
        )
    });
    let has_help = children
        .iter()
        .any(|child| text_child(child, "Title").is_some() || text_child(child, "Desc").is_some());

    if all_objects && has_help {
        groups.push(TooltipHelpGroup {
            path: path.to_string(),
            entries: children
                .iter()
                .map(|child| TooltipHelpEntry {
                    key: child.name.to_string(),
                    lt: vector_child(child, "lt"),
                    rb: vector_child(child, "rb"),
                    help: TooltipHelp::from_node(child),
                })
                .collect(),
        });
        // C# 하네스와 같이, 그룹 안에 또 다른 그룹이 있으면 계속 내려간다.
    }

    for child in children {
        let name = child.name.to_string();
        let next = if path.is_empty() {
            name
        } else {
            format!("{path}/{name}")
        };
        walk_groups(child, &next, groups);
    }
}

/// 경로(`Game/UIWnd/Stat`)의 그룹을 읽는다.
pub fn help_group_at(root: &Node, path: &str) -> Option<TooltipHelpGroup> {
    let node = find_path(root, path)?;
    let children = node.object_children();
    if children.is_empty() {
        return None;
    }
    Some(TooltipHelpGroup {
        path: path.to_string(),
        entries: children
            .iter()
            .map(|child| TooltipHelpEntry {
                key: child.name.to_string(),
                lt: vector_child(child, "lt"),
                rb: vector_child(child, "rb"),
                help: TooltipHelp::from_node(child),
            })
            .collect(),
    })
}

fn find_path<'a>(root: &'a Node, path: &str) -> Option<&'a Node> {
    let mut node = root;
    for part in path.split('/') {
        node = node
            .object_children()
            .iter()
            .find(|child| child.name.as_ref() == part)?;
    }
    Some(node)
}

fn vector_child(node: &Node, name: &str) -> Option<(i32, i32)> {
    node.object_children()
        .iter()
        .find(|child| child.name.as_ref() == name)
        .and_then(|child| match &child.value {
            Some(ImageValue::Vector(v)) => Some((v.x, v.y)),
            _ => None,
        })
}

fn text_child(node: &Node, name: &str) -> Option<String> {
    node.object_children()
        .iter()
        .find(|child| child.name.as_ref() == name)
        .and_then(|child| match &child.value {
            Some(ImageValue::Str(v)) => Some(v.to_string()),
            _ => None,
        })
}

/// `string.Format` 오류.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatDescError {
    /// 닫히지 않은 중괄호 등.
    Invalid(String),
    /// 인자가 하나뿐인데 다른 인덱스를 요구했다.
    MissingArgument(usize),
    /// `C`(통화)처럼 문화권 의존 서식.
    UnsupportedFormat(String),
}

impl fmt::Display for FormatDescError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(text) => write!(f, "형식 문자열이 잘못되었습니다: {text:?}"),
            Self::MissingArgument(index) => {
                write!(f, "인자가 하나뿐인데 {{{index}}} 를 요구합니다")
            }
            Self::UnsupportedFormat(spec) => {
                write!(f, "지원하지 않는 서식입니다(문화권 의존): {spec:?}")
            }
        }
    }
}

impl std::error::Error for FormatDescError {}

/// `string.Format(desc, 0)` — 인자 하나짜리 합성 서식.
///
/// 지원: `{0}`, `{0,정렬}`, `{0:D..}`, `{0:X..}`, `{0:N..}`, `{0:F..}`,
/// `{0:G..}`, `{{`, `}}`.
pub fn format_desc(desc: &str, value: i32) -> Result<String, FormatDescError> {
    let chars: Vec<char> = desc.chars().collect();
    let mut out = String::with_capacity(desc.len());
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '{' => {
                if chars.get(i + 1) == Some(&'{') {
                    out.push('{');
                    i += 2;
                    continue;
                }
                let (replacement, next) = format_placeholder(&chars, i, value)?;
                out.push_str(&replacement);
                i = next;
            }
            '}' => {
                if chars.get(i + 1) == Some(&'}') {
                    out.push('}');
                    i += 2;
                } else {
                    return Err(FormatDescError::Invalid(format!(
                        "위치 {i} 의 '}}' 가 짝이 맞지 않습니다"
                    )));
                }
            }
            ch => {
                out.push(ch);
                i += 1;
            }
        }
    }
    Ok(out)
}

fn format_placeholder(
    chars: &[char],
    start: usize,
    value: i32,
) -> Result<(String, usize), FormatDescError> {
    let mut i = start + 1;
    i = skip_spaces(chars, i);

    let digits_start = i;
    while i < chars.len() && chars[i].is_ascii_digit() {
        i += 1;
    }
    if i == digits_start {
        return Err(FormatDescError::Invalid(format!(
            "위치 {start} 에 인덱스가 없습니다"
        )));
    }
    let index = chars[digits_start..i]
        .iter()
        .collect::<String>()
        .parse::<usize>()
        .map_err(|_| FormatDescError::Invalid("인덱스가 너무 큽니다".to_string()))?;
    if index != 0 {
        return Err(FormatDescError::MissingArgument(index));
    }

    i = skip_spaces(chars, i);
    let mut alignment = 0i32;
    if chars.get(i) == Some(&',') {
        i += 1;
        i = skip_spaces(chars, i);
        let negative = chars.get(i) == Some(&'-');
        if negative {
            i += 1;
        }
        let align_start = i;
        while i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
        }
        if i == align_start {
            return Err(FormatDescError::Invalid("정렬 폭이 없습니다".to_string()));
        }
        let magnitude = chars[align_start..i]
            .iter()
            .collect::<String>()
            .parse::<i32>()
            .map_err(|_| FormatDescError::Invalid("정렬 폭이 너무 큽니다".to_string()))?;
        alignment = if negative { -magnitude } else { magnitude };
        i = skip_spaces(chars, i);
    }

    let mut format = String::new();
    if chars.get(i) == Some(&':') {
        i += 1;
        while i < chars.len() && chars[i] != '}' {
            format.push(chars[i]);
            i += 1;
        }
    }

    if chars.get(i) != Some(&'}') {
        return Err(FormatDescError::Invalid(format!(
            "위치 {start} 의 '{{' 가 닫히지 않았습니다"
        )));
    }
    i += 1;

    let mut text = format_value(value, &format)?;
    if alignment != 0 {
        let width = alignment.unsigned_abs() as usize;
        if text.len() < width {
            if alignment > 0 {
                text = format!("{}{}", " ".repeat(width - text.len()), text);
            } else {
                text.push_str(&" ".repeat(width - text.len()));
            }
        }
    }
    Ok((text, i))
}

fn skip_spaces(chars: &[char], mut i: usize) -> usize {
    while chars.get(i) == Some(&' ') {
        i += 1;
    }
    i
}

fn format_value(value: i32, format: &str) -> Result<String, FormatDescError> {
    if format.is_empty() {
        return Ok(value.to_string());
    }
    let mut chars = format.chars();
    let spec = chars.next().unwrap();
    let rest: String = chars.collect();
    let precision = parse_precision(&rest)?;
    match spec {
        'D' | 'd' => Ok(format_decimal(value, precision)),
        'X' => Ok(format_hex(value, precision, true)),
        'x' => Ok(format_hex(value, precision, false)),
        'N' | 'n' => Ok(format_grouped(value, precision.unwrap_or(2))),
        'F' | 'f' => Ok(format_fixed(value, precision.unwrap_or(2))),
        'G' | 'g' => Ok(value.to_string()),
        'C' | 'c' => Err(FormatDescError::UnsupportedFormat(format.to_string())),
        _ => Err(FormatDescError::UnsupportedFormat(format.to_string())),
    }
}

fn parse_precision(rest: &str) -> Result<Option<usize>, FormatDescError> {
    if rest.is_empty() {
        return Ok(None);
    }
    rest.parse::<usize>()
        .map(Some)
        .map_err(|_| FormatDescError::UnsupportedFormat(rest.to_string()))
}

fn format_decimal(value: i32, precision: Option<usize>) -> String {
    let precision = precision.unwrap_or(0);
    let negative = value < 0;
    let magnitude = value.unsigned_abs();
    let digits = magnitude.to_string();
    let digits = if digits.len() < precision {
        format!("{}{}", "0".repeat(precision - digits.len()), digits)
    } else {
        digits
    };
    if negative {
        format!("-{digits}")
    } else {
        digits
    }
}

fn format_hex(value: i32, precision: Option<usize>, upper: bool) -> String {
    let digits = if value < 0 {
        format!("{:08x}", value as u32)
    } else {
        format!("{value:x}")
    };
    let mut digits = if upper { digits.to_uppercase() } else { digits };
    if let Some(precision) = precision {
        if digits.len() < precision {
            digits = format!("{}{}", "0".repeat(precision - digits.len()), digits);
        }
    }
    digits
}

fn format_grouped(value: i32, decimals: usize) -> String {
    let negative = value < 0;
    let magnitude = value.unsigned_abs();
    let mut digits = magnitude.to_string();
    let mut grouped = String::new();
    while digits.len() > 3 {
        let split = digits.len() - 3;
        grouped.insert_str(0, &format!(",{}", &digits[split..]));
        digits.truncate(split);
    }
    grouped.insert_str(0, &digits);

    let mut out = grouped;
    if decimals > 0 {
        out.push('.');
        out.push_str(&"0".repeat(decimals));
    }
    if negative {
        out.insert(0, '-');
    }
    out
}

fn format_fixed(value: i32, decimals: usize) -> String {
    if decimals == 0 {
        return value.to_string();
    }
    format!("{value}.{}", "0".repeat(decimals))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn node(name: &str, value: Option<ImageValue>, children: Vec<Node>) -> Node {
        Node {
            name: Arc::from(name),
            value,
            children,
        }
    }

    fn string(name: &str, value: &str) -> Node {
        node(name, Some(ImageValue::Str(Arc::from(value))), Vec::new())
    }

    fn vector(name: &str, x: i32, y: i32) -> Node {
        node(
            name,
            Some(ImageValue::Vector(wz_core::image::Vec2 { x, y })),
            Vec::new(),
        )
    }

    #[test]
    fn format_desc_replaces_argument_and_escapes() {
        assert_eq!(format_desc("레벨 {0} 이상", 0).unwrap(), "레벨 0 이상");
        assert_eq!(format_desc("{{0}}", 0).unwrap(), "{0}");
        assert_eq!(format_desc("{0:D4}", 0).unwrap(), "0000");
        assert_eq!(format_desc("{0,4}|", 0).unwrap(), "   0|");
        assert_eq!(format_desc("{0,-4}|", 0).unwrap(), "0   |");
    }

    #[test]
    fn tooltip_help_string_format_and_empty() {
        let help = TooltipHelp::new(Some("제목".to_string()), Some("{0}초".to_string()));
        let text = help.text().unwrap();
        assert_eq!(text.title.as_deref(), Some("제목"));
        assert_eq!(text.desc.as_deref(), Some("0초"));
        assert!(!help.is_empty());

        let empty = TooltipHelp::new(Some(String::new()), Some("설명".to_string()));
        assert!(empty.is_empty());
        assert_eq!(empty.text().unwrap().title, None);
    }

    #[test]
    fn group_loader_reads_rect_and_help() {
        let root = node(
            "",
            None,
            vec![node(
                "Game",
                None,
                vec![node(
                    "UIWnd",
                    None,
                    vec![node(
                        "Stat",
                        None,
                        vec![node(
                            "0",
                            None,
                            vec![
                                vector("lt", 13, 31),
                                vector("rb", 69, 47),
                                string("Title", "캐릭터 이름"),
                                string("Desc", "설명"),
                            ],
                        )],
                    )],
                )],
            )],
        );
        let groups = help_groups_from_image(&root);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].path, "Game/UIWnd/Stat");
        assert_eq!(groups[0].entries.len(), 1);
        assert_eq!(groups[0].entries[0].key, "0");
        assert_eq!(
            groups[0].entries[0].rect(),
            TooltipHelpRect {
                left: 13,
                top: 31,
                right: 69,
                bottom: 47
            }
        );
        assert_eq!(
            groups[0].entries[0].help.title.as_deref(),
            Some("캐릭터 이름")
        );
    }
}
