//! `CharaSimLoader` — CharaSim 전역 데이터 통합 로더.
//!
//! 원본 `WzComparerR2/CharaSim/CharaSimLoader.cs` 는 세트/아스트라/데스티니/
//! 배타장비/캐시샵 상품을 **한 곳**에 적재하고, CharaSim 위젯들이 그 정적
//! 사전을 참조한다. 여기서는 그 적재 규칙을 [`CharaSimLoader`] 하나로 모은다.
//!
//! # 원본과 다른 점 (데이터 루트를 인자로 받는다)
//!
//! 원본은 `PluginManager.FindWz(...)` 로 이미 **열려 있는** WZ 를 고른다.
//! 그 검색기는 WinForms 호스트(`MainForm.CharaSimLoader_WzFileFinding`)가
//! 이벤트로 주입하는 것이라 헤드리스에서는 쓸 수 없다. 이 모듈은 대신
//! **데이터 루트 경로**를 받아 `Data/<그룹>/*.wz` 를 직접 읽는다.
//!
//! - 그룹 폴더의 모든 `*.wz` 를 이름순으로 훑어 이미지 인덱스를 만든다
//!   (`Etc/Etc_000.wz` … `Etc/Etc_002.wz` 처럼 분할된 파일 전체).
//! - 같은 이미지 이름이 여러 파일에 있으면 **이름순 마지막 파일**이 이긴다.
//!   원본 `Wz_Structure.LoadWzFolder` 가 엔트리 파일에 분할 파일을
//!   `MergeWzFile` 로 합치고 `Wz_Node.Nodes[name]` 이 마지막 중복을 돌려주는
//!   동작과 같다.
//! - 이미지 노드는 그룹/이미지 단위로 **한 번만** 파싱해 캐시한다
//!   (`RefCell`). 원본은 `Wz_Image.TryExtract` 가 이미지 객체에 결과를
//!   보관해 같은 효과를 낸다.
//!
//! 적재 **순서/맵 종류/중복 규칙**은 원본과 같다.
//!
//! | 원본 | Rust |
//! |---|---|
//! | `LoadedSetItems` (`Dictionary<int,SetItem>`) | [`CharaSimLoader::set_items`] (`BTreeMap`) |
//! | `LoadedAstraSubWeapons` | [`CharaSimLoader::astra_sub_weapons`] |
//! | `LoadedDestinyWeapons` | [`CharaSimLoader::destiny_weapons`] |
//! | `LoadedExclusiveEquips` | [`CharaSimLoader::exclusive_equips`] |
//! | `LoadedCommoditiesBySN` | [`CharaSimLoader::commodities_by_sn`] |
//! | `LoadedCommoditiesByItemId` | [`CharaSimLoader::commodities_by_item_id`] |
//! | `LoadedCommodityPricesByItemId[2]` | [`CharaSimLoader::commodity_prices_by_item_id`] |
//!
//! 사전은 `Dictionary` 대신 `BTreeMap` 이다. 키 순서가 결정적이어야
//! 키/요약 다이제스트가 재현되기 때문이다. 값/중복 규칙은 동일하다
//! (나중 항목이 앞 항목을 덮어쓴다).

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sha2::{Digest, Sha256};
use wz_core::image::Node;
use wz_core::WzArchive;
use wz_db::commodity::{Commodity, CommodityPriceInfo, ExclusiveEquip};

use crate::astra_job_req::AstraSubWeaponInfo;
use crate::chara_node::{child, frame_child, get_value_i32};
use crate::set_item::{create_from_node as create_set_item_from_node, SetItem};

/// `Commodity.SN / 10000 == 910` 인 상품만 아이템 ID 사전에 넣는다.
fn is_cash_package_item(item_id: i32) -> bool {
    item_id / 10_000 == 910
}

/// `Etc/SubWeaponTransferData.img/Job` → 아스트라 보조무기 표.
///
/// 원본 `LoadAstraSubWeapons` 의 `idSet` 정렬/인덱스 부여/inner target
/// 재귀 규칙을 그대로 옮겼다. 이미지 루트를 받는 형태라 통합 로더와
/// [`crate::gear::load_astra_sub_weapons`] 가 같은 구현을 공유한다.
pub fn astra_sub_weapons_from_image(root: &Node) -> BTreeMap<i32, AstraSubWeaponInfo> {
    let mut result = BTreeMap::new();
    let Some(job_root) = child(root, "Job") else {
        return result;
    };

    let mut id_set: Vec<i32> = Vec::new();
    let insert =
        |job_id: i32, id_set: &mut Vec<i32>, result: &mut BTreeMap<i32, AstraSubWeaponInfo>| {
            id_set.sort_unstable();
            for (index, id) in id_set.iter().enumerate() {
                result.insert(
                    *id,
                    AstraSubWeaponInfo {
                        id: *id,
                        index: index as i32,
                        job: job_id,
                    },
                );
            }
            id_set.clear();
        };

    for job in job_root.object_children() {
        let Ok(job_id) = job.name.parse::<i32>() else {
            continue;
        };
        let Some(targets) = child(job, "target") else {
            continue;
        };
        for target in targets.object_children() {
            if let Ok(id) = target.name.parse::<i32>() {
                id_set.push(id);
            } else {
                insert(job_id, &mut id_set, &mut result);
                for inner in target.object_children() {
                    if let Ok(inner_id) = inner.name.parse::<i32>() {
                        id_set.push(inner_id);
                    }
                }
                insert(job_id, &mut id_set, &mut result);
            }
        }
        insert(job_id, &mut id_set, &mut result);
    }
    result
}

/// `UI/UIWeaponQuest.img` → 단계별 데스티니 무기 목록 (1·2 단계).
///
/// 원본은 이미지를 못 찾으면 두 엔트리를 만들지 않고 반환한다. 찾았을 때는
/// 항상 1·2 키를 만들고 제로 무기 2개씩을 덧붙인다.
pub fn destiny_weapons_from_image(root: &Node) -> BTreeMap<i32, Vec<i32>> {
    let mut result = BTreeMap::new();
    result.insert(1, Vec::new());
    result.insert(2, Vec::new());

    let phases = [(1, "DestinyWeaponQuest"), (2, "DestinySecondWeaponQuest")];
    for (phase, name) in phases {
        let Some(reward) = child(root, name)
            .and_then(|n| child(n, "rewardList"))
            .and_then(|n| child(n, "3"))
        else {
            continue;
        };
        let list = result.entry(phase).or_default();
        for job in reward.object_children() {
            for value in job.object_children() {
                list.push(get_value_i32(Some(value), 0));
            }
        }
    }
    // 제로 무기 — 원본이 상수로 덧붙인다.
    result.entry(1).or_default().extend([1562011, 1572011]);
    result.entry(2).or_default().extend([1562012, 1572012]);
    result
}

/// 한 이미지의 위치 (분할 WZ 파일 + 절대 오프셋).
#[derive(Debug, Clone)]
struct ImageLocation {
    path: PathBuf,
    offset: u64,
}

/// 그룹 폴더 → 이미지 이름 → 위치. 그룹은 처음 필요할 때 만든다.
#[derive(Default)]
struct ImageIndex {
    groups: BTreeMap<String, BTreeMap<String, ImageLocation>>,
}

fn group_wz_files(dir: &Path) -> Vec<PathBuf> {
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

impl ImageIndex {
    /// 그룹 폴더의 이미지 인덱스를 만든다 (이미 있으면 유지).
    fn ensure(&mut self, data_root: &Path, group: &str) {
        if self.groups.contains_key(group) {
            return;
        }
        let mut images: BTreeMap<String, ImageLocation> = BTreeMap::new();
        for path in group_wz_files(&data_root.join(group)) {
            let Ok(archive) = WzArchive::open(&path) else {
                continue;
            };
            let Ok(tree) = archive.read_tree() else {
                continue;
            };
            for entry in &tree.root.entries {
                // node_type 4 = 이미지. 디렉터리(0)·기타는 건너뛴다.
                if entry.node_type != 4 {
                    continue;
                }
                let (Some(name), Some(offset)) = (entry.name.clone(), entry.offset) else {
                    continue;
                };
                // 이름순으로 덮어써 마지막 분할 파일이 이긴다 (C# MergeWzFile).
                images.insert(
                    name.to_string(),
                    ImageLocation {
                        path: path.clone(),
                        offset,
                    },
                );
            }
        }
        self.groups.insert(group.to_string(), images);
    }

    fn get(&self, group: &str, image: &str) -> Option<&ImageLocation> {
        self.groups.get(group)?.get(image)
    }
}

/// 캐시 키. 그룹/이미지 이름을 그대로 합친다.
fn cache_key(group: &str, image: &str) -> String {
    format!("{group}/{image}")
}

/// `CharaSimLoader` 를 한 번에 적재한 결과의 컬렉션 다이제스트.
///
/// `keys_sha256` 은 키를 10진수 오름차순으로 `\n` 결합한 텍스트의 SHA-256,
/// `summary_sha256` 은 같은 순서의 요약 라인을 `\n` 결합한 텍스트의 SHA-256
/// 이다. 빈 컬렉션은 빈 문자열의 SHA-256
/// (`e3b0c442...b855`) 이다. 라인 형식은 [`CharaSimLoader::digests`] 참고.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CollectionDigest {
    pub count: usize,
    pub keys_sha256: String,
    pub summary_sha256: String,
}

impl CollectionDigest {
    fn new(keys: Vec<i64>, lines: Vec<String>) -> Self {
        Self {
            count: keys.len(),
            keys_sha256: sha256_hex(&join_lines(keys.iter().map(|k| k.to_string()))),
            summary_sha256: sha256_hex(&join_lines(lines)),
        }
    }
}

/// 컬렉션별 다이제스트 묶음. C# 하네스 `charaloader` 출력과 같은 모양이다.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CharaIndexDigests {
    pub set_items: CollectionDigest,
    pub astra_sub_weapons: CollectionDigest,
    pub destiny_weapons: CollectionDigest,
    pub exclusive_equips: CollectionDigest,
    pub commodities_by_sn: CollectionDigest,
    pub commodities_by_item_id: CollectionDigest,
    pub commodity_prices_by_item_id: Vec<CollectionDigest>,
}

fn join_lines(lines: impl IntoIterator<Item = String>) -> String {
    lines.into_iter().collect::<Vec<_>>().join("\n")
}

fn sha256_hex(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// `CharaSimLoader` — 원본 정적 클래스의 인스턴스 버전.
///
/// 원본은 전역 정적 사전이지만, 데이터 루트가 실행 환경마다 다르므로
/// 여기서는 인스턴스가 그룹 인덱스와 이미지 캐시를 소유한다.
pub struct CharaSimLoader {
    data_root: PathBuf,
    index: RefCell<ImageIndex>,
    images: RefCell<HashMap<String, Arc<Node>>>,

    pub set_items: BTreeMap<i32, SetItem>,
    pub astra_sub_weapons: BTreeMap<i32, AstraSubWeaponInfo>,
    pub destiny_weapons: BTreeMap<i32, Vec<i32>>,
    pub exclusive_equips: BTreeMap<i32, ExclusiveEquip>,
    pub commodities_by_sn: BTreeMap<i32, Commodity>,
    pub commodities_by_item_id: BTreeMap<i32, Commodity>,
    /// 원본 `LoadedCommodityPricesByItemId` — 2 슬롯 고정.
    pub commodity_prices_by_item_id: [BTreeMap<i32, Vec<CommodityPriceInfo>>; 2],
}

impl CharaSimLoader {
    pub fn new(data_root: impl Into<PathBuf>) -> Self {
        Self {
            data_root: data_root.into(),
            index: RefCell::new(ImageIndex::default()),
            images: RefCell::new(HashMap::new()),
            set_items: BTreeMap::new(),
            astra_sub_weapons: BTreeMap::new(),
            destiny_weapons: BTreeMap::new(),
            exclusive_equips: BTreeMap::new(),
            commodities_by_sn: BTreeMap::new(),
            commodities_by_item_id: BTreeMap::new(),
            commodity_prices_by_item_id: [BTreeMap::new(), BTreeMap::new()],
        }
    }

    pub fn data_root(&self) -> &Path {
        &self.data_root
    }

    /// `Data/<group>/<image>.img` 이미지 루트 노드를 돌려준다.
    ///
    /// 첫 호출에서 그룹 인덱스를 만들고 이미지를 파싱해 캐시한다. 원본
    /// `PluginManager.FindWz(Wz_Type...)` + `FindNodeByPath` 의 결과와 같은
    /// 이미지 루트다. 없으면 `None`.
    pub fn image(&self, group: &str, image: &str) -> Option<Arc<Node>> {
        let key = cache_key(group, image);
        if let Some(node) = self.images.borrow().get(&key) {
            return Some(node.clone());
        }

        let location = {
            let mut index = self.index.borrow_mut();
            index.ensure(&self.data_root, group);
            index
                .get(group, image)
                .map(|location| (location.path.clone(), location.offset))
        }?;

        let archive = WzArchive::open(&location.0).ok()?;
        let mut node = archive.parse_image_at(location.1).ok()?;
        node.name = Arc::from(image);
        let node = Arc::new(node);
        self.images.borrow_mut().insert(key, node.clone());
        Some(node)
    }

    /// `CharaSimLoader.LoadSetItems` — `Etc/SetItemInfo.img` + `Item/ItemOption.img`.
    ///
    /// 둘 중 하나라도 없으면 원본처럼 **아무 것도 하지 않는다**(기존 사전 유지).
    pub fn load_set_items(&mut self) {
        let Some(set_root) = self.image("Etc", "SetItemInfo.img") else {
            return;
        };
        let Some(option_root) = self.image("Item", "ItemOption.img") else {
            return;
        };

        self.set_items.clear();
        for node in set_root.object_children() {
            let Ok(index) = node.name.parse::<i32>() else {
                continue;
            };
            if let Some(set) = create_set_item_from_node(node, Some(&option_root)) {
                self.set_items.insert(index, set);
            }
        }
    }

    /// `CharaSimLoader.LoadAstraSubWeapons` — `Etc/SubWeaponTransferData.img/Job`.
    pub fn load_astra_sub_weapons(&mut self) {
        let Some(root) = self.image("Etc", "SubWeaponTransferData.img") else {
            return;
        };
        if child(&root, "Job").is_none() {
            return;
        }
        self.astra_sub_weapons = astra_sub_weapons_from_image(&root);
    }

    /// `CharaSimLoader.LoadDestinyWeapons` — `UI/UIWeaponQuest.img`.
    pub fn load_destiny_weapons(&mut self) {
        let Some(root) = self.image("UI", "UIWeaponQuest.img") else {
            return;
        };
        self.destiny_weapons = destiny_weapons_from_image(&root);
    }

    /// `CharaSimLoader.LoadExclusiveEquips` — `Etc/ExclusiveEquip.img`.
    pub fn load_exclusive_equips(&mut self) {
        let Some(root) = self.image("Etc", "ExclusiveEquip.img") else {
            return;
        };

        self.exclusive_equips.clear();
        for node in root.object_children() {
            let Ok(index) = node.name.parse::<i32>() else {
                continue;
            };
            self.exclusive_equips
                .insert(index, ExclusiveEquip::from_node(node));
        }
    }

    /// `CharaSimLoader.LoadCommodities` — `Etc/Commodity.img`.
    ///
    /// `slot_idx` 는 원본의 `LoadedCommodityPricesByItemId[slot]` 인덱스다.
    /// 원본은 0/1 만 쓰며 범위 밖이면 `IndexOutOfRangeException` 이다.
    /// 여기서는 범위 밖 슬롯을 무시하고 나머지 적재는 계속한다(문서화된 차이).
    pub fn load_commodities(&mut self, slot_idx: usize) {
        let Some(root) = self.image("Etc", "Commodity.img") else {
            return;
        };

        self.commodities_by_sn.clear();
        self.commodities_by_item_id.clear();
        let slot = match self.commodity_prices_by_item_id.get_mut(slot_idx) {
            Some(slot) => slot,
            None => return,
        };
        slot.clear();

        for node in root.object_children() {
            if node.name.parse::<i32>().is_err() {
                continue;
            }
            let commodity = Commodity::from_node(node);
            self.commodities_by_sn
                .insert(commodity.sn, commodity.clone());
            if is_cash_package_item(commodity.item_id) {
                self.commodities_by_item_id
                    .insert(commodity.item_id, commodity.clone());
            }
            if commodity.on_sale > 0 {
                let prices = slot.entry(commodity.item_id).or_default();
                if commodity.price > 0 {
                    prices.push(commodity.price_info);
                }
            }
        }

        for prices in slot.values_mut() {
            prices.sort();
        }
    }

    /// `Load*IfEmpty` + `LoadCommodities` 를 모두 실행한다.
    ///
    /// 원본 앱 초기화(각 `*IfEmpty`)와 같은 결과를 내되, 항상 다시 적재해
    /// 결정적으로 만든다.
    pub fn load_all(&mut self, commodity_slot: usize) {
        self.load_set_items();
        self.load_astra_sub_weapons();
        self.load_destiny_weapons();
        self.load_exclusive_equips();
        self.load_commodities(commodity_slot);
    }

    /// 원본 `CharaSimLoader.LoadSetItem` — 세트 하나를 새로 만든다.
    ///
    /// 사전을 거치지 않고 `SetItemInfo.img` 를 다시 순회한다(원본과 동일).
    /// 첫 번째 일치 노드만 본다. 없으면 `None`.
    pub fn load_set_item(&self, set_id: i32) -> Option<SetItem> {
        let set_root = self.image("Etc", "SetItemInfo.img")?;
        let option_root = self.image("Item", "ItemOption.img")?;
        for node in set_root.object_children() {
            let Ok(index) = node.name.parse::<i32>() else {
                continue;
            };
            if index == set_id {
                return create_set_item_from_node(node, Some(&option_root));
            }
        }
        None
    }

    /// 원본 `CharaSimLoader.ClearAll` — 사전과 가격 슬롯만 비운다.
    ///
    /// 이미지 캐시는 내부 최적화라 유지한다(관측 가능한 상태가 아니다).
    pub fn clear_all(&mut self) {
        self.set_items.clear();
        self.astra_sub_weapons.clear();
        self.destiny_weapons.clear();
        self.exclusive_equips.clear();
        self.commodities_by_sn.clear();
        self.commodities_by_item_id.clear();
        for prices in &mut self.commodity_prices_by_item_id {
            prices.clear();
        }
    }

    /// 원본 `CharaSimLoader.GetActionDelay` — 액션 한 개의 프레임 delay 합.
    ///
    /// `Character/00002000.img/<action>/<frame>/delay` 의 **절댓값**을 더한다.
    /// 프레임 Canvas 의 mini property 는 [`frame_child`] 로 찾는다
    /// (Rust 파서는 Canvas 부속 값을 `PngRef::sub_property` 에 담는다).
    pub fn get_action_delay(&self, action_name: &str) -> i32 {
        if action_name.is_empty() {
            return 0;
        }
        let Some(body) = self.image("Character", "00002000.img") else {
            return 0;
        };
        let Some(action) = child(&body, action_name) else {
            return 0;
        };

        let mut delay: i32 = 0;
        for frame in action.object_children() {
            if let Some(node) = frame_child(frame, "delay") {
                delay = delay.saturating_add(get_value_i32(Some(node), 0).saturating_abs());
            }
        }
        delay
    }

    /// `Character/00002000.img` 의 액션 이름을 사전순으로 돌려준다.
    ///
    /// `GetActionDelay` 전수 대조용이다.
    pub fn action_names(&self) -> Vec<String> {
        let Some(body) = self.image("Character", "00002000.img") else {
            return Vec::new();
        };
        let mut names: Vec<String> = body
            .object_children()
            .iter()
            .map(|node| node.name.to_string())
            .collect();
        names.sort();
        names
    }

    /// 각 컬렉션의 키/요약 SHA-256. C# 하네스 `charaloader` 와 같은 규칙이다.
    ///
    /// 요약 라인 (오름차순, `|` 구분):
    ///
    /// - 세트: `id|name|completeCount|parts(0/1)|expandToolTip(0/1)|effects|itemIdParts`
    /// - 아스트라: `id|index|job`
    /// - 데스티니: `phase|id,id,...`
    /// - 배타장비: `id|info|item,item,...|msg`
    /// - SN 상품: `SN|ItemId|Count|Price|OnSale|pi.Count|pi.Price|pi.Meso|pi.Reboot`
    /// - 아이템ID 상품: `ItemId|SN`
    /// - 가격 슬롯: `ItemId|Count,Price,Meso,Reboot;...`
    pub fn digests(&self) -> CharaIndexDigests {
        let set_items = CollectionDigest::new(
            self.set_items.keys().map(|key| i64::from(*key)).collect(),
            self.set_items
                .iter()
                .map(|(id, set)| {
                    format!(
                        "{id}|{}|{}|{}|{}|{}|{}",
                        set.set_item_name.as_deref().unwrap_or(""),
                        set.complete_count,
                        u8::from(set.parts),
                        u8::from(set.expand_tool_tip),
                        set.effects.len(),
                        set.item_ids.parts.len(),
                    )
                })
                .collect(),
        );

        let astra_sub_weapons = CollectionDigest::new(
            self.astra_sub_weapons
                .keys()
                .map(|key| i64::from(*key))
                .collect(),
            self.astra_sub_weapons
                .values()
                .map(|info| format!("{}|{}|{}", info.id, info.index, info.job))
                .collect(),
        );

        let destiny_weapons = CollectionDigest::new(
            self.destiny_weapons
                .keys()
                .map(|key| i64::from(*key))
                .collect(),
            self.destiny_weapons
                .iter()
                .map(|(phase, ids)| {
                    let ids = ids.iter().map(i32::to_string).collect::<Vec<_>>().join(",");
                    format!("{phase}|{ids}")
                })
                .collect(),
        );

        let exclusive_equips = CollectionDigest::new(
            self.exclusive_equips
                .keys()
                .map(|key| i64::from(*key))
                .collect(),
            self.exclusive_equips
                .iter()
                .map(|(id, equip)| {
                    let items = equip
                        .items
                        .iter()
                        .map(i32::to_string)
                        .collect::<Vec<_>>()
                        .join(",");
                    format!(
                        "{id}|{}|{items}|{}",
                        equip.info.as_deref().unwrap_or(""),
                        equip.msg.as_deref().unwrap_or("")
                    )
                })
                .collect(),
        );

        let commodities_by_sn = CollectionDigest::new(
            self.commodities_by_sn
                .keys()
                .map(|key| i64::from(*key))
                .collect(),
            self.commodities_by_sn
                .values()
                .map(|item| {
                    format!(
                        "{}|{}|{}|{}|{}|{}|{}|{}|{}",
                        item.sn,
                        item.item_id,
                        item.count,
                        item.price,
                        item.on_sale,
                        item.price_info.count,
                        item.price_info.price,
                        u8::from(item.price_info.meso),
                        u8::from(item.price_info.reboot),
                    )
                })
                .collect(),
        );

        let commodities_by_item_id = CollectionDigest::new(
            self.commodities_by_item_id
                .keys()
                .map(|key| i64::from(*key))
                .collect(),
            self.commodities_by_item_id
                .iter()
                .map(|(item_id, item)| format!("{item_id}|{}", item.sn))
                .collect(),
        );

        let commodity_prices_by_item_id = self
            .commodity_prices_by_item_id
            .iter()
            .map(|slot| {
                CollectionDigest::new(
                    slot.keys().map(|key| i64::from(*key)).collect(),
                    slot.iter()
                        .map(|(item_id, prices)| {
                            let prices = prices
                                .iter()
                                .map(|price| {
                                    format!(
                                        "{},{},{},{}",
                                        price.count,
                                        price.price,
                                        u8::from(price.meso),
                                        u8::from(price.reboot)
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join(";");
                            format!("{item_id}|{prices}")
                        })
                        .collect(),
                )
            })
            .collect();

        CharaIndexDigests {
            set_items,
            astra_sub_weapons,
            destiny_weapons,
            exclusive_equips,
            commodities_by_sn,
            commodities_by_item_id,
            commodity_prices_by_item_id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::image::{ImageValue, Node};

    fn int(name: &str, value: i32) -> Node {
        let mut node = Node::new(name);
        node.value = Some(ImageValue::Int(value));
        node
    }

    fn parent(name: &str, children: Vec<Node>) -> Node {
        let mut node = Node::new(name);
        node.children = children;
        node
    }

    fn canvas(name: &str, delay: Option<i32>) -> Node {
        let mut node = Node::new(name);
        node.value = Some(ImageValue::Png(wz_core::image::PngRef {
            width: 1,
            height: 1,
            format: 1,
            scale: 0,
            pages: 0,
            unknown1: 0,
            data_len: 1,
            offset: 0,
            sub_property: delay.map(|d| {
                std::sync::Arc::new(Node {
                    name: std::sync::Arc::from(""),
                    value: None,
                    children: vec![int("delay", d)],
                })
            }),
        }));
        node
    }

    #[test]
    fn astra_inserts_sorted_index_per_group() {
        let root = parent(
            "SubWeaponTransferData.img",
            vec![parent(
                "Job",
                vec![
                    parent(
                        "112",
                        vec![parent("target", vec![int("3", 0), int("1", 0)])],
                    ),
                    parent(
                        "110",
                        vec![parent(
                            "target",
                            vec![parent("nested", vec![int("9", 0), int("7", 0)])],
                        )],
                    ),
                ],
            )],
        );
        let table = astra_sub_weapons_from_image(&root);
        assert_eq!(table.len(), 4);
        assert_eq!(table[&1].index, 0);
        assert_eq!(table[&1].job, 112);
        assert_eq!(table[&3].index, 1);
        assert_eq!(table[&9].job, 110);
        assert_eq!(table[&9].index, 1);
    }

    #[test]
    fn destiny_appends_zero_weapons() {
        let root = parent(
            "UIWeaponQuest.img",
            vec![
                parent(
                    "DestinyWeaponQuest",
                    vec![parent(
                        "rewardList",
                        vec![parent(
                            "3",
                            vec![parent("job", vec![int("0", 100), int("1", 200)])],
                        )],
                    )],
                ),
                parent("DestinySecondWeaponQuest", vec![]),
            ],
        );
        let table = destiny_weapons_from_image(&root);
        assert_eq!(table[&1], vec![100, 200, 1562011, 1572011]);
        assert_eq!(table[&2], vec![1562012, 1572012]);
    }

    #[test]
    fn action_delay_sums_abs_frame_delays() {
        let body = parent(
            "00002000.img",
            vec![parent(
                "walk1",
                vec![
                    canvas("0", Some(120)),
                    canvas("1", Some(-360)),
                    canvas("2", None),
                ],
            )],
        );
        let mut delay = 0;
        for frame in child(&body, "walk1").unwrap().object_children() {
            if let Some(node) = frame_child(frame, "delay") {
                delay += get_value_i32(Some(node), 0).saturating_abs();
            }
        }
        assert_eq!(delay, 480);

        // 빈 액션 이름과 없는 액션은 0.
        let loader = CharaSimLoader::new("/nonexistent");
        assert_eq!(loader.get_action_delay(""), 0);
        assert_eq!(loader.get_action_delay("walk1"), 0);
    }

    #[test]
    fn digests_match_line_rules() {
        let mut loader = CharaSimLoader::new("/nonexistent");
        let set = SetItem {
            set_item_id: 3,
            set_item_name: Some("세트".into()),
            complete_count: 5,
            parts: true,
            ..Default::default()
        };
        loader.set_items.insert(3, set);
        loader.exclusive_equips.insert(
            7,
            ExclusiveEquip {
                info: Some("info".into()),
                items: vec![1, 2],
                msg: None,
            },
        );
        let digests = loader.digests();
        assert_eq!(digests.set_items.count, 1);
        assert_eq!(
            digests.exclusive_equips.summary_sha256,
            sha256_hex("7|info|1,2|")
        );
        assert_eq!(
            digests.set_items.summary_sha256,
            sha256_hex("3|세트|5|1|0|0|0")
        );
        // 빈 컬렉션은 빈 문자열 해시.
        assert_eq!(digests.commodities_by_sn.keys_sha256, sha256_hex(""));
    }
}
