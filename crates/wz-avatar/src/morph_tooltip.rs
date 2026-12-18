//! `MorphTooltipRenderer` 순수 레이아웃/라벨 모델.
//!
//! 원본 `WzComparerR2/CharaSimControl/MorphTooltipRenderer.cs` 대응.

use crate::morph::Morph;
use wz_core::image::PngRef;

/// `MorphTooltipRenderer` 의 GDI 비의존 출력 모델.
#[derive(Debug, Clone, PartialEq)]
pub struct MorphTooltip {
    pub id: i32,
    pub object_id_label: String,
    pub margin: i32,
    pub width: i32,
    pub height: i32,
    pub default_frame: Option<PngRef>,
}

/// `MorphTooltipRenderer.Render` 의 기하/라벨을 계산한다.
pub fn morph_tooltip(morph: &Morph) -> MorphTooltip {
    const MARGIN: i32 = 20;
    let default_frame = morph.default.png.clone();
    let (w, h) = default_frame
        .as_ref()
        .map(|p| (p.width, p.height))
        .unwrap_or((0, 0));
    MorphTooltip {
        id: morph.id,
        object_id_label: format!("{:04}", morph.id),
        margin: MARGIN,
        width: w + MARGIN * 2,
        height: h + MARGIN * 2,
        default_frame,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn morph_tooltip_formats_4_digit_id_and_margin() {
        let mut m = Morph {
            id: 42,
            ..Default::default()
        };
        m.default.png = Some(PngRef {
            width: 64,
            height: 48,
            format: 0,
            scale: 0,
            pages: 0,
            unknown1: 0,
            offset: 0,
            data_len: 0,
            sub_property: None,
        });
        let tt = morph_tooltip(&m);
        assert_eq!(tt.object_id_label, "0042");
        assert_eq!(tt.width, 104);
        assert_eq!(tt.height, 88);
    }

    #[test]
    fn morph_tooltip_without_frame_uses_margin_only() {
        let m = Morph::default();
        let tt = morph_tooltip(&m);
        assert_eq!(tt.object_id_label, "0000");
        assert_eq!(tt.width, 40);
        assert_eq!(tt.height, 40);
    }
}
