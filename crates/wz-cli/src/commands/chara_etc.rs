//! 캐시샵/패키지/배타장비 데이터 조회.
//!
//! 원본 `CharaSimLoader.LoadCommodities` / `LoadExclusiveEquips` /
//! `CashPackage.CreateFromNode` 의 적재 규칙을 그대로 따른다.

use std::path::Path;
use std::sync::Arc;
use wz_core::image::Node;
use wz_core::WzArchive;

fn load_image(path: &Path, image_name: &str) -> Result<Node, Box<dyn std::error::Error>> {
    let archive = WzArchive::open(path)?;
    let tree = archive.read_tree()?;
    let entry = tree
        .root
        .entries
        .iter()
        .find(|entry| entry.name.as_deref() == Some(image_name))
        .ok_or_else(|| format!("이미지를 찾을 수 없습니다: {image_name}"))?;
    let mut node = archive.parse_image_at(entry.offset.ok_or("이미지 오프셋 없음")?)?;
    node.name = Arc::from(image_name);
    Ok(node)
}

pub fn cmd_commodities(
    etc_wz: &Path,
    json: bool,
    limit: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let node = load_image(etc_wz, "Commodity.img")?;
    let mut rows = wz_db::commodities_from_image(&node);
    rows.truncate(limit);

    if json {
        println!("{}", serde_json::to_string_pretty(&rows)?);
    } else {
        println!(
            "{:<11} {:<9} {:>4} {:>7} {:>4} {:>6} {:>4} terms",
            "SN", "item", "cnt", "price", "bonus", "period", "sale"
        );
        for c in rows {
            let term = match (&c.term_end, c.term_start) {
                (Some(end), start) if start > 0 => format!("{start}~{end}"),
                (Some(end), _) => end.clone(),
                (None, start) if start > 0 => format!("{start}~"),
                _ => String::new(),
            };
            println!(
                "{:<11} {:<9} {:>4} {:>7} {:>4} {:>6} {:>4} {}",
                c.sn, c.item_id, c.count, c.price, c.bonus, c.period, c.on_sale, term
            );
        }
    }
    Ok(())
}

pub fn cmd_cash_packages(
    item_wz: &Path,
    etc_wz: &Path,
    json: bool,
    limit: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let item_root = load_image(item_wz, "0910.img")?;
    let cash_root = load_image(etc_wz, "CashPackage.img")?;
    let mut rows = wz_db::cash_packages_from_images(&item_root, &cash_root);
    rows.truncate(limit);

    if json {
        println!("{}", serde_json::to_string_pretty(&rows)?);
    } else {
        println!("{:<9} {:<4} {:>2} name", "item", "icon", "SN");
        for p in rows {
            println!(
                "{:<9} {:<4} {:>2} {}",
                p.item_id,
                if p.has_icon { "o" } else { "-" },
                p.sn.len(),
                p.name.as_deref().unwrap_or("")
            );
        }
    }
    Ok(())
}

pub fn cmd_exclusive_equips(
    etc_wz: &Path,
    json: bool,
    limit: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let node = load_image(etc_wz, "ExclusiveEquip.img")?;
    let mut rows = wz_db::exclusive_equips_from_image(&node);
    rows.truncate(limit);

    if json {
        println!("{}", serde_json::to_string_pretty(&rows)?);
    } else {
        println!("{:<4} {:>3} info", "id", "n");
        for (id, equip) in rows {
            println!(
                "{:<4} {:>3} {}",
                id,
                equip.items.len(),
                equip.info.as_deref().unwrap_or("")
            );
        }
    }
    Ok(())
}

/// `String/<String_NNN>.wz` 에서 `StringEqp`/`StringItem` 이름만 모은다.
///
/// 원본 `StringLinker` 를 그대로 쓰므로 적재 규칙(UOL·분류 경로)이 C# 과 같다.
fn load_item_names(string_wz: &Path) -> Result<wz_db::ItemNames, Box<dyn std::error::Error>> {
    use wz_db::{Arena, StringLinker};

    let mut linker = StringLinker::new();
    for image in [
        "Eqp.img",
        "Cash.img",
        "Consume.img",
        "Etc.img",
        "Ins.img",
        "Pet.img",
    ] {
        let node = load_image(string_wz, image)?;
        let (arena, root) = Arena::from_wz_node(&node);
        linker.load_image(&arena, image, root);
    }
    Ok(wz_db::ItemNames {
        eqp: linker
            .string_eqp
            .iter()
            .map(|(id, sr)| (*id, sr.name.clone()))
            .collect(),
        item: linker
            .string_item
            .iter()
            .map(|(id, sr)| (*id, sr.name.clone()))
            .collect(),
    })
}

/// 캐시 패키지 하나의 툴팁 **텍스트**를 출력한다.
///
/// 레이아웃(픽셀 폭/열 나눔/아이콘)은 GDI 영역이라 출력하지 않는다.
pub fn cmd_cash_package_tooltip(
    item_wz: &Path,
    etc_wz: &Path,
    string_wz: &Path,
    item_id: i32,
    ani22: bool,
    json: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let item_root = load_image(item_wz, "0910.img")?;
    let cash_root = load_image(etc_wz, "CashPackage.img")?;
    let commodity_root = load_image(etc_wz, "Commodity.img")?;
    let package = wz_db::cash_packages_from_images(&item_root, &cash_root)
        .into_iter()
        .find(|package| package.item_id == item_id)
        .ok_or_else(|| format!("캐시 패키지를 찾을 수 없습니다: {item_id}"))?;

    let names = load_item_names(string_wz)?;
    let mut catalog = wz_db::CommodityCatalog::new(wz_db::commodities_from_image(&commodity_root));
    let style = if ani22 {
        wz_db::CashPackageTooltipStyle::Ani22
    } else {
        wz_db::CashPackageTooltipStyle::Default
    };
    let text = catalog.render_cash_package(&package, &names, style)?;

    if json {
        println!("{}", serde_json::to_string_pretty(&text)?);
        return Ok(());
    }

    println!("{}", text.title);
    for banner in text.plain_banners() {
        println!("{banner}");
    }
    println!();
    println!("{}", text.plain_description());
    println!();
    for item in &text.items {
        let time = item.time.as_deref().unwrap_or("");
        let discount = item.discount.as_deref().unwrap_or("");
        println!(
            "{:<24} {:<20} {:<16} {}",
            item.display_name, item.info, time, discount
        );
    }
    println!();
    println!(
        "{} {}",
        text.total.text,
        text.total.discount.as_deref().unwrap_or("")
    );
    Ok(())
}

/// `String/ToolTipHelp.img` 의 도움말 그룹을 출력한다.
///
/// `path` 를 주면 그 그룹만, 생략하면 전체 그룹을 출력한다.
pub fn cmd_help_tooltip(
    string_wz: &Path,
    path: Option<&str>,
    json: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let node = load_image(string_wz, "ToolTipHelp.img")?;
    if json {
        let value = match path {
            Some(path) => serde_json::to_value(wz_db::help_group_at(&node, path))?,
            None => serde_json::to_value(wz_db::help_groups_from_image(&node))?,
        };
        println!("{}", serde_json::to_string_pretty(&value)?);
        return Ok(());
    }

    let groups = match path {
        Some(path) => wz_db::help_group_at(&node, path).into_iter().collect(),
        None => wz_db::help_groups_from_image(&node),
    };
    for group in groups {
        println!("[{}]", group.path);
        for entry in group.entries {
            let rect = entry.rect();
            println!(
                "  {:<12} ({},{})-({},{})",
                entry.key, rect.left, rect.top, rect.right, rect.bottom
            );
            if let Some(title) = entry.help.title.as_deref().filter(|t| !t.is_empty()) {
                println!("    {title}");
            }
            if let Ok(text) = entry.help.text() {
                if let Some(desc) = text.desc {
                    for line in desc.lines() {
                        println!("    {line}");
                    }
                }
            }
        }
    }
    Ok(())
}
