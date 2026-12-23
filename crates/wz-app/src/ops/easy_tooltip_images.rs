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
use super::render::item_tooltip_bitmap;
use super::string::string_table;
use super::tooltip_image::{tooltip_bitmap, TooltipBitmap, TooltipKind};
use super::EasyTooltipIds;
use crate::workspace::{self, Located, NodeKind, Workspace};
use crate::{AppError, Engine, ErrorCode, OpContext};

/// 실패 목록에 담는 최대 수. 넘으면 `failed` 수만 센다.
const MAX_FAILURES: usize = 50;

/// 합성하는 그림 하나(RGBA8)의 바이트 상한. PNG 를 풀 때의 상한과 같다. 아이템 툴팁은 설명에
/// 따라 높이가 늘어난다.
const MAX_PICTURE_BYTES: u64 = wz_image::decoder::MAX_DECOMPRESSED_BYTES as u64;

/// `width`×`height` RGBA8 이 상한 안인지.
fn fits(width: u64, height: u64) -> bool {
    width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
        .is_some_and(|bytes| bytes <= MAX_PICTURE_BYTES)
}

/// 툴팁 그림 하나를 그리지 못한 이유.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct EasyTooltipFailure {
    /// 종류.
    pub kind: super::TooltipKindName,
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
    /// 건너뛴 ID 수: 산출물 상한에 닿았거나, 같은 ID 가 두 번 나왔거나, 같은 이름 파일이 이미 있다.
    pub skipped: usize,
    /// 그리지 못한 ID 수(원본 `ExceptionTooltipIDs`).
    pub failed: usize,
    /// 그리지 못한 ID(앞의 50개).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failures: Vec<EasyTooltipFailure>,
    /// 그림을 쓴 폴더(`스킬 툴팁` …). 같은 출력 폴더에 이미 툴팁 폴더가 있으면 이번 비교는
    /// `스킬 툴팁_1` 처럼 번호를 붙인 새 폴더에 쓴다(보고서 페이지가 `Character_1.html` 이 되듯).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<String>,
    /// 바뀐 동작(`tooltip_ids.changed_actions`)을 써서 그림에 더한 스킬 ID. `tooltip_ids.skill` 에는
    /// 없고 위 수에는 들어간다.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub action_skills: Vec<i32>,
    /// 그림은 냈지만 하지 못한 일(바뀐 동작 스캔, `index.html`·타입 페이지 링크).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// 그림을 그리는 함수.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Renderer {
    /// `tooltip_bitmap`.
    Tooltip(TooltipKind),
    /// `item_tooltip_bitmap`.
    Item,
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

    fn name(self) -> super::TooltipKindName {
        use super::TooltipKindName as N;
        match self {
            Kind::Skill => N::Skill,
            Kind::Item => N::Item,
            Kind::Gear => N::Gear,
            Kind::Map => N::Map,
            Kind::Mob => N::Mob,
            Kind::Npc => N::Npc,
            Kind::Quest => N::Quest,
            Kind::Achievement => N::Achievement,
        }
    }

    /// 그릴 렌더러. NPC·업적은 렌더러가 없다.
    fn renderer(self) -> Option<Renderer> {
        match self {
            Kind::Skill => Some(Renderer::Tooltip(TooltipKind::Skill)),
            Kind::Gear => Some(Renderer::Tooltip(TooltipKind::Gear)),
            Kind::Map => Some(Renderer::Tooltip(TooltipKind::Map)),
            Kind::Mob => Some(Renderer::Tooltip(TooltipKind::Mob)),
            Kind::Quest => Some(Renderer::Tooltip(TooltipKind::Quest)),
            Kind::Item => Some(Renderer::Item),
            Kind::Npc | Kind::Achievement => None,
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

    /// `kinds` 에서 골랐는지.
    fn selected(self, kinds: &wz_diff::TooltipKinds) -> bool {
        match self {
            Kind::Skill => kinds.skill,
            Kind::Item => kinds.item,
            Kind::Gear => kinds.gear,
            Kind::Map => kinds.map,
            Kind::Mob => kinds.mob,
            Kind::Npc => kinds.npc,
            Kind::Quest => kinds.quest,
            Kind::Achievement => kinds.achievement,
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

/// 툴팁 그림을 그릴 두 데이터 루트. 이름 있는 짝이라 순서를 바꿔 넣을 수 없다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooltipRoots<'a> {
    /// 이전 버전 데이터 루트.
    pub old: &'a Path,
    /// 새 버전 데이터 루트.
    pub new: &'a Path,
}

/// 비교에서 이미 쓴 산출물과 그 상한. 툴팁 그림은 남은 몫 안에서만 쓴다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooltipBudget {
    /// 상한.
    pub limits: AssetLimits,
    /// 이미 쓴 이미지·사운드 수.
    pub files: usize,
    /// 이미 쓴 바이트.
    pub bytes: u64,
}

/// 한쪽 데이터 루트.
struct Side {
    /// 오류 메시지 앞(`새`·`옛`).
    name: &'static str,
    ws: Workspace,
    linker: std::sync::Arc<StringLinker>,
    /// `Character` 아래 장비 분류(처음 장비를 찾을 때 한 번 읽는다). 분류마다 이미지 이름도 처음
    /// 볼 때 한 번 읽는다.
    gear: std::cell::OnceCell<Result<Vec<GearCategory>, AppError>>,
    /// 동작 딜레이(스킬 그림의 딜레이 줄).
    delays: super::tooltip_image::ActionDelays,
}

/// `Character` 아래 장비 분류 하나.
struct GearCategory {
    name: String,
    /// 분류 자리에 바로 있는 이미지(`Character/01302000.img`).
    image: bool,
    /// 이 분류의 이미지 이름. 읽지 못했으면 그 오류(다시 열지 않는다, 취소는 저장하지 않는다).
    images: std::cell::OnceCell<Result<std::collections::HashSet<String>, AppError>>,
}

/// 열어 확인한 두 데이터 루트. 비교·HTML 쓰기 전에 [`TooltipSides::open`] 으로 열어, 루트·폰트·
/// `String` 문제로 보고서만 남고 실패하는 일이 없게 한다.
pub struct TooltipSides {
    /// 그릴 종류가 없으면(NPC·업적만) 열지 않는다.
    sides: Option<Box<[Side; 2]>>,
    /// 연 종류. [`save_tooltip_images`] 는 이 밖의 ID 를 그리지도 세지도 않는다.
    kinds: wz_diff::TooltipKinds,
}

impl std::fmt::Debug for TooltipSides {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TooltipSides")
            .field("opened", &self.sides.is_some())
            .finish()
    }
}

impl TooltipSides {
    /// 두 루트를 열고 게임 폰트와 `String` 을 확인한다. `kinds` 에 그릴 수 있는 종류(NPC·업적
    /// 밖)가 없으면 아무것도 열지 않는다.
    ///
    /// # Errors
    ///
    /// 데이터 루트를 열지 못하거나 `String` 을 읽지 못하거나 게임 폰트가 없으면 [`AppError`],
    /// 취소되면 `cancelled`.
    pub fn open(
        engine: &Engine,
        roots: TooltipRoots<'_>,
        kinds: &wz_diff::TooltipKinds,
        cx: &OpContext,
    ) -> Result<Self, AppError> {
        let drawable =
            kinds.skill || kinds.item || kinds.gear || kinds.map || kinds.mob || kinds.quest;
        if !drawable {
            return Ok(Self {
                sides: None,
                kinds: *kinds,
            });
        }
        let open = |name: &'static str, root: &Path| -> Result<Side, AppError> {
            let ws = Workspace::open(root)?;
            ws.require_wz("툴팁 그림")?;
            if wz_avatar::render_game_label(ws.root(), "가", 11.0).is_none() {
                return Err(AppError::not_found(format!(
                    "게임 폰트(`Etc/*.wz` 의 `Font.img/NotoSansMP-Medium`)를 데이터 루트에서 찾지 못했다: {}",
                    root.display()
                )));
            }
            let linker = string_table(engine, &ws, "String", cx)?;
            Ok(Side {
                name,
                ws,
                linker,
                gear: std::cell::OnceCell::new(),
                delays: super::tooltip_image::ActionDelays::default(),
            })
        };
        Ok(Self {
            sides: Some(Box::new([open("새", roots.new)?, open("옛", roots.old)?])),
            kinds: *kinds,
        })
    }
}

impl EasyTooltipImages {
    /// ID 하나의 실패를 센다(앞의 [`MAX_FAILURES`] 개만 담는다).
    fn fail(&mut self, kind: Kind, id: i32, message: String) {
        self.failed += 1;
        if self.failures.len() < MAX_FAILURES {
            self.failures.push(EasyTooltipFailure {
                kind: kind.name(),
                id,
                message,
            });
        }
    }
}

/// `ids` 의 툴팁을 `sides` 에서 그려 `out` 아래 `<종류> 툴팁{_n}/` 에 쓴다. `budget` 이 있으면
/// 그 남은 몫 안에서만 쓴다. 쓴 폴더는 `out/index.html` 과 이번 비교가 쓴 페이지(`pages`, `out` 바로
/// 안의 파일 이름. 경로 조각이 하나가 아니면 건너뛰고 `warnings` 에 적는다)가 있으면 그 끝에 링크로 단다(이미 단 링크 절은 바꾼다). 그래서 같은 출력 폴더에 다시
/// 비교해 인덱스가 바뀌어도, 지난 페이지(`String_1.html`)는 제 툴팁 폴더를 가리킨다. 링크를 달지
/// 못하면 `warnings` 에 적고 집계는 그대로 돌려준다.
///
/// `ids` 는 `sides` 를 연 종류([`TooltipSides::open`] 의 `kinds`)로 모은 것이어야 한다. 그 밖의 종류
/// ID 는 그리지도 세지도 않는다.
///
/// 바뀐 동작(`changed_actions`)이 있으면 원본 `UpdateActionChanges` 처럼 두 쪽 `Skill` 에서 그
/// 동작을 쓰는 스킬을 찾아 스킬 ID 에 더하고(`action_skills`), 스킬 그림에 동작 딜레이 줄을 적는다
/// (원본 비교의 `ShowDelay`). 한 쪽 스캔이 실패하면 `warnings` 에 적고 나머지를 그린다.
///
/// 고른 종류의 ID 는 모두 `written`·`missing`·`unsupported`·`skipped`·`failed` 중 정확히 하나에
/// 들어간다(고르지 않은 종류의 ID 는 어디에도 세지 않는다).
/// 한쪽만 그리지 못해도 그 ID 는 실패다(반쪽 그림에 `추가`·`삭제` 를 적으면 틀린 말이 된다).
///
/// # Errors
///
/// 그림을 쓰지 못하면 [`AppError`], 취소되면 `cancelled`. ID 하나의 실패는 집계에 담는다.
pub fn save_tooltip_images(
    engine: &Engine,
    sides: &TooltipSides,
    ids: &EasyTooltipIds,
    out: &Path,
    pages: &[&str],
    budget: Option<TooltipBudget>,
    cx: &OpContext,
) -> Result<EasyTooltipImages, AppError> {
    let mut counts = EasyTooltipImages::default();
    let mut ids = ids.clone();
    let (mut files, mut bytes) = budget.map_or((0, 0), |b| (b.files, b.bytes));
    let over = |files: usize, bytes: u64| {
        budget.is_some_and(|b| files >= b.limits.max_files || bytes >= b.limits.max_bytes)
    };
    // 상한에 이미 닿았으면 하나도 그리지 않으므로, 바뀐 동작을 쓰는 스킬도 찾지 않는다.
    let scan = sides.kinds.skill && !ids.changed_actions.is_empty() && !over(files, bytes);
    if let (Some(opened), true) = (&sides.sides, scan) {
        for side in opened.iter() {
            let (found, errors) = skills_using_actions(engine, &side.ws, &ids.changed_actions, cx)?;
            for id in found {
                if !ids.skill.contains(&id) {
                    ids.skill.push(id);
                    counts.action_skills.push(id);
                }
            }
            for err in errors {
                counts.warnings.push(format!(
                    "{} 쪽 바뀐 동작을 쓰는 스킬을 다 찾지 못했다: {}",
                    side.name, err.message
                ));
            }
        }
    }
    let suffix = fresh_suffix(out);
    for kind in Kind::ALL {
        let list = kind.ids(&ids);
        if list.is_empty() || !kind.selected(&sides.kinds) {
            continue;
        }
        let (Some(renderer), Some(sides)) = (kind.renderer(), &sides.sides) else {
            counts.unsupported += list.len();
            continue;
        };
        let folder = format!("{} 툴팁{suffix}", kind.label());
        let dir = out.join(&folder);
        for &id in list {
            cx.check_cancelled()?;
            // 상한에 이미 닿았으면 그리지도 않는다.
            if over(files, bytes) {
                counts.skipped += 1;
                continue;
            }
            let [new, old] = [&sides[0], &sides[1]]
                .map(|side| render_side(engine, side, kind, renderer, id, cx));
            for result in [&new, &old] {
                if let Err(err) = result {
                    if err.code == ErrorCode::Cancelled {
                        return Err(err.clone());
                    }
                }
            }
            let (new, old) = match (new, old) {
                (Ok(new), Ok(old)) => (new, old),
                (Err(a), Err(b)) => {
                    counts.fail(
                        kind,
                        id,
                        format!("새 쪽: {} / 옛 쪽: {}", a.message, b.message),
                    );
                    continue;
                }
                (Err(err), Ok(_)) => {
                    counts.fail(kind, id, format!("새 쪽: {}", err.message));
                    continue;
                }
                (Ok(_), Err(err)) => {
                    counts.fail(kind, id, format!("옛 쪽: {}", err.message));
                    continue;
                }
            };
            let change = match (&new, &old) {
                (Some(_), Some(_)) => "변경",
                (None, Some(_)) => "삭제",
                (Some(_), None) => "추가",
                (None, None) => {
                    counts.missing += 1;
                    continue;
                }
            };
            // 합성하기 전에 결과 크기를 본다. 넘으면 그 ID 만 실패로 센다. 상한은 쓰는 그림 한
            // 장의 크기이고, 렌더러가 양쪽을 그리는 동안의 메모리는 묶지 않는다.
            let size = |p: &Picture| (u64::from(p.width), u64::from(p.height));
            let joined = match (&new, &old) {
                (Some(new), Some(old)) => {
                    let ((nw, nh), (ow, oh)) = (size(new), size(old));
                    (nw + ow, nh.max(oh))
                }
                (Some(one), None) | (None, Some(one)) => size(one),
                (None, None) => (0, 0),
            };
            let framed = (
                joined.0.max(u64::from(LABEL_WIDTH_MAX)),
                joined.1 + u64::from(LABEL_BAND_MAX),
            );
            if !fits(framed.0, framed.1) {
                counts.fail(
                    kind,
                    id,
                    format!(
                        "툴팁 그림이 너무 크다: 글자 띠까지 {}x{}",
                        framed.0, framed.1
                    ),
                );
                continue;
            }
            let picture = match (new, old) {
                (Some(new), Some(old)) => side_by_side(&old, &new),
                (Some(one), None) | (None, Some(one)) => one,
                (None, None) => continue,
            };
            let Some(picture) = with_label(sides[0].ws.root(), picture, change) else {
                counts.fail(kind, id, format!("`{change}` 글자를 그리지 못했다"));
                continue;
            };
            let png = wz_image::encode_png_rgba8(picture.width, picture.height, &picture.rgba);
            if let Some(b) = budget {
                if files + 1 > b.limits.max_files || bytes + png.len() as u64 > b.limits.max_bytes {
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
            std::fs::create_dir_all(&dir)
                .map_err(|err| AppError::internal(format!("{}: {err}", dir.display())))?;
            // 원본도 같은 이름이 있으면 쓰지 않는다. 있던 파일(중복 ID, 같은 폴더에 동시에 쓴
            // 다른 비교)은 건너뜀으로 센다.
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut file) => std::io::Write::write_all(&mut file, &png)
                    .map_err(|err| AppError::internal(format!("{}: {err}", path.display())))?,
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    counts.skipped += 1;
                    continue;
                }
                Err(err) => {
                    return Err(AppError::internal(format!("{}: {err}", path.display())));
                }
            }
            files += 1;
            bytes += png.len() as u64;
            counts.written += 1;
            counts.bytes += png.len() as u64;
            if !counts.folders.contains(&folder) {
                counts.folders.push(folder.clone());
            }
        }
    }
    for page in std::iter::once("index.html").chain(pages.iter().copied()) {
        // 출력 폴더 바로 안의 파일 이름만 받는다(`../x.html` 같은 이름이 폴더 밖 파일을 고치지 않게).
        // 이름만 본다: 출력 폴더 안에 미리 둔 심볼릭 링크는 `index.html` 처럼 그대로 따라간다.
        let mut parts = Path::new(page).components();
        if !matches!(
            (parts.next(), parts.next()),
            (Some(std::path::Component::Normal(_)), None)
        ) {
            counts.warnings.push(format!(
                "{page} 는 출력 폴더 안의 파일 이름이 아니라 링크를 달지 않았다"
            ));
            continue;
        }
        if let Err(err) = link_folders(&out.join(page), &counts.folders) {
            counts.warnings.push(format!(
                "{page} 에 툴팁 폴더 링크를 달지 못했다: {}",
                err.message
            ));
        }
    }
    Ok(counts)
}

/// 툴팁 링크 절의 시작.
const LINKS_OPEN: &str = "<p class=\"tooltips\">";

/// 보고서 페이지(`index.html`·타입 페이지) 끝에 이번 비교의 툴팁 폴더 링크 절을 단다. 이미 절이
/// 있으면 바꾼다(다시 불러도 쌓이지 않는다). 같은 출력 폴더에 다시 비교하면 새 인덱스가 새
/// 페이지(`String_1.html`)를 가리키듯 툴팁도 이번 폴더(`몬스터 툴팁_1`)를 가리키고, 지난 페이지는
/// 지난 폴더를 그대로 가리킨다. 페이지가 없으면 아무것도 하지 않는다.
fn link_folders(index: &Path, folders: &[String]) -> Result<(), AppError> {
    if folders.is_empty() || !index.is_file() {
        return Ok(());
    }
    let io = |err: std::io::Error| AppError::internal(format!("{}: {err}", index.display()));
    let html = std::fs::read_to_string(index).map_err(io)?;
    let links: Vec<String> = folders
        .iter()
        .map(|folder| {
            format!(
                "<a href=\"{}/\">{}</a>",
                folder.replace(' ', "%20"),
                wz_diff::easy_compare::html_encode(folder)
            )
        })
        .collect();
    let section = format!("{LINKS_OPEN}툴팁 그림: {}</p>\n", links.join(" · "));
    let html = if let Some(start) = html.find(LINKS_OPEN) {
        let end = html[start..]
            .find("</p>\n")
            .map_or(html.len(), |at| start + at + "</p>\n".len());
        format!("{}{section}{}", &html[..start], &html[end..])
    } else if let Some(at) = html.rfind("</body>") {
        format!("{}{section}{}", &html[..at], &html[at..])
    } else {
        format!("{html}{section}")
    };
    std::fs::write(index, html).map_err(io)
}

/// 이번 비교의 툴팁 폴더 꼬리. 어느 종류의 `<종류> 툴팁` 도 없으면 빈 문자열, 있으면 모든 종류에
/// 비어 있는 가장 작은 `_<n>`. 지난 비교의 그림이 새 보고서 옆에 섞이지 않는다.
fn fresh_suffix(out: &Path) -> String {
    let taken = |suffix: &str| {
        Kind::ALL
            .iter()
            .any(|kind| out.join(format!("{} 툴팁{suffix}", kind.label())).exists())
    };
    if !taken("") {
        return String::new();
    }
    (1..)
        .map(|n| format!("_{n}"))
        .find(|suffix| !taken(suffix))
        .unwrap_or_default()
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
    renderer: Renderer,
    id: i32,
    cx: &OpContext,
) -> Result<Option<Picture>, AppError> {
    let Some(path) = locate(engine, side, kind, id, cx)? else {
        return Ok(None);
    };
    let picture = match renderer {
        Renderer::Item => {
            let item = item_tooltip_bitmap(
                engine,
                &side.ws,
                &path,
                || Ok(std::sync::Arc::clone(&side.linker)),
                cx,
            )?;
            Picture {
                width: item.width,
                height: item.height,
                rgba: item.rgba,
            }
        }
        Renderer::Tooltip(tooltip_kind) => {
            // 원본 비교 툴팁은 스킬 동작 딜레이를 적는다(`ShowDelay = true`). 딜레이는 쪽마다 한
            // 번 읽은 표에서 찾는다.
            let delays = (tooltip_kind == TooltipKind::Skill).then_some(&side.delays);
            tooltip_bitmap(
                engine,
                &side.ws,
                &side.linker,
                tooltip_kind,
                &path,
                delays,
                cx,
            )?
            .ok_or_else(|| AppError::not_found("게임 폰트를 찾지 못했다"))?
            .into()
        }
    };
    Ok(Some(picture))
}

/// 경로를 찾으면 그 위치, 없으면 `None`. 다른 오류는 그대로.
fn find(
    engine: &Engine,
    ws: &Workspace,
    path: &str,
    cx: &OpContext,
) -> Result<Option<Located>, AppError> {
    match ws.resolve(engine, path, cx) {
        Ok(at) => Ok(Some(at)),
        Err(err) if err.code == ErrorCode::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

/// 원본 `Save…Tooltip` 이 ID 로 찾는 노드의 가상 경로.
fn locate(
    engine: &Engine,
    side: &Side,
    kind: Kind,
    id: i32,
    cx: &OpContext,
) -> Result<Option<String>, AppError> {
    let ws = &side.ws;
    let candidates: Vec<String> = match kind {
        Kind::Skill => skill_books(id)
            .iter()
            .flat_map(|image| {
                SKILL_DIRS
                    .iter()
                    .map(move |dir| format!("{dir}/{image}/skill/{id:07}"))
            })
            .collect(),
        Kind::Item => {
            let ty = wz_db::item_type(id);
            if ty == wz_db::ItemType::Unknown {
                return Ok(None);
            }
            return locate_item(engine, ws, ty.name(), id, cx);
        }
        Kind::Gear => return locate_gear(engine, side, id, cx),
        Kind::Map => vec![format!("Map/Map/Map{}/{id:09}.img", id / 100_000_000)],
        Kind::Mob => vec![format!("Mob/{id:07}.img")],
        // 구형 데이터는 `QuestInfo.img` 한 이미지에 퀘스트를 모은다(원본 `SaveQuestTooltip`).
        Kind::Quest => vec![
            format!("Quest/QuestData/{id}.img"),
            format!("Quest/QuestInfo.img/{id}"),
        ],
        Kind::Npc | Kind::Achievement => return Ok(None),
    };
    // 후보 하나를 읽지 못해도(깨진 `Skill` 팩) 다른 후보(`Skill001`)에서 찾으면 그것을 돌려준다.
    // 바뀐 동작 스캔도 깨진 팩을 건너뛰고 찾으므로 둘이 맞는다. 끝까지 못 찾았는데 읽지 못한 후보가
    // 있으면 "없음" 이 아니라 그 오류다. 취소는 곧바로 돌려준다.
    let mut unreadable: Option<AppError> = None;
    for path in candidates {
        match find(engine, ws, &path, cx) {
            Ok(Some(_)) => return Ok(Some(path)),
            Ok(None) => {}
            Err(err) if err.code == ErrorCode::Cancelled => return Err(err),
            Err(err) => {
                unreadable.get_or_insert(err);
            }
        }
    }
    unreadable.map_or(Ok(None), Err)
}

/// 아이템 노드. 후보 책마다 이름이 꼭 맞는 노드를 먼저 찾고, 없으면 그 책 안에서 이름 앞뒤 공백을
/// 뺀 숫자가 ID 인 노드(실데이터의 `02439339 ` 처럼)를 실제 이름 그대로 돌려준다.
fn locate_item(
    engine: &Engine,
    ws: &Workspace,
    folder: &str,
    id: i32,
    cx: &OpContext,
) -> Result<Option<String>, AppError> {
    for node in item_nodes(id) {
        let path = format!("Item/{folder}/{node}");
        if find(engine, ws, &path, cx)?.is_some() {
            return Ok(Some(path));
        }
        let Some((image, _)) = node.split_once('/') else {
            continue;
        };
        let image_path = format!("Item/{folder}/{image}");
        let Some(at) = find(engine, ws, &image_path, cx)? else {
            continue;
        };
        let near = workspace::children(&at)?
            .into_iter()
            .find(|child| child.name.trim().parse::<i32>() == Ok(id));
        if let Some(child) = near {
            return Ok(Some(format!("{image_path}/{}", child.name)));
        }
    }
    Ok(None)
}

/// 아이템 노드의 `Item/<종류>/` 아래 경로. 원본 `SaveItemTooltip` 의 갈래(펫·3015·301·나머지)를 먼저
/// 보고, 설치 아이템(3)은 다른 책 길이(`0301.img`·`03010.img`·`030100.img`)도 본다. 후보 집합은
/// `wz_db::object_paths_for_string` 과 같고, 순서는 원본 갈래가 먼저다. 배치가 다른 두 데이터
/// 루트에서도 같은 아이템을 찾는다.
fn item_nodes(id: i32) -> Vec<String> {
    let primary = if id / 10_000 == 500 {
        format!("{id:07}.img")
    } else if id / 1000 == 3015 {
        format!("{:06}.img/{id:08}", id / 100)
    } else if id / 10_000 == 301 {
        format!("{:05}.img/{id:08}", id / 1000)
    } else {
        format!("{:04}.img/{id:08}", id / 10_000)
    };
    let mut nodes = vec![primary];
    if id / 1_000_000 == 3 {
        let padded = format!("{id:08}");
        for len in 4..=6 {
            let node = format!("{}.img/{padded}", &padded[..len]);
            if !nodes.contains(&node) {
                nodes.push(node);
            }
        }
    }
    nodes
}

/// 스킬이 든 책 이미지. 원본은 8로 시작하는 8자리 스킬을 `<ID/100>.img` 에서 찾지만, 예전 데이터는
/// 다른 스킬처럼 `<ID/10000>.img` 에 두므로(`wz_db::object_paths_for_string` 과 같다) 그 책도 본다.
fn skill_books(id: i32) -> Vec<String> {
    let mut books = Vec::new();
    if id / 10_000_000 == 8 {
        books.push(format!("{:03}.img", id / 100));
    }
    books.push(format!("{:03}.img", id / 10_000));
    books
}

/// 원본 `SaveGearTooltip`: `Character` 아래 분류(이름에 `canvas` 가 든 것은 빼고)마다
/// `<ID:08>.img` 를 찾는다. 분류 자리에 바로 이미지가 있어도 된다. 분류 목록은 처음 찾을 때 한 번,
/// 분류마다 이미지 이름은 처음 볼 때 한 번 읽어 둔다(둘 다에 있으면 앞 분류가 이긴다). 장비 ID 는
/// 분류마다 앞자리가 달라(`0130` 무기, `0100` 모자 …) 한 분류에만 있으므로, 읽지 못한 분류가 앞에
/// 있든 뒤에 있든 다른 분류에서 찾으면 그것을 돌려준다. 끝까지 못 찾았는데 읽지 못한 분류가 있으면
/// "없음" 이 아니라 그 오류다. 취소는 저장하지 않는다([`super::tooltip_image::load_once`]).
fn locate_gear(
    engine: &Engine,
    side: &Side,
    id: i32,
    cx: &OpContext,
) -> Result<Option<String>, AppError> {
    let categories =
        super::tooltip_image::load_once(&side.gear, || gear_categories(engine, &side.ws, cx))?;
    let want = format!("{id:08}.img");
    let mut unreadable: Option<AppError> = None;
    for category in categories {
        cx.check_cancelled()?;
        if category.image {
            if category.name == want {
                return Ok(Some(format!("Character/{}", category.name)));
            }
            continue;
        }
        let images = super::tooltip_image::load_once(&category.images, || {
            category_images(engine, &side.ws, &category.name, cx)
        });
        match images {
            Ok(images) if images.contains(&want) => {
                return Ok(Some(format!("Character/{}/{want}", category.name)));
            }
            Ok(_) => {}
            Err(err) if err.code == ErrorCode::Cancelled => return Err(err),
            Err(err) => {
                unreadable.get_or_insert(err);
            }
        }
    }
    unreadable.map_or(Ok(None), Err)
}

/// `Character` 아래 장비 분류(이름에 `canvas` 가 든 것은 뺀다).
fn gear_categories(
    engine: &Engine,
    ws: &Workspace,
    cx: &OpContext,
) -> Result<Vec<GearCategory>, AppError> {
    let Some(character) = find(engine, ws, "Character", cx)? else {
        return Ok(Vec::new());
    };
    Ok(workspace::children(&character)?
        .into_iter()
        .filter(|category| !category.name.to_lowercase().contains("canvas"))
        .map(|category| GearCategory {
            image: category.kind == NodeKind::Image,
            name: category.name,
            images: std::cell::OnceCell::new(),
        })
        .collect())
}

/// 장비 분류 하나의 이미지 이름.
fn category_images(
    engine: &Engine,
    ws: &Workspace,
    category: &str,
    cx: &OpContext,
) -> Result<std::collections::HashSet<String>, AppError> {
    let Some(dir) = find(engine, ws, &format!("Character/{category}"), cx)? else {
        return Ok(std::collections::HashSet::new());
    };
    Ok(workspace::children(&dir)?
        .into_iter()
        .filter(|image| image.kind == NodeKind::Image)
        .map(|image| image.name)
        .collect())
}

/// 스킬 책이 있는 폴더. 그림을 찾는 [`locate`] 와 같은 목록이다.
const SKILL_DIRS: [&str; 4] = ["Skill", "Skill001", "Skill002", "Skill003"];

/// 원본 `UpdateActionChanges`: `<스킬 폴더>/<숫자>.img/skill/<ID>/action/*` 값이 `actions` 에 든 스킬.
/// 원본은 `Skill` 만 보지만, 분할 팩(`Skill001`~`Skill003`)에만 있는 스킬도 그림을 찾는 쪽과 같이
/// 본다.
///
/// 한 폴더를 읽지 못해도 다른 폴더에서 찾은 스킬은 그대로 돌려주고, 그 오류는 따로 돌려준다(취소만
/// `Err`).
fn skills_using_actions(
    engine: &Engine,
    ws: &Workspace,
    actions: &[String],
    cx: &OpContext,
) -> Result<(Vec<i32>, Vec<AppError>), AppError> {
    let mut out = Vec::new();
    let mut errors = Vec::new();
    for dir in SKILL_DIRS {
        match skills_using_actions_in(engine, ws, dir, actions, &mut out, cx) {
            Ok(()) => {}
            Err(err) if err.code == ErrorCode::Cancelled => return Err(err),
            Err(err) => errors.push(err),
        }
    }
    Ok((out, errors))
}

fn skills_using_actions_in(
    engine: &Engine,
    ws: &Workspace,
    dir: &str,
    actions: &[String],
    out: &mut Vec<i32>,
    cx: &OpContext,
) -> Result<(), AppError> {
    let skill_dir = match ws.resolve(engine, dir, cx) {
        Ok(at) => at,
        Err(err) if err.code == ErrorCode::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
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
            (match ws.resolve(engine, &format!("{dir}/{}/skill", image.name), cx) {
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
    Ok(())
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

/// 위에 띠를 하나 더해 `변경`·`삭제`·`추가` 를 흰 글자로 적는다. 원본은 툴팁 왼쪽 위
/// (`typePicH`)에 바로 적지만, 이 렌더러는 그 자리에 아이콘·제목을 그리므로 겹치지 않게 띠를 둔다.
/// 글자 띠 높이의 넉넉한 위 한계(11px 글자 + 여백). 크기 검사에 쓴다.
const LABEL_BAND_MAX: u32 = 64;
/// 글자 띠 너비의 넉넉한 위 한계(두 글자 + 여백). 아주 좁은 그림은 띠 너비로 넓어진다.
const LABEL_WIDTH_MAX: u32 = 128;

/// 글자를 그리지 못하면 `None`(폰트는 [`TooltipSides::open`] 이 확인하므로 드물다). 띠 없는 그림을
/// `_변경` 이름으로 쓰지 않도록 그 ID 는 실패로 센다.
fn with_label(root: &Path, picture: Picture, text: &str) -> Option<Picture> {
    const PAD: u32 = 2;
    const BACKGROUND: [u8; 4] = [24, 26, 36, 245];
    let label = wz_avatar::render_game_label(root, text, 11.0)?;
    let band = label.height + PAD * 2;
    let width = picture.width.max(label.width + PAD * 2);
    let height = picture.height + band;
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for _ in 0..band * width {
        rgba.extend_from_slice(&BACKGROUND);
    }
    let row = picture.width as usize * 4;
    for y in 0..picture.height as usize {
        rgba.extend_from_slice(&picture.rgba[y * row..(y + 1) * row]);
        rgba.resize(rgba.len() + (width - picture.width) as usize * 4, 0);
    }
    for y in 0..label.height {
        for x in 0..label.width {
            let src = ((y * label.width + x) * 4) as usize;
            let alpha = u32::from(label.rgba[src + 3]);
            if alpha == 0 {
                continue;
            }
            let dst = (((PAD + y) * width + PAD + x) * 4) as usize;
            for c in 0..3 {
                let blended = (u32::from(label.rgba[src + c]) * alpha
                    + u32::from(rgba[dst + c]) * (255 - alpha))
                    / 255;
                rgba[dst + c] = u8::try_from(blended).unwrap_or(u8::MAX);
            }
            rgba[dst + 3] = u8::MAX;
        }
    }
    Some(Picture {
        width,
        height,
        rgba,
    })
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
    fn pictures_over_the_decoder_limit_do_not_fit() {
        assert!(fits(2000, 1000));
        assert!(fits(16384, 8192));
        assert!(!fits(16384, 8193));
        assert!(!fits(u64::MAX, u64::MAX));
    }

    #[test]
    fn folder_links_replace_the_earlier_section() {
        let dir = tempfile::tempdir().unwrap();
        let index = dir.path().join("index.html");
        // 인덱스가 없으면 아무것도 하지 않는다.
        link_folders(&index, &["스킬 툴팁".to_owned()]).unwrap();
        assert!(!index.exists());
        std::fs::write(&index, "<html><body><p>x</p>\n</body></html>").unwrap();
        link_folders(&index, &["스킬 툴팁".to_owned()]).unwrap();
        link_folders(&index, &["몬스터 툴팁_1".to_owned()]).unwrap();
        let html = std::fs::read_to_string(&index).unwrap();
        assert_eq!(html.matches(LINKS_OPEN).count(), 1, "{html}");
        assert!(
            html.contains("<a href=\"몬스터%20툴팁_1/\">몬스터 툴팁_1</a>"),
            "{html}"
        );
        assert!(!html.contains("스킬 툴팁"), "{html}");
        assert!(html.ends_with("</p>\n</body></html>"), "{html}");
        assert!(html.starts_with("<html><body><p>x</p>\n"), "{html}");
    }

    #[test]
    fn a_second_comparison_gets_its_own_folders() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(fresh_suffix(dir.path()), "");
        std::fs::create_dir(dir.path().join("맵 툴팁")).unwrap();
        assert_eq!(fresh_suffix(dir.path()), "_1");
        std::fs::create_dir(dir.path().join("스킬 툴팁_1")).unwrap();
        assert_eq!(fresh_suffix(dir.path()), "_2");
    }

    #[test]
    fn install_items_look_in_every_book_length() {
        assert_eq!(
            item_nodes(3_010_000),
            [
                "03010.img/03010000",
                "0301.img/03010000",
                "030100.img/03010000"
            ]
        );
        assert_eq!(
            item_nodes(3_015_000),
            [
                "030150.img/03015000",
                "0301.img/03015000",
                "03015.img/03015000"
            ]
        );
        assert_eq!(item_nodes(2_000_000), ["0200.img/02000000"]);
        assert_eq!(item_nodes(5_000_000), ["5000000.img"]);
    }

    #[test]
    fn eight_digit_skills_look_in_both_books() {
        assert_eq!(skill_books(80_001_000), ["800010.img", "8000.img"]);
        assert_eq!(skill_books(1_001_003), ["100.img"]);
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
