//! `Quest` / `QuestReward` — CharaSim 퀘스트 모델
//! (`WzComparerR2.Common/CharaSim/Quest.cs`, `QuestReward.cs`).
//!
//! # 기존 `wz-db::quest_tooltip` 과의 관계
//!
//! 이 모듈은 `QuestTooltipRenderer` 가 쓰던 텍스트 전용 부분집합을 **대체**한다.
//! 렌더러가 필요로 하던 필드(`name`/`desc`/`lvmin`/`act1_reward` 등)는 모두 이
//! 모델에 있고, [`Quest::summary_lines`] 가 같은 줄 묶음을 낸다. 차이는 원본
//! `Quest` 의 나머지 필드(`QuestInfo/reward`, `medalCategory`, `category`,
//! `Check0Npc`, `state`)를 함께 담는다는 것 뿐이다. 따라서 파싱 로직은 여기
//! 한 곳에만 있다.
//!
//! # `CreateFromNode` 순서 (원본 그대로)
//!
//! 1. ID — `fromInfoNode` 가 있으면 그 값, 없으면 `^(\d+)\.img$`
//! 2. `QuestInfo`(UOL 해석) — 이름/설명 0~2/차단/보상/카테고리/추천/수요
//! 3. `Check/0` — NPC(→ [`Npc`] 모델)/`lvmin`/`lvmax`
//! 4. `Check/1` — `mob`/`item` 요구, `npc`, `infoex`
//! 5. `Act/1` — [`QuestReward::create_from_act1_node`]
//! 6. `recommend` — `lvmin`/`lvmax`(+`lv_limit`)/`except`
//! 7. `demand` — `base`
//!
//! # 원본과 다르게 처리한 지점
//!
//! - `Check0Npc` 는 GDI `Bitmap` 대신 [`Npc`] 모델(GDI 없는 필드)이다
//!   (`docs/parity-inventory.md` 의 아이콘 예외와 같다).
//! - `Quest.Check1Items`/`Check1Infoex` 는 `Dictionary` 지만 삽입 순서를
//!   보존하는 `Vec` 이다 (원본도 add-only 라 열거 순서가 삽입 순서다).
//! - `State` 는 private 필드 + 클램프 setter 대신 [`Quest::state`] /
//!   [`Quest::set_state`] 로 노출한다.

use serde::{Deserialize, Serialize};
use wz_core::image::Node;

use crate::chara_node::{
    child, get_value_i32, get_value_string, resolve_node, resolve_node_path, WzLookup,
};
use crate::npc::Npc;

/// `QuestReward.ItemIDnCount`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestItem {
    pub id: i32,
    pub count: i32,
    pub prob: Option<i32>,
    pub job: i32,
    pub gender: i32,
}

/// `QuestReward.SPnJob`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestSp {
    pub sp: i32,
    pub jobs: Vec<i32>,
}

/// `QuestReward` — `QuestInfo/reward` 와 `Act/1` 보상.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestReward {
    pub exp: i32,
    pub meso: i32,
    pub pop: i32,
    pub pet_tameness: i32,
    pub attr_exps: Vec<(String, i32)>,
    pub items: Vec<QuestItem>,
    pub sps: Vec<QuestSp>,
}

impl QuestReward {
    /// `QuestReward.Count` — `Sps` 는 세지 않는다 (원본 그대로).
    pub fn count(&self) -> i32 {
        i32::from(self.exp > 0)
            + i32::from(self.meso > 0)
            + i32::from(self.pop > 0)
            + i32::from(self.pet_tameness > 0)
            + self.attr_exps.len() as i32
            + self.items.len() as i32
    }

    /// `QuestReward.HasValues`.
    pub fn has_values(&self) -> bool {
        self.count() > 0
    }

    /// `QuestReward.ExpString` — `"경험치 " + Exp.ToString("N0")`.
    pub fn exp_string(&self) -> String {
        format!("경험치 {}", format_n0(self.exp))
    }

    /// `QuestReward.MesoString` — `"메소 " + Meso.ToString("N0")`.
    pub fn meso_string(&self) -> String {
        format!("메소 {}", format_n0(self.meso))
    }

    /// `QuestReward.TotalProb` — 아이템 확률의 절댓값 합.
    pub fn total_prob(&self) -> i32 {
        self.items
            .iter()
            .map(|item| item.prob.unwrap_or(0))
            .sum::<i32>()
            .abs()
    }

    /// `QuestReward.CreateFromNode(rewardNode)` — `QuestInfo/reward`.
    ///
    /// `base` 는 `node` 의 **부모** 경로다 (UOL 해석 기준).
    pub fn create_from_node(root: &Node, base: &[String], node: Option<&Node>) -> Self {
        let Some(node) = node else {
            return QuestReward::default();
        };
        let path = node_path(base, node);
        let mut reward = QuestReward {
            exp: resolved_i32(root, &path, child(node, "exp"), 0),
            meso: resolved_i32(root, &path, child(node, "meso"), 0),
            ..Default::default()
        };
        let item_node = child(node, "item").and_then(|n| resolve_node(root, &path, n));
        if let Some(items) = item_node {
            for item in items.object_children() {
                let id = get_value_i32(child(item, "id"), 0);
                let count = get_value_i32(child(item, "count"), 0);
                if id > 0 && count > 0 {
                    reward.items.push(QuestItem {
                        id,
                        count,
                        ..Default::default()
                    });
                }
            }
        }
        reward
    }

    /// `QuestReward.CreateFromAct1Node(act1Node)`.
    pub fn create_from_act1_node(root: &Node, base: &[String], node: Option<&Node>) -> Self {
        let Some(node) = node else {
            return QuestReward::default();
        };
        let path = node_path(base, node);
        let mut reward = QuestReward {
            exp: resolved_i32(root, &path, child(node, "exp"), 0),
            meso: resolved_i32(root, &path, child(node, "money"), 0),
            pop: resolved_i32(root, &path, child(node, "pop"), 0),
            pet_tameness: resolved_i32(root, &path, child(node, "pettameness"), 0),
            ..Default::default()
        };

        for attr in [
            "charismaEXP",
            "insightEXP",
            "willEXP",
            "craftEXP",
            "senseEXP",
            "charmEXP",
        ] {
            let exp = resolved_i32(root, &path, child(node, attr), 0);
            if exp > 0 {
                reward.attr_exps.push((attr.to_string(), exp));
            }
        }

        let item_node = child(node, "item").and_then(|n| resolve_node(root, &path, n));
        if let Some(items) = item_node {
            for item in items.object_children() {
                let id = get_value_i32(child(item, "id"), 0);
                let count = get_value_i32(child(item, "count"), 0);
                let prob = child(item, "prop").map(|n| get_value_i32(Some(n), 0));
                let job = get_value_i32(child(item, "job"), 0);
                let gender = get_value_i32(child(item, "gender"), 2);
                if id > 0 && count > 0 {
                    reward.items.push(QuestItem {
                        id,
                        count,
                        prob,
                        job,
                        gender,
                    });
                }
            }
        }

        let sp_node = child(node, "sp").and_then(|n| resolve_node(root, &path, n));
        if let Some(sps) = sp_node {
            for entry in sps.object_children() {
                let sp_value = get_value_i32(child(entry, "sp_value"), 0);
                let mut jobs = Vec::new();
                if let Some(job_node) =
                    child(entry, "job").and_then(|n| resolve_node(root, &path, n))
                {
                    for job in job_node.object_children() {
                        let job_id = get_value_i32(Some(job), 0);
                        if job_id > 0 {
                            jobs.push(job_id);
                        }
                    }
                }
                if sp_value > 0 {
                    reward.sps.push(QuestSp { sp: sp_value, jobs });
                }
            }
        }

        reward
    }
}

/// `Quest.Check1Items` 의 한 항목 (`mob0`, `item1` …).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check1Item {
    pub key: String,
    pub id: i32,
    pub count: i32,
}

/// `Quest` — CharaSim 퀘스트.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Quest {
    pub id: i32,
    pub lvmin: i32,
    pub lvmax: i32,
    pub blocked: bool,
    pub lv_limit: bool,
    pub recommend_except: bool,
    pub name: Option<String>,
    pub demand_base: Option<String>,
    pub demand_summary: Option<String>,
    pub place_summary: Option<String>,
    pub reward_summary: Option<String>,
    pub summary: Option<String>,
    /// `Desc[0..3]`.
    pub desc: [Option<String>; 3],
    /// `Check/0/npc` 로 만든 NPC 모델. 원본은 GDI 픽셀까지 담는다.
    pub check0_npc: Option<Npc>,
    pub check1_npc_id: i32,
    /// `QuestInfo/reward`.
    pub reward: QuestReward,
    /// `Act/1`.
    pub act1_reward: QuestReward,
    pub medal_category: i32,
    pub category: Vec<i32>,
    pub check1_items: Vec<Check1Item>,
    pub check1_infoex: Vec<(String, bool)>,
    state: i32,
}

impl Quest {
    /// `new Quest()` — 원본 생성자의 기본값.
    pub fn new() -> Self {
        Quest {
            id: -1,
            ..Default::default()
        }
    }

    /// `Quest.State` — 항상 `0..=2`.
    pub fn state(&self) -> i32 {
        self.state
    }

    /// `Quest.State = value` — `Math.Max(Math.Min(value, 2), 0)`.
    pub fn set_state(&mut self, value: i32) {
        self.state = value.clamp(0, 2);
    }

    /// `Quest.CreateFromNode(node, findNode, wzf, fromInfoNode)`.
    ///
    /// - `base` 는 `node` **자신의 경로**다 (이미지 루트면 빈 슬라이스).
    /// - `from_info_id` 가 `Some` 이면 `node` 는 `QuestInfo` 노드이고 ID 는
    ///   그 값이며 `Check`/`Act` 는 `Quest/…img` 에서 `lookup` 으로 찾는다
    ///   (`QuestInfo.img` 단독 이미지 경로).
    pub fn create_from_node(
        root: &Node,
        base: &[String],
        node: &Node,
        lookup: Option<&dyn WzLookup>,
        from_info_id: Option<i32>,
    ) -> Option<Self> {
        let quest_id = match from_info_id {
            Some(id) => id,
            None => parse_quest_id(&node.name)?,
        };

        let mut quest = Quest::new();
        quest.id = quest_id;

        // `base` 는 `node` 자신의 경로다 (이미지 루트면 빈 경로).
        // `node` 의 자식들은 이 경로를 부모 경로로 쓴다.
        let own_path = base.to_vec();

        // 2. `QuestInfo`
        let info_ctx: Option<(&Node, Vec<String>)> = if from_info_id.is_some() {
            Some((node, own_path.clone()))
        } else {
            child(node, "QuestInfo").and_then(|info| resolve_node_path(root, &own_path, info))
        };
        // 원본은 `recommend`/`demand` 노드를 보관했다가 **`Act/1` 이후**에
        // 적용한다 (Check/0 의 lvmin/lvmax 를 덮어쓴다).
        let mut recommend: Option<Node> = None;
        let mut demand: Option<Node> = None;
        if let Some((info, info_path)) = info_ctx {
            for prop in info.object_children() {
                match prop.name.as_ref() {
                    "name" => quest.name = resolved_string(root, &info_path, Some(prop)),
                    "0" => quest.desc[0] = resolved_string(root, &info_path, Some(prop)),
                    "1" => quest.desc[1] = resolved_string(root, &info_path, Some(prop)),
                    "2" => quest.desc[2] = resolved_string(root, &info_path, Some(prop)),
                    "blocked" => quest.blocked = get_value_i32(Some(prop), 0) == 1,
                    "reward" => {
                        quest.reward = QuestReward::create_from_node(root, &info_path, Some(prop))
                    }
                    "category" => {
                        let category =
                            get_value_string(Some(prop)).unwrap_or_else(|| "0|0".to_string());
                        for part in category.split('|') {
                            if let Ok(value) = part.trim().parse::<i32>() {
                                quest.category.push(value);
                            }
                        }
                    }
                    "medalCategory" => quest.medal_category = get_value_i32(Some(prop), 0),
                    "demandSummary" => {
                        quest.demand_summary = resolved_string(root, &info_path, Some(prop))
                    }
                    "placeSummary" => {
                        quest.place_summary = resolved_string(root, &info_path, Some(prop))
                    }
                    "rewardSummary" => {
                        quest.reward_summary = resolved_string(root, &info_path, Some(prop))
                    }
                    "summary" => quest.summary = resolved_string(root, &info_path, Some(prop)),
                    "recommend" | "demand" => {}
                    _ => {}
                }
            }
            // `recommend`/`demand` 는 UOL 일 수 있어 노드 자체를 보관한다.
            recommend = child(info, "recommend")
                .and_then(|n| resolve_node(root, &info_path, n))
                .cloned();
            demand = child(info, "demand")
                .and_then(|n| resolve_node(root, &info_path, n))
                .cloned();
        }

        // `Check`/`Act` 노드의 경로 (자식 `0`/`1` 의 부모 경로).
        let check_path = child(node, "Check").map(|check| node_path(&own_path, check));

        // 3. `Check/0`
        let check0_owned = find_quest_sub_image(lookup, from_info_id, quest_id, "0");
        let check0 = match check0_owned.as_ref() {
            Some(node) => Some(node),
            None => match &check_path {
                Some(check_path) => child(node, "Check")
                    .and_then(|check| child(check, "0"))
                    .and_then(|n| resolve_node(root, check_path, n)),
                None => None,
            },
        };
        if let Some(check0) = check0 {
            for prop in check0.object_children() {
                match prop.name.as_ref() {
                    "npc" => {
                        let npc_id = get_value_i32(Some(prop), 0);
                        quest.check0_npc = lookup
                            .and_then(|lookup| lookup.find_image(&format!("Npc/{npc_id:07}.img")))
                            .and_then(|image| Npc::create_from_node(&image, &[], &image, lookup));
                    }
                    "lvmin" => quest.lvmin = get_value_i32(Some(prop), 0),
                    "lvmax" => quest.lvmax = get_value_i32(Some(prop), 0),
                    _ => {}
                }
            }
        }

        // 4. `Check/1`
        let check1_owned = find_quest_sub_image(lookup, from_info_id, quest_id, "1");
        let check1 = match check1_owned.as_ref() {
            Some(node) => Some(node),
            None => match &check_path {
                Some(check_path) => child(node, "Check")
                    .and_then(|check| child(check, "1"))
                    .and_then(|n| resolve_node(root, check_path, n)),
                None => None,
            },
        };
        if let Some(check1) = check1 {
            for prop in check1.object_children() {
                match prop.name.as_ref() {
                    "mob" | "item" => {
                        let kind = prop.name.to_string();
                        for sub in prop.object_children() {
                            let id = get_value_i32(child(sub, "id"), 0);
                            let count = get_value_i32(child(sub, "count"), 0);
                            quest.check1_items.push(Check1Item {
                                key: format!("{kind}{}", sub.name),
                                id,
                                count,
                            });
                        }
                    }
                    "npc" => quest.check1_npc_id = get_value_i32(Some(prop), 0),
                    "infoex" => {
                        for sub in prop.object_children() {
                            let variable =
                                get_value_string(child(sub, "exVariable")).unwrap_or_default();
                            let cond = get_value_i32(child(sub, "cond"), 0);
                            if !quest.check1_infoex.iter().any(|(key, _)| key == &variable) {
                                quest.check1_infoex.push((variable, cond > 0));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        // 5. `Act/1`
        let act1_owned = find_quest_sub_image(lookup, from_info_id, quest_id, "act1");
        let act1 = match act1_owned.as_ref() {
            Some(node) => Some(node),
            None => match child(node, "Act") {
                Some(act) => {
                    let act_path = node_path(&own_path, act);
                    child(act, "1").and_then(|n| resolve_node(root, &act_path, n))
                }
                None => None,
            },
        };
        // 찾은 노드(다른 이미지)는 이 이미지의 경로로 UOL 을 풀 수 없으므로
        // base 를 비운다. 실데이터의 `Act/1` 에는 UOL 이 없다.
        let act1_parent_path = match act1_owned.as_ref() {
            Some(_) => Vec::new(),
            None => child(node, "Act")
                .map(|act| node_path(&own_path, act))
                .unwrap_or_default(),
        };
        quest.act1_reward = QuestReward::create_from_act1_node(root, &act1_parent_path, act1);

        // 6~7. `recommend` → `demand` (원본은 Check/Act 이후에 적용한다).
        apply_recommend(&mut quest, recommend.as_ref());
        apply_demand(&mut quest, demand.as_ref());

        Some(quest)
    }

    /// 렌더러가 표시하는 핵심 텍스트(이름/설명/수요/보상 요약).
    ///
    /// `wz-db::quest_tooltip::QuestTooltip::summary_lines` 와 같은 순서다.
    pub fn summary_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(name) = &self.name {
            lines.push(name.clone());
        }
        for desc in self.desc.iter().flatten() {
            lines.push(desc.clone());
        }
        if let Some(base) = self.demand_base.as_ref().filter(|s| !s.is_empty()) {
            lines.push(base.clone());
        }
        if self.act1_reward.exp > 0 {
            lines.push(format!("경험치 {}", self.act1_reward.exp));
        }
        if self.act1_reward.meso > 0 {
            lines.push(format!("메소 {}", self.act1_reward.meso));
        }
        for item in &self.act1_reward.items {
            lines.push(format!("아이템 {} x{}", item.id, item.count));
        }
        lines
    }
}

fn apply_recommend(quest: &mut Quest, node: Option<&Node>) {
    let Some(node) = node else {
        return;
    };
    for prop in node.object_children() {
        match prop.name.as_ref() {
            "lvmin" => quest.lvmin = get_value_i32(Some(prop), 0),
            "lvmax" => {
                quest.lvmax = get_value_i32(Some(prop), 0);
                quest.lv_limit = true;
            }
            "except" => quest.recommend_except = true,
            _ => {}
        }
    }
}

fn apply_demand(quest: &mut Quest, node: Option<&Node>) {
    let Some(node) = node else {
        return;
    };
    for prop in node.object_children() {
        if prop.name.as_ref() == "base" {
            quest.demand_base = get_value_string(Some(prop));
        }
    }
}

fn find_quest_sub_image(
    lookup: Option<&dyn WzLookup>,
    from_info_id: Option<i32>,
    quest_id: i32,
    which: &str,
) -> Option<Node> {
    from_info_id?;
    let lookup = lookup?;
    let path = match which {
        "act1" => format!("Quest/Act.img/{quest_id}/1"),
        other => format!("Quest/Check.img/{quest_id}/{other}"),
    };
    lookup.find_node(&path)
}

/// `Quest/QuestInfo.img/<id>` 처럼 `QuestInfo` 만 있는 이미지용 편의 함수.
pub fn quest_from_info_node(
    image: &Node,
    quest_id: i32,
    lookup: Option<&dyn WzLookup>,
) -> Option<Quest> {
    let info = child(image, &quest_id.to_string())?;
    let base = vec![quest_id.to_string()];
    Quest::create_from_node(image, &base, info, lookup, Some(quest_id))
}

/// 노드의 경로(`base` = 부모 경로).
fn node_path(base: &[String], node: &Node) -> Vec<String> {
    let mut path = base.to_vec();
    path.push(node.name.to_string());
    path
}

/// `node.FindNodeByPath(name).ResolveUol().GetValueEx<int>(default)`.
fn resolved_i32(root: &Node, base: &[String], node: Option<&Node>, default_value: i32) -> i32 {
    match node.and_then(|node| resolve_node(root, base, node)) {
        Some(node) => get_value_i32(Some(node), default_value),
        None => default_value,
    }
}

/// `node.FindNodeByPath(name).ResolveUol().GetValueEx<string>(null)`.
fn resolved_string(root: &Node, base: &[String], node: Option<&Node>) -> Option<String> {
    node.and_then(|node| resolve_node(root, base, node))
        .and_then(|node| get_value_string(Some(node)))
}

/// `Quest` ID — `^(\d+)\.img$`.
pub fn parse_quest_id(text: &str) -> Option<i32> {
    let digits = text.strip_suffix(".img")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// `value.ToString("N0")` — 3자리 콤마 묶음.
fn format_n0(value: i32) -> String {
    let negative = value < 0;
    let digits = value.unsigned_abs().to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if negative {
        format!("-{out}")
    } else {
        out
    }
}

/// `Quest` 를 JSON 으로 — CLI(`wz quest-model`)와 파리티 테스트 공용.
pub fn quest_model_json(quest: &Quest) -> serde_json::Value {
    serde_json::json!({
        "id": quest.id,
        "lvmin": quest.lvmin,
        "lvmax": quest.lvmax,
        "blocked": quest.blocked,
        "lv_limit": quest.lv_limit,
        "recommend_except": quest.recommend_except,
        "name": quest.name,
        "demand_base": quest.demand_base,
        "demand_summary": quest.demand_summary,
        "place_summary": quest.place_summary,
        "reward_summary": quest.reward_summary,
        "summary": quest.summary,
        "desc": quest.desc,
        "check0_npc": quest.check0_npc.as_ref().map(crate::npc::npc_model_json),
        "check1_npc": quest.check1_npc_id,
        "reward": quest.reward,
        "act1_reward": quest.act1_reward,
        "reward_count": quest.reward.count(),
        "act1_reward_count": quest.act1_reward.count(),
        "medal_category": quest.medal_category,
        "category": quest.category,
        "check1_items": quest.check1_items,
        "check1_infoex": quest.check1_infoex,
        "state": quest.state(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::image::ImageValue;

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

    #[test]
    fn parses_quest_info_check_and_act() {
        let root = parent(
            "1000.img",
            vec![
                parent(
                    "QuestInfo",
                    vec![
                        leaf("name", ImageValue::Str("퀘스트".into())),
                        leaf("0", ImageValue::Str("설명".into())),
                        leaf("blocked", ImageValue::Int(1)),
                        leaf("category", ImageValue::Str("0|2".into())),
                        leaf("medalCategory", ImageValue::Int(7)),
                        leaf(
                            "reward",
                            ImageValue::Property(std::sync::Arc::new(parent(
                                "reward",
                                vec![leaf("exp", ImageValue::Int(30))],
                            ))),
                        ),
                        leaf(
                            "recommend",
                            ImageValue::Property(std::sync::Arc::new(parent(
                                "recommend",
                                vec![
                                    leaf("lvmin", ImageValue::Int(20)),
                                    leaf("lvmax", ImageValue::Int(40)),
                                ],
                            ))),
                        ),
                        leaf(
                            "demand",
                            ImageValue::Property(std::sync::Arc::new(parent(
                                "demand",
                                vec![leaf("base", ImageValue::Str("수요".into()))],
                            ))),
                        ),
                    ],
                ),
                parent(
                    "Check",
                    vec![
                        parent("0", vec![leaf("lvmin", ImageValue::Int(10))]),
                        parent(
                            "1",
                            vec![
                                leaf("npc", ImageValue::Int(2000)),
                                parent(
                                    "mob",
                                    vec![parent(
                                        "0",
                                        vec![
                                            leaf("id", ImageValue::Int(100100)),
                                            leaf("count", ImageValue::Int(5)),
                                        ],
                                    )],
                                ),
                                parent(
                                    "infoex",
                                    vec![parent(
                                        "0",
                                        vec![
                                            leaf("exVariable", ImageValue::Str("c".into())),
                                            leaf("cond", ImageValue::Int(1)),
                                        ],
                                    )],
                                ),
                            ],
                        ),
                    ],
                ),
                parent(
                    "Act",
                    vec![parent(
                        "1",
                        vec![leaf(
                            "item",
                            ImageValue::Property(std::sync::Arc::new(parent(
                                "item",
                                vec![parent(
                                    "0",
                                    vec![
                                        leaf("id", ImageValue::Int(4000000)),
                                        leaf("count", ImageValue::Int(3)),
                                        leaf("prop", ImageValue::Int(50)),
                                    ],
                                )],
                            ))),
                        )],
                    )],
                ),
            ],
        );
        let mut quest = Quest::create_from_node(&root, &[], &root, None, None).expect("퀘스트");
        assert_eq!(quest.id, 1000);
        assert_eq!(quest.name.as_deref(), Some("퀘스트"));
        assert_eq!(quest.desc[0].as_deref(), Some("설명"));
        assert!(quest.blocked);
        assert_eq!(quest.category, vec![0, 2]);
        assert_eq!(quest.medal_category, 7);
        assert_eq!(quest.reward.exp, 30);
        assert_eq!(quest.lvmin, 20);
        assert_eq!(quest.lvmax, 40);
        assert!(quest.lv_limit);
        assert_eq!(quest.demand_base.as_deref(), Some("수요"));
        assert_eq!(quest.check1_npc_id, 2000);
        assert_eq!(quest.check1_items.len(), 1);
        assert_eq!(quest.check1_items[0].key, "mob0");
        assert_eq!(quest.check1_items[0].id, 100100);
        assert_eq!(quest.check1_infoex, vec![("c".to_string(), true)]);
        assert_eq!(quest.act1_reward.items[0].prob, Some(50));
        assert_eq!(quest.act1_reward.items[0].gender, 2);
        assert_eq!(quest.state(), 0);
        quest.set_state(5);
        assert_eq!(quest.state(), 2);
        quest.set_state(-1);
        assert_eq!(quest.state(), 0);
    }

    #[test]
    fn category_defaults_to_zero_pair_when_value_missing() {
        let root = parent(
            "1.img",
            vec![parent(
                "QuestInfo",
                vec![leaf("category", ImageValue::Null)],
            )],
        );
        let quest = Quest::create_from_node(&root, &[], &root, None, None).unwrap();
        assert_eq!(quest.category, vec![0, 0]);
    }

    #[test]
    fn reward_filters_nonpositive_counts_and_formats_strings() {
        let root = parent(
            "1.img",
            vec![parent(
                "Act",
                vec![parent(
                    "1",
                    vec![
                        leaf("exp", ImageValue::Int(1234567)),
                        leaf("money", ImageValue::Int(5)),
                        parent(
                            "item",
                            vec![
                                parent(
                                    "0",
                                    vec![
                                        leaf("id", ImageValue::Int(1)),
                                        leaf("count", ImageValue::Int(-1)),
                                    ],
                                ),
                                parent(
                                    "1",
                                    vec![
                                        leaf("id", ImageValue::Int(2)),
                                        leaf("count", ImageValue::Int(1)),
                                        leaf("prop", ImageValue::Int(30)),
                                    ],
                                ),
                            ],
                        ),
                    ],
                )],
            )],
        );
        let reward = QuestReward::create_from_act1_node(
            &root,
            &["Act".to_string()],
            Some(&root.children[0].children[0]),
        );
        assert_eq!(reward.items.len(), 1);
        assert_eq!(reward.items[0].id, 2);
        assert_eq!(reward.items[0].prob, Some(30));
        assert_eq!(reward.exp_string(), "경험치 1,234,567");
        assert_eq!(reward.meso_string(), "메소 5");
        assert_eq!(reward.count(), 3);
        assert_eq!(reward.total_prob(), 30);
    }

    #[test]
    fn from_info_node_reads_check_and_act_from_lookup() {
        use wz_core::image::PngRef;

        struct FixtureLookup {
            check0: Node,
            check1: Node,
            act1: Node,
        }
        impl WzLookup for FixtureLookup {
            fn find_png(&self, _path: &str) -> Option<PngRef> {
                None
            }
            fn find_node(&self, path: &str) -> Option<Node> {
                if path.ends_with("/0") && path.contains("Check") {
                    Some(self.check0.clone())
                } else if path.ends_with("/1") && path.contains("Check") {
                    Some(self.check1.clone())
                } else if path.contains("Act") {
                    Some(self.act1.clone())
                } else {
                    None
                }
            }
        }

        let image = parent(
            "QuestInfo.img",
            vec![parent(
                "1234",
                vec![
                    leaf("name", ImageValue::Str("정보".into())),
                    leaf("blocked", ImageValue::Int(1)),
                ],
            )],
        );
        let lookup = FixtureLookup {
            check0: parent("0", vec![leaf("lvmin", ImageValue::Int(30))]),
            check1: parent(
                "1",
                vec![
                    leaf("npc", ImageValue::Int(4000)),
                    parent(
                        "item",
                        vec![parent(
                            "0",
                            vec![
                                leaf("id", ImageValue::Int(4031001)),
                                leaf("count", ImageValue::Int(2)),
                            ],
                        )],
                    ),
                ],
            ),
            act1: parent("1", vec![leaf("exp", ImageValue::Int(77))]),
        };
        let quest = quest_from_info_node(&image, 1234, Some(&lookup)).expect("퀘스트");
        assert_eq!(quest.id, 1234);
        assert_eq!(quest.name.as_deref(), Some("정보"));
        assert_eq!(quest.lvmin, 30);
        assert_eq!(quest.check1_npc_id, 4000);
        assert_eq!(quest.check1_items[0].key, "item0");
        assert_eq!(quest.act1_reward.exp, 77);
    }

    #[test]
    fn parse_quest_id_accepts_any_digit_count() {
        assert_eq!(parse_quest_id("1000.img"), Some(1000));
        assert_eq!(parse_quest_id("0001000.img"), Some(1000));
        assert_eq!(parse_quest_id("1000"), None);
        assert_eq!(parse_quest_id("abc.img"), None);
    }
}
