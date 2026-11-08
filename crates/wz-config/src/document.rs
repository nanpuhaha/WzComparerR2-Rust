//! `Setting.config` 문서 모델 — 파싱/직렬화/조회/설정.
//!
//! # 원본과의 관계
//!
//! 원본 `ConfigManager.Save()` 는 `ConfigurationSaveMode.Full` 로 저장한다.
//! 즉 기본값도 전부 기록한다. 반대로 **변경된 적 없는 섹션은 저장하지 않는다**
//! (C# 실측: `WcR2.CharaSim`, `WcR2.UIState`, `WcR2.LuaConsole` 은 기본값만
//! 있으면 파일에 나타나지 않는다). 이 크레이트는 사용성을 위해 항상 모든
//! 스키마 섹션을 기록한다. 값 의미는 같고, C# 도 읽는다.
//!
//! 알 수 없는 섹션은 원형 그대로 보존해 다시 기록한다. 알 수 없는 **속성/요소**는
//! C# 과 같이 기본적으로 오류다(`WcR2Config` 의 폐기된 `wzVersionVerifyMode`
//! 만 예외). `LoadOptions::lenient` 로 무시할 수 있다.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

use crate::schema::{self, ElementSchema, ItemSchema, PropSchema, SectionSchema};
use crate::uuid;
use crate::value::{ScalarKind, Value};
use crate::xml::{self, XElement};

/// 값을 읽을 때의 정책.
#[derive(Clone, Copy, Debug, Default)]
pub struct LoadOptions {
    /// 알 수 없는 요소/속성을 무시한다. 기본값은 C# 과 같은 엄격 모드.
    pub lenient: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("I/O 오류: {0}")]
    Io(#[from] std::io::Error),
    #[error("XML 오류: {0}")]
    Xml(String),
    #[error("설정 경로 오류: {0}")]
    Path(String),
    #[error("설정 값 오류: {0}")]
    Value(String),
}

impl From<String> for ConfigError {
    fn from(s: String) -> Self {
        ConfigError::Xml(s)
    }
}

/// `ConfigArrayList<string>` 의 항목.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct RecentDocument {
    pub hash: String,
    pub value: String,
}

/// `PatcherSetting` 의 직렬화 대상 필드.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatcherSettingEntry {
    pub server_name: String,
    pub url_format: Option<String>,
    pub version0: Option<i32>,
    pub version1: Option<i32>,
    pub max_version: i32,
    pub versions: Option<Vec<i32>>,
}

#[derive(Clone, Debug)]
pub struct FieldValue {
    pub schema: &'static ItemSchema,
    pub value: Value,
}

#[derive(Clone, Debug)]
pub enum PropValue {
    Item {
        schema: &'static ItemSchema,
        value: Value,
    },
    Attribute {
        schema: &'static ItemSchema,
        value: Value,
    },
    Nested {
        schema: &'static ElementSchema,
        fields: Vec<FieldValue>,
    },
    RecentDocuments(Vec<RecentDocument>),
    PatcherSettings(Vec<PatcherSettingEntry>),
}

#[derive(Clone, Debug)]
pub struct SectionValues {
    pub schema: &'static SectionSchema,
    pub props: Vec<PropValue>,
}

/// `<configSections>` 의 `<section>` 선언. 원본 속성 순서를 보존한다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SectionDeclaration {
    pub attrs: Vec<(String, String)>,
}

/// 하나의 `Setting.config`.
#[derive(Clone, Debug)]
pub struct ConfigDocument {
    sections: Vec<SectionValues>,
    /// 스키마에 없는 최상위 요소(미래 버전 설정 등) — 원형 보존.
    extra_sections: Vec<XElement>,
    declarations: Vec<SectionDeclaration>,
}

impl Default for ConfigDocument {
    fn default() -> Self {
        Self::defaults()
    }
}

impl ConfigDocument {
    /// 모든 섹션이 기본값인 문서.
    pub fn defaults() -> Self {
        let sections = schema::SECTIONS
            .iter()
            .map(default_section)
            .collect::<Vec<_>>();
        Self {
            sections,
            extra_sections: Vec::new(),
            declarations: Vec::new(),
        }
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|e| {
            ConfigError::Io(std::io::Error::new(
                e.kind(),
                format!("{}: {e}", path.display()),
            ))
        })?;
        Self::parse_str(&text, LoadOptions::default())
    }

    /// 파일이 없으면 기본값 문서를 돌려준다(CLI 의 "없으면 생성" 용).
    pub fn load_or_defaults(path: impl AsRef<Path>) -> Result<(Self, bool), ConfigError> {
        let path = path.as_ref();
        if path.exists() {
            Ok((Self::load(path)?, true))
        } else {
            Ok((Self::defaults(), false))
        }
    }

    pub fn parse_str(text: &str, options: LoadOptions) -> Result<Self, ConfigError> {
        let root = xml::parse(text)?;

        let declarations = root
            .child("configSections")
            .map(|cs| {
                cs.children_named("section")
                    .map(|s| SectionDeclaration {
                        attrs: s.attrs.clone(),
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let mut parsed: HashMap<&str, &XElement> = HashMap::new();
        let mut extra_sections = Vec::new();
        for child in &root.children {
            if child.name == "configSections" {
                continue;
            }
            if schema::section(&child.name).is_some() {
                if parsed.insert(child.name.as_str(), child).is_some() {
                    if options.lenient {
                        continue;
                    }
                    return Err(ConfigError::Xml(format!(
                        "섹션 <{}> 이 두 번 나타난다",
                        child.name
                    )));
                }
            } else {
                extra_sections.push(child.clone());
            }
        }

        let mut sections = Vec::with_capacity(schema::SECTIONS.len());
        for sec in schema::SECTIONS {
            let values = match parsed.get(sec.name) {
                Some(node) => parse_section(sec, node, options)?,
                None => default_section(sec),
            };
            sections.push(values);
        }

        Ok(Self {
            sections,
            extra_sections,
            declarations,
        })
    }

    pub fn sections(&self) -> &[SectionValues] {
        &self.sections
    }

    pub fn section(&self, name: &str) -> Option<&SectionValues> {
        self.sections.iter().find(|s| s.schema.name == name)
    }

    pub fn extra_sections(&self) -> &[XElement] {
        &self.extra_sections
    }

    // ── 쓰기 ─────────────────────────────────────────────────────────

    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), ConfigError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() && !parent.exists() {
                std::fs::create_dir_all(parent)?;
            }
        }
        std::fs::write(path, self.to_xml())?;
        Ok(())
    }

    pub fn to_xml(&self) -> String {
        let mut out = String::new();
        out.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<configuration>\n");
        out.push_str("    <configSections>\n");
        for decl in self.effective_declarations() {
            out.push_str("        <section");
            for (key, value) in &decl.attrs {
                let _ = write!(out, " {key}=\"{}\"", xml::escape_attr(value));
            }
            out.push_str(" />\n");
        }
        out.push_str("    </configSections>\n");

        for section in &self.sections {
            write_section(&mut out, section);
        }
        for extra in &self.extra_sections {
            write_element(&mut out, extra, 1);
        }

        out.push_str("</configuration>\n");
        out
    }

    fn effective_declarations(&self) -> Vec<SectionDeclaration> {
        if self.declarations.is_empty() {
            return schema::SECTIONS
                .iter()
                .map(|sec| SectionDeclaration {
                    attrs: vec![
                        ("name".to_string(), sec.name.to_string()),
                        (
                            "type".to_string(),
                            format!("{}, {}", sec.csharp_type, sec.assembly),
                        ),
                    ],
                })
                .collect();
        }

        let mut out = self.declarations.clone();
        for sec in schema::SECTIONS {
            let declared = out
                .iter()
                .any(|d| d.attrs.iter().any(|(k, v)| k == "name" && v == sec.name));
            if !declared {
                out.push(SectionDeclaration {
                    attrs: vec![
                        ("name".to_string(), sec.name.to_string()),
                        (
                            "type".to_string(),
                            format!("{}, {}", sec.csharp_type, sec.assembly),
                        ),
                    ],
                });
            }
        }
        out
    }

    // ── JSON (C# 하네스와 동일 표현) ─────────────────────────────────

    pub fn to_json(&self) -> serde_json::Value {
        let mut map = serde_json::Map::new();
        for section in &self.sections {
            map.insert(section.schema.name.to_string(), section_json(section));
        }
        serde_json::Value::Object(map)
    }

    pub fn to_json_string(&self) -> String {
        serde_json::to_string(&self.to_json()).expect("JSON 직렬화는 실패하지 않는다")
    }

    // ── 경로 조회/설정 ───────────────────────────────────────────────

    /// `section.prop` 또는 `section.prop.field`.
    pub fn get(&self, path: &str) -> Result<Lookup<'_>, ConfigError> {
        let (section, rest) = split_path(path)?;
        let section = self
            .section(section.name)
            .ok_or_else(|| ConfigError::Path(format!("섹션 없음: {}", section.name)))?;
        let (prop_idx, sub) = split_prop(section.schema, rest)?;
        let prop = &section.props[prop_idx];
        Ok(match (prop, sub) {
            (PropValue::Item { value, .. } | PropValue::Attribute { value, .. }, None) => {
                Lookup::Scalar(value)
            }
            (PropValue::Item { .. } | PropValue::Attribute { .. }, Some(sub)) => {
                return Err(ConfigError::Path(format!(
                    "{} 는 하위 항목이 없다 (지정: {sub})",
                    rest
                )))
            }
            (PropValue::Nested { schema, fields }, Some(sub)) => {
                let field = fields
                    .iter()
                    .find(|f| f.schema.name == sub)
                    .ok_or_else(|| {
                        ConfigError::Path(format!(
                            "{}.{} 항목 없음 (가능: {})",
                            schema.name,
                            sub,
                            schema
                                .fields
                                .iter()
                                .map(|f| f.name)
                                .collect::<Vec<_>>()
                                .join(", ")
                        ))
                    })?;
                Lookup::Scalar(&field.value)
            }
            (PropValue::Nested { schema, .. }, None) => {
                return Err(ConfigError::Path(format!(
                    "{} 는 하위 항목을 지정해야 한다 (가능: {})",
                    schema.name,
                    schema
                        .fields
                        .iter()
                        .map(|f| f.name)
                        .collect::<Vec<_>>()
                        .join(", ")
                )))
            }
            (PropValue::RecentDocuments(docs), None) => Lookup::RecentDocuments(docs),
            (PropValue::PatcherSettings(entries), None) => Lookup::PatcherSettings(entries),
            (PropValue::RecentDocuments(_) | PropValue::PatcherSettings(_), Some(_)) => {
                return Err(ConfigError::Path(format!(
                    "{rest} 는 컬렉션이며 하위 항목 조회를 지원하지 않는다"
                )))
            }
        })
    }

    /// `section.prop` 또는 `section.prop.field` 에 문자열 값을 넣는다.
    /// 컬렉션은 지원하지 않는다.
    pub fn set(&mut self, path: &str, raw: &str) -> Result<(), ConfigError> {
        let (section_schema, rest) = split_path(path)?;
        let section = self
            .sections
            .iter_mut()
            .find(|s| s.schema.name == section_schema.name)
            .ok_or_else(|| ConfigError::Path(format!("섹션 없음: {}", section_schema.name)))?;
        let (prop_idx, sub) = split_prop(section.schema, rest)?;
        let prop = &mut section.props[prop_idx];
        match (prop, sub) {
            (PropValue::Item { schema, value } | PropValue::Attribute { schema, value }, None) => {
                *value = schema.normalize(
                    schema
                        .kind
                        .parse(raw)
                        .map_err(|e| ConfigError::Value(format!("{}: {e}", schema.name)))?,
                );
                Ok(())
            }
            (PropValue::Item { .. } | PropValue::Attribute { .. }, Some(sub)) => Err(
                ConfigError::Path(format!("{rest} 는 하위 항목이 없다 (지정: {sub})")),
            ),
            (PropValue::Nested { schema, fields }, Some(sub)) => {
                let field = fields
                    .iter_mut()
                    .find(|f| f.schema.name == sub)
                    .ok_or_else(|| {
                        ConfigError::Path(format!(
                            "{}.{} 항목 없음 (가능: {})",
                            schema.name,
                            sub,
                            schema
                                .fields
                                .iter()
                                .map(|f| f.name)
                                .collect::<Vec<_>>()
                                .join(", ")
                        ))
                    })?;
                field.value =
                    field
                        .schema
                        .normalize(field.schema.kind.parse(raw).map_err(|e| {
                            ConfigError::Value(format!(
                                "{}.{}: {e}",
                                schema.name, field.schema.name
                            ))
                        })?);
                Ok(())
            }
            (PropValue::Nested { schema, .. }, None) => Err(ConfigError::Path(format!(
                "{} 는 하위 항목을 지정해야 한다 (가능: {})",
                schema.name,
                schema
                    .fields
                    .iter()
                    .map(|f| f.name)
                    .collect::<Vec<_>>()
                    .join(", ")
            ))),
            (PropValue::RecentDocuments(_) | PropValue::PatcherSettings(_), _) => Err(
                ConfigError::Path(format!("{rest} 는 컬렉션이며 set 을 지원하지 않는다")),
            ),
        }
    }

    /// `recentDocuments` 에 항목을 추가한다(새 GUID 생성).
    pub fn push_recent_document(&mut self, section: &str, value: impl Into<String>) {
        if let Some(section) = self.sections.iter_mut().find(|s| s.schema.name == section) {
            for prop in &mut section.props {
                if let PropValue::RecentDocuments(docs) = prop {
                    docs.push(RecentDocument {
                        hash: uuid::new_uuid_v4(),
                        value: value.into(),
                    });
                    return;
                }
            }
        }
    }
}

/// `get` 결과.
#[derive(Clone, Debug)]
pub enum Lookup<'a> {
    Scalar(&'a Value),
    RecentDocuments(&'a [RecentDocument]),
    PatcherSettings(&'a [PatcherSettingEntry]),
}

impl Lookup<'_> {
    /// CLI 표시용 문자열.
    pub fn display(&self) -> String {
        match self {
            Lookup::Scalar(v) => v.display(),
            Lookup::RecentDocuments(docs) => {
                serde_json::to_string(docs).unwrap_or_else(|_| "[]".to_string())
            }
            Lookup::PatcherSettings(entries) => {
                serde_json::to_string(entries).unwrap_or_else(|_| "[]".to_string())
            }
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        match self {
            Lookup::Scalar(v) => v.to_json(),
            Lookup::RecentDocuments(docs) => serde_json::to_value(docs).unwrap_or_default(),
            Lookup::PatcherSettings(entries) => serde_json::to_value(entries).unwrap_or_default(),
        }
    }
}

fn split_path(path: &str) -> Result<(&'static SectionSchema, &str), ConfigError> {
    let mut best: Option<&'static SectionSchema> = None;
    for sec in schema::SECTIONS {
        // 섹션 이름 자체도 '.' 을 포함하므로(WcR2.CharaSim) 접두사 중 가장 긴 것을 쓴다.
        if let Some(rest) = path.strip_prefix(sec.name) {
            if let Some(rest) = rest.strip_prefix('.') {
                if !rest.is_empty() && best.is_none_or(|b| b.name.len() < sec.name.len()) {
                    best = Some(sec);
                }
            }
        }
    }
    match best {
        Some(sec) => Ok((sec, &path[sec.name.len() + 1..])),
        None => Err(ConfigError::Path(format!(
            "알 수 없는 설정 경로: {path:?} (예: WcR2.sortWzOnOpened, WcR2.CharaSim.skill.showID)"
        ))),
    }
}

fn split_prop<'a>(
    section: &'static SectionSchema,
    rest: &'a str,
) -> Result<(usize, Option<&'a str>), ConfigError> {
    let mut best: Option<(usize, Option<&str>)> = None;
    for (idx, prop) in section.props.iter().enumerate() {
        let name = prop.name();
        if rest == name {
            return Ok((idx, None));
        }
        if let Some(sub) = rest.strip_prefix(name).and_then(|r| r.strip_prefix('.')) {
            // 속성 이름에도 '.' 이 있으므로(topBar.Visible) 가장 긴 일치를 고른다.
            if best.is_none_or(|(best_idx, _)| section.props[best_idx].name().len() < name.len()) {
                best = Some((idx, Some(sub)));
            }
        }
    }
    best.ok_or_else(|| {
        ConfigError::Path(format!(
            "{} 에서 항목을 찾을 수 없다: {rest:?} (가능: {})",
            section.name,
            section
                .props
                .iter()
                .map(|p| p.name())
                .collect::<Vec<_>>()
                .join(", ")
        ))
    })
}

// ── 파싱 ─────────────────────────────────────────────────────────────

fn parse_section(
    schema: &'static SectionSchema,
    node: &XElement,
    options: LoadOptions,
) -> Result<SectionValues, ConfigError> {
    let mut values: Vec<Option<PropValue>> = vec![None; schema.props.len()];

    // 섹션 속성 (CustomCSS 의 색 9개).
    for (idx, prop) in schema.props.iter().enumerate() {
        if let PropSchema::Item {
            def,
            attribute: true,
        } = prop
        {
            if let Some(raw) = node.attr(def.name) {
                let value = def.kind.parse(raw).map_err(|e| {
                    ConfigError::Value(format!("{}.{}: {e}", schema.name, def.name))
                })?;
                values[idx] = Some(PropValue::Attribute {
                    schema: def,
                    value: def.normalize(value),
                });
            } else {
                values[idx] = Some(PropValue::Attribute {
                    schema: def,
                    value: def.default_value(),
                });
            }
        }
    }

    // 섹션 속성 중 스키마에 없는 것.
    for (key, _) in &node.attrs {
        if key == "name" || key == "type" {
            continue;
        }
        let known = schema.props.iter().any(|p| {
            matches!(
                p,
                PropSchema::Item {
                    def,
                    attribute: true
                } if def.name == key
            )
        });
        if !known {
            if options.lenient {
                continue;
            }
            return Err(ConfigError::Xml(format!(
                "섹션 <{}> 에 알 수 없는 속성: {key}",
                schema.name
            )));
        }
    }

    for child in &node.children {
        let idx = schema
            .props
            .iter()
            .position(|p| p.child_name() == Some(child.name.as_str()));
        let Some(idx) = idx else {
            // 원본 WcR2Config.OnDeserializeUnrecognizedElement: 폐기 항목은 대소문자 무시로 skip.
            if schema.name == "WcR2" && child.name.eq_ignore_ascii_case("wzVersionVerifyMode") {
                continue;
            }
            if options.lenient {
                continue;
            }
            return Err(ConfigError::Xml(format!(
                "섹션 <{}> 에 알 수 없는 요소 <{}>",
                schema.name, child.name
            )));
        };

        if values[idx].is_some() {
            if options.lenient {
                continue;
            }
            return Err(ConfigError::Xml(format!(
                "섹션 <{}> 의 요소 <{}> 이 두 번 나타난다",
                schema.name, child.name
            )));
        }

        values[idx] = Some(match &schema.props[idx] {
            PropSchema::Item {
                def,
                attribute: false,
            } => {
                let raw = child.attr("value").ok_or_else(|| {
                    ConfigError::Value(format!(
                        "{}.{}: 필수 속성 value 가 없다 (System.Configuration 은 필수)",
                        schema.name, def.name
                    ))
                })?;
                let value = def.kind.parse(raw).map_err(|e| {
                    ConfigError::Value(format!("{}.{}: {e}", schema.name, def.name))
                })?;
                PropValue::Item {
                    schema: def,
                    value: def.normalize(value),
                }
            }
            PropSchema::Nested { def } => PropValue::Nested {
                schema: def,
                fields: parse_nested(def, child, options).map_err(|e| {
                    ConfigError::Value(format!("{}.{}: {e}", schema.name, def.name))
                })?,
            },
            PropSchema::RecentDocuments { .. } => {
                PropValue::RecentDocuments(parse_recent_documents(child, options).map_err(|e| {
                    ConfigError::Value(format!("{}.recentDocuments: {e}", schema.name))
                })?)
            }
            PropSchema::PatcherSettings { .. } => {
                PropValue::PatcherSettings(parse_patcher_settings(child, options).map_err(|e| {
                    ConfigError::Value(format!("{}.patcherSettings: {e}", schema.name))
                })?)
            }
            PropSchema::Item {
                attribute: true, ..
            } => unreachable!("attribute 는 자식 요소가 아니다"),
        });
    }

    // 남은 항목은 기본값.
    let props = schema
        .props
        .iter()
        .zip(values)
        .map(|(prop, value)| value.unwrap_or_else(|| default_prop(prop)))
        .collect();

    // 섹션 속성은 자식이 아니므로, CustomCSS 처럼 자식이 없어도 여기서 끝난다.
    Ok(SectionValues { schema, props })
}

fn parse_nested(
    def: &'static ElementSchema,
    node: &XElement,
    options: LoadOptions,
) -> Result<Vec<FieldValue>, String> {
    for (key, _) in &node.attrs {
        if !def.fields.iter().any(|f| f.name == key) && !options.lenient {
            return Err(format!("알 수 없는 속성: {key}"));
        }
    }
    if let Some(child) = node.children.first() {
        if !options.lenient {
            return Err(format!("<{}> 는 자식 요소를 가질 수 없다", child.name));
        }
    }

    let mut fields = Vec::with_capacity(def.fields.len());
    for schema in def.fields {
        let value = match node.attr(schema.name) {
            Some(raw) => match schema.kind.parse(raw) {
                Ok(value) => schema.normalize(value),
                Err(e) if options.lenient => {
                    let _ = e;
                    schema.default_value()
                }
                Err(e) => return Err(format!("{}: {e}", schema.name)),
            },
            None => schema.default_value(),
        };
        fields.push(FieldValue { schema, value });
    }
    Ok(fields)
}

fn parse_recent_documents(
    node: &XElement,
    options: LoadOptions,
) -> Result<Vec<RecentDocument>, String> {
    let mut docs = Vec::new();
    for child in &node.children {
        match child.name.as_str() {
            "clear" => docs.clear(),
            "add" => {
                let value = child
                    .attr("value")
                    .ok_or_else(|| "필수 속성 value 가 없다".to_string())?;
                let hash = child
                    .attr("hash")
                    .filter(|h| is_guid(h))
                    .map(|h| h.to_ascii_lowercase())
                    .unwrap_or_else(|| "00000000-0000-0000-0000-000000000000".to_string());
                docs.push(RecentDocument {
                    hash,
                    value: value.to_string(),
                });
            }
            "remove" => {}
            other => {
                if options.lenient {
                    continue;
                }
                return Err(format!("알 수 없는 요소 <{other}>"));
            }
        }
    }
    Ok(docs)
}

fn parse_patcher_settings(
    node: &XElement,
    options: LoadOptions,
) -> Result<Vec<PatcherSettingEntry>, String> {
    let mut entries = Vec::new();
    for child in &node.children {
        match child.name.as_str() {
            "clear" => entries.clear(),
            "add" => {
                for (key, _) in &child.attrs {
                    if !matches!(
                        key.as_str(),
                        "serverName"
                            | "urlFormat"
                            | "version0"
                            | "version1"
                            | "maxVersion"
                            | "versions"
                    ) && !options.lenient
                    {
                        return Err(format!("알 수 없는 속성: {key}"));
                    }
                }
                let versions = match child.attr("versions") {
                    Some(raw) => Some(
                        ScalarKind::IntArray
                            .parse(raw)
                            .map_err(|e| format!("versions: {e}"))
                            .and_then(|v| match v {
                                Value::IntArray(arr) => Ok(arr),
                                _ => Err("versions: int[] 변환 실패".to_string()),
                            })?,
                    ),
                    None => None,
                };
                entries.push(PatcherSettingEntry {
                    server_name: child.attr("serverName").unwrap_or("").to_string(),
                    url_format: child.attr("urlFormat").map(str::to_string),
                    version0: parse_optional_int(child.attr("version0"))?,
                    version1: parse_optional_int(child.attr("version1"))?,
                    max_version: child
                        .attr("maxVersion")
                        .map(|raw| {
                            ScalarKind::Int
                                .parse(raw)
                                .map(|v| match v {
                                    Value::Int(n) => n,
                                    _ => 0,
                                })
                                .map_err(|e| format!("maxVersion: {e}"))
                        })
                        .transpose()?
                        .unwrap_or(0),
                    versions,
                });
            }
            "remove" => {}
            other => {
                if options.lenient {
                    continue;
                }
                return Err(format!("알 수 없는 요소 <{other}>"));
            }
        }
    }
    Ok(entries)
}

fn parse_optional_int(raw: Option<&str>) -> Result<Option<i32>, String> {
    match raw {
        None => Ok(None),
        Some(raw) => match ScalarKind::NullableInt.parse(raw)? {
            Value::NullableInt(v) => Ok(v),
            _ => Ok(None),
        },
    }
}

fn is_guid(s: &str) -> bool {
    let s = s.as_bytes();
    s.len() == 36
        && s.iter().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                *b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

// ── 기본값/직렬화 ────────────────────────────────────────────────────

fn default_section(schema: &'static SectionSchema) -> SectionValues {
    SectionValues {
        schema,
        props: schema.props.iter().map(default_prop).collect(),
    }
}

fn default_prop(prop: &PropSchema) -> PropValue {
    match prop {
        PropSchema::Item { def, attribute } => {
            let value = def.default_value();
            if *attribute {
                PropValue::Attribute { schema: def, value }
            } else {
                PropValue::Item { schema: def, value }
            }
        }
        PropSchema::Nested { def } => PropValue::Nested {
            schema: def,
            fields: def
                .fields
                .iter()
                .map(|f| FieldValue {
                    schema: f,
                    value: f.default_value(),
                })
                .collect(),
        },
        PropSchema::RecentDocuments { .. } => PropValue::RecentDocuments(Vec::new()),
        PropSchema::PatcherSettings { .. } => PropValue::PatcherSettings(Vec::new()),
    }
}

impl PropSchema {
    fn name(&self) -> &'static str {
        match self {
            PropSchema::Item { def, .. } => def.name,
            PropSchema::Nested { def } => def.name,
            PropSchema::RecentDocuments { name } | PropSchema::PatcherSettings { name } => name,
        }
    }

    fn child_name(&self) -> Option<&'static str> {
        match self {
            PropSchema::Item {
                def,
                attribute: false,
            } => Some(def.name),
            PropSchema::Item {
                attribute: true, ..
            } => None,
            PropSchema::Nested { def } => Some(def.name),
            PropSchema::RecentDocuments { name } | PropSchema::PatcherSettings { name } => {
                Some(name)
            }
        }
    }
}

fn write_section(out: &mut String, section: &SectionValues) {
    let attrs = section
        .props
        .iter()
        .filter_map(|p| match p {
            PropValue::Attribute { schema, value } => Some((*schema, value)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let has_children = section
        .props
        .iter()
        .any(|p| !matches!(p, PropValue::Attribute { .. }));

    let _ = write!(out, "    <{}", section.schema.name);
    for (schema, value) in &attrs {
        let rendered = schema
            .kind
            .to_config_string(value)
            .unwrap_or_else(|_| value.display());
        let _ = write!(out, " {}=\"{}\"", schema.name, xml::escape_attr(&rendered));
    }
    if !has_children {
        out.push_str(" />\n");
        return;
    }
    out.push_str(">\n");

    for prop in &section.props {
        match prop {
            PropValue::Attribute { .. } => {}
            PropValue::Item { schema, value } => {
                write_item(out, "        ", schema, value);
            }
            PropValue::Nested { schema, fields } => {
                let _ = write!(out, "        <{}", schema.name);
                for field in fields {
                    let rendered = field
                        .schema
                        .kind
                        .to_config_string(&field.value)
                        .unwrap_or_else(|_| field.value.display());
                    let _ = write!(
                        out,
                        " {}=\"{}\"",
                        field.schema.name,
                        xml::escape_attr(&rendered)
                    );
                }
                out.push_str(" />\n");
            }
            PropValue::RecentDocuments(docs) => {
                let _ = writeln!(out, "        <recentDocuments>");
                out.push_str("            <clear />\n");
                for doc in docs {
                    let _ = writeln!(
                        out,
                        "            <add hash=\"{}\" value=\"{}\" />",
                        xml::escape_attr(&doc.hash),
                        xml::escape_attr(&doc.value)
                    );
                }
                out.push_str("        </recentDocuments>\n");
            }
            PropValue::PatcherSettings(entries) => {
                let _ = writeln!(out, "        <patcherSettings>");
                out.push_str("            <clear />\n");
                for entry in entries {
                    let mut line = format!(
                        "            <add serverName=\"{}\"",
                        xml::escape_attr(&entry.server_name)
                    );
                    if let Some(url) = &entry.url_format {
                        let _ = write!(line, " urlFormat=\"{}\"", xml::escape_attr(url));
                    }
                    if let Some(v) = entry.version0 {
                        let _ = write!(line, " version0=\"{v}\"");
                    }
                    if let Some(v) = entry.version1 {
                        let _ = write!(line, " version1=\"{v}\"");
                    }
                    let _ = write!(line, " maxVersion=\"{}\"", entry.max_version);
                    if let Some(versions) = &entry.versions {
                        let joined = versions
                            .iter()
                            .map(|v| v.to_string())
                            .collect::<Vec<_>>()
                            .join(",");
                        let _ = write!(line, " versions=\"{joined}\"");
                    }
                    line.push_str(" />\n");
                    out.push_str(&line);
                }
                out.push_str("        </patcherSettings>\n");
            }
        }
    }
    let _ = writeln!(out, "    </{}>", section.schema.name);
}

fn write_item(out: &mut String, indent: &str, schema: &ItemSchema, value: &Value) {
    // System.Configuration 은 값이 null 인 int? ConfigItem 을 통째로 생략한다.
    if matches!(value, Value::NullableInt(None)) {
        return;
    }
    let rendered = schema
        .kind
        .to_config_string(value)
        .unwrap_or_else(|_| value.display());
    let _ = writeln!(
        out,
        "{indent}<{} value=\"{}\" />",
        schema.name,
        xml::escape_attr(&rendered)
    );
}

fn write_element(out: &mut String, element: &XElement, depth: usize) {
    let indent = "    ".repeat(depth);
    let _ = write!(out, "{indent}<{}", element.name);
    for (key, value) in &element.attrs {
        let _ = write!(out, " {key}=\"{}\"", xml::escape_attr(value));
    }
    if element.children.is_empty() {
        out.push_str(" />\n");
        return;
    }
    out.push_str(">\n");
    for child in &element.children {
        write_element(out, child, depth + 1);
    }
    let _ = writeln!(out, "{indent}</{}>", element.name);
}

fn section_json(section: &SectionValues) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    for prop in &section.props {
        match prop {
            PropValue::Item { schema, value } | PropValue::Attribute { schema, value } => {
                map.insert(schema.name.to_string(), value.to_json());
            }
            PropValue::Nested { schema, fields } => {
                let mut nested = serde_json::Map::new();
                for field in fields {
                    nested.insert(field.schema.name.to_string(), field.value.to_json());
                }
                map.insert(schema.name.to_string(), serde_json::Value::Object(nested));
            }
            PropValue::RecentDocuments(docs) => {
                let array = docs
                    .iter()
                    .map(|d| {
                        let mut obj = serde_json::Map::new();
                        obj.insert(
                            "hash".to_string(),
                            serde_json::Value::String(d.hash.clone()),
                        );
                        obj.insert(
                            "value".to_string(),
                            serde_json::Value::String(d.value.clone()),
                        );
                        serde_json::Value::Object(obj)
                    })
                    .collect();
                map.insert(
                    "recentDocuments".to_string(),
                    serde_json::Value::Array(array),
                );
            }
            PropValue::PatcherSettings(entries) => {
                let array = entries
                    .iter()
                    .map(|e| {
                        let mut obj = serde_json::Map::new();
                        obj.insert(
                            "serverName".to_string(),
                            serde_json::Value::String(e.server_name.clone()),
                        );
                        obj.insert(
                            "urlFormat".to_string(),
                            e.url_format
                                .clone()
                                .map(serde_json::Value::String)
                                .unwrap_or(serde_json::Value::Null),
                        );
                        obj.insert(
                            "version0".to_string(),
                            e.version0
                                .map(serde_json::Value::from)
                                .unwrap_or(serde_json::Value::Null),
                        );
                        obj.insert(
                            "version1".to_string(),
                            e.version1
                                .map(serde_json::Value::from)
                                .unwrap_or(serde_json::Value::Null),
                        );
                        obj.insert(
                            "maxVersion".to_string(),
                            serde_json::Value::from(e.max_version),
                        );
                        obj.insert(
                            "versions".to_string(),
                            e.versions
                                .as_ref()
                                .map(|v| {
                                    serde_json::Value::Array(
                                        v.iter().map(|n| serde_json::Value::from(*n)).collect(),
                                    )
                                })
                                .unwrap_or(serde_json::Value::Null),
                        );
                        serde_json::Value::Object(obj)
                    })
                    .collect();
                map.insert(
                    "patcherSettings".to_string(),
                    serde_json::Value::Array(array),
                );
            }
        }
    }
    serde_json::Value::Object(map)
}
