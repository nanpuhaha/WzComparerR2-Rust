//! 캐시샵/패키지 데이터 모델 — 원본 `Commodity`, `CashPackage`,
//! `ExclusiveEquip`.
//!
//! 원본은 모두 `Wz_Node` 순회만 하는 순수 데이터 파서라 GDI/호스트 의존이
//! 없다. 아이콘은 `BitmapOrigin`(픽셀)이지만, 여기서는 **아이콘이 실제 PNG로
//! 해석되는지**만 기록하고 픽셀은 다루지 않는다.
//!
//! 원본 소스:
//! - `WzComparerR2.Common/CharaSim/Commodity.cs`
//! - `WzComparerR2.Common/CharaSim/CashPackage.cs`
//! - `WzComparerR2.Common/CharaSim/ExclusiveEquip.cs`
//! - `WzComparerR2/CharaSim/CharaSimLoader.cs` (적재 규칙)

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use wz_core::image::{ImageValue, Node};

/// `CommodityPriceInfo` — 가격 비교용 값.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommodityPriceInfo {
    #[serde(rename = "Count")]
    pub count: i32,
    #[serde(rename = "Price")]
    pub price: i32,
    /// `SN / 10000000 == 8` (메소 상품)
    #[serde(rename = "Meso")]
    pub meso: bool,
    /// `gameWorlds` 에 45가 있고 1 또는 0 이 없는 경우
    #[serde(rename = "Reboot")]
    pub reboot: bool,
}

impl Ord for CommodityPriceInfo {
    /// 원본 `CompareTo`: Reboot → Count → Meso → Price 오름차순.
    fn cmp(&self, other: &Self) -> Ordering {
        self.reboot
            .cmp(&other.reboot)
            .then(self.count.cmp(&other.count))
            .then(self.meso.cmp(&other.meso))
            .then(self.price.cmp(&other.price))
    }
}

impl PartialOrd for CommodityPriceInfo {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// `Commodity.CreateFromNode`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Commodity {
    #[serde(rename = "SN")]
    pub sn: i32,
    #[serde(rename = "ItemId")]
    pub item_id: i32,
    #[serde(rename = "Count")]
    pub count: i32,
    #[serde(rename = "Price")]
    pub price: i32,
    #[serde(rename = "Bonus")]
    pub bonus: i32,
    #[serde(rename = "Period")]
    pub period: i32,
    #[serde(rename = "Priority")]
    pub priority: i32,
    #[serde(rename = "ReqPOP")]
    pub req_pop: i32,
    #[serde(rename = "ReqLEV")]
    pub req_lev: i32,
    #[serde(rename = "Gender")]
    pub gender: i32,
    #[serde(rename = "OnSale")]
    pub on_sale: i32,
    #[serde(rename = "Class")]
    pub item_class: i32,
    #[serde(rename = "Limit")]
    pub limit: i32,
    #[serde(rename = "gameWorld")]
    pub game_world: Option<String>,
    #[serde(rename = "gameWorlds")]
    pub game_worlds: Vec<i32>,
    #[serde(rename = "LimitMax")]
    pub limit_max: i32,
    #[serde(rename = "LimitQuestID")]
    pub limit_quest_id: i32,
    #[serde(rename = "originalPrice")]
    pub original_price: i32,
    #[serde(rename = "discount")]
    pub discount: i32,
    #[serde(rename = "PbCash")]
    pub pb_cash: i32,
    #[serde(rename = "PbPoint")]
    pub pb_point: i32,
    #[serde(rename = "PbGift")]
    pub pb_gift: i32,
    #[serde(rename = "Refundable")]
    pub refundable: i32,
    #[serde(rename = "WebShop")]
    pub web_shop: i32,
    #[serde(rename = "termStart")]
    pub term_start: i32,
    #[serde(rename = "termEnd")]
    pub term_end: Option<String>,
    #[serde(rename = "PriceInfo")]
    pub price_info: CommodityPriceInfo,
}

/// `Convert.ToString(node.Value)` — 숫자/문자열만 실제 텍스트가 되고
/// 그 외(PNG/벡터 등)는 `Int32.TryParse` 가 실패할 문자열이 된다.
fn convert_to_string(value: Option<&ImageValue>) -> String {
    match value {
        Some(ImageValue::Short(v)) => v.to_string(),
        Some(ImageValue::Int(v)) => v.to_string(),
        Some(ImageValue::Long(v)) => v.to_string(),
        Some(ImageValue::Uint(v)) => v.to_string(),
        Some(ImageValue::Float(v)) => v.to_string(),
        Some(ImageValue::Double(v)) => v.to_string(),
        Some(ImageValue::Bool(v)) => {
            if *v {
                "True".to_string()
            } else {
                "False".to_string()
            }
        }
        Some(ImageValue::Str(v)) | Some(ImageValue::Uol(v)) => v.to_string(),
        _ => String::new(),
    }
}

/// `Int32.TryParse(Convert.ToString(value), out value)` — 실패하면 0.
fn parsed_int(value: Option<&ImageValue>) -> i32 {
    convert_to_string(value).trim().parse::<i32>().unwrap_or(0)
}

/// `Convert.ToString(child.Value)` 를 그대로 반환 (문자열 필드용).
fn text_of(node: &Node) -> String {
    convert_to_string(node.value.as_ref())
}

/// `Wz_Node.Nodes` 에 해당하는 자식 목록. WZ 이미지의 중첩 객체는
/// `ImageValue::Property` 로 감싸여 오므로 [`Node::object_children`] 을 쓴다.
fn object_child<'a>(node: &'a Node, name: &str) -> Option<&'a Node> {
    node.object_children()
        .iter()
        .find(|child| &*child.name == name)
}

fn object_children(node: &Node) -> &[Node] {
    node.object_children()
}

impl Commodity {
    /// `Commodity.CreateFromNode(commodityNode)`.
    pub fn from_node(node: &Node) -> Self {
        let mut c = Commodity::default();
        for sub in object_children(node) {
            let value = parsed_int(sub.value.as_ref());
            match sub.name.as_ref() {
                "SN" => c.sn = value,
                "ItemId" => c.item_id = value,
                "Count" => c.count = value,
                "Price" => c.price = value,
                "Bonus" => c.bonus = value,
                "Period" => c.period = value,
                "Priority" => c.priority = value,
                "ReqPOP" => c.req_pop = value,
                "ReqLEV" => c.req_lev = value,
                "Gender" => c.gender = value,
                "OnSale" => c.on_sale = value,
                "Class" => c.item_class = value,
                "Limit" => c.limit = value,
                "LimitMax" => c.limit_max = value,
                "gameWorld" => {
                    let text = text_of(sub);
                    c.game_worlds = text
                        .split('/')
                        .filter_map(|part| part.parse::<i32>().ok())
                        .collect();
                    c.game_world = Some(text);
                }
                "originalPrice" => c.original_price = value,
                "discount" => c.discount = value,
                "PbCash" => c.pb_cash = value,
                "PbPoint" => c.pb_point = value,
                "PbGift" => c.pb_gift = value,
                "Refundable" => c.refundable = value,
                "WebShop" => c.web_shop = value,
                "termStart" => c.term_start = value,
                "termEnd" => {
                    c.term_end = Some(if value != 0 {
                        // `string.Format("{0:D8}/{1:D2}0000", value/100, value%100)`
                        format!("{:08}/{:02}0000", value / 100, value % 100)
                    } else {
                        text_of(sub)
                    });
                }
                _ => {}
            }
        }

        c.price_info = CommodityPriceInfo {
            count: c.count,
            price: c.price,
            meso: c.sn / 10_000_000 == 8,
            reboot: c.game_worlds.contains(&45)
                && (!c.game_worlds.contains(&1) || !c.game_worlds.contains(&0)),
        };
        c
    }
}

/// `Commodity.img` 이미지 루트를 순회해 숫자 이름 노드만 적재한다
/// (`CharaSimLoader.LoadCommodities`).
pub fn commodities_from_image(root: &Node) -> Vec<Commodity> {
    object_children(root)
        .iter()
        .filter(|node| node.name.parse::<i32>().is_ok())
        .map(Commodity::from_node)
        .collect()
}

/// `CashPackage.CreateFromNode`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CashPackage {
    #[serde(rename = "ItemID")]
    pub item_id: i32,
    pub name: Option<String>,
    pub desc: Option<String>,
    #[serde(rename = "onlyCash")]
    pub only_cash: i32,
    #[serde(rename = "SN")]
    pub sn: Vec<i32>,
    /// `icon` 이 실제 PNG로 해석되는지 (픽셀은 다루지 않는다).
    pub has_icon: bool,
}

/// UOL 경로를 현재 노드의 부모 경로 기준으로 해석한다.
fn resolve_uol<'a>(root: &'a Node, base: &[String], target: &str) -> Option<&'a Node> {
    let mut stack: Vec<&str> = base.iter().map(String::as_str).collect();
    for part in target.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            other => stack.push(other),
        }
    }
    let mut cur = root;
    for part in stack {
        cur = object_child(cur, part)?;
    }
    Some(cur)
}

fn icon_is_png(root: &Node, base: &[String], node: &Node) -> bool {
    match node.value.as_ref() {
        Some(ImageValue::Png(_)) => true,
        Some(ImageValue::Uol(target)) => resolve_uol(root, base, target)
            .map(|resolved| matches!(resolved.value, Some(ImageValue::Png(_))))
            .unwrap_or(false),
        _ => false,
    }
}

impl CashPackage {
    /// `CashPackage.CreateFromNode(itemNode, cashPackageNode, ...)`.
    ///
    /// `icon_base` 는 `item_node` 의 부모 경로(아이템 ID까지)로, UOL 해석에
    /// 쓰인다. `CashPackage.img/<ID>/SN` 의 값들이 `SN` 목록이 된다.
    pub fn from_node(
        item_node: &Node,
        cash_package_node: Option<&Node>,
        image_root: &Node,
        icon_base: &[String],
    ) -> Option<Self> {
        let value = item_node.name.parse::<i32>().ok().or_else(|| {
            item_node
                .name
                .find(".img")
                .filter(|&index| index > 0)
                .and_then(|index| item_node.name[..index].parse::<i32>().ok())
        })?;

        let mut package = CashPackage {
            item_id: value,
            ..Default::default()
        };

        for sub in object_children(item_node) {
            match sub.name.as_ref() {
                "icon" => package.has_icon = icon_is_png(image_root, icon_base, sub),
                "name" => package.name = Some(text_of(sub)),
                "desc" => package.desc = Some(text_of(sub)),
                "onlyCash" => package.only_cash = parsed_int(sub.value.as_ref()),
                _ => {}
            }
        }

        if let Some(sn_node) = cash_package_node.and_then(|node| object_child(node, "SN")) {
            for sub in object_children(sn_node) {
                package.sn.push(parsed_int(sub.value.as_ref()));
            }
        }

        Some(package)
    }
}

/// `CashPackage.img` 를 `0910.img` 의 아이템들과 결합한다.
///
/// `item_root` = `Item/Special/0910.img`, `cash_package_root` =
/// `Etc/CashPackage.img`.
pub fn cash_packages_from_images(item_root: &Node, cash_package_root: &Node) -> Vec<CashPackage> {
    let mut rows = Vec::new();
    for node in object_children(item_root) {
        let Ok(item_id) = node.name.parse::<i32>() else {
            continue;
        };
        let cash_node = cash_package_root.child(&item_id.to_string());
        let base = vec![node.name.to_string()];
        if let Some(package) = CashPackage::from_node(node, cash_node, item_root, &base) {
            rows.push(package);
        }
    }
    rows
}

/// `ExclusiveEquip.CreateFromNode`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExclusiveEquip {
    pub info: Option<String>,
    pub items: Vec<i32>,
    pub msg: Option<String>,
}

impl ExclusiveEquip {
    pub fn from_node(node: &Node) -> Self {
        let mut equip = ExclusiveEquip::default();
        for sub in object_children(node) {
            match sub.name.as_ref() {
                "info" => equip.info = Some(text_of(sub)),
                "item" => {
                    equip.items = object_children(sub)
                        .iter()
                        .map(|item| parsed_int(item.value.as_ref()))
                        .collect();
                }
                "msg" => equip.msg = Some(text_of(sub)),
                _ => {}
            }
        }
        equip
    }
}

/// `CharaSimLoader.LoadExclusiveEquips` — 숫자 인덱스만 적재한다.
pub fn exclusive_equips_from_image(root: &Node) -> Vec<(i32, ExclusiveEquip)> {
    object_children(root)
        .iter()
        .filter_map(|node| node.name.parse::<i32>().ok().map(|id| (id, node)))
        .map(|(id, node)| (id, ExclusiveEquip::from_node(node)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn int(name: &str, value: i32) -> Node {
        Node {
            name: Arc::from(name),
            value: Some(ImageValue::Int(value)),
            children: Vec::new(),
        }
    }

    fn text(name: &str, value: &str) -> Node {
        Node {
            name: Arc::from(name),
            value: Some(ImageValue::Str(Arc::from(value))),
            children: Vec::new(),
        }
    }

    fn property(name: &str, children: Vec<Node>) -> Node {
        Node {
            name: Arc::from(name),
            value: None,
            children,
        }
    }

    #[test]
    fn commodity_parses_worlds_and_price_info() {
        let node = property(
            "110000000",
            vec![
                int("SN", 110_000_000),
                int("ItemId", 5_680_159),
                int("Count", 1),
                int("Price", 2200),
                text("gameWorld", "0/1/45"),
                int("termEnd", 20_241_231),
            ],
        );
        let c = Commodity::from_node(&node);
        assert_eq!(c.game_worlds, vec![0, 1, 45]);
        assert_eq!(c.price_info.count, 1);
        assert_eq!(c.price_info.price, 2200);
        assert!(!c.price_info.meso);
        // 45가 있지만 0/1도 있으므로 reboot 아님
        assert!(!c.price_info.reboot);
        assert_eq!(c.term_end.as_deref(), Some("00202412/310000"));
    }

    #[test]
    fn commodity_reboot_requires_no_regular_world() {
        let node = property("1", vec![int("SN", 1), text("gameWorld", "45/46")]);
        let c = Commodity::from_node(&node);
        assert!(c.price_info.reboot);
    }

    #[test]
    fn commodity_meso_uses_sn_prefix() {
        let node = property("1", vec![int("SN", 80_000_001), int("Price", 1)]);
        assert!(Commodity::from_node(&node).price_info.meso);
    }

    #[test]
    fn exclusive_equip_parses_items() {
        let node = property(
            "0",
            vec![
                text("info", "테스트"),
                property("item", vec![int("0", 100), int("1", 200)]),
                text("msg", "메시지"),
            ],
        );
        let equip = ExclusiveEquip::from_node(&node);
        assert_eq!(equip.info.as_deref(), Some("테스트"));
        assert_eq!(equip.items, vec![100, 200]);
        assert_eq!(equip.msg.as_deref(), Some("메시지"));
    }

    #[test]
    fn cash_package_resolves_uol_icon() {
        let icon = Node {
            name: Arc::from("icon"),
            value: Some(ImageValue::Png(wz_core::image::PngRef {
                width: 1,
                height: 1,
                format: 1,
                scale: 0,
                pages: 0,
                unknown1: 0,
                data_len: 11,
                offset: 0,
                sub_property: None,
            })),
            children: Vec::new(),
        };
        let uol = Node {
            name: Arc::from("icon"),
            value: Some(ImageValue::Uol(Arc::from("../9101000/icon"))),
            children: Vec::new(),
        };
        let first = property("9101000", vec![icon.clone(), text("name", "패키지")]);
        let second = property("9101001", vec![uol, text("name", "패키지2")]);
        let root = property("0910.img", vec![first, second]);
        let sn = property("SN", vec![int("0", 1), int("1", 2)]);
        let cash_root = property("CashPackage.img", vec![property("9101001", vec![sn])]);

        let rows = cash_packages_from_images(&root, &cash_root);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].has_icon);
        assert!(rows[1].has_icon, "UOL ../9101000/icon 이 해석되어야 한다");
        assert_eq!(rows[1].sn, vec![1, 2]);
        assert_eq!(rows[1].name.as_deref(), Some("패키지2"));
    }
}
