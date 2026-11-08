//! .NET `System.Drawing.Color` 값 모델.
//!
//! `Setting.config` 의 Color 직렬화는 `System.Drawing.ColorConverter` 를 따른다.
//! 규칙은 macOS .NET 10 에서 실측했다:
//!
//! - `Color.Empty`            -> `""`
//! - 이름 있는 색(`IsNamedColor`) -> 이름 그대로 (`White`, `DimGray`, `LightGoldenrodYellow`)
//! - 그 외(알파 255)          -> `"R, G, B"`
//! - 그 외(알파 255 미만)     -> `"A, R, G, B"`
//! - 읽기: `""`, `#RRGGBB`, `#AARRGGBB`, `"R,G,B"`, `"A,R,G,B"`, 이름(대소문자 무시)
//!
//! 중요한 함정: `Color.FromArgb(255, 255, 255)` 는 **이름 있는 색이 아니다**.
//! 따라서 `WcR2.CustomCSS` 의 기본 배경색은 `"White"` 가 아니라
//! `"255, 255, 255"` 로 저장된다(원본 ctor 가 `Color.FromArgb(int)` 를 쓰기 때문).
//! 반대로 `ImageHandlerConfig.BackgroundColor = Color.White` 는 `"White"` 다.
//! 이름 여부를 함께 보존해야 왕복이 깨지지 않는다.
//!
//! 이름 테이블은 macOS .NET 10 `KnownColor` 175개를 그대로 옮긴 것이다.
//! 시스템 색(`ActiveBorder` 등)의 ARGB 는 플랫폼/테마에 따라 달라질 수 있으므로
//! ARGB 비교는 비-시스템 색에만 의미가 있다(직렬화는 이름으로 하므로 왕복은 안전).

/// `Color.Empty` 가 아닌 색 값.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ConfigColor {
    /// 0xAARRGGBB
    pub argb: u32,
    /// `IsNamedColor` 인 경우 정규 이름. `Color.FromArgb` 로 만든 색은 `None`.
    pub name: Option<&'static str>,
}

impl ConfigColor {
    /// `Color.FromArgb(int)` 과 같다 — 이름 있는 색으로 정규화하지 않는다.
    pub const fn from_argb(argb: u32) -> Self {
        Self { argb, name: None }
    }

    /// `Color.FromName(name)` — 대소문자 무시, `KnownColor` 만 인정한다.
    /// (`ColorTranslator.FromHtml` 의 `lightgrey` 같은 HTML 별칭은 .NET 10
    /// `ColorConverter` 가 거부하므로 여기서도 거부한다.)
    pub fn from_name(name: &str) -> Option<Self> {
        let lower = name.trim().to_ascii_lowercase();
        KNOWN_COLORS
            .iter()
            .find(|(known, _)| known.to_ascii_lowercase() == lower)
            .map(|(known, argb)| Self {
                argb: *argb,
                name: Some(known),
            })
    }

    pub fn a(&self) -> u8 {
        (self.argb >> 24) as u8
    }

    pub fn r(&self) -> u8 {
        (self.argb >> 16) as u8
    }

    pub fn g(&self) -> u8 {
        (self.argb >> 8) as u8
    }

    pub fn b(&self) -> u8 {
        self.argb as u8
    }

    /// `WzComparerR2` 설정 XML 에 쓰는 문자열.
    pub fn to_config_string(&self) -> String {
        if let Some(name) = self.name {
            return name.to_string();
        }
        if self.a() == 255 {
            format!("{}, {}, {}", self.r(), self.g(), self.b())
        } else {
            format!("{}, {}, {}, {}", self.a(), self.r(), self.g(), self.b())
        }
    }

    /// `#AARRGGBB` — JSON/CLI 표시용.
    pub fn to_hex(&self) -> String {
        format!("#{:08X}", self.argb)
    }

    /// `ColorConverter.ConvertFromString` 을 따른다. 빈 문자열은 `Color.Empty`(= None).
    pub fn parse(raw: &str) -> Result<Option<Self>, String> {
        let s = raw.trim();
        if s.is_empty() {
            return Ok(None);
        }
        if let Some(hex) = s.strip_prefix('#') {
            return parse_hex(hex).map(Some);
        }
        if s.contains(',') {
            return parse_csv(s).map(Some);
        }
        Self::from_name(s)
            .map(Some)
            .ok_or_else(|| format!("알 수 없는 색 이름: {s:?} (KnownColor 이름이어야 한다)"))
    }
}

fn parse_hex(hex: &str) -> Result<ConfigColor, String> {
    if hex.is_empty() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("잘못된 16진 색: #{hex}"));
    }
    let value =
        u32::from_str_radix(hex, 16).map_err(|e| format!("잘못된 16진 색: #{hex} ({e})"))?;
    // .NET ColorTranslator.FromHtml 실측 동작:
    //   8자리 -> ARGB 그대로, 6자리 -> 알파 255, 그 외 자리수 -> 값 그대로 ARGB.
    Ok(ConfigColor::from_argb(match hex.len() {
        8 => value,
        6 => 0xFF00_0000 | value,
        _ => value,
    }))
}

fn parse_csv(s: &str) -> Result<ConfigColor, String> {
    let mut parts = Vec::new();
    for part in s.split(',') {
        let part = part.trim();
        let v: i64 = part
            .parse()
            .map_err(|_| format!("색 성분이 정수가 아니다: {part:?}"))?;
        if !(0..=255).contains(&v) {
            return Err(format!("색 성분 범위 초과(0..=255): {v}"));
        }
        parts.push(v as u8);
    }
    match parts.as_slice() {
        [r, g, b] => Ok(ConfigColor::from_argb(u32::from_be_bytes([
            255, *r, *g, *b,
        ]))),
        [a, r, g, b] => Ok(ConfigColor::from_argb(u32::from_be_bytes([*a, *r, *g, *b]))),
        _ => Err(format!(
            "색 성분은 3개 또는 4개여야 한다: {}개",
            parts.len()
        )),
    }
}

/// macOS .NET 10 `KnownColor` 전체 목록(이름, ARGB).
pub static KNOWN_COLORS: &[(&str, u32)] = &[
    ("ActiveBorder", 0xFFD4D0C8),
    ("ActiveCaption", 0xFF0054E3),
    ("ActiveCaptionText", 0xFFFFFFFF),
    ("AppWorkspace", 0xFF808080),
    ("Control", 0xFFECE9D8),
    ("ControlDark", 0xFFACA899),
    ("ControlDarkDark", 0xFF716F64),
    ("ControlLight", 0xFFF1EFE2),
    ("ControlLightLight", 0xFFFFFFFF),
    ("ControlText", 0xFF000000),
    ("Desktop", 0xFF004E98),
    ("GrayText", 0xFFACA899),
    ("Highlight", 0xFF316AC5),
    ("HighlightText", 0xFFFFFFFF),
    ("HotTrack", 0xFF000080),
    ("InactiveBorder", 0xFFD4D0C8),
    ("InactiveCaption", 0xFF7A96DF),
    ("InactiveCaptionText", 0xFFD8E4F8),
    ("Info", 0xFFFFFFE1),
    ("InfoText", 0xFF000000),
    ("Menu", 0xFFFFFFFF),
    ("MenuText", 0xFF000000),
    ("ScrollBar", 0xFFD4D0C8),
    ("Window", 0xFFFFFFFF),
    ("WindowFrame", 0xFF000000),
    ("WindowText", 0xFF000000),
    ("Transparent", 0x00FFFFFF),
    ("AliceBlue", 0xFFF0F8FF),
    ("AntiqueWhite", 0xFFFAEBD7),
    ("Aqua", 0xFF00FFFF),
    ("Aquamarine", 0xFF7FFFD4),
    ("Azure", 0xFFF0FFFF),
    ("Beige", 0xFFF5F5DC),
    ("Bisque", 0xFFFFE4C4),
    ("Black", 0xFF000000),
    ("BlanchedAlmond", 0xFFFFEBCD),
    ("Blue", 0xFF0000FF),
    ("BlueViolet", 0xFF8A2BE2),
    ("Brown", 0xFFA52A2A),
    ("BurlyWood", 0xFFDEB887),
    ("CadetBlue", 0xFF5F9EA0),
    ("Chartreuse", 0xFF7FFF00),
    ("Chocolate", 0xFFD2691E),
    ("Coral", 0xFFFF7F50),
    ("CornflowerBlue", 0xFF6495ED),
    ("Cornsilk", 0xFFFFF8DC),
    ("Crimson", 0xFFDC143C),
    ("Cyan", 0xFF00FFFF),
    ("DarkBlue", 0xFF00008B),
    ("DarkCyan", 0xFF008B8B),
    ("DarkGoldenrod", 0xFFB8860B),
    ("DarkGray", 0xFFA9A9A9),
    ("DarkGreen", 0xFF006400),
    ("DarkKhaki", 0xFFBDB76B),
    ("DarkMagenta", 0xFF8B008B),
    ("DarkOliveGreen", 0xFF556B2F),
    ("DarkOrange", 0xFFFF8C00),
    ("DarkOrchid", 0xFF9932CC),
    ("DarkRed", 0xFF8B0000),
    ("DarkSalmon", 0xFFE9967A),
    ("DarkSeaGreen", 0xFF8FBC8F),
    ("DarkSlateBlue", 0xFF483D8B),
    ("DarkSlateGray", 0xFF2F4F4F),
    ("DarkTurquoise", 0xFF00CED1),
    ("DarkViolet", 0xFF9400D3),
    ("DeepPink", 0xFFFF1493),
    ("DeepSkyBlue", 0xFF00BFFF),
    ("DimGray", 0xFF696969),
    ("DodgerBlue", 0xFF1E90FF),
    ("Firebrick", 0xFFB22222),
    ("FloralWhite", 0xFFFFFAF0),
    ("ForestGreen", 0xFF228B22),
    ("Fuchsia", 0xFFFF00FF),
    ("Gainsboro", 0xFFDCDCDC),
    ("GhostWhite", 0xFFF8F8FF),
    ("Gold", 0xFFFFD700),
    ("Goldenrod", 0xFFDAA520),
    ("Gray", 0xFF808080),
    ("Green", 0xFF008000),
    ("GreenYellow", 0xFFADFF2F),
    ("Honeydew", 0xFFF0FFF0),
    ("HotPink", 0xFFFF69B4),
    ("IndianRed", 0xFFCD5C5C),
    ("Indigo", 0xFF4B0082),
    ("Ivory", 0xFFFFFFF0),
    ("Khaki", 0xFFF0E68C),
    ("Lavender", 0xFFE6E6FA),
    ("LavenderBlush", 0xFFFFF0F5),
    ("LawnGreen", 0xFF7CFC00),
    ("LemonChiffon", 0xFFFFFACD),
    ("LightBlue", 0xFFADD8E6),
    ("LightCoral", 0xFFF08080),
    ("LightCyan", 0xFFE0FFFF),
    ("LightGoldenrodYellow", 0xFFFAFAD2),
    ("LightGray", 0xFFD3D3D3),
    ("LightGreen", 0xFF90EE90),
    ("LightPink", 0xFFFFB6C1),
    ("LightSalmon", 0xFFFFA07A),
    ("LightSeaGreen", 0xFF20B2AA),
    ("LightSkyBlue", 0xFF87CEFA),
    ("LightSlateGray", 0xFF778899),
    ("LightSteelBlue", 0xFFB0C4DE),
    ("LightYellow", 0xFFFFFFE0),
    ("Lime", 0xFF00FF00),
    ("LimeGreen", 0xFF32CD32),
    ("Linen", 0xFFFAF0E6),
    ("Magenta", 0xFFFF00FF),
    ("Maroon", 0xFF800000),
    ("MediumAquamarine", 0xFF66CDAA),
    ("MediumBlue", 0xFF0000CD),
    ("MediumOrchid", 0xFFBA55D3),
    ("MediumPurple", 0xFF9370DB),
    ("MediumSeaGreen", 0xFF3CB371),
    ("MediumSlateBlue", 0xFF7B68EE),
    ("MediumSpringGreen", 0xFF00FA9A),
    ("MediumTurquoise", 0xFF48D1CC),
    ("MediumVioletRed", 0xFFC71585),
    ("MidnightBlue", 0xFF191970),
    ("MintCream", 0xFFF5FFFA),
    ("MistyRose", 0xFFFFE4E1),
    ("Moccasin", 0xFFFFE4B5),
    ("NavajoWhite", 0xFFFFDEAD),
    ("Navy", 0xFF000080),
    ("OldLace", 0xFFFDF5E6),
    ("Olive", 0xFF808000),
    ("OliveDrab", 0xFF6B8E23),
    ("Orange", 0xFFFFA500),
    ("OrangeRed", 0xFFFF4500),
    ("Orchid", 0xFFDA70D6),
    ("PaleGoldenrod", 0xFFEEE8AA),
    ("PaleGreen", 0xFF98FB98),
    ("PaleTurquoise", 0xFFAFEEEE),
    ("PaleVioletRed", 0xFFDB7093),
    ("PapayaWhip", 0xFFFFEFD5),
    ("PeachPuff", 0xFFFFDAB9),
    ("Peru", 0xFFCD853F),
    ("Pink", 0xFFFFC0CB),
    ("Plum", 0xFFDDA0DD),
    ("PowderBlue", 0xFFB0E0E6),
    ("Purple", 0xFF800080),
    ("Red", 0xFFFF0000),
    ("RosyBrown", 0xFFBC8F8F),
    ("RoyalBlue", 0xFF4169E1),
    ("SaddleBrown", 0xFF8B4513),
    ("Salmon", 0xFFFA8072),
    ("SandyBrown", 0xFFF4A460),
    ("SeaGreen", 0xFF2E8B57),
    ("SeaShell", 0xFFFFF5EE),
    ("Sienna", 0xFFA0522D),
    ("Silver", 0xFFC0C0C0),
    ("SkyBlue", 0xFF87CEEB),
    ("SlateBlue", 0xFF6A5ACD),
    ("SlateGray", 0xFF708090),
    ("Snow", 0xFFFFFAFA),
    ("SpringGreen", 0xFF00FF7F),
    ("SteelBlue", 0xFF4682B4),
    ("Tan", 0xFFD2B48C),
    ("Teal", 0xFF008080),
    ("Thistle", 0xFFD8BFD8),
    ("Tomato", 0xFFFF6347),
    ("Turquoise", 0xFF40E0D0),
    ("Violet", 0xFFEE82EE),
    ("Wheat", 0xFFF5DEB3),
    ("White", 0xFFFFFFFF),
    ("WhiteSmoke", 0xFFF5F5F5),
    ("Yellow", 0xFFFFFF00),
    ("YellowGreen", 0xFF9ACD32),
    ("ButtonFace", 0xFFF0F0F0),
    ("ButtonHighlight", 0xFFFFFFFF),
    ("ButtonShadow", 0xFFA0A0A0),
    ("GradientActiveCaption", 0xFFB9D1EA),
    ("GradientInactiveCaption", 0xFFD7E4F2),
    ("MenuBar", 0xFFF0F0F0),
    ("MenuHighlight", 0xFF3399FF),
    ("RebeccaPurple", 0xFF663399),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_and_unnamed_are_distinct() {
        // FromArgb 는 이름 있는 색으로 정규화하지 않는다.
        let unnamed = ConfigColor::from_argb(0xFFFF_FFFF);
        assert_eq!(unnamed.to_config_string(), "255, 255, 255");

        let named = ConfigColor::from_name("White").unwrap();
        assert_eq!(named.to_config_string(), "White");
        assert_eq!(named.argb, unnamed.argb);
        assert_ne!(named.name, unnamed.name);
    }

    #[test]
    fn parses_dotnet_forms() {
        assert_eq!(ConfigColor::parse("").unwrap(), None);
        assert_eq!(
            ConfigColor::parse("#010203").unwrap().unwrap().argb,
            0xFF01_0203
        );
        assert_eq!(
            ConfigColor::parse("#80010203").unwrap().unwrap().argb,
            0x8001_0203
        );
        // .NET 의 3자리 hex 는 확장이 아니라 값 그대로 ARGB 로 읽힌다.
        assert_eq!(
            ConfigColor::parse("#abc").unwrap().unwrap().argb,
            0x0000_0ABC
        );
        assert_eq!(
            ConfigColor::parse("1,2,3").unwrap().unwrap().argb,
            0xFF01_0203
        );
        assert_eq!(
            ConfigColor::parse(" 128 , 1 , 2 , 3 ")
                .unwrap()
                .unwrap()
                .argb,
            0x8001_0203
        );
        assert_eq!(
            ConfigColor::parse(" lightgoldenrodyellow ")
                .unwrap()
                .unwrap()
                .name,
            Some("LightGoldenrodYellow")
        );
    }

    #[test]
    fn round_trips_names_and_csv() {
        for raw in ["DimGray", "LightGoldenrodYellow", "1, 2, 3", "128, 1, 2, 3"] {
            let parsed = ConfigColor::parse(raw).unwrap().unwrap();
            assert_eq!(parsed.to_config_string(), raw);
        }
    }
}
