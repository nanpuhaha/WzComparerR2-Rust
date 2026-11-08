//! `Setting.config` 전용 최소 XML 트리.
//!
//! System.Configuration 이 만드는 XML 만 다루므로 전체 XPath/XSD 는 필요 없지만,
//! 다음은 .NET 과 동일하게 지킨다:
//!
//! - 속성 값의 엔티티(`&lt;`, `&amp;`, `&#xA;`) 해석
//! - 속성 값 공백 **정규화 없음** (.NET XmlReader 는 탭/줄바꿈을 보존한다)
//! - 요소 이름/속성 이름 대소문자 구분
//! - 요소 사이 공백 텍스트만 허용, 그 외 텍스트/CDATA 는 오류
//! - `configSections`/알 수 없는 섹션 원형 보존

use quick_xml::events::Event;
use quick_xml::Reader;

/// 파싱된 XML 요소.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XElement {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<XElement>,
}

impl XElement {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn child(&self, name: &str) -> Option<&XElement> {
        self.children.iter().find(|c| c.name == name)
    }

    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a XElement> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }
}

/// XML 문서를 파싱해 루트(`<configuration>`)를 돌려준다.
pub fn parse(text: &str) -> Result<XElement, String> {
    let mut reader = Reader::from_str(text);
    // 주석/선언은 무시하고, 텍스트는 공백만 허용한다.
    let mut stack: Vec<XElement> = Vec::new();
    let mut root: Option<XElement> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = e.name().as_ref().to_string();
                let attrs = read_attrs(&e)?;
                stack.push(XElement {
                    name,
                    attrs,
                    children: Vec::new(),
                });
            }
            Ok(Event::Empty(e)) => {
                let name = e.name().as_ref().to_string();
                let attrs = read_attrs(&e)?;
                let node = XElement {
                    name,
                    attrs,
                    children: Vec::new(),
                };
                push_node(&mut stack, &mut root, node)?;
            }
            Ok(Event::End(_)) => {
                let node = stack
                    .pop()
                    .ok_or_else(|| "XML 종료 태그가 짝을 이루지 않는다".to_string())?;
                push_node(&mut stack, &mut root, node)?;
            }
            Ok(Event::Text(t)) => {
                let value = t.into_inner();
                if !value.trim().is_empty() {
                    return Err(format!(
                        "설정 XML 에 텍스트 노드가 있다(허용되지 않음): {:?}",
                        value.trim()
                    ));
                }
            }
            Ok(Event::CData(_)) => {
                return Err("설정 XML 에 CDATA 가 있다(허용되지 않음)".to_string())
            }
            Ok(Event::Decl(_))
            | Ok(Event::Comment(_))
            | Ok(Event::DocType(_))
            | Ok(Event::PI(_)) => {}
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(e) => return Err(format!("XML 파싱 실패: {e}")),
        }
    }

    if !stack.is_empty() {
        return Err(format!(
            "XML 요소가 닫히지 않았다: <{}>",
            stack[stack.len() - 1].name
        ));
    }
    let root = root.ok_or_else(|| "빈 XML 문서".to_string())?;
    if root.name != "configuration" {
        return Err(format!(
            "루트 요소가 <configuration> 이 아니다: <{}>",
            root.name
        ));
    }
    Ok(root)
}

fn read_attrs(e: &quick_xml::events::BytesStart<'_>) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    for attr in e.attributes() {
        let attr = attr.map_err(|e| format!("XML 속성 파싱 실패: {e}"))?;
        let key = attr.key.as_ref().to_string();
        // 주의: quick-xml 의 normalized_value() 는 XML 스펙대로 탭/줄바꿈을
        // 공백으로 정규화한다. .NET XmlReader 는 보존하므로 엔티티만 푼다.
        let value = quick_xml::escape::unescape(&attr.value)
            .map_err(|e| format!("XML 속성 값 해석 실패({key}): {e}"))?
            .into_owned();
        if out.iter().any(|(k, _)| k == &key) {
            return Err(format!("중복 속성: {key}"));
        }
        out.push((key, value));
    }
    Ok(out)
}

fn push_node(
    stack: &mut [XElement],
    root: &mut Option<XElement>,
    node: XElement,
) -> Result<(), String> {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(node);
    } else if root.is_none() {
        *root = Some(node);
    } else {
        return Err("루트 요소가 두 개 이상이다".to_string());
    }
    Ok(())
}

/// 속성 값으로 넣을 문자열을 이스케이프한다. .NET XmlWriter 실측과 같다:
/// `& < > "` 와 CR/LF 는 엔티티, 탭은 그대로 쓴다.
pub fn escape_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 8);
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\r' => out.push_str("&#xD;"),
            '\n' => out.push_str("&#xA;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_entities_and_preserves_tabs() {
        let root =
            parse("<configuration><a v=\"x &lt; &amp; &quot; y&#xA;z\ttab\" /></configuration>")
                .unwrap();
        assert_eq!(
            root.child("a").unwrap().attr("v").unwrap(),
            "x < & \" y\nz\ttab"
        );
    }

    #[test]
    fn rejects_text_and_cdata() {
        assert!(parse("<configuration>hello</configuration>").is_err());
        assert!(parse("<configuration><![CDATA[x]]></configuration>").is_err());
    }

    #[test]
    fn requires_configuration_root() {
        assert!(parse("<settings />").is_err());
        assert!(parse("<configuration><x></configuration>").is_err());
    }

    #[test]
    fn escape_matches_dotnet_samples() {
        assert_eq!(
            escape_attr("a<b>c&d\"e'f\ttab\nnew"),
            "a&lt;b&gt;c&amp;d&quot;e'f\ttab&#xA;new"
        );
    }
}
