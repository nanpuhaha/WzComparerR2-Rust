//! `Mob` — CharaSim 몬스터 모델 (`WzComparerR2.Common/CharaSim/Mob.cs`).
//!
//! 원본은 `BitmapOrigin`(GDI 픽셀)을 담지만, 여기서는 UOL/`_outlink` 해석 후
//! [`BitmapOriginRef`] (PNG 디스크립터 + origin) 만 남긴다.
//!
//! # 원본과 다르게 처리한 지점
//!
//! - **기본 동작 프레임** — 원본은 `stand/0`, `move/0`, `fly/0`,
//!   `info/thumbnail`, `info/default/0` 순서로 `Bitmap` 을 만들고 1x1 이 아닌
//!   첫 프레임을 고른다. 여기서는 `PngRef` 존재 + 크기로 같은 규칙을 쓴다.
//! - **`info/link`** — 다른 WZ 이미지를 가리킨다. [`WzLookup::find_image`] 로
//!   해석하고, 실패하면 원본과 같이 **자기 이미지**로 돌아간다.
//!   이 클라이언트는 `info/link` 가 0건이라 실데이터 경로는 없다.
//! - **`avatarLook`** — 원본은 노드 포인터만 보관한다. 여기서는 존재 여부만
//!   `is_avatar_look` 으로 남긴다.
//!
//! # `CreateFromNode` 순서 (그대로 유지)
//!
//! 1. 노드 텍스트 `^(\d{7})\.img$` → ID
//! 2. `info`(UOL 해석) 순회 — level/HP/MP/speed/데미지/보스 여부/속성/링크 등
//! 3. 기본 동작 프레임 선택 (`stand/0` → `info/default/0`)

use wz_core::image::Node;

use crate::chara_node::{
    bitmap_origin_with, child, get_value_i32, get_value_i64, get_value_string, resolve_node,
    BitmapOriginRef, WzLookup,
};

/// `ElemResistance` (byte enum).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElemResistance {
    Normal = 0,
    Immune = 1,
    Resist = 2,
    Weak = 3,
}

impl ElemResistance {
    /// `(ElemResistance)code` — 정의되지 않은 값은 `None`.
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Normal),
            1 => Some(Self::Immune),
            2 => Some(Self::Resist),
            3 => Some(Self::Weak),
            _ => None,
        }
    }

    pub fn code(self) -> u8 {
        self as u8
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Immune => "Immune",
            Self::Resist => "Resist",
            Self::Weak => "Weak",
        }
    }

    /// `Enum.GetName(typeof(ElemResistance), code)`.
    pub fn name_of(code: u8) -> Option<&'static str> {
        Self::from_code(code).map(Self::name)
    }
}

/// `MobElemAttr` — `"I1L2..."` 형태의 속성 문자열.
///
/// 원본은 2글자씩 읽어 `(ElemResistance)(elemAttr[i+1] - 48)` 로 캐스팅한다.
/// 정의되지 않은 숫자도 그대로 보존하기 위해 내부 값은 `u8` 이다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MobElemAttr {
    pub string_value: Option<String>,
    pub i: u8,
    pub l: u8,
    pub f: u8,
    pub s: u8,
    pub h: u8,
    pub d: u8,
    pub p: u8,
}

impl MobElemAttr {
    /// `new MobElemAttr(elemAttr)`.
    pub fn parse(elem_attr: Option<&str>) -> Self {
        let mut attr = MobElemAttr {
            string_value: elem_attr.map(str::to_string),
            ..MobElemAttr::default()
        };
        let Some(text) = elem_attr else {
            return attr;
        };
        let bytes = text.as_bytes();
        let mut index = 0;
        while index + 1 < bytes.len() {
            let resist = bytes[index + 1].wrapping_sub(b'0');
            match bytes[index] {
                b'I' => attr.i = resist,
                b'L' => attr.l = resist,
                b'F' => attr.f = resist,
                b'S' => attr.s = resist,
                b'H' => attr.h = resist,
                b'D' => attr.d = resist,
                b'P' => attr.p = resist,
                _ => {}
            }
            index += 2;
        }
        attr
    }

    /// `ElemResistances` — `(한글 이름, 값)` 7쌍.
    pub fn resistances(&self) -> [(&'static str, u8); 7] {
        [
            ("얼음", self.i),
            ("번개", self.l),
            ("불", self.f),
            ("독", self.s),
            ("성", self.h),
            ("암흑", self.d),
            ("물리", self.p),
        ]
    }
}

/// `Mob` — CharaSim 몬스터.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mob {
    pub id: i32,
    pub level: i32,
    pub default_hp: Option<String>,
    pub default_mp: Option<String>,
    pub final_max_hp: Option<String>,
    pub final_max_mp: Option<String>,
    pub max_hp: i64,
    pub max_mp: i64,
    pub hp_recovery: i32,
    pub mp_recovery: i32,
    pub speed: Option<i32>,
    pub fly_speed: Option<i32>,
    pub pa_damage: i32,
    pub ma_damage: i32,
    pub pd_damage: i32,
    pub md_damage: i32,
    pub pd_rate: i32,
    pub md_rate: i32,
    pub acc: i32,
    pub eva: i32,
    pub pushed: i32,
    pub exp: i32,
    pub boss: bool,
    pub undead: bool,
    pub category: i32,
    pub first_attack: bool,
    pub body_attack: bool,
    pub remove_after: i32,
    pub damaged_by_mob: bool,
    pub invincible: bool,
    pub not_attack: bool,
    pub fixed_damage: i32,
    pub elem_attr: MobElemAttr,
    pub link: Option<i32>,
    pub skeleton: bool,
    pub json_load: bool,
    pub revive: Vec<i32>,
    /// `AvatarLook != null`.
    pub is_avatar_look: bool,
    pub default_frame: BitmapOriginRef,
}

impl Mob {
    /// `new Mob()` — 원본 생성자의 기본값.
    pub fn new() -> Self {
        Self {
            id: -1,
            pd_damage: -1,
            md_damage: -1,
            pd_rate: -1,
            md_rate: -1,
            ..Self::default()
        }
    }

    /// `Mob.CreateFromNode(node, findNode, wzf)`.
    ///
    /// `base` 는 이미지 루트 기준 `node` 의 경로다 (UOL 해석 기준).
    pub fn create_from_node(
        root: &Node,
        base: &[String],
        node: &Node,
        lookup: Option<&dyn WzLookup>,
    ) -> Option<Self> {
        let mob_id = parse_mob_id(&node.name)?;
        let mut mob = Mob::new();
        mob.id = mob_id;

        let info = child(node, "info");
        let info_node = info.and_then(|info| {
            let mut path = base.to_vec();
            path.push("info".to_string());
            resolve_node(root, &path, info)
        });
        if let Some(info) = info_node {
            for prop in info.object_children() {
                match prop.name.as_ref() {
                    "level" => mob.level = get_value_i32(Some(prop), 0),
                    "defaultHP" => mob.default_hp = get_value_string(Some(prop)),
                    "defaultMP" => mob.default_mp = get_value_string(Some(prop)),
                    "finalmaxHP" => mob.final_max_hp = get_value_string(Some(prop)),
                    "finalmaxMP" => mob.final_max_mp = get_value_string(Some(prop)),
                    "maxHP" => mob.max_hp = get_value_i64(Some(prop), 0),
                    "maxMP" => mob.max_mp = get_value_i64(Some(prop), 0),
                    "hpRecovery" => mob.hp_recovery = get_value_i32(Some(prop), 0),
                    "mpRecovery" => mob.mp_recovery = get_value_i32(Some(prop), 0),
                    "speed" => mob.speed = Some(get_value_i32(Some(prop), 0)),
                    "flySpeed" => mob.fly_speed = Some(get_value_i32(Some(prop), 0)),
                    "PADamage" => mob.pa_damage = get_value_i32(Some(prop), 0),
                    "MADamage" => mob.ma_damage = get_value_i32(Some(prop), 0),
                    "PDDamage" => mob.pd_damage = get_value_i32(Some(prop), 0),
                    "MDDamage" => mob.md_damage = get_value_i32(Some(prop), 0),
                    "PDRate" => mob.pd_rate = get_value_i32(Some(prop), 0),
                    "MDRate" => mob.md_rate = get_value_i32(Some(prop), 0),
                    "acc" => mob.acc = get_value_i32(Some(prop), 0),
                    "eva" => mob.eva = get_value_i32(Some(prop), 0),
                    "pushed" => mob.pushed = get_value_i32(Some(prop), 0),
                    "exp" => mob.exp = get_value_i32(Some(prop), 0),
                    "boss" => mob.boss = get_value_i32(Some(prop), 0) != 0,
                    "undead" => mob.undead = get_value_i32(Some(prop), 0) != 0,
                    "firstAttack" => mob.first_attack = get_value_i32(Some(prop), 0) != 0,
                    "bodyAttack" => mob.body_attack = get_value_i32(Some(prop), 0) != 0,
                    "category" => mob.category = get_value_i32(Some(prop), 0),
                    "removeAfter" => mob.remove_after = get_value_i32(Some(prop), 0),
                    "damagedByMob" => mob.damaged_by_mob = get_value_i32(Some(prop), 0) != 0,
                    "invincible" => mob.invincible = get_value_i32(Some(prop), 0) != 0,
                    "notAttack" => mob.not_attack = get_value_i32(Some(prop), 0) != 0,
                    "fixedDamage" => mob.fixed_damage = get_value_i32(Some(prop), 0),
                    "elemAttr" => {
                        let text = get_value_string(Some(prop));
                        mob.elem_attr = MobElemAttr::parse(text.as_deref());
                    }
                    "link" => mob.link = Some(get_value_i32(Some(prop), 0)),
                    "skeleton" => mob.skeleton = get_value_i32(Some(prop), 0) != 0,
                    "jsonLoad" => mob.json_load = get_value_i32(Some(prop), 0) != 0,
                    "avatarLook" => mob.is_avatar_look = true,
                    "revive" => {
                        let mut index = 0;
                        while let Some(revive) = child(prop, &index.to_string()) {
                            mob.revive.push(get_value_i32(Some(revive), 0));
                            index += 1;
                        }
                    }
                    _ => {}
                }
            }
        }

        // 기본 동작 프레임. `info/link` 가 있으면 다른 이미지를 먼저 본다.
        let mut linked_image: Option<Node> = None;
        if let Some(link) = mob.link {
            if let Some(lookup) = lookup {
                linked_image = lookup.find_image(&format!("Mob/{link:07}.img"));
            }
        }
        let action_root = linked_image.as_ref().unwrap_or(root);
        let mut frame = BitmapOriginRef::default();
        for action in [
            "stand/0",
            "move/0",
            "fly/0",
            "info/thumbnail",
            "info/default/0",
        ] {
            // UOL 은 `node` 의 **부모** 경로 기준으로 풀린다.
            let action_base = action.split('/').map(str::to_string).collect::<Vec<_>>();
            let action_base = &action_base[..action_base.len() - 1];
            // 원본은 노드가 없어도 `BitmapOrigin.CreateFromNode(null)` 결과로
            // 덮어쓴다 (Npc 와 다른 점).
            let act_node = match find_path(action_root, action) {
                Some(node) => bitmap_origin_with(action_root, action_base, node, lookup),
                None => BitmapOriginRef::default(),
            };
            frame = act_node;
            if let Some(png) = &frame.png {
                if !(png.width == 1 && png.height == 1) {
                    break;
                }
            }
        }
        mob.default_frame = frame;

        Some(mob)
    }
}

/// `node.FindNodeByPath(path)` — `\`/`/` 구분자 모두 허용.
pub(crate) fn find_path<'a>(root: &'a Node, path: &str) -> Option<&'a Node> {
    let mut cur = root;
    for part in path.split(['\\', '/']).filter(|part| !part.is_empty()) {
        cur = child(cur, part)?;
    }
    Some(cur)
}

/// 노드 텍스트에서 몬스터 ID 파싱 (`^(\d{7})\.img$`).
pub fn parse_mob_id(text: &str) -> Option<i32> {
    let digits = text.strip_suffix(".img")?;
    if digits.len() != 7 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// `Mob` 을 JSON 으로 — CLI(`wz mob-model`)와 파리티 테스트 공용.
pub fn mob_model_json(mob: &Mob) -> serde_json::Value {
    let png = mob.default_frame.png.as_ref();
    serde_json::json!({
        "id": mob.id,
        "level": mob.level,
        "default_hp": mob.default_hp,
        "default_mp": mob.default_mp,
        "final_max_hp": mob.final_max_hp,
        "final_max_mp": mob.final_max_mp,
        "max_hp": mob.max_hp,
        "max_mp": mob.max_mp,
        "hp_recovery": mob.hp_recovery,
        "mp_recovery": mob.mp_recovery,
        "speed": mob.speed,
        "fly_speed": mob.fly_speed,
        "pa_damage": mob.pa_damage,
        "ma_damage": mob.ma_damage,
        "pd_damage": mob.pd_damage,
        "md_damage": mob.md_damage,
        "pd_rate": mob.pd_rate,
        "md_rate": mob.md_rate,
        "acc": mob.acc,
        "eva": mob.eva,
        "pushed": mob.pushed,
        "exp": mob.exp,
        "boss": mob.boss,
        "undead": mob.undead,
        "category": mob.category,
        "first_attack": mob.first_attack,
        "body_attack": mob.body_attack,
        "remove_after": mob.remove_after,
        "damaged_by_mob": mob.damaged_by_mob,
        "invincible": mob.invincible,
        "not_attack": mob.not_attack,
        "fixed_damage": mob.fixed_damage,
        "elem_attr": {
            "string": mob.elem_attr.string_value,
            "i": mob.elem_attr.i,
            "l": mob.elem_attr.l,
            "f": mob.elem_attr.f,
            "s": mob.elem_attr.s,
            "h": mob.elem_attr.h,
            "d": mob.elem_attr.d,
            "p": mob.elem_attr.p,
            "names": mob.elem_attr.resistances().iter()
                .map(|(name, code)| serde_json::json!({
                    "name": name,
                    "value": code,
                    "resist_name": ElemResistance::name_of(*code),
                }))
                .collect::<Vec<_>>(),
        },
        "link": mob.link,
        "skeleton": mob.skeleton,
        "json_load": mob.json_load,
        "revive": mob.revive,
        "is_avatar_look": mob.is_avatar_look,
        "default": {
            "has_png": png.is_some(),
            "width": png.map(|p| p.width).unwrap_or(0),
            "height": png.map(|p| p.height).unwrap_or(0),
            "origin_x": mob.default_frame.origin.0,
            "origin_y": mob.default_frame.origin.1,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::image::{ImageValue, PngRef};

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
            ImageValue::Png(PngRef {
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
    fn parses_mob_id_exactly_seven_digits() {
        assert_eq!(parse_mob_id("0100100.img"), Some(100_100));
        assert_eq!(parse_mob_id("8645262.img"), Some(8_645_262));
        assert_eq!(parse_mob_id("100100.img"), None);
        assert_eq!(parse_mob_id("8645262"), None);
        assert_eq!(parse_mob_id("abcdefg.img"), None);
        assert_eq!(parse_mob_id("8645262.img.bak"), None);
    }

    #[test]
    fn elem_attr_parses_pairs_and_preserves_unknown() {
        let attr = MobElemAttr::parse(Some("I1L2F3S0H2D1P3"));
        assert_eq!((attr.i, attr.l, attr.f), (1, 2, 3));
        assert_eq!((attr.s, attr.h, attr.d, attr.p), (0, 2, 1, 3));
        assert_eq!(attr.string_value.as_deref(), Some("I1L2F3S0H2D1P3"));
        // 홀수 길이는 마지막 글자를 버린다.
        let odd = MobElemAttr::parse(Some("I1L"));
        assert_eq!((odd.i, odd.l), (1, 0));
        // 정의되지 않은 저항 값도 보존.
        let unknown = MobElemAttr::parse(Some("I9"));
        assert_eq!(unknown.i, 9);
        assert_eq!(ElemResistance::name_of(9), None);
    }

    #[test]
    fn create_from_node_reads_info_and_picks_default_frame() {
        let one_by_one = PngRef {
            width: 1,
            height: 1,
            format: 1,
            scale: 0,
            pages: 0,
            unknown1: 0,
            data_len: 1,
            offset: 0,
            sub_property: None,
        };
        let root = parent(
            "0100100.img",
            vec![
                parent(
                    "info",
                    vec![
                        int("level", 30),
                        leaf("maxHP", ImageValue::Long(1_000)),
                        int("boss", 1),
                        leaf("elemAttr", ImageValue::Str("I1F2".into())),
                        int("link", 0),
                        parent("revive", vec![int("0", 9_300_000), int("1", 9_300_001)]),
                    ],
                ),
                parent("stand", vec![leaf("0", ImageValue::Png(one_by_one))]),
                parent("move", vec![png("0", 32, 40)]),
            ],
        );
        // `stand/0` 이 1x1 이므로 `move/0` 이 선택된다.
        let mob = Mob::create_from_node(&root, &[], &root, None).expect("몹");
        assert_eq!(mob.id, 100_100);
        assert_eq!(mob.level, 30);
        assert_eq!(mob.max_hp, 1_000);
        assert!(mob.boss);
        assert!(!mob.undead);
        assert_eq!(mob.link, Some(0));
        assert_eq!(mob.revive, vec![9_300_000, 9_300_001]);
        assert_eq!(mob.elem_attr.i, 1);
        assert_eq!(mob.elem_attr.f, 2);
        assert_eq!(
            mob.default_frame
                .png
                .as_ref()
                .map(|png| (png.width, png.height)),
            Some((32, 40))
        );
    }

    #[test]
    fn non_mob_name_returns_none() {
        let root = parent("not_a_mob", vec![parent("info", vec![int("level", 1)])]);
        assert!(Mob::create_from_node(&root, &[], &root, None).is_none());
    }
}
