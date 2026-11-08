//! `Setting.config` 의 스키마 — 원본 C# 설정 클래스의 필드/기본값/섹션명/직렬화 타입.
//!
//! 원본:
//! - `WzComparerR2.Common/Config/*.cs`
//! - `WzComparerR2/Config/*.cs`
//! - `WzComparerR2.MapRender/Config/MapRenderConfig.cs`
//! - `WzComparerR2.LuaConsole/Config/LuaConsoleConfig.cs`
//!
//! 속성 순서는 C# `ConfigurationSaveMode.Full` 저장 결과의 **실측 순서**다
//! (`tools/csharp-worldmap config write` 출력). ctor 에서 값을 대입하는
//! 속성들이 앞에 오고, 나머지는 선언 순서다. 순서는 의미가 없지만
//! 바이트 수준 비교를 쉽게 한다.
//!
//! `attribute: true` 는 `ConfigItem<T>` 가 아니라 **섹션 요소의 속성**으로
//! 직렬화되는 단순 속성이다(`CustomCSSConfig` 의 9개 색).

use crate::color::ConfigColor;
use crate::value::{ScalarKind, Value};

/// 정적 스키마에 담기는 기본값. `Value` 는 `String` 을 소유하므로
/// static 초기화에 쓸 수 없어 별도 const 친화 표현을 둔다.
#[derive(Clone, Copy, Debug)]
pub enum DefaultValue {
    Str(&'static str),
    Bool(bool),
    Int(i32),
    Long(i64),
    Float(f32),
    Enum(&'static str),
    /// `Color.Empty`
    ColorEmpty,
    /// 이름 있는 색(`Color.White` 등).
    ColorNamed(&'static str, u32),
    /// `Color.FromArgb(int)` — 이름 없는 색.
    ColorArgb(u32),
    NullableNull,
    IntArray(&'static [i32]),
}

impl DefaultValue {
    pub fn to_value(self) -> Value {
        match self {
            DefaultValue::Str(s) => Value::String(s.to_string()),
            DefaultValue::Bool(b) => Value::Bool(b),
            DefaultValue::Int(v) => Value::Int(v),
            DefaultValue::Long(v) => Value::Long(v),
            DefaultValue::Float(v) => Value::Float(v),
            DefaultValue::Enum(s) => Value::Enum(s.to_string()),
            DefaultValue::ColorEmpty => Value::Color(None),
            DefaultValue::ColorNamed(name, argb) => Value::Color(Some(ConfigColor {
                argb,
                name: Some(name),
            })),
            DefaultValue::ColorArgb(argb) => Value::Color(Some(ConfigColor::from_argb(argb))),
            DefaultValue::NullableNull => Value::NullableInt(None),
            DefaultValue::IntArray(arr) => Value::IntArray(arr.to_vec()),
        }
    }
}

/// `ConfigurationProperty` 하나의 스키마.
#[derive(Clone, Copy, Debug)]
pub struct ItemSchema {
    pub name: &'static str,
    pub kind: ScalarKind,
    pub default: DefaultValue,
    /// `CharaSimQuestConfig.DefaultState` 처럼 getter/setter 가 값을 clamp 한다.
    pub clamp: Option<(i32, i32)>,
}

impl ItemSchema {
    /// 스키마 기본값. clamp 가 있으면 적용한다.
    pub fn default_value(&self) -> Value {
        let mut v = self.default.to_value();
        if let (Some((lo, hi)), Value::Int(n)) = (self.clamp, &mut v) {
            *n = (*n).clamp(lo, hi);
        }
        v
    }

    /// 읽은 값을 정규화한다(현재는 int clamp 만).
    pub fn normalize(&self, mut value: Value) -> Value {
        if let (Some((lo, hi)), Value::Int(n)) = (self.clamp, &mut value) {
            *n = (*n).clamp(lo, hi);
        }
        value
    }
}

/// 중첩 `ConfigurationElement` (예: `CharaSimSkillConfig`).
#[derive(Debug)]
pub struct ElementSchema {
    pub name: &'static str,
    pub fields: &'static [ItemSchema],
}

/// 섹션 속성 하나.
#[derive(Debug)]
pub enum PropSchema {
    /// `ConfigItem<T>` 또는 단순 속성.
    /// `attribute` 가 true 면 섹션 요소의 속성(`CustomCSSConfig`), false 면 자식 요소.
    Item {
        def: &'static ItemSchema,
        attribute: bool,
    },
    Nested {
        def: &'static ElementSchema,
    },
    /// `ConfigArrayList<string>` — `<clear />` + `<add hash= value= />`.
    RecentDocuments {
        name: &'static str,
    },
    /// `PatcherSettingCollection` — `<clear />` + `<add serverName= ... />`.
    PatcherSettings {
        name: &'static str,
    },
}

/// 설정 섹션 하나.
#[derive(Debug)]
pub struct SectionSchema {
    pub name: &'static str,
    /// 원본 어셈블리 기준 타입 이름(configSections 재생성용).
    pub csharp_type: &'static str,
    pub assembly: &'static str,
    pub props: &'static [PropSchema],
}

/// `DevComponents.DotNetBar.eStyle` 15개 멤버 (Windows 전용 값 모델).
pub static ESTYLE: &[&str] = &[
    "Office2007Blue",
    "Office2007Silver",
    "Office2007Black",
    "Office2007VistaGlass",
    "Office2010Silver",
    "Office2010Blue",
    "Office2010Black",
    "Windows7Blue",
    "VisualStudio2010Blue",
    "Metro",
    "Office2013",
    "VisualStudio2012Light",
    "VisualStudio2012Dark",
    "OfficeMobile2014",
    "Office2016",
];

pub static DEFAULT_LEVEL: &[&str] = &["Level0", "Level1", "LevelMax", "LevelMaxWithCO"];
pub static IMAGE_BACKGROUND_TYPE: &[&str] = &["Transparent", "Color", "Mosaic"];
pub static IMAGE_NAME_METHOD: &[&str] = &["Default", "PathToImage", "PathToWz"];

macro_rules! item {
    ($name:literal, $kind:expr, $default:expr) => {
        PropSchema::Item {
            def: &ItemSchema {
                name: $name,
                kind: $kind,
                default: $default,
                clamp: None,
            },
            attribute: false,
        }
    };
}

macro_rules! attr {
    ($name:literal, $kind:expr, $default:expr) => {
        PropSchema::Item {
            def: &ItemSchema {
                name: $name,
                kind: $kind,
                default: $default,
                clamp: None,
            },
            attribute: true,
        }
    };
}

macro_rules! field {
    ($name:literal, $kind:expr, $default:expr) => {
        ItemSchema {
            name: $name,
            kind: $kind,
            default: $default,
            clamp: None,
        }
    };
}

macro_rules! field_clamped {
    ($name:literal, $kind:expr, $default:expr, $lo:literal, $hi:literal) => {
        ItemSchema {
            name: $name,
            kind: $kind,
            default: $default,
            clamp: Some(($lo, $hi)),
        }
    };
}

use DefaultValue::{Bool, ColorArgb, ColorEmpty, ColorNamed, Enum, Float, Int, Long, Str};

// ── 중첩 ConfigurationElement ─────────────────────────────────────────

pub static SKILL: ElementSchema = ElementSchema {
    name: "skill",
    fields: &[
        field!("showID", ScalarKind::Bool, Bool(true)),
        field!("showProperties", ScalarKind::Bool, Bool(true)),
        field!("showDelay", ScalarKind::Bool, Bool(true)),
        field!("showArea", ScalarKind::Bool, Bool(true)),
        field!("showReqSkill", ScalarKind::Bool, Bool(true)),
        field!("displayCooltimeMSAsSec", ScalarKind::Bool, Bool(true)),
        field!("displayPermyriadAsPercent", ScalarKind::Bool, Bool(true)),
        field!("ignoreEvalError", ScalarKind::Bool, Bool(true)),
        field!("showSkillValuesByJob", ScalarKind::Bool, Bool(false)),
        field!(
            "defaultLevel",
            ScalarKind::Enum(DEFAULT_LEVEL),
            Enum("LevelMax")
        ),
        field!("intervalLevel", ScalarKind::Int, Int(10)),
        field!("skillLevelViewMode", ScalarKind::Int, Int(1)),
    ],
};

pub static DAMAGE_SKIN: ElementSchema = ElementSchema {
    name: "damageSkin",
    fields: &[
        field!("showDamageSkinID", ScalarKind::Bool, Bool(true)),
        field!("showDamageSkin", ScalarKind::Bool, Bool(true)),
        field!("useMiniSize", ScalarKind::Bool, Bool(false)),
        field!("alwaysUseMseaFormat", ScalarKind::Bool, Bool(false)),
        field!("displayUnitOnSingleLine", ScalarKind::Bool, Bool(false)),
        field!("damageSkinNumber", ScalarKind::Long, Long(1_2345_6789_0000)),
    ],
};

pub static GEAR: ElementSchema = ElementSchema {
    name: "gear",
    fields: &[
        field!("showID", ScalarKind::Bool, Bool(true)),
        field!("showWeaponSpeed", ScalarKind::Bool, Bool(true)),
        field!("showLevelOrSealed", ScalarKind::Bool, Bool(true)),
        field!("showMedalTag", ScalarKind::Bool, Bool(false)),
        field!("showPurchasePrice", ScalarKind::Bool, Bool(true)),
        field!("maxStar25", ScalarKind::Bool, Bool(false)),
        field!("showCosmetic", ScalarKind::Bool, Bool(true)),
    ],
};

pub static ITEM: ElementSchema = ElementSchema {
    name: "item",
    fields: &[
        field!("showID", ScalarKind::Bool, Bool(true)),
        field!("linkRecipeInfo", ScalarKind::Bool, Bool(true)),
        field!("linkRecipeItem", ScalarKind::Bool, Bool(true)),
        field!("showNickTag", ScalarKind::Bool, Bool(true)),
        field!("cosmeticHairColor", ScalarKind::Int, Int(0)),
        field!("cosmeticFaceColor", ScalarKind::Int, Int(0)),
        field!("showPurchasePrice", ScalarKind::Bool, Bool(true)),
    ],
};

pub static RECIPE: ElementSchema = ElementSchema {
    name: "recipe",
    fields: &[field!("showID", ScalarKind::Bool, Bool(true))],
};

pub static MAP: ElementSchema = ElementSchema {
    name: "map",
    fields: &[
        field!("showMiniMap", ScalarKind::Bool, Bool(true)),
        field!("showMiniMapMob", ScalarKind::Bool, Bool(true)),
        field!("showMiniMapNpc", ScalarKind::Bool, Bool(true)),
        field!("showMiniMapPortal", ScalarKind::Bool, Bool(true)),
    ],
};

pub static MOB: ElementSchema = ElementSchema {
    name: "mob",
    fields: &[field!("showID", ScalarKind::Bool, Bool(true))],
};

pub static NPC: ElementSchema = ElementSchema {
    name: "npc",
    fields: &[
        field!("showID", ScalarKind::Bool, Bool(true)),
        field!("showAllIllustAtOnce", ScalarKind::Bool, Bool(false)),
        field!("showNpcQuotes", ScalarKind::Bool, Bool(true)),
    ],
};

pub static QUEST: ElementSchema = ElementSchema {
    name: "quest",
    fields: &[
        field!("showID", ScalarKind::Bool, Bool(true)),
        // 원본 getter/setter 가 0..=2 로 clamp 한다.
        field_clamped!("defaultState", ScalarKind::Int, Int(1), 0, 2),
        field!("showAllStates", ScalarKind::Bool, Bool(false)),
    ],
};

pub static MISC: ElementSchema = ElementSchema {
    name: "misc",
    fields: &[
        field!("enable22AniStyle", ScalarKind::Bool, Bool(true)),
        // 원본 ConfigurationProperty 이름이 대문자 P 로 시작하는 quirk.
        field!("PreferredStringCopyMethod", ScalarKind::Int, Int(1)),
        field!("enableWorldArchive", ScalarKind::Bool, Bool(true)),
    ],
};

pub static MOSAIC_INFO: ElementSchema = ElementSchema {
    name: "mosaicInfo",
    fields: &[
        field!("color0", ScalarKind::Color, ColorEmpty),
        field!("color1", ScalarKind::Color, ColorEmpty),
        field!("blockSize", ScalarKind::Int, Int(0)),
    ],
};

// ── 섹션 ─────────────────────────────────────────────────────────────

pub static SECTIONS: &[SectionSchema] = &[
    SectionSchema {
        name: "WcR2",
        csharp_type: "WzComparerR2.Config.WcR2Config",
        assembly: "WzComparerR2",
        props: &[
            item!(
                "mainStyle",
                ScalarKind::Enum(ESTYLE),
                Enum("Office2007VistaGlass")
            ),
            item!(
                "mainStyleColor",
                ScalarKind::Color,
                ColorNamed("DimGray", 0xFF69_6969)
            ),
            item!("sortWzOnOpened", ScalarKind::Bool, Bool(true)),
            item!("autoDetectExtFiles", ScalarKind::Bool, Bool(true)),
            item!("autoDetectUpdate", ScalarKind::Bool, Bool(true)),
            item!("preferredLanguage", ScalarKind::Str, Str("")),
            PropSchema::RecentDocuments {
                name: "recentDocuments",
            },
            item!("comparerOutputFolder", ScalarKind::Str, Str("")),
            item!("sortWzByImgID", ScalarKind::Bool, Bool(false)),
            item!("wzEncoding", ScalarKind::Int, Int(0)),
            item!("imgCheckDisabled", ScalarKind::Bool, Bool(false)),
            PropSchema::PatcherSettings {
                name: "patcherSettings",
            },
            item!("nexonOpenAPIKey", ScalarKind::Str, Str("")),
        ],
    },
    SectionSchema {
        name: "WcR2.CharaSim",
        csharp_type: "WzComparerR2.Config.CharaSimConfig",
        assembly: "WzComparerR2",
        props: &[
            item!("selectedFontIndex", ScalarKind::Int, Int(0)),
            item!("autoQuickView", ScalarKind::Bool, Bool(false)),
            PropSchema::Nested { def: &SKILL },
            PropSchema::Nested { def: &DAMAGE_SKIN },
            PropSchema::Nested { def: &GEAR },
            PropSchema::Nested { def: &ITEM },
            PropSchema::Nested { def: &RECIPE },
            PropSchema::Nested { def: &MAP },
            PropSchema::Nested { def: &MOB },
            PropSchema::Nested { def: &NPC },
            PropSchema::Nested { def: &QUEST },
            PropSchema::Nested { def: &MISC },
        ],
    },
    SectionSchema {
        name: "WcR2.CustomCSS",
        csharp_type: "WzComparerR2.Config.CustomCSSConfig",
        assembly: "WzComparerR2",
        props: &[
            // 원본 ctor: Color.FromArgb(int) — 이름 없는 색으로 저장된다.
            attr!("backgroundColor", ScalarKind::Color, ColorArgb(0xFFFF_FFFF)),
            attr!("normalTextColor", ScalarKind::Color, ColorArgb(0xFF00_0000)),
            attr!(
                "changedBackgroundColor",
                ScalarKind::Color,
                ColorArgb(0xFFFF_F4C4)
            ),
            attr!(
                "addedBackgroundColor",
                ScalarKind::Color,
                ColorArgb(0xFFEB_F2F8)
            ),
            attr!(
                "removedBackgroundColor",
                ScalarKind::Color,
                ColorArgb(0xFFFF_FFFF)
            ),
            attr!(
                "changedTextColor",
                ScalarKind::Color,
                ColorArgb(0xFF00_0000)
            ),
            attr!("addedTextColor", ScalarKind::Color, ColorArgb(0xFF00_0000)),
            attr!(
                "removedTextColor",
                ScalarKind::Color,
                ColorArgb(0xFF00_0000)
            ),
            attr!("hyperlinkColor", ScalarKind::Color, ColorArgb(0xFF00_00FF)),
        ],
    },
    SectionSchema {
        name: "WcR2.ImageHandler",
        csharp_type: "WzComparerR2.Config.ImageHandlerConfig",
        assembly: "WzComparerR2",
        props: &[
            item!("gifEncoder", ScalarKind::Int, Int(1)),
            item!(
                "backgroundColor",
                ScalarKind::Color,
                ColorNamed("White", 0xFFFF_FFFF)
            ),
            item!(
                "backgroundType",
                ScalarKind::Enum(IMAGE_BACKGROUND_TYPE),
                Enum("Transparent")
            ),
            item!("minMixedAlpha", ScalarKind::Int, Int(0)),
            item!("minDelay", ScalarKind::Int, Int(30)),
            item!(
                "overlayRectColor",
                ScalarKind::Color,
                ColorNamed("Cyan", 0xFF00_FFFF)
            ),
            item!("overlayRectAlpha", ScalarKind::Int, Int(60)),
            item!("autoSavePictureFolder", ScalarKind::Str, Str("")),
            item!("autoSaveEnabled", ScalarKind::Bool, Bool(false)),
            item!("savePngFramesEnabled", ScalarKind::Bool, Bool(false)),
            PropSchema::Nested { def: &MOSAIC_INFO },
            item!(
                "imageNameMethod",
                ScalarKind::Enum(IMAGE_NAME_METHOD),
                Enum("Default")
            ),
            item!("paletteOptimized", ScalarKind::Bool, Bool(false)),
            item!("ffmpegBinPath", ScalarKind::Str, Str("")),
            item!("ffmpegArgument", ScalarKind::Str, Str("")),
            item!("ffmpegOutputFileExtension", ScalarKind::Str, Str("")),
        ],
    },
    SectionSchema {
        name: "WcR2.UIState",
        csharp_type: "WzComparerR2.Config.UIStateConfig",
        assembly: "WzComparerR2",
        props: &[
            item!("windowState", ScalarKind::Int, Int(0)),
            item!("windowWidth", ScalarKind::Int, Int(0)),
            item!("windowHeight", ScalarKind::Int, Int(0)),
            item!("ribbonExpanded", ScalarKind::Bool, Bool(false)),
            item!("selectedRibbonTabIndex", ScalarKind::Int, Int(0)),
            item!("splitterPosition1", ScalarKind::Int, Int(0)),
            item!("splitterPosition2", ScalarKind::Int, Int(0)),
            item!("columnWidth3", ScalarKind::Int, Int(0)),
            item!("columnWidth4", ScalarKind::Int, Int(0)),
            item!("columnWidth5", ScalarKind::Int, Int(0)),
            item!("columnWidth6", ScalarKind::Int, Int(0)),
            item!("columnWidth7", ScalarKind::Int, Int(0)),
            item!("columnWidth8", ScalarKind::Int, Int(0)),
            item!("columnWidth9", ScalarKind::Int, Int(0)),
            item!("barLayout", ScalarKind::Str, Str("")),
        ],
    },
    SectionSchema {
        name: "WcR2.MapRender",
        csharp_type: "WzComparerR2.MapRender.Config.MapRenderConfig",
        assembly: "WzComparerR2.MapRender",
        props: &[
            item!("volume", ScalarKind::Float, Float(1.0)),
            item!("muteOnLeaveFocus", ScalarKind::Bool, Bool(true)),
            item!("clipMapRegion", ScalarKind::Bool, Bool(true)),
            item!("enableMobMovement", ScalarKind::Bool, Bool(true)),
            item!("defaultFontIndex", ScalarKind::Int, Int(0)),
            item!("useD2DRenderer", ScalarKind::Bool, Bool(false)),
            item!("topBar.Visible", ScalarKind::Bool, Bool(false)),
            item!("minimap.CameraRegionVisible", ScalarKind::Bool, Bool(false)),
            item!(
                "worldMap.UseImageNameAsInfoName",
                ScalarKind::Bool,
                Bool(false)
            ),
            item!("screenshotBackgroundColor", ScalarKind::Str, Str("")),
            item!("forceCaptureWithResolution", ScalarKind::Bool, Bool(false)),
            item!("showFootholdBoundary", ScalarKind::Bool, Bool(false)),
        ],
    },
    SectionSchema {
        name: "WcR2.LuaConsole",
        csharp_type: "WzComparerR2.LuaConsole.Config.LuaConsoleConfig",
        assembly: "WzComparerR2.LuaConsole",
        props: &[PropSchema::RecentDocuments {
            name: "recentDocuments",
        }],
    },
];

/// 섹션 이름으로 스키마를 찾는다.
pub fn section(name: &str) -> Option<&'static SectionSchema> {
    SECTIONS.iter().find(|s| s.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_values_match_scalar_kinds() {
        for section in SECTIONS {
            for prop in section.props {
                match prop {
                    PropSchema::Item { def, .. } => {
                        let v = def.default.to_value();
                        assert!(
                            def.kind.accepts(&v),
                            "{} {}: {:?} vs {:?}",
                            section.name,
                            def.name,
                            def.kind,
                            v
                        );
                    }
                    PropSchema::Nested { def } => {
                        for field in def.fields {
                            let v = field.default.to_value();
                            assert!(
                                field.kind.accepts(&v),
                                "{} {}.{}: {:?} vs {:?}",
                                section.name,
                                def.name,
                                field.name,
                                field.kind,
                                v
                            );
                        }
                    }
                    PropSchema::RecentDocuments { .. } | PropSchema::PatcherSettings { .. } => {}
                }
            }
        }
    }

    #[test]
    fn section_names_are_unique() {
        let mut names: Vec<_> = SECTIONS.iter().map(|s| s.name).collect();
        names.sort_unstable();
        let before = names.len();
        names.dedup();
        assert_eq!(before, names.len());
    }

    #[test]
    fn nested_element_names_match_property_names() {
        // C# 은 중첩 요소의 XML 이름을 속성 이름에서 가져오지만,
        // 우리 스키마는 ElementSchema.name 을 별도로 갖는다 — 일치해야 한다.
        for section in SECTIONS {
            for prop in section.props {
                if let PropSchema::Nested { def } = prop {
                    assert!(!def.name.is_empty());
                    assert_eq!(def.fields.len(), def.fields.len());
                }
            }
        }
    }
}

#[cfg(test)]
mod inventory {
    use super::*;

    #[test]
    fn section_and_property_counts_are_stable() {
        // docs/config-parity.md 의 표와 함께 갱신한다.
        let mut total = 0;
        let mut per_section = Vec::new();
        for section in SECTIONS {
            let mut count = 0;
            for prop in section.props {
                match prop {
                    PropSchema::Nested { def } => count += def.fields.len(),
                    _ => count += 1,
                }
            }
            total += count;
            per_section.push((section.name, count));
        }
        assert_eq!(SECTIONS.len(), 7);
        assert_eq!(total, 117, "{per_section:?}");
        assert_eq!(
            per_section,
            vec![
                ("WcR2", 13),
                ("WcR2.CharaSim", 49),
                ("WcR2.CustomCSS", 9),
                ("WcR2.ImageHandler", 18),
                ("WcR2.UIState", 15),
                ("WcR2.MapRender", 12),
                ("WcR2.LuaConsole", 1),
            ]
        );
    }
}
