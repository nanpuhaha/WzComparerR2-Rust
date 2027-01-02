//! 새 화면의 색과 글자 크기. 밝게·어둡게는 운영체제를 따른다. 예전 화면은 egui 기본 모양 그대로다.

use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Theme};

/// 화면 하나를 그리는 색. 이름은 쓰임새다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// 글이 놓이는 바탕.
    pub page: Color32,
    /// 위쪽 줄.
    pub bar: Color32,
    /// 글.
    pub ink: Color32,
    /// 덜 중요한 글.
    pub mute: Color32,
    /// 나누는 선.
    pub line: Color32,
    /// 단추와 입력칸.
    pub button: Color32,
    /// 가리킨 단추.
    pub hover: Color32,
    /// 고른 것.
    pub picked: Color32,
    /// 지금 할 일 하나.
    pub accent: Color32,
    /// `accent` 위의 글.
    pub on_accent: Color32,
    /// 그림 뒤.
    pub stage: Color32,
}

const LIGHT: Palette = Palette {
    page: Color32::from_rgb(0xff, 0xff, 0xff),
    bar: Color32::from_rgb(0xbf, 0xe0, 0xf2),
    ink: Color32::from_rgb(0x16, 0x22, 0x2f),
    mute: Color32::from_rgb(0x4d, 0x61, 0x75),
    line: Color32::from_rgb(0xdb, 0xe4, 0xec),
    button: Color32::from_rgb(0xe8, 0xef, 0xf5),
    hover: Color32::from_rgb(0xd5, 0xe2, 0xec),
    picked: Color32::from_rgb(0xff, 0xe9, 0xb8),
    accent: Color32::from_rgb(0xc8, 0x37, 0x1b),
    on_accent: Color32::from_rgb(0xff, 0xff, 0xff),
    stage: Color32::from_rgb(0xdf, 0xea, 0xf3),
};

const DARK: Palette = Palette {
    page: Color32::from_rgb(0x17, 0x1e, 0x26),
    bar: Color32::from_rgb(0x1f, 0x33, 0x40),
    ink: Color32::from_rgb(0xea, 0xf0, 0xf5),
    mute: Color32::from_rgb(0xa3, 0xb3, 0xc2),
    line: Color32::from_rgb(0x33, 0x40, 0x4d),
    button: Color32::from_rgb(0x29, 0x35, 0x41),
    hover: Color32::from_rgb(0x36, 0x45, 0x54),
    picked: Color32::from_rgb(0x5c, 0x49, 0x1c),
    accent: Color32::from_rgb(0xf0, 0x8a, 0x6c),
    on_accent: Color32::from_rgb(0x2b, 0x10, 0x08),
    stage: Color32::from_rgb(0x10, 0x16, 0x1d),
};

const fn palette_of(theme: Theme) -> Palette {
    match theme {
        Theme::Light => LIGHT,
        Theme::Dark => DARK,
    }
}

/// 지금 밝기의 색.
pub fn palette(ctx: &egui::Context) -> Palette {
    palette_of(ctx.theme())
}

/// 새 화면의 모양을 입히거나(`on`) egui 기본 모양으로 되돌린다.
pub fn apply(ctx: &egui::Context, on: bool) {
    for theme in [Theme::Light, Theme::Dark] {
        let style = if on {
            style_of(theme)
        } else {
            theme.default_style()
        };
        ctx.set_style_of(theme, style);
    }
    // 운영체제가 밝기를 알려 주지 않을 때. 예전 화면은 egui 처음 값(어둡게) 그대로 둔다.
    ctx.options_mut(|options| {
        options.fallback_theme = if on { Theme::Light } else { Theme::Dark };
    });
}

fn style_of(theme: Theme) -> egui::Style {
    let p = palette_of(theme);
    let mut style = theme.default_style();
    for (text, size) in [
        (TextStyle::Heading, 20.0),
        (TextStyle::Body, 14.0),
        (TextStyle::Button, 14.0),
        (TextStyle::Small, 12.0),
    ] {
        style
            .text_styles
            .insert(text, FontId::new(size, FontFamily::Proportional));
    }
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.interact_size.y = 30.0;

    let round = CornerRadius::same(6);
    let v = &mut style.visuals;
    v.panel_fill = p.page;
    v.window_fill = p.page;
    v.window_stroke = Stroke::new(1.0, p.line);
    v.extreme_bg_color = p.button;
    v.faint_bg_color = p.button;
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.picked;
    v.selection.stroke = Stroke::new(1.0, p.ink);
    v.weak_text_color = Some(p.mute);
    let w = &mut v.widgets;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.ink);
    for (state, fill) in [
        (&mut w.inactive, p.button),
        (&mut w.hovered, p.hover),
        (&mut w.active, p.hover),
        (&mut w.open, p.hover),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::NONE;
        state.fg_stroke = Stroke::new(1.0, p.ink);
        state.corner_radius = round;
        state.expansion = 0.0;
    }
    // 키보드로 고른 단추가 보이게 테두리를 준다.
    w.active.bg_stroke = Stroke::new(2.0, p.accent);
    w.hovered.bg_stroke = Stroke::new(1.0, p.mute);
    style
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color32) -> f32 {
        let part = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b())
    }

    /// 글은 바탕 위에서 읽힌다(WCAG AA 4.5:1).
    #[test]
    fn text_is_readable_in_both_themes() {
        for theme in [Theme::Light, Theme::Dark] {
            let p = palette_of(theme);
            for (name, text, back) in [
                ("ink/page", p.ink, p.page),
                ("ink/bar", p.ink, p.bar),
                ("ink/button", p.ink, p.button),
                ("ink/hover", p.ink, p.hover),
                ("ink/picked", p.ink, p.picked),
                ("ink/stage", p.ink, p.stage),
                ("mute/page", p.mute, p.page),
                ("mute/button", p.mute, p.button),
                ("mute/hover", p.mute, p.hover),
                ("accent/page", p.accent, p.page),
                ("on_accent/accent", p.on_accent, p.accent),
            ] {
                let (a, b) = (luminance(text), luminance(back));
                let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(ratio >= 4.5, "{theme:?} {name}: {ratio:.2}");
            }
        }
    }
}
