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
