//! 실데이터에서 `Gear`/`SetItem` 을 찾아 읽는 헬퍼.
//!
//! CLI(`wz character`)와 통합 테스트가 같은 로딩 규칙을 쓰도록 둔다.
//! WZ 경로 규칙은 [`crate::loader::item_id_to_slot`]/`slot_dir_name` 과
//! `Character/**/*_NNN.wz` 분할 파일 규칙을 따른다.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use wz_core::WzArchive;

use crate::gear::{Gear, GearDeps};
use crate::loader::{item_id_to_slot, slot_dir_name};
use crate::set_item::{create_from_node, SetItem};

/// `Character/<Category>/*.wz` 디렉터리 목록 (`_Canvas` 제외).
fn character_dirs(data_root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(data_root.join("Character")) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .filter(|path| path.file_name().and_then(|n| n.to_str()) != Some("_Canvas"))
        .collect();
    dirs.sort();
    dirs
}

fn wz_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext == "wz")
        })
        .collect();
    files.sort();
    files
}

/// 아이템 ID 로 장비 이미지를 찾아 `Gear` 로 읽는다.
///
/// 후보 디렉터리는 [`item_id_to_slot`] 로 좁히고, 매핑이 없으면 모든
/// `Character` 카테고리를 순회한다. 파일/이미지가 없으면 `None`.
pub fn load_gear_by_id(data_root: &Path, item_id: i32) -> Option<Gear> {
    let image_name = format!("{item_id:08}.img");
    let deps = GearDeps::load(data_root);
    let candidate_dirs: Vec<PathBuf> = item_id_to_slot(item_id)
        .and_then(slot_dir_name)
        .map(|dir| vec![data_root.join("Character").join(dir)])
        .unwrap_or_else(|| character_dirs(data_root));
    let mut visited = HashSet::new();
    for dir in candidate_dirs {
        for path in wz_files(&dir) {
            if !visited.insert(path.clone()) {
                continue;
            }
            let Ok(archive) = WzArchive::open(&path) else {
                continue;
            };
            let Ok(tree) = archive.read_tree() else {
                continue;
            };
            let Some(entry) = tree
                .root
                .entries
                .iter()
                .find(|entry| entry.name.as_deref() == Some(image_name.as_str()))
            else {
                continue;
            };
            let Some(offset) = entry.offset else {
                continue;
            };
            let Ok(mut node) = archive.parse_image_at(offset) else {
                continue;
            };
            node.name = std::sync::Arc::from(image_name.as_str());
            return Gear::create_from_node(&node, &[], &node, &deps);
        }
    }
    // 슬롯 추론이 틀린 경우 (예: 135xxxx 보조무기) 전체 카테고리를 다시 본다.
    for dir in character_dirs(data_root) {
        for path in wz_files(&dir) {
            if !visited.insert(path.clone()) {
                continue;
            }
            let Ok(archive) = WzArchive::open(&path) else {
                continue;
            };
            let Ok(tree) = archive.read_tree() else {
                continue;
            };
            let Some(entry) = tree
                .root
                .entries
                .iter()
                .find(|entry| entry.name.as_deref() == Some(image_name.as_str()))
            else {
                continue;
            };
            let Some(offset) = entry.offset else {
                continue;
            };
            let Ok(mut node) = archive.parse_image_at(offset) else {
                continue;
            };
            node.name = std::sync::Arc::from(image_name.as_str());
            return Gear::create_from_node(&node, &[], &node, &deps);
        }
    }
    None
}

fn find_image(data_root: &Path, group: &str, image: &str) -> Option<wz_core::image::Node> {
    let dir = data_root.join(group);
    for path in wz_files(&dir) {
        let Ok(archive) = WzArchive::open(&path) else {
            continue;
        };
        let Ok(tree) = archive.read_tree() else {
            continue;
        };
        let Some(entry) = tree
            .root
            .entries
            .iter()
            .find(|entry| entry.name.as_deref() == Some(image))
        else {
            continue;
        };
        let Some(offset) = entry.offset else {
            continue;
        };
        if let Ok(node) = archive.parse_image_at(offset) {
            return Some(node);
        }
    }
    None
}

/// `Etc/SetItemInfo.img` 전체를 `SetItem` 목록으로 읽는다.
///
/// `Item/Item_000.wz` 의 `ItemOption.img` 도 함께 읽어 `Option` 효과를
/// 해석한다. 원본 `CharaSimLoader.LoadSetItems` 와 같은 데이터다.
pub fn load_set_items(data_root: &Path) -> Vec<SetItem> {
    let Some(root) = find_image(data_root, "Etc", "SetItemInfo.img") else {
        return Vec::new();
    };
    let option_root = find_image(data_root, "Item", "ItemOption.img");
    let mut sets = Vec::new();
    for node in root.object_children() {
        if node.name.as_ref().parse::<i32>().is_err() {
            continue;
        }
        if let Some(set) = create_from_node(node, option_root.as_ref()) {
            sets.push(set);
        }
    }
    sets
}
