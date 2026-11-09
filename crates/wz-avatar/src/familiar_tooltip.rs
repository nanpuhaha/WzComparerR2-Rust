//! `FamiliarTooltipRender.cs` 의 **텍스트/배치 계산**만 옮긴 것.
//!
//! 원본은 두 가지 카드 UI 를 그린다.
//!
//! - `GeneratePreAssembleFamiliarCard` — 카드 배경 위에 몬스터 커버를 자르고
//!   (`Crop`), 제목(몹 이름)과 스킬 이름을 중앙 정렬한다.
//! - `GeneratePostAssembleFamiliarCard` — 조립 후 UI. 이름만 그린다.
//!
//! macOS 에서는 GDI `Bitmap` 을 만들 수 없으므로 다음만 남긴다.
//!
//! - `GetMobName`/`GetFamiliarSkillName` 결과 (null → `"(null)"`/생략)
//! - `Crop` 의 **정수 기하** (오프셋/델타/사각형/크기)
//! - `Measure` 결과를 입력으로 받은 **텍스트 배치 좌표**
//!
//! # 원본 함정을 그대로 보존한 지점
//!
//! - `titleXoffset` 의 조건
//!   `Resource.UIFamiliar_img_familiarCard_name.Width >= Resource.UIFamiliar_img_familiarCard_name.Width`
//!   는 **항상 참**이다 (같은 값을 두 번 비교한다). 그래서 항상 중앙 정렬이다.
//! - 스킬 줄의 y 는 중앙 정렬이 아니라 `name.Height + 1` 오프셋이다.
//! - `Crop` 은 `AllowOutOfBounds` 일 때만 원본 비트맵을 그대로 돌려주고,
//!   아니면 사각형으로 자른다. 자른 뒤 `xOffset`/`yOffset` 을 53/46 (pre) 또는
//!   16/18 (post) 로 덮어쓴다.
//! - `mobOrigin` 은 pre 에서는 `Origin`, post 에서는 `(Origin.X, Height / 2)`.
//! - 카드의 좌표 상수는 pre `(31, 222)`, post `(17, 252)` 계열이다.
//! - 정수 나눗셈은 C# 과 같이 0 방향 절단이다.
//!
//! GDI 리소스(`UIFamiliar_img_*`)의 실제 크기는 입력 [`FamiliarTooltipInput`]
//! 으로 받는다. 하네스도 같은 값을 넣으므로 좌표가 그대로 대조된다.

use crate::chara_node::BitmapOriginRef;
use crate::familiar::Familiar;

/// `Crop` 의 정수 결과.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CropGeometry {
    pub x_offset: i32,
    pub y_offset: i32,
    pub t_delta: i32,
    pub b_delta: i32,
    pub l_delta: i32,
    pub r_delta: i32,
    /// `AllowOutOfBounds` 가 아니면 자른 사각형 `(x, y, w, h)`.
    pub rect: Option<(i32, i32, i32, i32)>,
    /// 결과 비트맵 크기 (자르기 전이면 원본 크기).
    pub width: i32,
    pub height: i32,
}

/// 텍스트 한 블록의 배치.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextPlacement {
    pub text: String,
    pub x: i32,
    pub y: i32,
}

/// Familiar 모델에서 그대로 읽는 값 (GDI 없이 검증 가능한 부분).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FamiliarModelSummary {
    pub familiar_id: i32,
    pub mob_id: i32,
    pub monster_card_id: i32,
    pub familiar_category: i32,
    pub familiar_skill_id: i32,
    pub skill_effect_after: i32,
    pub range: i32,
    pub familiar_attribute: Option<String>,
}

/// 카드 텍스트/배치 입력.
pub struct FamiliarTooltipInput<'a> {
    pub mob_name: Option<&'a str>,
    pub familiar_skill_name: Option<&'a str>,
    pub tier: i32,
    pub use_assemble_ui: bool,
    pub allow_out_of_bounds: bool,
    /// 커버가 없을 때 `mob.Default` 대신 쓰는 값. 원본은 실제 Mob 모델을 쓴다.
    pub fallback_cover: Option<BitmapOriginRef>,
    /// `UIFamiliar_img_familiarCard_name` 의 `(width, height)`.
    pub name_box: (i32, i32),
    /// `RenderHelper.Measure` 를 대신하는 측정 함수.
    pub measure: &'a dyn Fn(&str) -> (i32, i32),
}

/// `FamiliarTooltipRender` 의 텍스트/배치 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FamiliarTooltip {
    pub model: FamiliarModelSummary,
    /// `GetMobName ?? "(null)"`.
    pub display_name: String,
    /// `GetFamiliarSkillName` — null/빈 문자열이면 블록을 그리지 않는다.
    pub skill_name: Option<String>,
    /// `FamiliarID.ToString()` — `ShowObjectID` 오버레이.
    pub object_id: String,
    pub use_assemble_ui: bool,
    pub tier: i32,
    pub crop: CropGeometry,
    pub title: TextPlacement,
    pub skill: Option<TextPlacement>,
}

/// `FamiliarTooltipRender.Render` 의 텍스트/배치.
pub fn familiar_tooltip(familiar: &Familiar, input: &FamiliarTooltipInput<'_>) -> FamiliarTooltip {
    let cover = familiar_cover(familiar, input.fallback_cover.as_ref());
    let (align_x, align_y, name_x, name_y) = if input.use_assemble_ui {
        (165, 131, 17, 252)
    } else {
        (161, 200, 31, 222)
    };

    let (cover_w, cover_h) = cover
        .png
        .as_ref()
        .map(|png| (png.width, png.height))
        .unwrap_or((0, 0));
    let mob_origin = if input.use_assemble_ui {
        (cover.origin.0, cover_h / 2)
    } else {
        cover.origin
    };

    let crop = crop(
        cover_w,
        cover_h,
        (align_x, align_y),
        mob_origin,
        input.use_assemble_ui,
        input.allow_out_of_bounds,
    );

    let display_name = input.mob_name.unwrap_or("(null)").to_string();
    let skill_name = input
        .familiar_skill_name
        .filter(|name| !name.is_empty())
        .map(str::to_string);

    let (name_w, name_h) = input.name_box;
    let (title_w, title_h) = (input.measure)(&display_name);
    // pre/post 모두 이름 박스 안에서 중앙 정렬한다. (`Width >= Width` 는 항상 참)
    let title_x = name_x + crop.l_delta + (name_w - title_w) / 2;
    let title_y = name_y + crop.t_delta + (name_h - title_h) / 2;

    let skill = skill_name.as_ref().map(|name| {
        let (skill_w, _skill_h) = (input.measure)(name);
        let skill_x = name_x + crop.l_delta + (name_w - skill_w) / 2;
        // 원본은 skill 높이를 쓰지 않고 `name.Height + 1` 오프셋이다.
        let skill_y = name_y + crop.t_delta + name_h + 1;
        TextPlacement {
            text: name.clone(),
            x: skill_x,
            y: skill_y,
        }
    });

    FamiliarTooltip {
        model: FamiliarModelSummary {
            familiar_id: familiar.familiar_id,
            mob_id: familiar.mob_id,
            monster_card_id: familiar.monster_card_id,
            familiar_category: familiar.familiar_category,
            familiar_skill_id: familiar.skill_id,
            skill_effect_after: familiar.skill_effect_after,
            range: familiar.range,
            familiar_attribute: familiar.familiar_attribute.clone(),
        },
        display_name: display_name.clone(),
        skill_name,
        object_id: familiar.familiar_id.to_string(),
        use_assemble_ui: input.use_assemble_ui,
        tier: input.tier,
        crop,
        title: TextPlacement {
            text: display_name.clone(),
            x: title_x,
            y: title_y,
        },
        skill,
    }
}

/// `familiar.FamiliarCover.Bitmap != null ? FamiliarCover : mob.Default`.
fn familiar_cover(familiar: &Familiar, fallback: Option<&BitmapOriginRef>) -> BitmapOriginRef {
    if familiar.familiar_cover.png.is_some() {
        return familiar.familiar_cover.clone();
    }
    fallback.cloned().unwrap_or_default()
}

/// `Crop(sourceBmp, alignOrigin, mobOrigin, out ...)` — 원본 정수 블록 그대로.
fn crop(
    source_width: i32,
    source_height: i32,
    align_origin: (i32, i32),
    mob_origin: (i32, i32),
    use_assemble_ui: bool,
    allow_out_of_bounds: bool,
) -> CropGeometry {
    let mut geo = CropGeometry {
        width: source_width,
        height: source_height,
        ..CropGeometry::default()
    };

    geo.x_offset = align_origin.0 - mob_origin.0;
    geo.y_offset = align_origin.1 - mob_origin.1;

    if allow_out_of_bounds {
        if use_assemble_ui {
            geo.l_delta = (mob_origin.0 - align_origin.0).max(0);
            geo.r_delta = (source_width - mob_origin.0 - 165).max(0);
            geo.t_delta = (mob_origin.1 - align_origin.1).max(0);
            geo.b_delta = (source_height - mob_origin.1 - 74).max(0);
        } else {
            geo.l_delta = (mob_origin.0 - align_origin.0).max(0);
            geo.r_delta = (source_width - mob_origin.0 - 154).max(0);
            geo.t_delta = (mob_origin.1 - align_origin.1).max(0);
            geo.b_delta = (source_height - mob_origin.1 - 228).max(0);
        }
        return geo;
    }

    let (mut rect_x, mut rect_y, mut rect_w, mut rect_h) = (0, 0, 0, 0);
    if use_assemble_ui {
        if mob_origin.0 > 146 {
            rect_x = mob_origin.0 - 146;
            rect_w += 146;
        } else {
            rect_w += mob_origin.0;
        }
        if source_width - mob_origin.0 > 151 {
            rect_w += 151;
        } else {
            rect_w += source_width - mob_origin.0;
        }
        if mob_origin.1 > 115 {
            rect_y = mob_origin.1 - 115;
            rect_h += 115;
        } else {
            rect_h += mob_origin.1;
        }
        if source_height - mob_origin.1 > 112 {
            rect_h += 112;
        } else {
            rect_h += source_height - mob_origin.1;
        }
        geo.x_offset = if rect_x == 0 { geo.x_offset } else { 16 };
        geo.y_offset = if rect_y == 0 { geo.y_offset } else { 18 };
    } else {
        if mob_origin.0 > 108 {
            rect_x = mob_origin.0 - 108;
            rect_w += 108;
        } else {
            rect_w += mob_origin.0;
        }
        if source_width - mob_origin.0 > 104 {
            rect_w += 104;
        } else {
            rect_w += source_width - mob_origin.0;
        }
        if mob_origin.1 > 154 {
            rect_y = mob_origin.1 - 154;
            rect_h += 154;
        } else {
            rect_h += mob_origin.1;
        }
        if source_height - mob_origin.1 > 18 {
            rect_h += 18;
        } else {
            rect_h += source_height - mob_origin.1;
        }
        geo.x_offset = if rect_x == 0 { geo.x_offset } else { 53 };
        geo.y_offset = if rect_y == 0 { geo.y_offset } else { 46 };
    }

    geo.rect = Some((rect_x, rect_y, rect_w, rect_h));
    geo.width = rect_w;
    geo.height = rect_h;
    geo
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::image::PngRef;

    fn familiar() -> Familiar {
        Familiar {
            familiar_id: 9_990_001,
            mob_id: 100_100,
            monster_card_id: 2_870_001,
            familiar_category: 2,
            skill_id: 80_000_001,
            skill_effect_after: 0,
            range: 300,
            familiar_attribute: Some("B".to_string()),
            familiar_cover: BitmapOriginRef {
                png: Some(PngRef {
                    width: 120,
                    height: 90,
                    format: 1,
                    scale: 0,
                    pages: 0,
                    unknown1: 0,
                    data_len: 0,
                    offset: 0,
                    sub_property: None,
                }),
                origin: (60, 80),
            },
        }
    }

    fn measure(text: &str) -> (i32, i32) {
        (text.chars().count() as i32 * 10, 20)
    }

    #[test]
    fn pre_assemble_crop_and_offsets() {
        let input = FamiliarTooltipInput {
            mob_name: Some("초록 버섯"),
            familiar_skill_name: Some("스킬"),
            tier: 4,
            use_assemble_ui: false,
            allow_out_of_bounds: false,
            fallback_cover: None,
            name_box: (200, 40),
            measure: &measure,
        };
        let tooltip = familiar_tooltip(&familiar(), &input);
        // source 120x90, origin (60,80), align (161,200).
        assert_eq!(tooltip.crop.x_offset, 101);
        assert_eq!(tooltip.crop.y_offset, 120);
        // origin.X 60 <= 108 → rect x 0, width 60+104? source.W - origin = 60 <= 104 → +60.
        assert_eq!(tooltip.crop.rect, Some((0, 0, 120, 90)));
        assert_eq!(tooltip.title.x, 31 + (200 - 50) / 2);
        assert_eq!(tooltip.title.y, 222 + (40 - 20) / 2);
        assert_eq!(tooltip.skill.as_ref().unwrap().y, 222 + 40 + 1);
    }

    #[test]
    fn missing_cover_uses_fallback() {
        let mut familiar = familiar();
        familiar.familiar_cover = BitmapOriginRef::default();
        let fallback = BitmapOriginRef {
            png: Some(PngRef {
                width: 10,
                height: 20,
                format: 1,
                scale: 0,
                pages: 0,
                unknown1: 0,
                data_len: 0,
                offset: 0,
                sub_property: None,
            }),
            origin: (5, 10),
        };
        let input = FamiliarTooltipInput {
            mob_name: None,
            familiar_skill_name: None,
            tier: 0,
            use_assemble_ui: false,
            allow_out_of_bounds: false,
            fallback_cover: Some(fallback),
            name_box: (100, 20),
            measure: &measure,
        };
        let tooltip = familiar_tooltip(&familiar, &input);
        assert_eq!(tooltip.display_name, "(null)");
        assert!(tooltip.skill.is_none());
        assert_eq!(tooltip.crop.width, 10);
    }

    #[test]
    fn assemble_mode_uses_half_height_origin() {
        let input = FamiliarTooltipInput {
            mob_name: Some("m"),
            familiar_skill_name: None,
            tier: 1,
            use_assemble_ui: true,
            allow_out_of_bounds: true,
            fallback_cover: None,
            name_box: (100, 20),
            measure: &measure,
        };
        let tooltip = familiar_tooltip(&familiar(), &input);
        // origin (60, 90/2=45); align (165,131).
        assert_eq!(tooltip.crop.x_offset, 105);
        assert_eq!(tooltip.crop.y_offset, 86);
        // allow_out_of_bounds 라 tDelta 는 0 이다 (yOffset 과 다르다).
        assert_eq!(tooltip.crop.t_delta, 0);
        assert_eq!(tooltip.title.x, 17 + (100 - 10) / 2);
        assert_eq!(tooltip.title.y, 252);
    }
}
