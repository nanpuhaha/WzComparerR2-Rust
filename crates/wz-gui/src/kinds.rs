//! 종류 표. 도감에서 찾을 수 있는 데이터 종류가 한 줄씩 있다.
//!
//! 새 종류는 [`KINDS`] 에 한 줄을 더한다. 찾기, 종류로 거르기, 작은 그림, 설명은 이 표만 읽으므로
//! 화면을 고치지 않아도 나온다. 데이터는 CLI·MCP 와 같은 연산으로 읽는다.

use std::path::Path;

use serde_json::{json, Value};

use crate::app_ops::AppOps;

/// 데이터 종류 하나.
pub struct Kind {
    /// `string.lookup` 의 `kind` 이기도 하다.
    pub id: &'static str,
    pub name: &'static str,
    /// 대상 마디 아래에서 그림 한 장이 있는 자리. 앞에서부터 찾는다.
    pub still: &'static [&'static str],
    /// 대상 마디 아래에 움직이는 그림이 있는지(동작, 이펙트).
    pub moves: bool,
    /// 이 종류의 이미지가 있는 폴더.
    pub area: &'static str,
    /// 이미지 하나가 통째로 대상 하나면 그 번호. 이미지 이름(`0100100.img`)으로 안다.
    pub image_id: fn(image: &str) -> Option<i32>,
    /// 그렇지 않은 이미지가 대상 여럿을 담으면, 그 대상들이 있는 마디(`""` 는 맨 위).
    pub inside: Option<&'static str>,
    /// 게임 안 설명창 그림을 만드는 연산의 입력. 없으면 설명창이 없다.
    pub window: Option<fn(root: &str, path: &str) -> Window>,
    /// 값과 이어진 것을 읽는다.
    pub detail: fn(&Reader<'_>) -> Result<Detail, String>,
}

impl Kind {
    /// 번호가 `id` 인 것을 보일지. 맨몸의 몸통(`Character/00002000.img`)과 머리(`00012000.img`)는
    /// 이름표에 피부로 올라 있을 때만 장비다.
    pub fn shows(&self, id: i32, named: bool) -> bool {
        named || self.id != "eqp" || id >= 20_000
    }
}

/// 번호로 된 이미지 이름.
fn numbered(image: &str) -> Option<i32> {
    let id = image.strip_suffix(".img")?;
    let digits = !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
    digits.then(|| id.parse().ok())?
}

/// 게임 안 설명창 그림을 만드는 연산.
pub struct Window {
    pub op: &'static str,
    pub input: Value,
    /// 출력에서 PNG 산출물이 있는 자리(JSON 포인터).
    pub png: &'static str,
}

/// 대상의 값과 이어진 것.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Detail {
    /// 이름표에 없는 설명(아이템 속성 등).
    pub notes: Vec<String>,
    /// 이름과 값.
    pub facts: Vec<(String, String)>,
    pub groups: Vec<Group>,
}

/// 이어진 것의 묶음.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub title: &'static str,
    /// [`Kind::id`].
    pub kind: &'static str,
    pub ids: Vec<i32>,
}

/// 대상 하나를 읽는 데 쓰는 것.
pub struct Reader<'a> {
    pub ops: &'a AppOps,
    pub root: &'a Path,
    /// 대상 마디의 가상 경로.
    pub path: &'a str,
    pub id: i32,
}

impl Reader<'_> {
    /// `{"root", "path"}` 만 받는 연산을 부른다.
    fn read(&self, op: &str) -> Result<Value, String> {
        self.read_at(op, self.path, json!({}))
    }

    fn read_at(&self, op: &str, path: &str, mut input: Value) -> Result<Value, String> {
        input["root"] = Value::from(self.root.to_string_lossy());
        input["path"] = Value::from(path);
        self.ops.call(op, &input).map_err(|err| err.message)
    }
}

/// 몬스터가 나오는 맵 묶음의 제목.
pub const PLACES: &str = "나오는 곳";

pub static KINDS: &[Kind] = &[
    Kind {
        id: "mob",
        name: "몬스터",
        still: &["stand", "fly", "move", ""],
        moves: true,
        area: "Mob",
        image_id: numbered,
        inside: None,
        window: Some(|root, path| tooltip_window("mob", root, path)),
        detail: mob,
    },
    Kind {
        id: "map",
        name: "맵",
        still: &["miniMap/canvas"],
        moves: false,
        area: "Map/Map",
        image_id: numbered,
        inside: None,
        window: Some(|root, path| tooltip_window("map", root, path)),
        detail: map,
    },
    Kind {
        id: "skill",
        name: "스킬",
        still: &["icon"],
        moves: true,
        area: "Skill",
        image_id: |_| None,
        inside: Some("skill"),
        window: Some(|root, path| tooltip_window("skill", root, path)),
        detail: skill,
    },
    Kind {
        id: "eqp",
        name: "장비",
        still: &["info/icon", "info/iconRaw", ""],
        moves: false,
        area: "Character",
        image_id: wz_avatar::parse_gear_id,
        inside: None,
        window: Some(|root, path| tooltip_window("gear", root, path)),
        detail: gear,
    },
    Kind {
        id: "item",
        name: "아이템",
        still: &["info/icon", "info/iconRaw", ""],
        moves: false,
        area: "Item",
        // `Item/Pet/5000000.img` 은 아이템 하나이고, `Item/Consume/0200.img` 은 여럿이다.
        image_id: |image| numbered(image).filter(|id| *id >= 1_000_000),
        inside: Some(""),
        window: Some(|root, path| Window {
            op: "item.tooltip_image",
            input: json!({ "root": root, "path": path }),
            png: "/png",
        }),
        detail: item,
    },
    Kind {
        id: "npc",
        name: "NPC",
        still: &["stand", "default", ""],
        moves: true,
        area: "Npc",
        image_id: numbered,
        inside: None,
        window: None,
        detail: npc,
    },
];

/// `id` 종류.
pub fn find(id: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.id == id)
}

fn tooltip_window(kind: &str, root: &str, path: &str) -> Window {
    Window {
        op: "tooltip.image",
        input: json!({ "root": root, "kind": kind, "paths": [path] }),
        png: "/items/0/png",
    }
}

/// `"레벨: 3"`, `"공격력 : +17"` 을 이름과 값으로. 나눌 수 없으면 `None`.
fn fact(line: &str) -> Option<(String, String)> {
    let (name, value) = line
        .split_once(" : ")
        .or_else(|| line.split_once(": "))
        .or_else(|| line.split_once('\n'))?;
    let (name, value) = (name.trim(), value.trim());
    (!name.is_empty() && !value.is_empty()).then(|| (name.to_owned(), value.to_owned()))
}

/// 줄들을 값과 글로 나눈다.
fn split_lines(lines: impl IntoIterator<Item = String>) -> Detail {
    let mut out = Detail::default();
    for line in lines {
        match fact(&line) {
            Some(fact) => out.facts.push(fact),
            None if line.trim().is_empty() => {}
            None => out.notes.push(line.trim().to_owned()),
        }
    }
    out
}

fn strings(value: &Value) -> Vec<String> {
    let text = |v: &Value| v.as_str().map(str::to_owned);
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(text)
        .collect()
}

fn mob(r: &Reader<'_>) -> Result<Detail, String> {
    let out = r.read("mob.tooltip")?;
    let mut detail = split_lines(strings(&out["tooltip"]["blocks"]));
    // 나오는 맵은 값이 아니라 이어진 것으로 보인다. 표가 없는 몬스터도 많다.
    let at = format!("Etc/MobLocation.img/{}", r.id);
    if let Ok(places) = r.read_at("node.get", &at, json!({ "depth": 1, "max_nodes": 1000 })) {
        let mut ids = Vec::new();
        for child in places["node"]["children"].as_array().into_iter().flatten() {
            if let Some(id) = int(&child["value"]) {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        detail.push(PLACES, "map", ids);
    }
    Ok(detail)
}

fn map(r: &Reader<'_>) -> Result<Detail, String> {
    let out = r.read("map.tooltip")?;
    let tip = &out["tooltip"];
    let mut detail = Detail::default();
    for (name, key) in [("음악", "bgm"), ("표지", "map_mark"), ("같은 맵", "link")] {
        match &tip[key] {
            Value::String(v) if !v.is_empty() => detail.facts.push((name.into(), v.clone())),
            Value::Number(v) => detail.facts.push((name.into(), v.to_string())),
            _ => {}
        }
    }
    for (name, key) in [
        ("필요한 스타포스", "barrier"),
        ("필요한 아케인포스", "barrier_arc"),
        ("필요한 어센틱포스", "barrier_aut"),
    ] {
        if let Some(v) = tip[key].as_i64().filter(|v| *v > 0) {
            detail.facts.push((name.into(), v.to_string()));
        }
    }
    let ids = |key: &str| {
        let rows = tip[key].as_array().into_iter().flatten();
        rows.filter_map(|row| int(&row[0])).collect::<Vec<_>>()
    };
    detail.push("이 맵에 나오는 몬스터", "mob", ids("mobs"));
    detail.push("이 맵에 있는 NPC", "npc", ids("npcs"));
    Ok(detail)
}

/// `common` 의 이름 가운데 뜻이 정해진 것. 나머지는 원본 이름 그대로 보인다.
const SKILL_LABELS: &[(&str, &str)] = &[
    ("maxLevel", "마스터 레벨"),
    ("mpCon", "MP 소비"),
    ("hpCon", "HP 소비"),
    ("damage", "데미지(%)"),
    ("mobCount", "맞히는 수"),
    ("attackCount", "타수"),
    ("bulletCount", "발사체 수"),
    ("time", "지속 시간(초)"),
    ("cooltime", "재사용 대기시간(초)"),
    ("range", "사거리"),
];

fn skill(r: &Reader<'_>) -> Result<Detail, String> {
    let (book, _) = r.path.split_once("/skill/").ok_or("스킬 경로가 아니에요")?;
    let id = r.path.rsplit('/').next().unwrap_or_default();
    let out = r.read_at("skill.model", book, json!({ "id": id }))?;
    Ok(skill_facts(&out["skills"][0]))
}

fn skill_facts(skill: &Value) -> Detail {
    let mut detail = Detail::default();
    let pairs = |values: &Value| values.as_array().cloned().unwrap_or_default();
    let mut values = pairs(&skill["common"]);
    // 옛 스킬은 식 하나가 아니라 레벨마다 값을 적어 둔다. 가장 높은 레벨의 것을 공통 값에 덮어
    // 보인다(`Skill::get_common` 과 같은 규칙).
    let levels = pairs(&skill["level_common"]);
    if let Some(top) = levels.last() {
        let top = pairs(top);
        values.retain(|pair| pair[0] != "maxLevel" && top.iter().all(|new| new[0] != pair[0]));
        values.splice(0..0, top);
        let count = levels.len().to_string();
        detail.notes.push(format!("값은 {count}레벨의 것이에요."));
        detail.facts.push(("마스터 레벨".into(), count));
    }
    for pair in &values {
        let (Some(key), Some(value)) = (pair[0].as_str(), pair[1].as_str()) else {
            continue;
        };
        let label = SKILL_LABELS.iter().find(|(k, _)| *k == key);
        let label = label.map_or(key, |(_, label)| *label);
        detail.facts.push((label.to_owned(), value.to_owned()));
        if value.contains('x') && detail.notes.is_empty() {
            detail.notes.push("값에 든 x는 스킬 레벨이에요.".to_owned());
        }
    }
    detail
}

fn gear(r: &Reader<'_>) -> Result<Detail, String> {
    let out = r.read("gear.model")?;
    let props = out["model"]["props"].as_array().into_iter().flatten();
    let lines =
        props.filter_map(|p| wz_avatar::tooltip_stat_line(p["name"].as_str()?, p["v"].as_i64()?));
    Ok(split_lines(lines.collect::<Vec<_>>()))
}

fn item(r: &Reader<'_>) -> Result<Detail, String> {
    // 펫은 이미지 하나가 통째로 아이템이라(`Item/Pet/5000000.img`) 읽을 값 줄이 없다.
    if r.path.ends_with(".img") {
        return Ok(Detail::default());
    }
    let out = r.read("item.tooltip")?;
    let mut lines = strings(&out["attributes"]);
    let desc = plain(out["auto_desc"].as_str().unwrap_or_default());
    lines.extend(desc.lines().map(str::to_owned));
    Ok(split_lines(lines))
}

fn npc(r: &Reader<'_>) -> Result<Detail, String> {
    let out = r.read("npc.model")?;
    let mut detail = Detail::default();
    if out["model"]["shop"].as_bool() == Some(true) {
        detail.facts.push(("하는 일".into(), "상점".into()));
    }
    Ok(detail)
}

impl Detail {
    fn push(&mut self, title: &'static str, kind: &'static str, ids: Vec<i32>) {
        if !ids.is_empty() {
            self.groups.push(Group { title, kind, ids });
        }
    }
}

fn int(value: &Value) -> Option<i32> {
    match value {
        Value::Number(n) => n.as_i64().and_then(|n| i32::try_from(n).ok()),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// 게임 글의 꾸밈 표시(`#c…#`, `#fc…#`, `\n`)를 벗긴다.
pub fn plain(text: &str) -> String {
    wz_db::cash_package_tooltip::plain_text(text)
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique() {
        for (i, kind) in KINDS.iter().enumerate() {
            assert!(KINDS[..i].iter().all(|k| k.id != kind.id), "{}", kind.id);
            assert!(std::ptr::eq(find(kind.id).unwrap(), kind));
        }
    }

    /// 레벨마다 값을 적어 둔 옛 스킬은 가장 높은 레벨의 값을 보인다.
    #[test]
    fn old_skills_show_their_top_level() {
        let skill = json!({
            "common": [["floatValue", "0.5"], ["maxLevel", "20"], ["mpCon", "9"]],
            "level_common": [[["damage", "110"]], [["damage", "120"], ["mpCon", "5"]]],
        });
        let detail = skill_facts(&skill);
        let facts: Vec<(&str, &str)> = (detail.facts.iter())
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        assert_eq!(
            facts,
            [
                ("마스터 레벨", "2"),
                ("데미지(%)", "120"),
                ("MP 소비", "5"),
                ("floatValue", "0.5"),
            ]
        );
        assert_eq!(detail.notes, ["값은 2레벨의 것이에요."]);
    }

    #[test]
    fn lines_split_into_facts_and_notes() {
        let d = split_lines(
            [
                "레벨: 3",
                "공격력 : +17",
                "교환 불가",
                "",
                "얼번불독성암물\n○○○",
            ]
            .map(str::to_owned),
        );
        let facts: Vec<(&str, &str)> = d.facts.iter().map(|(a, b)| (&**a, &**b)).collect();
        assert_eq!(
            facts,
            [("레벨", "3"), ("공격력", "+17"), ("얼번불독성암물", "○○○")]
        );
        assert_eq!(d.notes, ["교환 불가"]);
    }

    #[test]
    fn game_markup_is_removed() {
        assert_eq!(plain("#c주문서#를\\n쓴다\\r"), "주문서를\n쓴다");
        assert_eq!(plain("그대로"), "그대로");
        assert_eq!(
            plain("#fcFFE4FF00#잠재능력#fcFFFFFFFF# #$r강화#k"),
            "잠재능력 강화"
        );
        assert_eq!(plain("#@1/2/3@그림"), "그림");
    }
}
