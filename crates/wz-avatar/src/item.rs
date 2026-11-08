//! `Item` — CharaSim 아이템 모델 (`WzComparerR2.Common/CharaSim/Item.cs`).
//!
//! 원본은 `ItemBase`(ItemID/Icon/IconRaw/Sample) + `Item`(info/spec/corespec
//! 파싱) 두 클래스다. 여기서는 GDI `BitmapOrigin` 대신 UOL 해석 후
//! [`BitmapOriginRef`] (Png 디스크립터 + origin) 만 담는다.
//!
//! # 원본과 다르게 처리한 지점
//!
//! - **아이콘 픽셀** — 원본은 `BitmapOrigin.CreateFromNode` 가 PNG 를 디코드해
//!   `Bitmap` 을 만든다. macOS 에서는 `System.Drawing` 이 없으므로 UOL/`_inlink`
//!   해석 결과의 `PngRef` 존재·크기·origin 만 남긴다. `Bitmap` 이 null 인
//!   경우의 icon ↔ iconRaw 대체는 **PngRef 존재 여부**로 같은 규칙을 적용한다.
//! - **중복 키** — 원본 `Props.Add`/`Specs.Add`/`CoreSpecs.Add` 는 중복에서
//!   예외를 던진다 (`Item.CreateFromNode` 전체가 실패). 실데이터에 중복이
//!   없어 여기서는 마지막 값이 남는 `insert` 로 완화했다.
//! - **변환 실패** — 원본 `Convert.ToInt32` 는 형식 오류에서 예외를 던진다.
//!   여기서는 `get_value_i32` 가 기본값 0 으로 접는다 (실데이터 해당 없음).
//!
//! # `CreateFromNode` 순서 (그대로 유지)
//!
//! 1. 노드 텍스트에서 ID 파싱 (`"02000000"`, `"02000000.img"`)
//! 2. 아이템 노드가 UOL 이면 해석
//! 3. `info`(UOL 해석) 순회 — icon/iconRaw/sample/lv/damageSkinID/familiarID/
//!    grade/consumableFrom/endUseDate/samplePath/exp/level/addTooltip/default
//! 4. icon ↔ iconRaw 대체
//! 5. `info/customChair/self/tamingMob` → `Props[tamingMob]`
//! 6. `spec` 순회 — recipe / 그 외 enum
//! 7. `corespec` 순회 — `Props[tradeBlock]` 제거, `Ctrl_addMission` 만 남김
//! 8. `type = GetItemType(ItemID)`

use std::collections::BTreeMap;

use wz_core::image::{ImageValue, Node};
use wz_db::item_prop::{ItemCoreSpecType, ItemPropType, ItemSpecType};
use wz_db::item_type::{item_type, ItemType};

use crate::chara_node::{
    bitmap_origin, child, convert_to_string, get_value_i32, get_value_i64, node_text,
    resolve_node_path, BitmapOriginRef,
};
use crate::gear_level_info::{gear_level_json, parse_level_node, GearLevelInfo};

/// `ItemBase.ItemID / 1000000` — `ItemBase.Type` 의 값.
///
/// 원본 `ItemBaseType` 은 `Unknown=0, Equip=1, Consume=2, Install=3, Etc=4,
/// Cash=5` 이고, 프로퍼티는 **캐스트**라 정의되지 않은 값도 나온다. 그래서
/// enum 대신 원본 숫자를 그대로 돌려주는 함수로 둔다.
pub fn item_base_type(item_id: i32) -> i32 {
    item_id / 1_000_000
}

/// `ItemBase.Type` 의 원본 `ItemBaseType` 값.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum ItemBaseType {
    Unknown = 0,
    Equip = 1,
    Consume = 2,
    Install = 3,
    Etc = 4,
    Cash = 5,
}

impl ItemBaseType {
    /// `(ItemBaseType)code` — 정의되지 않은 값은 `None`
    /// (`Enum.GetName` 이 null 인 것과 같다).
    pub fn from_code(code: i32) -> Option<Self> {
        match code {
            0 => Some(Self::Unknown),
            1 => Some(Self::Equip),
            2 => Some(Self::Consume),
            3 => Some(Self::Install),
            4 => Some(Self::Etc),
            5 => Some(Self::Cash),
            _ => None,
        }
    }

    /// `Enum.GetName(typeof(ItemBaseType), ...)`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Unknown => "Unknown",
            Self::Equip => "Equip",
            Self::Consume => "Consume",
            Self::Install => "Install",
            Self::Etc => "Etc",
            Self::Cash => "Cash",
        }
    }

    pub fn code(self) -> i32 {
        self as i32
    }
}

/// `corespec` 한 노드의 요약.
///
/// 원본은 `Wz_Node` 를 그대로 `CoreSpecs` 에 담고, 툴팁 렌더러가
/// `p.Value.Value`(정수), `p.Value.Nodes["desc"]`, `Ctrl_addMob` 의
/// `Nodes["mobID"]`/첫 숫자 이름 자식만 읽는다. 여기서는 그 값들만 남긴다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoreSpecNode {
    /// `subNode.Text` (노드 이름).
    pub name: String,
    /// `Convert.ToInt64(value)` — 변환 불가면 `None`.
    pub value: Option<i64>,
    /// `Convert.ToString(value)` — 변환 불가면 `None`.
    pub text: Option<String>,
    /// 모든 자식의 (이름, `Convert.ToInt64(value)`).
    pub children: Vec<(String, Option<i64>)>,
    /// `Nodes["desc"]` 의 `Convert.ToString` (없으면 빈 문자열).
    pub desc: String,
    /// `Nodes["mobID"]` 의 `Convert.ToInt32` (`Ctrl_addMob` 전용).
    ///
    /// 원본은 노드가 없으면 NRE 지만, 하네스/툴팁 경로는 0 으로 접는다.
    pub mob_id: i32,
    /// `int.TryParse(child.Text)` 가 처음 성공한 자식 이름 (`Ctrl_addMob` 전용).
    pub first_numeric_child: Option<i32>,
}

/// `Item` — CharaSim 아이템.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Item {
    pub item_id: i32,
    pub level: i32,
    pub damage_skin_id: Option<i32>,
    pub consumable_from: Option<String>,
    pub end_use_date: Option<String>,
    pub sample_path: Option<String>,
    /// `info/level` 이 있을 때만 `Some` (원본은 이때 `new List<>()`).
    pub levels: Option<Vec<GearLevelInfo>>,
    pub familiar_id: Option<i32>,
    pub grade: i32,
    pub item_type: ItemType,
    pub props: BTreeMap<ItemPropType, i64>,
    pub specs: BTreeMap<ItemSpecType, i64>,
    pub core_specs: BTreeMap<ItemCoreSpecType, CoreSpecNode>,
    pub add_tooltips: Vec<i32>,
    pub recipes: Vec<i32>,
    pub icon: BitmapOriginRef,
    pub icon_raw: BitmapOriginRef,
    pub sample: BitmapOriginRef,
}

impl Item {
    /// `Item.Cash`.
    pub fn cash(&self) -> bool {
        self.get_boolean_value(ItemPropType::Cash)
    }

    /// `Item.TimeLimited`.
    pub fn time_limited(&self) -> bool {
        self.get_boolean_value(ItemPropType::TimeLimited)
    }

    /// `Item.ShowCosmetic` — `spec/cosmetic` 이 0 보다 크다.
    pub fn show_cosmetic(&self) -> bool {
        self.specs
            .get(&ItemSpecType::Cosmetic)
            .is_some_and(|value| *value > 0)
    }

    /// `Item.GetBooleanValue` — 키가 있고 값이 0 이 아니다.
    pub fn get_boolean_value(&self, prop: ItemPropType) -> bool {
        self.props.get(&prop).is_some_and(|value| *value != 0)
    }

    /// `Item.IsPet`.
    pub fn is_pet(&self) -> bool {
        self.item_type == ItemType::Pet
    }

    /// `ItemBase.Type` (정의되지 않은 값 포함).
    pub fn base_type(&self) -> i32 {
        item_base_type(self.item_id)
    }

    /// `Item.CreateFromNode(node, findNode, wzf)`.
    ///
    /// `image_root` 는 UOL 해석 기준 이미지 노드, `node_base` 는 아이템
    /// 노드까지의 경로(이미지 루트 제외)다. `findNode`/`wzf` 는 다른 WZ
    /// 파일을 찾는 용도라 여기서는 지원하지 않는다 (실데이터 해당 없음).
    pub fn create_from_node(image_root: &Node, node_base: &[String], node: &Node) -> Option<Self> {
        let item_id = parse_item_id(&node.name)?;
        let mut item = Item {
            item_id,
            ..Item::default()
        };

        // msn 데이터는 아이템 노드 자체가 UOL 일 수 있다. 원본은 해석 실패 시
        // ID 만 담은 item 을 돌려준다.
        let mut item_node = node;
        let mut item_path = node_base.to_vec();
        if matches!(node.value, Some(ImageValue::Uol(_))) {
            match resolve_node_path(image_root, node_base, node) {
                Some((resolved, path)) => {
                    item_node = resolved;
                    item_path = path;
                }
                None => return Some(item),
            }
        }

        // 원본: `node.FindNodeByPath("info").ResolveUol()`.
        if let Some(info) = child(item_node, "info") {
            let mut info_base = item_path.clone();
            info_base.push("info".to_string());
            if let Some((info_node, info_path)) = resolve_node_path(image_root, &info_base, info) {
                item.parse_info(image_root, &info_path, info_node);
            }
        }

        item.fix_icons();

        // 원본 `node.FindNodeByPath("info\\customChair\\self\\tamingMob")` —
        // UOL 을 풀지 않는다 (`info` 자체가 UOL 이면 찾지 못한다).
        if let Some(custom_chair) = child(item_node, "info")
            .and_then(|n| child(n, "customChair"))
            .and_then(|n| child(n, "self"))
            .and_then(|n| child(n, "tamingMob"))
        {
            item.props.insert(
                ItemPropType::TamingMob,
                get_value_i64(Some(custom_chair), 0),
            );
        }

        if let Some(spec) = child(item_node, "spec") {
            item.parse_spec(spec);
        }

        if let Some(core_spec) = child(item_node, "corespec") {
            item.parse_core_spec(core_spec);
        }

        item.item_type = item_type(item.item_id);
        Some(item)
    }

    /// `info` 하위 순회.
    fn parse_info(&mut self, image_root: &Node, info_path: &[String], info: &Node) {
        for sub in info.object_children() {
            match sub.name.as_ref() {
                "icon" => {
                    if is_uol_or_png(sub) {
                        self.icon = bitmap_origin(image_root, info_path, sub);
                    }
                }
                "iconRaw" => {
                    if is_uol_or_png(sub) {
                        self.icon_raw = bitmap_origin(image_root, info_path, sub);
                    }
                }
                "sample" => {
                    if is_uol_or_png(sub) {
                        self.sample = bitmap_origin(image_root, info_path, sub);
                    }
                }
                "lv" => self.level = get_value_i32(Some(sub), 0),
                "damageSkinID" => self.damage_skin_id = Some(get_value_i32(Some(sub), 0)),
                "familiarID" => self.familiar_id = Some(get_value_i32(Some(sub), 0)),
                "grade" => self.grade = parse_grade(sub),
                "consumableFrom" => self.consumable_from = Some(convert_to_string(sub)),
                "endUseDate" => self.end_use_date = Some(convert_to_string(sub)),
                "samplePath" => self.sample_path = Some(convert_to_string(sub)),
                "exp" => {
                    for prop in sub.object_children() {
                        let name = format!("exp_{}", prop.name);
                        let Some(prop_type) = ItemPropType::parse_exact(&name) else {
                            continue;
                        };
                        // 원본 `Convert.ToInt32` → `Props` 는 `long`.
                        self.props
                            .insert(prop_type, i64::from(get_value_i32(Some(prop), 0)));
                    }
                }
                "level" => {
                    // 원본은 `info/level/info` 를 UOL 해석 없이 바로 본다.
                    self.levels = Some(parse_level_node(sub));
                    self.props.insert(ItemPropType::Level, 1);
                }
                "addTooltip" => {
                    let children = sub.object_children();
                    if children.is_empty() {
                        self.add_tooltips.push(get_value_i32(Some(sub), 0));
                    } else {
                        for tooltip in children {
                            self.add_tooltips.push(get_value_i32(Some(tooltip), 0));
                        }
                    }
                }
                other => {
                    if other.trim().parse::<i32>().is_err() {
                        if let Some(prop_type) = ItemPropType::parse_exact(other) {
                            // 원본은 변환 불가 값에서 예외를 던지고 `catch`
                            // 로 삼킨다 — 여기서는 넣지 않는다.
                            if let Some(value) = convert_i64(sub) {
                                self.props.insert(prop_type, value);
                            }
                        }
                    }
                }
            }
        }
    }

    /// `spec` 하위 순회.
    fn parse_spec(&mut self, spec: &Node) {
        for sub in spec.object_children() {
            if sub.name.as_ref() == "recipe" {
                if has_no_value(sub) && !sub.object_children().is_empty() {
                    for recipe in sub.object_children() {
                        self.recipes.push(get_value_i32(Some(recipe), 0));
                    }
                } else {
                    self.recipes.push(get_value_i32(Some(sub), 0));
                }
            } else if let Some(spec_type) = ItemSpecType::parse_exact(&sub.name) {
                // 원본 `try/finally` 는 변환 불가에서 예외 — 여기서는 skip.
                if let Some(value) = convert_i64(sub) {
                    self.specs.insert(spec_type, value);
                }
            }
        }
    }

    /// `corespec` 하위 순회.
    fn parse_core_spec(&mut self, core_spec: &Node) {
        self.props.remove(&ItemPropType::TradeBlock);
        for sub in core_spec.object_children() {
            let Some(core_type) = ItemCoreSpecType::parse_exact(&sub.name) else {
                continue;
            };
            self.core_specs.insert(core_type, core_spec_node(sub));
        }
        // 원본: `Ctrl_addMission` 이 있으면 나머지를 모두 제거한다.
        if self
            .core_specs
            .contains_key(&ItemCoreSpecType::CtrlAddMission)
        {
            self.core_specs
                .retain(|key, _| *key == ItemCoreSpecType::CtrlAddMission);
        }
    }

    /// 원본 `Item.CreateFromNode` 의 icon/iconRaw 대체.
    fn fix_icons(&mut self) {
        if self.icon.png.is_none() {
            self.icon = self.icon_raw.clone();
        } else if self.icon_raw.png.is_none() {
            self.icon_raw = self.icon.clone();
        }
    }
}

/// 아이템 노드 텍스트에서 ID 파싱.
///
/// `Int32.TryParse(text)` 가 실패하면 `text.IndexOf(".img")` 앞부분을 다시
/// 시도한다 (`"02000000.img"`). 접두 파싱도 실패하면 `None`.
pub fn parse_item_id(text: &str) -> Option<i32> {
    let text = text.trim();
    if let Ok(id) = text.parse::<i32>() {
        return Some(id);
    }
    let index = text.find(".img")?;
    if index == 0 {
        return None;
    }
    text[..index].trim().parse::<i32>().ok()
}

/// `BitmapOrigin.CreateFromNode` 이 호출되는 값 타입 (`Wz_Uol` 또는 `Wz_Png`).
fn is_uol_or_png(node: &Node) -> bool {
    matches!(
        node.value,
        Some(ImageValue::Uol(_)) | Some(ImageValue::Png(_))
    )
}

/// C# `Value == null` 대응.
///
/// WZ Property 노드는 WzLib 에서 `Value` 가 **null** 이고 자식만 갖는다
/// (`ExtractImg` 의 Property 분기). Rust 트리는 `ImageValue::Property` 로
/// 표현하므로 셋을 모두 "값 없음" 으로 본다.
fn has_no_value(node: &Node) -> bool {
    matches!(
        node.value,
        None | Some(ImageValue::Null) | Some(ImageValue::Property(_))
    )
}

/// `info/grade` — 숫자 문자열이면 그 값, 아니면 이름 표.
fn parse_grade(node: &Node) -> i32 {
    let text = convert_to_string(node);
    if let Ok(value) = text.trim().parse::<i32>() {
        // 원본 `Convert.ToInt32(value)` — 문자열이 숫자면 그 값.
        return value;
    }
    match text.as_str() {
        "rare" => 1,
        "epic" => 2,
        "unique" => 3,
        "legendary" => 4,
        // 원본 `default:` 와 `case "normal":`.
        _ => 0,
    }
}

/// `Convert.ToInt64(node.Value)` — 변환 불가면 `None`, 값이 없으면 `0`.
///
/// C# 은 문자열이 숫자가 아니면 `FormatException`, `Wz_Property`/`Wz_Vector`
/// 등은 `InvalidCastException` 이다. `Item.cs` 는 그 예외를 삼키므로 여기서도
/// `None` 으로 접는다.
fn convert_i64(node: &Node) -> Option<i64> {
    match &node.value {
        None | Some(ImageValue::Null) | Some(ImageValue::Property(_)) => Some(0),
        Some(ImageValue::Int(v)) => Some(i64::from(*v)),
        Some(ImageValue::Short(v)) => Some(i64::from(*v)),
        Some(ImageValue::Uint(v)) => Some(i64::from(*v)),
        Some(ImageValue::Long(v)) => Some(*v),
        // `Convert.ToInt64(double)` 은 banker's rounding, 범위 밖은 예외.
        Some(ImageValue::Float(_)) | Some(ImageValue::Double(_)) => {
            Some(get_value_i64(Some(node), 0))
        }
        Some(ImageValue::Str(text)) | Some(ImageValue::Uol(text)) => text.trim().parse().ok(),
        _ => None,
    }
}

fn core_spec_node(node: &Node) -> CoreSpecNode {
    let children: Vec<(String, Option<i64>)> = node
        .object_children()
        .iter()
        .map(|sub| (sub.name.to_string(), convert_i64(sub)))
        .collect();
    let first_numeric_child = children
        .iter()
        .find_map(|(name, _)| name.trim().parse::<i32>().ok());
    CoreSpecNode {
        name: node.name.to_string(),
        value: convert_i64(node),
        text: convert_text(node),
        children,
        desc: child(node, "desc")
            .map(convert_to_string)
            .unwrap_or_default(),
        mob_id: child(node, "mobID").map_or(0, |mob| get_value_i32(Some(mob), 0)),
        first_numeric_child,
    }
}

/// `Convert.ToString(node.Value)` — Property/Null 은 빈 문자열.
fn convert_text(node: &Node) -> Option<String> {
    if has_no_value(node) {
        return Some(String::new());
    }
    node_text(node)
}

/// `Item` 을 JSON 으로 — CLI(`wz items-model`)와 파리티 테스트 공용.
pub fn item_model_json(item: &Item) -> serde_json::Value {
    let props: Vec<serde_json::Value> = item
        .props
        .iter()
        .map(|(prop, value)| {
            serde_json::json!({
                "value": prop.value(),
                "name": prop.csharp_name(),
                "v": value,
            })
        })
        .collect();
    let specs: Vec<serde_json::Value> = item
        .specs
        .iter()
        .map(|(spec, value)| {
            serde_json::json!({
                "value": spec.value(),
                "name": spec.csharp_name(),
                "v": value,
            })
        })
        .collect();
    let core_specs: Vec<serde_json::Value> = item
        .core_specs
        .iter()
        .map(|(core, node)| {
            serde_json::json!({
                "value": core.value(),
                "name": core.csharp_name(),
                "node": {
                    "name": node.name,
                    "value": node.value,
                    "text": node.text,
                    "children": node.children.iter()
                        .map(|(name, value)| serde_json::json!([name, value]))
                        .collect::<Vec<_>>(),
                    "desc": node.desc,
                    "mob_id": node.mob_id,
                    "first_numeric_child": node.first_numeric_child,
                },
            })
        })
        .collect();
    let levels = item
        .levels
        .as_ref()
        .map(|levels| levels.iter().map(gear_level_json).collect::<Vec<_>>());

    serde_json::json!({
        "id": item.item_id,
        "type": item.item_type.name(),
        "type_code": item.item_type.code(),
        "base_type_code": item.base_type(),
        "base_type": ItemBaseType::from_code(item.base_type()).map(ItemBaseType::name),
        "level": item.level,
        "damage_skin_id": item.damage_skin_id,
        "consumable_from": item.consumable_from,
        "end_use_date": item.end_use_date,
        "sample_path": item.sample_path,
        "familiar_id": item.familiar_id,
        "grade": item.grade,
        "props": props,
        "specs": specs,
        "core_specs": core_specs,
        "add_tooltips": item.add_tooltips,
        "recipes": item.recipes,
        "levels": levels,
        "cash": item.cash(),
        "time_limited": item.time_limited(),
        "show_cosmetic": item.show_cosmetic(),
        "is_pet": item.is_pet(),
        "icon": origin_json(&item.icon),
        "icon_raw": origin_json(&item.icon_raw),
        "sample": origin_json(&item.sample),
    })
}

fn origin_json(frame: &BitmapOriginRef) -> serde_json::Value {
    let png = frame.png.as_ref();
    serde_json::json!({
        "has_png": png.is_some(),
        "width": png.map(|p| p.width).unwrap_or(0),
        "height": png.map(|p| p.height).unwrap_or(0),
        "origin_x": frame.origin.0,
        "origin_y": frame.origin.1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::image::Vec2;

    fn leaf(name: &str, value: ImageValue) -> Node {
        let mut node = Node::new(name);
        node.value = Some(value);
        node
    }

    fn parent(name: &str, children: Vec<Node>) -> Node {
        let mut node = Node::new(name);
        node.children = children;
        node
    }

    fn int(name: &str, value: i32) -> Node {
        leaf(name, ImageValue::Int(value))
    }

    fn png(name: &str, w: i32, h: i32) -> Node {
        leaf(
            name,
            ImageValue::Png(wz_core::image::PngRef {
                width: w,
                height: h,
                format: 1,
                scale: 0,
                pages: 0,
                unknown1: 0,
                data_len: 1,
                offset: 0,
                sub_property: None,
            }),
        )
    }

    #[test]
    fn parses_item_id_from_text_and_img_suffix() {
        assert_eq!(parse_item_id("2000012"), Some(2_000_012));
        assert_eq!(parse_item_id("02000012.img"), Some(2_000_012));
        assert_eq!(parse_item_id(" 2000012 "), Some(2_000_012));
        assert_eq!(parse_item_id(".img"), None);
        assert_eq!(parse_item_id("abc"), None);
        assert_eq!(parse_item_id("abc.img"), None);
    }

    #[test]
    fn create_from_node_reads_info_spec_and_core_spec() {
        let root = parent(
            "0200.img",
            vec![parent(
                "02000012",
                vec![
                    parent(
                        "info",
                        vec![
                            png("icon", 32, 30),
                            int("lv", 3),
                            leaf("consumableFrom", ImageValue::Str("2024-01-01".into())),
                            int("cash", 1),
                            int("tradeBlock", 1),
                            parent("exp", vec![int("minLev", 10), int("maxLev", 20)]),
                            parent("addTooltip", vec![int("0", 7), int("1", 8)]),
                            leaf("grade", ImageValue::Str("unique".into())),
                        ],
                    ),
                    parent("spec", vec![int("cosmetic", 5), int("recipe", 2)]),
                    parent(
                        "corespec",
                        vec![
                            int("Ctrl_mobLv", 30),
                            parent("Ctrl_addMission", vec![int("0", 99), int("desc", 0)]),
                        ],
                    ),
                ],
            )],
        );
        let item_node = &root.children[0];
        let item = Item::create_from_node(&root, &["02000012".to_string()], item_node)
            .expect("아이템이어야 한다");
        assert_eq!(item.item_id, 2_000_012);
        assert_eq!(item.level, 3);
        assert_eq!(item.consumable_from.as_deref(), Some("2024-01-01"));
        assert_eq!(item.grade, 3);
        assert!(item.cash());
        assert!(!item.time_limited());
        assert!(item.show_cosmetic());
        assert_eq!(item.props.get(&ItemPropType::ExpMinLev), Some(&10));
        assert_eq!(item.props.get(&ItemPropType::ExpMaxLev), Some(&20));
        assert_eq!(item.add_tooltips, vec![7, 8]);
        assert_eq!(item.specs.get(&ItemSpecType::Cosmetic), Some(&5));
        assert_eq!(item.recipes, vec![2]);
        // `Ctrl_addMission` 이 있으면 나머지 core spec 은 제거된다.
        assert_eq!(item.core_specs.len(), 1);
        assert!(item
            .core_specs
            .contains_key(&ItemCoreSpecType::CtrlAddMission));
        // corespec 이 있으면 tradeBlock 이 제거된다.
        assert_eq!(item.props.get(&ItemPropType::TradeBlock), None);
        assert_eq!(item.item_type, ItemType::Consume);
        assert_eq!(item.base_type(), 2);
        assert_eq!(
            ItemBaseType::from_code(item.base_type()).map(ItemBaseType::name),
            Some("Consume")
        );
        // iconRaw 가 없으면 icon 을 복제한다.
        assert_eq!(item.icon.png.as_ref().map(|p| p.width), Some(32));
        assert_eq!(item.icon_raw.png.as_ref().map(|p| p.width), Some(32));
    }

    #[test]
    fn level_and_custom_chair_and_uol_icon() {
        let mut source_icon = png("icon", 16, 16);
        source_icon
            .children
            .push(leaf("origin", ImageValue::Vector(Vec2 { x: -3, y: 4 })));
        let root = parent(
            "0300.img",
            vec![
                parent("source", vec![source_icon]),
                parent(
                    "03000000",
                    vec![parent(
                        "info",
                        vec![
                            leaf("icon", ImageValue::Uol("../../source/icon".into())),
                            parent(
                                "customChair",
                                vec![parent("self", vec![int("tamingMob", 1983000)])],
                            ),
                            parent(
                                "level",
                                vec![parent(
                                    "info",
                                    vec![parent("1", vec![int("exp", 10), int("incSTRMin", 1)])],
                                )],
                            ),
                        ],
                    )],
                ),
            ],
        );
        let item_node = &root.children[1];
        let item = Item::create_from_node(&root, &["03000000".to_string()], item_node)
            .expect("아이템이어야 한다");
        assert_eq!(item.props.get(&ItemPropType::TamingMob), Some(&1_983_000));
        let levels = item.levels.as_ref().expect("levels");
        assert_eq!(levels.len(), 1);
        assert_eq!(levels[0].level, 1);
        assert_eq!(item.props.get(&ItemPropType::Level), Some(&1));
        assert_eq!(
            item.icon.png.as_ref().map(|p| (p.width, p.height)),
            Some((16, 16))
        );
        assert_eq!(item.icon.origin, (-3, 4));
        // iconRaw 가 비어 있으므로 icon 을 복제.
        assert_eq!(item.icon_raw.origin, (-3, 4));
    }

    #[test]
    fn item_node_uol_and_non_item_names() {
        let root = parent(
            "0400.img",
            vec![
                parent("real", vec![parent("info", vec![int("cash", 1)])]),
                leaf("04000001", ImageValue::Uol("../real".into())),
                leaf("not_an_item", ImageValue::Int(1)),
            ],
        );
        let uol_item = Item::create_from_node(&root, &["04000001".to_string()], &root.children[1])
            .expect("UOL 아이템");
        assert_eq!(uol_item.item_id, 4_000_001);
        assert!(uol_item.cash());
        assert!(
            Item::create_from_node(&root, &["not_an_item".to_string()], &root.children[2])
                .is_none()
        );
    }

    #[test]
    fn grade_mapping_and_numeric_string() {
        let cases = [
            ("normal", 0),
            ("rare", 1),
            ("epic", 2),
            ("unique", 3),
            ("legendary", 4),
            ("2", 2),
            ("unknown", 0),
        ];
        for (text, want) in cases {
            let node = leaf("grade", ImageValue::Str(text.into()));
            assert_eq!(parse_grade(&node), want, "grade {text}");
        }
        assert_eq!(parse_grade(&int("grade", 4)), 4);
        assert_eq!(parse_grade(&leaf("grade", ImageValue::Null)), 0);
    }
}
