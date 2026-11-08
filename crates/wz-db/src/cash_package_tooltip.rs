//! 캐시패키지 툴팁의 **텍스트 라인** — 원본
//! `WzComparerR2/CharaSimControl/CashPackageRender.cs` 의
//! `RenderCashPackage` 에서 GDI/레이아웃을 걷어낸 부분.
//!
//! 원본은 `Bitmap`/`Graphics` 로 직접 그리기 때문에 문자열이 중간값으로
//! 남지 않는다. 여기서는 **그리기 직전의 문자열과 순서**를 그대로 모델로
//! 만든다. 레이아웃(열 나눔, 픽셀 폭, 아이콘 위치, 점선)은 다루지 않는다.
//!
//! 순서(원본 `RenderCashPackage`):
//! 1. 제목 — `CashPackage.name`
//! 2. 상단 배너 — 판매기간, 구매 제한 (`topAttrList`)
//! 3. 설명 — `desc` + `onlyCash`/`onlyCashTrade` 분기
//! 4. 아이템별 — 이름/가격/사용기간/할인율
//! 5. 합계 — 원가 합계/현재가 합계/할인율
//!
//! 상태(부수효과)도 그대로 옮겼다. 원본은 `originalPrice == 0` 인 상품을
//! 만나면 `LoadedCommoditiesBySN` 전체를 훑어 같은 아이템/수량/기간/월드의
//! 더 비싼 가격을 **상품 객체에 기록**한다. 그 기록은 이후 패키지 렌더에도
//! 남으므로 [`CommodityCatalog`] 도 값을 보관하고 `&mut` 로 갱신한다.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::commodity::{CashPackage, Commodity};
use crate::format_parser::{self, DocElement};

/// 원본 `CashPackageTooltipRender.Enable22AniStyle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CashPackageTooltipStyle {
    /// 기본(구) 스타일.
    #[default]
    Default,
    /// 22주년/신 스타일 (`#$r` 강조가 더 많이 들어간다).
    Ani22,
}

impl CashPackageTooltipStyle {
    pub fn is_ani22(self) -> bool {
        self == Self::Ani22
    }
}

/// 아이템 ID → 이름 조회.
///
/// 원본 `CashPackageRender` 는 `StringLinker.StringEqp` 를 먼저 보고,
/// 없으면 `StringLinker.StringItem` 을 본다. [`ItemNames`] 가 그 순서를
/// 그대로 구현한다.
pub trait ItemNameSource {
    fn item_name(&self, item_id: i32) -> Option<&str>;
}

/// `StringLinker.StringEqp` / `StringItem` 의 이름만 담는 사전.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemNames {
    /// `String/Eqp.img` 에서 온 이름.
    #[serde(default)]
    pub eqp: BTreeMap<i32, String>,
    /// `String/Cash.img`·`Consume.img`·`Etc.img`·`Ins.img`·`Pet.img` 에서 온 이름.
    #[serde(default)]
    pub item: BTreeMap<i32, String>,
}

impl ItemNames {
    /// `StringEqp.TryGetValue` → `StringItem.TryGetValue` 순서.
    pub fn resolve(&self, item_id: i32) -> Option<&str> {
        self.eqp
            .get(&item_id)
            .or_else(|| self.item.get(&item_id))
            .map(String::as_str)
    }
}

impl ItemNameSource for ItemNames {
    fn item_name(&self, item_id: i32) -> Option<&str> {
        self.resolve(item_id)
    }
}

/// `CharaSimLoader.LoadedCommoditiesBySN` / `LoadedCommoditiesByItemId` 의
/// 삽입 순서와 참조 공유를 흉내내는 카탈로그.
///
/// - `Commodity.img` 의 행 순서를 유지한다(`Dictionary.Values` 열거 순서).
/// - 같은 SN 이 다시 오면 **기존 자리의 값만** 바꾼다(.NET Dictionary 와 동일).
/// - `ItemId / 10000 == 910` 인 상품만 아이템 ID 사전에 들어간다.
#[derive(Debug, Clone, Default)]
pub struct CommodityCatalog {
    values: Vec<Commodity>,
    by_sn: HashMap<i32, usize>,
    by_item_id: HashMap<i32, usize>,
}

impl CommodityCatalog {
    pub fn new(commodities: impl IntoIterator<Item = Commodity>) -> Self {
        let mut catalog = Self::default();
        for commodity in commodities {
            catalog.insert(commodity);
        }
        catalog
    }

    /// `LoadedCommoditiesBySN[SN] = commodity` 에 해당한다.
    pub fn insert(&mut self, commodity: Commodity) {
        let sn = commodity.sn;
        let item_id = commodity.item_id;
        let index = match self.by_sn.get(&sn) {
            Some(&index) => {
                self.values[index] = commodity;
                index
            }
            None => {
                let index = self.values.len();
                self.values.push(commodity);
                self.by_sn.insert(sn, index);
                index
            }
        };
        // `CharaSimLoader.LoadCommodities` 는 910xxxx 만 아이템 ID 사전에 넣는다.
        if item_id / 10000 == 910 {
            self.by_item_id.insert(item_id, index);
        }
    }

    /// `LoadedCommoditiesBySN.Values` 순서.
    pub fn values(&self) -> &[Commodity] {
        &self.values
    }

    pub fn by_sn(&self, sn: i32) -> Option<&Commodity> {
        self.by_sn.get(&sn).map(|&index| &self.values[index])
    }

    pub fn by_item_id(&self, item_id: i32) -> Option<&Commodity> {
        self.by_item_id
            .get(&item_id)
            .map(|&index| &self.values[index])
    }
}

/// 아이템 한 줄에서 그려지는 문자열.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CashPackageTooltipItem {
    /// 상품 SN (`CashPackage.SN[i]`).
    #[serde(rename = "SN")]
    pub sn: i32,
    /// `StringLinker` 에서 온 이름. 없으면 `"(null)"`.
    pub name: String,
    /// 원본이 실제로 그리는 이름 —
    /// 사용기간이 없으면 `TrimEnd('\r','\n')`, 있으면 `Replace("\r\n","")`.
    pub display_name: String,
    /// 가격 줄 (`"3개 1,000캐시"` 같은 형태, 쉼표 없음).
    pub info: String,
    /// `"N일동안 사용 가능"` 또는 `None`.
    pub time: Option<String>,
    /// `"-N%"` 또는 `None`.
    pub discount: Option<String>,
}

/// 합계 줄.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CashPackageTooltipTotal {
    /// 원가 합계 (`totalOriginalPrice`).
    pub original_price: i32,
    /// 현재가 합계 (`totalPrice`).
    pub price: i32,
    /// 원가와 현재가가 다를 때만 `"-N%"`.
    pub discount: Option<String>,
    /// 합계 아이콘 옆에 그려지는 문자열.
    pub text: String,
}

/// 캐시패키지 툴팁 하나의 텍스트 전체.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CashPackageTooltipText {
    #[serde(rename = "ItemID")]
    pub item_id: i32,
    /// 상단 제목 (`CashPackage.name`).
    pub title: String,
    /// 상단 배너. 원본 `topAttrList` 그대로 — `#$r...#` 마크업을 포함한다.
    pub banners: Vec<String>,
    /// 설명. `#` 마크업과 `\n` 을 포함한 원문 그대로.
    pub description: String,
    pub items: Vec<CashPackageTooltipItem>,
    pub total: CashPackageTooltipTotal,
}

impl CashPackageTooltipText {
    /// 마크업을 뺀 배너 텍스트.
    pub fn plain_banners(&self) -> Vec<String> {
        self.banners.iter().map(|line| plain_text(line)).collect()
    }

    /// 마크업을 뺀 설명 텍스트.
    pub fn plain_description(&self) -> String {
        plain_text(&self.description)
    }
}

/// 캐시패키지 툴팁 렌더 실패.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CashPackageTooltipError {
    /// `LoadedCommoditiesBySN[SN]` 에 없는 SN (원본은 KeyNotFoundException).
    MissingCommodity(i32),
    /// `termEnd` 가 `"날짜/시간"` 형식이 아니다 (원본은 FormatException).
    InvalidTermEnd(String),
}

impl fmt::Display for CashPackageTooltipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingCommodity(sn) => write!(f, "상품 SN {sn} 이 Commodity.img 에 없습니다"),
            Self::InvalidTermEnd(end) => write!(f, "termEnd 형식이 잘못되었습니다: {end:?}"),
        }
    }
}

impl std::error::Error for CashPackageTooltipError {}

/// `#` 마크업을 제거한 표시 문자열.
pub fn plain_text(markup: &str) -> String {
    let mut out = String::new();
    for element in format_parser::parse(markup) {
        match element {
            DocElement::Span(span) => out.push_str(&span.text),
            DocElement::LineBreak => out.push('\n'),
        }
    }
    out
}

/// `GearGraphics` 없이 상단 배너 문자열을 만든다.
///
/// `commodity` 는 `LoadedCommoditiesByItemId[CashPackage.ItemID]` 이며,
/// 없으면 `new Commodity()` (모든 값 0, `termEnd == null`) 이다.
pub fn top_banners(commodity: Option<&Commodity>) -> Result<Vec<String>, CashPackageTooltipError> {
    let mut banners = Vec::new();
    let term_start = commodity.map_or(0, |c| c.term_start);
    let term_end = commodity.and_then(|c| c.term_end.clone());

    if term_start > 0 || term_end.is_some() {
        let mut term = String::from("< 판매기간 :");
        if term_start > 0 {
            term.push_str(&format!(
                " {}년 {}월 {}일",
                term_start / 1_000_000,
                (term_start / 10_000) % 100,
                (term_start / 100) % 100
            ));
        }

        if term_start > 0 && term_end.is_some() {
            term.push_str("\n~");
        } else {
            term.push_str(" ~");
        }

        if let Some(end) = term_end {
            let (date, time) = end
                .split_once('/')
                .ok_or_else(|| CashPackageTooltipError::InvalidTermEnd(end.clone()))?;
            let date = date
                .parse::<i32>()
                .map_err(|_| CashPackageTooltipError::InvalidTermEnd(end.clone()))?;
            let time = time
                .parse::<i32>()
                .map_err(|_| CashPackageTooltipError::InvalidTermEnd(end.clone()))?;
            term.push_str(&format!(
                " {}년 {}월 {}일 {}시 {}분 {}초",
                date / 10_000,
                (date / 100) % 100,
                date % 100,
                time / 10_000,
                (time / 100) % 100,
                time % 100
            ));
        }
        term.push_str(" >");
        banners.push(format!("#$r{term}#"));
    }

    if let Some(commodity) = commodity {
        if commodity.limit_max > 0 {
            let limit = match commodity.limit_max {
                1 => "메이플 ID".to_string(),
                2 => "월드".to_string(),
                3 => "넥슨 ID".to_string(),
                other => other.to_string(),
            };
            banners.push(format!("#$r< {limit} 당 구매 제한 >#"));
        } else if commodity.limit > 0 {
            let limit = match commodity.limit {
                // 원본 `case 2:` 는 의도적으로 비어 있다(최초구매).
                2 => None,
                3 => Some("넥슨 ID".to_string()),
                4 => Some("캐릭터".to_string()),
                other => Some(other.to_string()),
            };
            if let Some(limit) = limit {
                banners.push(format!("#$r< {limit} 한정판매 >#"));
            }
        }
    }

    Ok(banners)
}

/// 설명 문자열 (`desc` + `onlyCash`/`onlyCashTrade` 분기).
pub fn description(
    package: &CashPackage,
    only_cash_trade: bool,
    style: CashPackageTooltipStyle,
) -> String {
    let mut desc = package.desc.clone().unwrap_or_default();
    if !desc.is_empty() {
        desc.push('\n');
    }
    if package.only_cash == 0 {
        let bonus = if only_cash_trade {
            "(보너스 아이템 포함)"
        } else {
            "(보너스 아이템 제외)"
        };
        if style.is_ani22() {
            desc.push_str(&format!(
                "#$r넥슨캐시로 구매 시 사용 전 타인과 1회 교환 가능 {bonus}#"
            ));
        } else {
            desc.push_str(&format!(
                "#넥슨캐시로 구매하면 사용 전 1회에 한해 타인과 교환 할 수 있습니다. {bonus}#"
            ));
        }
    } else {
        if style.is_ani22() {
            desc.push_str("#$r넥슨캐시로만 구매 가능#");
        } else {
            desc.push_str("#넥슨캐시로만 구매할 수 있습니다.#");
        }
        if only_cash_trade {
            if style.is_ani22() {
                desc.push_str(
                    "\n#$r넥슨캐시로 구매 시 사용 전 타인과 1회 교환 가능 (보너스 아이템 포함)#",
                );
            } else {
                desc.push_str(
                    "\n#넥슨캐시로 구매하면 사용 전 1회에 한해 타인과 교환 할 수 있습니다. (보너스 아이템 포함)#",
                );
            }
        }
    }
    desc
}

fn display_name(name: &str, has_time: bool) -> String {
    if has_time {
        name.replace("\r\n", "")
    } else {
        name.trim_end_matches(['\r', '\n']).to_string()
    }
}

impl CommodityCatalog {
    /// 원본 `RenderCashPackage` 의 문자열 산출 전체.
    ///
    /// GDI/레이아웃을 제외하고, 그리기 직전 문자열만 순서대로 돌려준다.
    pub fn render_cash_package(
        &mut self,
        package: &CashPackage,
        names: &dyn ItemNameSource,
        style: CashPackageTooltipStyle,
    ) -> Result<CashPackageTooltipText, CashPackageTooltipError> {
        // 원본은 `renderDetail` 진입 전에만 `onlyCashTrade` 를 계산한다.
        // 이름 폭 측정 루프에서 `Bonus == 2` 를 만나면 true 로 남는다.
        let mut only_cash_trade = false;

        // 첫 번째 루프: 이름 폭 계산(레이아웃) 대신 `onlyCashTrade` 만 필요하다.
        for &sn in &package.sn {
            let commodity = self
                .by_sn(sn)
                .ok_or(CashPackageTooltipError::MissingCommodity(sn))?;
            if commodity.bonus == 2 {
                only_cash_trade = true;
            }
        }

        let commodity_package = self.by_item_id(package.item_id);
        let banners = top_banners(commodity_package)?;
        let description = description(package, only_cash_trade, style);

        let mut total_price = 0i32;
        let mut total_original_price = 0i32;
        let mut items = Vec::with_capacity(package.sn.len());

        for &sn in &package.sn {
            // 아래 `originalPrice` 추론은 원본처럼 **카탈로그에 기록**한다.
            let (name, item_id, count, bonus, period, price, original_price, game_world) = {
                let commodity = self
                    .by_sn(sn)
                    .ok_or(CashPackageTooltipError::MissingCommodity(sn))?;
                (
                    names
                        .item_name(commodity.item_id)
                        .unwrap_or("(null)")
                        .to_string(),
                    commodity.item_id,
                    commodity.count,
                    commodity.bonus,
                    commodity.period,
                    commodity.price,
                    commodity.original_price,
                    commodity.game_world.clone(),
                )
            };

            let mut original_price = original_price;
            let mut info = String::new();
            if bonus == 0 {
                if count > 1 {
                    info.push_str(&format!("{count}개 "));
                }
                if original_price == 0 {
                    original_price = self.infer_original_price(item_id, count, period, &game_world);
                    if original_price == price {
                        original_price = 0;
                    }
                    if let Some(index) = self.by_sn.get(&sn).copied() {
                        self.values[index].original_price = original_price;
                    }
                }
                if original_price > 0 && price < original_price {
                    info.push_str(&format!("{original_price}캐시      "));
                    total_original_price += original_price;
                } else {
                    total_original_price += price;
                }
                info.push_str(&format!("{price}캐시"));
                total_price += price;
            } else {
                info.push_str(&format!("{count}개 "));
                if original_price > 0 {
                    info.push_str(&format!("{original_price}캐시"));
                    total_original_price += original_price;
                } else {
                    info.push_str(&format!("{price}캐시"));
                    total_original_price += price;
                }
            }

            let time = (period > 0).then(|| format!("{period}일동안 사용 가능"));
            let discount = (bonus == 0 && original_price > 0 && price < original_price)
                .then(|| format!("-{}%", discount_percent(price, original_price)));

            items.push(CashPackageTooltipItem {
                sn,
                display_name: display_name(&name, time.is_some()),
                name,
                info,
                time,
                discount,
            });
        }

        let (total_text, total_discount) = if total_original_price == total_price {
            (format!("{total_price}캐시"), None)
        } else {
            (
                format!("{total_original_price}캐시     {total_price}캐시"),
                Some(format!(
                    "-{}%",
                    discount_percent(total_price, total_original_price)
                )),
            )
        };

        Ok(CashPackageTooltipText {
            item_id: package.item_id,
            title: package.name.clone().unwrap_or_default(),
            banners,
            description,
            items,
            total: CashPackageTooltipTotal {
                original_price: total_original_price,
                price: total_price,
                discount: total_discount,
                text: total_text,
            },
        })
    }

    /// 원본의 `originalPrice == 0` 추론 루프.
    ///
    /// `LoadedCommoditiesBySN.Values` 를 순서대로 훑으며 **더 비싼** 가격만
    /// 반영하므로 결과는 조건에 맞는 가격의 최댓값이다. 조건에 맞는 값이
    /// 없으면 0.
    fn infer_original_price(
        &self,
        item_id: i32,
        count: i32,
        period: i32,
        game_world: &Option<String>,
    ) -> i32 {
        let mut price = 0;
        for other in &self.values {
            if other.item_id == item_id
                && other.count == count
                && other.period == period
                && &other.game_world == game_world
                && other.price > price
            {
                price = other.price;
            }
        }
        price
    }
}

/// `(int)(100 - 100.0 * price / original)` — C# 의 0 방향 절단.
fn discount_percent(price: i32, original: i32) -> i32 {
    if original == 0 {
        return 0;
    }
    (100.0 - 100.0 * f64::from(price) / f64::from(original)) as i32
}

/// 편의 함수 — 새 카탈로그로 한 패키지만 렌더한다.
///
/// 원본은 정적 사전을 공유하므로 여러 패키지를 연속 렌더할 때는
/// [`CommodityCatalog::render_cash_package`] 를 순서대로 호출해야 한다.
pub fn render_cash_package(
    commodities: Vec<Commodity>,
    package: &CashPackage,
    names: &dyn ItemNameSource,
    style: CashPackageTooltipStyle,
) -> Result<CashPackageTooltipText, CashPackageTooltipError> {
    CommodityCatalog::new(commodities).render_cash_package(package, names, style)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commodity(sn: i32, item_id: i32, price: i32) -> Commodity {
        Commodity {
            sn,
            item_id,
            count: 1,
            price,
            ..Default::default()
        }
    }

    #[test]
    fn top_banners_cover_term_and_limit_branches() {
        // termStart 만.
        let mut c = Commodity {
            term_start: 2024010209,
            ..Default::default()
        };
        assert_eq!(
            top_banners(Some(&c)).unwrap(),
            vec!["#$r< 판매기간 : 2024년 1월 2일 ~ >#"]
        );

        // termEnd 만.
        c.term_start = 0;
        c.term_end = Some("20240102/235900".to_string());
        assert_eq!(
            top_banners(Some(&c)).unwrap(),
            vec!["#$r< 판매기간 : ~ 2024년 1월 2일 23시 59분 0초 >#"]
        );

        // 둘 다 — 원본은 `\n~` 로 줄을 바꾼다.
        c.term_start = 2023123109;
        assert_eq!(
            top_banners(Some(&c)).unwrap(),
            vec!["#$r< 판매기간 : 2023년 12월 31일\n~ 2024년 1월 2일 23시 59분 0초 >#"]
        );

        // LimitMax 1/2/3/기타.
        for (limit_max, label) in [(1, "메이플 ID"), (2, "월드"), (3, "넥슨 ID"), (7, "7")] {
            let c = Commodity {
                limit_max,
                ..Default::default()
            };
            assert_eq!(
                top_banners(Some(&c)).unwrap(),
                vec![format!("#$r< {label} 당 구매 제한 >#")]
            );
        }

        // Limit 2 는 줄이 없다(최초구매), 3/4/기타.
        let c = Commodity {
            limit: 2,
            ..Default::default()
        };
        assert_eq!(top_banners(Some(&c)).unwrap(), Vec::<String>::new());
        for (limit, label) in [(3, "넥슨 ID"), (4, "캐릭터"), (6, "6")] {
            let c = Commodity {
                limit,
                ..Default::default()
            };
            assert_eq!(
                top_banners(Some(&c)).unwrap(),
                vec![format!("#$r< {label} 한정판매 >#")]
            );
        }

        assert_eq!(top_banners(None).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn description_covers_only_cash_and_trade_combinations() {
        let mut package = CashPackage {
            item_id: 9100000,
            name: Some("패키지".to_string()),
            desc: Some("설명".to_string()),
            ..Default::default()
        };
        let default_trade = description(&package, false, CashPackageTooltipStyle::Default);
        assert_eq!(
            default_trade,
            "설명\n#넥슨캐시로 구매하면 사용 전 1회에 한해 타인과 교환 할 수 있습니다. (보너스 아이템 제외)#"
        );
        let ani_trade = description(&package, true, CashPackageTooltipStyle::Ani22);
        assert_eq!(
            ani_trade,
            "설명\n#$r넥슨캐시로 구매 시 사용 전 타인과 1회 교환 가능 (보너스 아이템 포함)#"
        );

        package.only_cash = 1;
        assert_eq!(
            description(&package, false, CashPackageTooltipStyle::Default),
            "설명\n#넥슨캐시로만 구매할 수 있습니다.#"
        );
        assert_eq!(
            description(&package, true, CashPackageTooltipStyle::Default),
            "설명\n#넥슨캐시로만 구매할 수 있습니다.#\n#넥슨캐시로 구매하면 사용 전 1회에 한해 타인과 교환 할 수 있습니다. (보너스 아이템 포함)#"
        );
        assert_eq!(
            description(&package, false, CashPackageTooltipStyle::Ani22),
            "설명\n#$r넥슨캐시로만 구매 가능#"
        );

        package.desc = None;
        assert_eq!(
            description(&package, false, CashPackageTooltipStyle::Ani22),
            "#$r넥슨캐시로만 구매 가능#"
        );
    }

    #[test]
    fn catalog_keeps_insertion_order_and_shared_values() {
        let catalog = CommodityCatalog::new(vec![
            commodity(10, 1000, 100),
            commodity(20, 2000, 200),
            commodity(10, 1000, 300),
        ]);
        assert_eq!(catalog.values().len(), 2);
        assert_eq!(catalog.by_sn(10).unwrap().price, 300);
        assert_eq!(catalog.values()[0].price, 300);
        assert_eq!(catalog.values()[1].price, 200);
    }

    #[test]
    fn original_price_inference_takes_the_max_and_persists() {
        let mut catalog = CommodityCatalog::new(vec![
            commodity(1, 5000000, 100),
            commodity(2, 5000000, 700),
            commodity(3, 5000000, 500),
        ]);
        let package = CashPackage {
            item_id: 9100000,
            name: Some("패키지".to_string()),
            desc: None,
            only_cash: 0,
            sn: vec![1],
            has_icon: false,
        };
        let text = catalog
            .render_cash_package(
                &package,
                &ItemNames::default(),
                CashPackageTooltipStyle::Default,
            )
            .unwrap();
        // 700 이 최댓값이므로 원가 700, 현재가 100, 할인 85%.
        assert_eq!(text.items[0].info, "700캐시      100캐시");
        assert_eq!(text.items[0].discount.as_deref(), Some("-85%"));
        assert_eq!(catalog.by_sn(1).unwrap().original_price, 700);

        // 같은 상품을 다시 렌더해도 기록된 원가를 그대로 쓴다.
        let again = catalog
            .render_cash_package(
                &package,
                &ItemNames::default(),
                CashPackageTooltipStyle::Default,
            )
            .unwrap();
        assert_eq!(again.items[0].info, "700캐시      100캐시");
    }

    #[test]
    fn render_reports_invalid_term_end() {
        let mut catalog = CommodityCatalog::new(vec![commodity(1, 9100000, 100)]);
        catalog.values[0].term_end = Some("broken".to_string());
        let package = CashPackage {
            item_id: 9100000,
            name: Some("패키지".to_string()),
            desc: None,
            only_cash: 0,
            sn: vec![1],
            has_icon: false,
        };
        assert_eq!(
            catalog.render_cash_package(
                &package,
                &ItemNames::default(),
                CashPackageTooltipStyle::Default
            ),
            Err(CashPackageTooltipError::InvalidTermEnd(
                "broken".to_string()
            ))
        );
    }
}
