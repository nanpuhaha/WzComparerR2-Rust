//! 모은 툴팁 ID 를 새·옛 데이터 루트에서 그려 원본 `EasyComparer.SaveTooltips` 처럼
//! `<종류> 툴팁/<종류>_<ID><정보>_<변경|삭제|추가>.png` 로 쓴다(#174).
//!
//! 두 쪽에 다 있으면 옛 그림을 왼쪽, 새 그림을 오른쪽에 붙이고, 한쪽에만 있으면 그 그림만 쓴다.
//! 왼쪽 위에 `변경`·`삭제`·`추가` 를 적는다(원본 `SaveTooltip`). 그림은 `tooltip.image` 와 같은
//! CPU 합성이라 원본 GDI+ 툴팁과 픽셀이 같지 않다(ADR-0008). NPC·업적은 그릴 렌더러가 없어 세기만
//! 한다. 원본처럼 바뀐 꼬리표를 강조하지는 않는다.

use std::path::Path;

use serde::Serialize;
use wz_core::image::ImageValue;
use wz_db::StringLinker;

use super::easy::AssetLimits;
use super::render::item_tooltip_image;
use super::string::string_table;
use super::tooltip_image::{tooltip_bitmap, TooltipBitmap, TooltipKind};
use super::EasyTooltipIds;
use crate::workspace::{self, Located, NodeKind, Workspace};
use crate::{AppError, Engine, ErrorCode, OpContext};

/// 실패 목록에 담는 최대 수. 넘으면 `failed` 수만 센다.
const MAX_FAILURES: usize = 50;

/// 툴팁 그림 하나를 그리지 못한 이유.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct EasyTooltipFailure {
    /// 종류(`skill` …).
    pub kind: &'static str,
    /// ID.
    pub id: i32,
    /// 오류 메시지.
    pub message: String,
}

/// 툴팁 그림 집계.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct EasyTooltipImages {
    /// 쓴 그림 수.
    pub written: usize,
    /// 쓴 바이트 합.
    pub bytes: u64,
    /// 새·옛 어느 쪽에도 없는 ID 수(원본도 건너뛴다).
    pub missing: usize,
    /// 그릴 렌더러가 없어 건너뛴 ID 수(NPC·업적).
    pub unsupported: usize,
    /// 산출물 상한으로 쓰지 않은 그림 수.
    pub skipped: usize,
    /// 그리지 못한 ID 수(원본 `ExceptionTooltipIDs`).
    pub failed: usize,
    /// 그리지 못한 ID(앞의 50개).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failures: Vec<EasyTooltipFailure>,
}

/// 그릴 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Skill,
    Item,
    Gear,
    Map,
    Mob,
    Npc,
    Quest,
    Achievement,
}

impl Kind {
    const ALL: [Kind; 8] = [
        Kind::Skill,
        Kind::Item,
        Kind::Gear,
        Kind::Map,
        Kind::Mob,
        Kind::Npc,
        Kind::Quest,
        Kind::Achievement,
    ];

    fn key(self) -> &'static str {
        match self {
            Kind::Skill => "skill",
            Kind::Item => "item",
            Kind::Gear => "gear",
            Kind::Map => "map",
            Kind::Mob => "mob",
            Kind::Npc => "npc",
            Kind::Quest => "quest",
            Kind::Achievement => "achievement",
        }
    }

    /// 원본 `tooltipType`(폴더·파일 이름 앞).
    fn label(self) -> &'static str {
        match self {
            Kind::Skill => "스킬",
            Kind::Item => "아이템",
            Kind::Gear => "장비",
            Kind::Map => "맵",
            Kind::Mob => "몬스터",
            Kind::Npc => "NPC",
            Kind::Quest => "퀘스트",
            Kind::Achievement => "업적",
        }
    }

    /// 원본 `typePicH`: `변경` 글자를 적는 높이.
    fn label_y(self) -> u32 {
        match self {
            Kind::Map => 1,
            Kind::Mob | Kind::Npc => 3,
            _ => 13,
        }
    }

    fn ids(self, ids: &EasyTooltipIds) -> &[i32] {
        match self {
            Kind::Skill => &ids.skill,
            Kind::Item => &ids.item,
            Kind::Gear => &ids.gear,
            Kind::Map => &ids.map,
            Kind::Mob => &ids.mob,
            Kind::Npc => &ids.npc,
            Kind::Quest => &ids.quest,
            Kind::Achievement => &ids.achievement,
        }
    }

    /// 원본 `SaveTooltip` 의 `infoText`.
    fn info(self, id: i32) -> String {
        match self {
            Kind::Skill => format!(
                "[{}]",
                wz_avatar::get_job_name(id / 10000).unwrap_or("기타")
            ),
            Kind::Gear => format!(
                "[{}]",
                wz_db::gear_type_name(wz_db::get_gear_type(id))
                    .and_then(wz_db::gear_type_string)
                    .unwrap_or(if id / 10000 == 170 {
                        "무기"
                    } else {
                        "기타"
                    })
            ),
            Kind::Item => format!(
                "[{}]",
                wz_db::item_category_name(wz_db::item_type(id).name()).unwrap_or("?")
            ),
            _ => String::new(),
        }
    }
}

/// 한쪽 데이터 루트.
struct Side {
    ws: Workspace,
    linker: std::sync::Arc<StringLinker>,
}

/// `ids` 의 툴팁을 `new`·`old` 데이터 루트에서 그려 `out` 아래에 쓴다. `limits` 가 있으면
/// `used`(이미 쓴 이미지·사운드 수와 바이트)를 더해 그 안에서만 쓴다.
///
/// 바뀐 동작(`changed_actions`)이 있으면 원본 `UpdateActionChanges` 처럼 두 쪽 `Skill` 에서 그
/// 동작을 쓰는 스킬을 찾아 스킬 ID 에 더한다.
///
/// # Errors
///
/// 데이터 루트를 열지 못하거나 `String` 을 읽지 못하거나 게임 폰트가 없거나 쓰지 못하면
/// [`AppError`], 취소되면 `cancelled`. ID 하나의 실패는 집계에 담는다.
#[allow(clippy::too_many_arguments)]
pub fn save_tooltip_images(
    engine: &Engine,
    new_root: &Path,
    old_root: &Path,
    ids: &EasyTooltipIds,
    out: &Path,
    limits: Option<AssetLimits>,
    used: (usize, u64),
    cx: &OpContext,
) -> Result<EasyTooltipImages, AppError> {
    let open = |root: &Path| -> Result<Side, AppError> {
        let ws = Workspace::open(root)?;
        ws.require_wz("툴팁 그림")?;
        if wz_avatar::render_game_label(ws.root(), "가", 11.0).is_none() {
            return Err(AppError::not_found(format!(
                "게임 폰트(`Etc/*.wz` 의 `Font.img/NotoSansMP-Medium`)를 데이터 루트에서 찾지 못했다: {}",
                root.display()
            )));
        }
        let linker = string_table(engine, &ws, "String", cx)?;
        Ok(Side { ws, linker })
    };
    let sides = [open(new_root)?, open(old_root)?];
    let mut ids = ids.clone();
    if !ids.changed_actions.is_empty() {
        for side in &sides {
            for id in skills_using_actions(engine, &side.ws, &ids.changed_actions, cx)? {
                if !ids.skill.contains(&id) {
                    ids.skill.push(id);
                }
            }
        }
    }
    let mut counts = EasyTooltipImages::default();
    let (mut files, mut bytes) = used;
    for kind in Kind::ALL {
        let list = kind.ids(&ids);
        if list.is_empty() {
            continue;
        }
        if matches!(kind, Kind::Npc | Kind::Achievement) {
            counts.unsupported += list.len();
            continue;
        }
        let dir = out.join(format!("{} 툴팁", kind.label()));
        for &id in list {
            cx.check_cancelled()?;
            // 파일 수 상한에 이미 닿았으면 그리지도 않는다(바이트 상한은 그린 뒤에 안다).
            if limits.is_some_and(|limits| files >= limits.max_files) {
                counts.skipped += 1;
                continue;
            }
            let pictures = [
                render_side(engine, &sides[0], kind, id, cx),
                render_side(engine, &sides[1], kind, id, cx),
            ];
            let (new, old) = match pictures {
                [Ok(new), Ok(old)] => (new, old),
                [Err(err), _] | [_, Err(err)] => {
                    if err.code == ErrorCode::Cancelled {
                        return Err(err);
                    }
                    counts.failed += 1;
                    if counts.failures.len() < MAX_FAILURES {
                        counts.failures.push(EasyTooltipFailure {
                            kind: kind.key(),
                            id,
                            message: err.message,
                        });
                    }
                    continue;
                }
            };
            let (change, picture) = match (new, old) {
                (Some(new), Some(old)) => ("변경", side_by_side(&old, &new)),
                (None, Some(old)) => ("삭제", old),
                (Some(new), None) => ("추가", new),
                (None, None) => {
                    counts.missing += 1;
                    continue;
                }
            };
            let picture = with_label(sides[0].ws.root(), picture, change, kind.label_y());
            let png = wz_image::encode_png_rgba8(picture.width, picture.height, &picture.rgba);
            if let Some(limits) = limits {
                if files + 1 > limits.max_files || bytes + png.len() as u64 > limits.max_bytes {
                    counts.skipped += 1;
                    continue;
                }
            }
            let name = file_name(&format!(
                "{}_{id}{}_{change}.png",
                kind.label(),
                kind.info(id)
            ));
            let path = dir.join(name);
            // 원본도 같은 이름이 있으면 쓰지 않는다.
            if path.exists() {
                continue;
            }
            std::fs::create_dir_all(&dir)
                .and_then(|()| std::fs::write(&path, &png))
                .map_err(|err| AppError::internal(format!("{}: {err}", path.display())))?;
            files += 1;
            bytes += png.len() as u64;
            counts.written += 1;
            counts.bytes += png.len() as u64;
        }
    }
    Ok(counts)
}

/// 파일 이름에 쓸 수 없는 글자를 `_` 로 바꾼다(직업·장비 분류 이름에 `/` 등이 들 수 있다).
fn file_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect()
}

/// RGBA8 그림.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Picture {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl From<TooltipBitmap> for Picture {
    fn from(b: TooltipBitmap) -> Self {
        Self {
            width: b.width,
            height: b.height,
            rgba: b.rgba,
        }
    }
}

/// 한쪽 데이터 루트에서 ID 의 툴팁. 그 쪽에 없으면 `Ok(None)`.
fn render_side(
    engine: &Engine,
    side: &Side,
    kind: Kind,
    id: i32,
    cx: &OpContext,
) -> Result<Option<Picture>, AppError> {
    let Some(path) = locate(engine, &side.ws, kind, id, cx)? else {
        return Ok(None);
    };
    let font_missing = || AppError::not_found("게임 폰트를 찾지 못했다");
    let picture = match kind {
        Kind::Item => {
            let rendered = item_tooltip_image(engine, side.ws.root(), &path, "String", cx)?;
            let (width, height, rgba) = wz_image::decode_png_rgba8(&rendered.image.bytes)
                .map_err(|err| AppError::internal(format!("{path}: {err}")))?;
            Picture {
                width,
                height,
                rgba,
            }
        }
        _ => {
            let tooltip_kind = match kind {
                Kind::Skill => TooltipKind::Skill,
                Kind::Gear => TooltipKind::Gear,
                Kind::Map => TooltipKind::Map,
                Kind::Mob => TooltipKind::Mob,
                _ => TooltipKind::Quest,
            };
            tooltip_bitmap(engine, &side.ws, &side.linker, tooltip_kind, &path, cx)?
                .ok_or_else(font_missing)?
                .into()
        }
    };
    Ok(Some(picture))
}

/// 경로가 있으면 참, 없으면 거짓. 다른 오류는 그대로.
fn exists(engine: &Engine, ws: &Workspace, path: &str, cx: &OpContext) -> Result<bool, AppError> {
    match ws.resolve(engine, path, cx) {
        Ok(_) => Ok(true),
        Err(err) if err.code == ErrorCode::NotFound => Ok(false),
        Err(err) => Err(err),
    }
}

/// 원본 `Save…Tooltip` 이 ID 로 찾는 노드의 가상 경로.
fn locate(
    engine: &Engine,
    ws: &Workspace,
    kind: Kind,
    id: i32,
    cx: &OpContext,
) -> Result<Option<String>, AppError> {
    let candidates: Vec<String> = match kind {
        Kind::Skill => {
            let image = if id / 10_000_000 == 8 {
                format!("{:03}.img", id / 100)
            } else {
                format!("{:03}.img", id / 10_000)
            };
            ["Skill", "Skill001", "Skill002", "Skill003"]
                .iter()
                .map(|dir| format!("{dir}/{image}/skill/{id:07}"))
                .collect()
        }
        Kind::Item => {
            let ty = wz_db::item_type(id);
            if ty == wz_db::ItemType::Unknown {
                return Ok(None);
            }
            let node = if id / 10_000 == 500 {
                format!("{id:07}.img")
            } else if id / 1000 == 3015 {
                format!("{:06}.img/{id:08}", id / 100)
            } else if id / 10_000 == 301 {
                format!("{:05}.img/{id:08}", id / 1000)
            } else {
                format!("{:04}.img/{id:08}", id / 10_000)
            };
            vec![format!("Item/{}/{node}", ty.name())]
        }
        Kind::Gear => return locate_gear(engine, ws, id, cx),
        Kind::Map => vec![format!("Map/Map/Map{}/{id:09}.img", id / 100_000_000)],
        Kind::Mob => vec![format!("Mob/{id:07}.img")],
        Kind::Quest => vec![format!("Quest/QuestData/{id}.img")],
        Kind::Npc | Kind::Achievement => return Ok(None),
    };
    for path in candidates {
        if exists(engine, ws, &path, cx)? {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

/// 원본 `SaveGearTooltip`: `Character` 아래 분류(이름에 `canvas` 가 든 것은 빼고)마다
/// `<ID:08>.img` 를 찾는다. 분류 자리에 바로 이미지가 있어도 된다.
fn locate_gear(
    engine: &Engine,
    ws: &Workspace,
    id: i32,
    cx: &OpContext,
) -> Result<Option<String>, AppError> {
    let image = format!("{id:08}.img");
    let character = match ws.resolve(engine, "Character", cx) {
        Ok(at) => at,
        Err(err) if err.code == ErrorCode::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    for category in workspace::children(&character)? {
        cx.check_cancelled()?;
        if category.name.to_lowercase().contains("canvas") {
            continue;
        }
        if category.kind == NodeKind::Image {
            if category.name == image {
                return Ok(Some(format!("Character/{image}")));
            }
            continue;
        }
        let path = format!("Character/{}/{image}", category.name);
        if exists(engine, ws, &path, cx)? {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

/// 원본 `UpdateActionChanges`: `Skill/<숫자>.img/skill/<ID>/action/*` 값이 `actions` 에 든 스킬.
fn skills_using_actions(
    engine: &Engine,
    ws: &Workspace,
    actions: &[String],
    cx: &OpContext,
) -> Result<Vec<i32>, AppError> {
    let skill_dir = match ws.resolve(engine, "Skill", cx) {
        Ok(at) => at,
        Err(err) if err.code == ErrorCode::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err),
    };
    let mut out = Vec::new();
    for image in workspace::children(&skill_dir)? {
        cx.check_cancelled()?;
        let numbered = image
            .name
            .strip_suffix(".img")
            .is_some_and(|stem| !stem.is_empty() && stem.bytes().all(|b| b.is_ascii_digit()));
        if image.kind != NodeKind::Image || !numbered {
            continue;
        }
        let Located::Node { node: skills, .. } =
            (match ws.resolve(engine, &format!("Skill/{}/skill", image.name), cx) {
                Ok(at) => at,
                Err(err) if err.code == ErrorCode::NotFound => continue,
                Err(err) => return Err(err),
            })
        else {
            continue;
        };
        for skill in workspace::node_children(&skills) {
            let Ok(id) = skill.name.parse::<i32>() else {
                continue;
            };
            let Some(action) = workspace::named_child(skill, "action") else {
                continue;
            };
            let uses = workspace::node_children(action).any(|a| {
                matches!(&a.value, Some(ImageValue::Str(name)) if actions.iter().any(|x| **x == **name))
            });
            if uses && !out.contains(&id) {
                out.push(id);
            }
        }
    }
    Ok(out)
}

/// 옛 그림을 왼쪽, 새 그림을 오른쪽에(원본 `SaveTooltip` 의 `변경`).
fn side_by_side(old: &Picture, new: &Picture) -> Picture {
    let width = old.width + new.width;
    let height = old.height.max(new.height);
    let mut rgba = vec![0u8; width as usize * height as usize * 4];
    for (picture, x0) in [(old, 0u32), (new, old.width)] {
        let row = picture.width as usize * 4;
        for y in 0..picture.height as usize {
            let src = &picture.rgba[y * row..(y + 1) * row];
            let dst = (y * width as usize + x0 as usize) * 4;
            rgba[dst..dst + row].copy_from_slice(src);
        }
    }
    Picture {
        width,
        height,
        rgba,
    }
}

/// 왼쪽 위(x 2, y `top`)에 흰 글자를 적는다(원본 `DrawPlainText(…, 2, 100, ref picH, 10)`).
fn with_label(root: &Path, mut picture: Picture, text: &str, top: u32) -> Picture {
    let Some(label) = wz_avatar::render_game_label(root, text, 11.0) else {
        return picture;
    };
    for y in 0..label.height {
        for x in 0..label.width {
            let (px, py) = (2 + x, top + y);
            if px >= picture.width || py >= picture.height {
                continue;
            }
            let src = ((y * label.width + x) * 4) as usize;
            let alpha = u32::from(label.rgba[src + 3]);
            if alpha == 0 {
                continue;
            }
            let dst = ((py * picture.width + px) * 4) as usize;
            for c in 0..3 {
                let blended = (u32::from(label.rgba[src + c]) * alpha
                    + u32::from(picture.rgba[dst + c]) * (255 - alpha))
                    / 255;
                picture.rgba[dst + c] = u8::try_from(blended).unwrap_or(u8::MAX);
            }
            let a = u32::from(picture.rgba[dst + 3]);
            picture.rgba[dst + 3] =
                u8::try_from(alpha + a * (255 - alpha) / 255).unwrap_or(u8::MAX);
        }
    }
    picture
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: u32, height: u32, v: u8) -> Picture {
        Picture {
            width,
            height,
            rgba: vec![v; (width * height * 4) as usize],
        }
    }

    #[test]
    fn changed_pictures_put_the_old_one_on_the_left() {
        let joined = side_by_side(&solid(2, 3, 10), &solid(1, 1, 200));
        assert_eq!((joined.width, joined.height), (3, 3));
        let px = |x: u32, y: u32| joined.rgba[((y * 3 + x) * 4) as usize];
        assert_eq!((px(0, 0), px(1, 2), px(2, 0), px(2, 1)), (10, 10, 200, 0));
    }

    /// 빈 실패 목록은 응답에서 빠지므로 스키마에서도 선택 필드다.
    #[test]
    fn empty_failures_are_optional_in_the_schema() {
        let schema = schemars::schema_for!(EasyTooltipImages).to_value();
        let required = schema["required"].as_array().unwrap();
        assert!(!required.iter().any(|f| f == "failures"));
        let response = serde_json::to_value(EasyTooltipImages::default()).unwrap();
        for field in required {
            assert!(response.get(field.as_str().unwrap()).is_some(), "{field}");
        }
    }

    #[test]
    fn info_text_follows_the_original() {
        assert_eq!(Kind::Item.info(2_000_000), "[소비]");
        assert_eq!(Kind::Item.info(9_000_000), "[?]");
        assert_eq!(Kind::Map.info(100_000_000), "");
        assert!(Kind::Skill.info(1_001_003).starts_with('['));
        assert!(Kind::Gear.info(1_302_000).starts_with('['));
        assert_eq!(file_name("스킬_1[a/b]_변경.png"), "스킬_1[a_b]_변경.png");
    }
}
