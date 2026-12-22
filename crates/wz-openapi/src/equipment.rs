//! 원본 `NexonOpenAPI.GetAvatarResult2` — 장비창 기준 아바타 불러오기.
//!
//! `item-equipment`·`cashitem-equipment`·`beauty-equipment` 세 응답에서
//! `LoadedAvatarData`를 만든다. 아이콘 URL 끝의 `icon/<대문자>`를
//! [`crate::get_item_id`]로 아이템 ID로 바꾸는 것도 원본과 같다.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// `/v1/character/item-equipment` 중 원본이 읽는 필드.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemEquipmentBody {
    #[serde(default)]
    pub preset_no: Option<i64>,
    #[serde(default)]
    pub item_equipment: Vec<ItemEquipment>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemEquipment {
    #[serde(default)]
    pub item_equipment_slot: Option<String>,
    #[serde(default)]
    pub item_name: Option<String>,
    #[serde(default)]
    pub item_icon: Option<String>,
}

/// `/v1/character/cashitem-equipment` 중 원본이 읽는 필드.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CashItemEquipmentBody {
    #[serde(default)]
    pub preset_no: Option<i64>,
    #[serde(default)]
    pub cash_item_equipment_base: Vec<CashItemEquipment>,
    #[serde(default)]
    pub cash_item_equipment_preset_1: Vec<CashItemEquipment>,
    #[serde(default)]
    pub cash_item_equipment_preset_2: Vec<CashItemEquipment>,
    #[serde(default)]
    pub cash_item_equipment_preset_3: Vec<CashItemEquipment>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CashItemEquipment {
    #[serde(default)]
    pub cash_item_equipment_slot: Option<String>,
    #[serde(default)]
    pub cash_item_name: Option<String>,
    #[serde(default)]
    pub cash_item_icon: Option<String>,
}

/// `/v1/character/beauty-equipment` 중 원본이 읽는 필드.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BeautyEquipmentBody {
    #[serde(default)]
    pub character_gender: Option<String>,
    #[serde(default)]
    pub character_hair: Option<BeautyHair>,
    #[serde(default)]
    pub character_face: Option<BeautyFace>,
    #[serde(default)]
    pub character_skin: Option<BeautySkin>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BeautyHair {
    #[serde(default)]
    pub hair_name: Option<String>,
    #[serde(default)]
    pub base_color: Option<String>,
    #[serde(default)]
    pub mix_color: Option<String>,
    #[serde(default)]
    pub mix_rate: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BeautyFace {
    #[serde(default)]
    pub face_name: Option<String>,
    #[serde(default)]
    pub base_color: Option<String>,
    #[serde(default)]
    pub mix_color: Option<String>,
    #[serde(default)]
    pub mix_rate: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BeautySkin {
    #[serde(default)]
    pub skin_name: Option<String>,
    #[serde(default)]
    pub color_style: Option<String>,
    #[serde(default)]
    pub hue: Option<i64>,
    #[serde(default)]
    pub saturation: Option<i64>,
    #[serde(default)]
    pub brightness: Option<i64>,
}

/// 원본 `LoadedAvatarData`. 정보 사전의 키도 원본 그대로다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadedAvatarData {
    /// 0 = 남, 1 = 그 밖(원본 `CharacterGender == "남" ? 0 : 1`).
    pub gender: i32,
    pub preset: i64,
    pub cash_preset: i64,
    pub item_list: Vec<String>,
    pub cash_base_item_list: Vec<String>,
    pub cash_preset_item_list: Vec<String>,
    pub hair_info: BTreeMap<String, String>,
    pub face_info: BTreeMap<String, String>,
    pub skin_info: BTreeMap<String, String>,
}

/// 아이콘 URL의 `icon/<대문자>`가 아이템 ID로 풀리지 않을 때.
///
/// 원본은 `GetItemID`가 `CharTable` 범위를 벗어나면 예외를 던져 불러오기 전체가
/// 실패한다. 같은 조건을 오류로 돌려준다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconCodeError {
    pub code: String,
}

impl std::fmt::Display for IconCodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "아이콘 코드를 아이템 ID로 바꿀 수 없습니다: {}",
            self.code
        )
    }
}

impl std::error::Error for IconCodeError {}

/// 원본 정규식 `icon/([A-Z]+)$` — URL 끝이 대문자 코드일 때만 맞는다.
pub fn icon_code(url: &str) -> Option<&str> {
    let index = url.rfind("icon/")?;
    let rest = &url[index + "icon/".len()..];
    (!rest.is_empty() && rest.bytes().all(|b| b.is_ascii_uppercase())).then_some(rest)
}

/// 아이콘 코드에서 아이템 ID 부분.
///
/// 2026-12 실제 API 의 캐시 장비 아이콘에는 18자 코드가 섞여 있다(색을 바꾼
/// 아이템으로 보인다). 실데이터 71개 모두 앞 8자를 `CharTable` 로 풀면 API 의
/// `cash_item_name` 과 이름이 같은 아이템이었다(#145 Windows 확인). 뒤 10자의 뜻은
/// 아직 모르므로 쓰지 않는다. 원본 `GetItemID` 는 이 코드에서 예외를 던진다.
fn item_part(code: &str) -> &str {
    const ITEM_LEN: usize = 8;
    const LONG_LEN: usize = 18;
    if code.len() == LONG_LEN {
        &code[..ITEM_LEN]
    } else {
        code
    }
}

fn push_icon(list: &mut Vec<String>, icon: Option<&str>) -> Result<(), IconCodeError> {
    let Some(code) = icon.and_then(icon_code) else {
        return Ok(());
    };
    let id = crate::get_item_id(item_part(code)).ok_or_else(|| IconCodeError {
        code: code.to_string(),
    })?;
    list.push(id);
    Ok(())
}

fn info(pairs: [(&str, String); 4]) -> BTreeMap<String, String> {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

/// 원본 `GetAvatarItems`·`GetAvatarCashItems`·`GetAvatarBeautyEquipment`를 차례로 적용한다.
pub fn loaded_avatar(
    items: &ItemEquipmentBody,
    cash: &CashItemEquipmentBody,
    beauty: &BeautyEquipmentBody,
) -> Result<LoadedAvatarData, IconCodeError> {
    let mut result = LoadedAvatarData {
        preset: items.preset_no.unwrap_or(0),
        cash_preset: cash.preset_no.unwrap_or(0),
        ..Default::default()
    };
    for item in &items.item_equipment {
        push_icon(&mut result.item_list, item.item_icon.as_deref())?;
    }
    for item in &cash.cash_item_equipment_base {
        push_icon(
            &mut result.cash_base_item_list,
            item.cash_item_icon.as_deref(),
        )?;
    }
    if result.cash_preset > 0 {
        // 원본: 1 → 프리셋1, 2 → 프리셋2, 그 밖 → 프리셋3.
        let preset = match result.cash_preset {
            1 => &cash.cash_item_equipment_preset_1,
            2 => &cash.cash_item_equipment_preset_2,
            _ => &cash.cash_item_equipment_preset_3,
        };
        for item in preset {
            push_icon(
                &mut result.cash_preset_item_list,
                item.cash_item_icon.as_deref(),
            )?;
        }
    }

    result.gender = if beauty.character_gender.as_deref() == Some("남") {
        0
    } else {
        1
    };
    let hair = beauty.character_hair.clone().unwrap_or_default();
    result.hair_info = info([
        ("HairName", hair.hair_name.unwrap_or_default()),
        ("BaseColor", hair.base_color.unwrap_or_default()),
        ("MixColor", hair.mix_color.unwrap_or_default()),
        ("MixRate", hair.mix_rate.unwrap_or_else(|| "0".into())),
    ]);
    let face = beauty.character_face.clone().unwrap_or_default();
    result.face_info = info([
        ("FaceName", face.face_name.unwrap_or_default()),
        ("BaseColor", face.base_color.unwrap_or_default()),
        ("MixColor", face.mix_color.unwrap_or_default()),
        ("MixRate", face.mix_rate.unwrap_or_else(|| "0".into())),
    ]);
    let skin = beauty.character_skin.clone().unwrap_or_default();
    // 원본 `(int?).ToString()`은 null 이면 빈 문자열이다.
    let num = |v: Option<i64>| v.map(|v| v.to_string()).unwrap_or_default();
    result.skin_info = [
        ("SkinName", skin.skin_name.unwrap_or_default()),
        ("ColorStyle", skin.color_style.unwrap_or_default()),
        ("Hue", num(skin.hue)),
        ("Saturation", num(skin.saturation)),
        ("Brightness", num(skin.brightness)),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_code_needs_uppercase_tail() {
        assert_eq!(icon_code("https://x/item/icon/LFPAKDO"), Some("LFPAKDO"));
        assert_eq!(icon_code("https://x/item/icon/LFPAKDO?x=1"), None);
        assert_eq!(icon_code("https://x/item/icon/"), None);
        assert_eq!(icon_code("https://x/item/no-code"), None);
    }

    #[test]
    fn missing_sections_use_original_defaults() {
        let loaded = loaded_avatar(
            &ItemEquipmentBody::default(),
            &CashItemEquipmentBody::default(),
            &BeautyEquipmentBody::default(),
        )
        .unwrap();
        assert_eq!(loaded.gender, 1);
        assert_eq!(loaded.preset, 0);
        assert_eq!(loaded.hair_info["MixRate"], "0");
        assert_eq!(loaded.face_info["FaceName"], "");
        assert_eq!(loaded.skin_info["Hue"], "");
    }

    #[test]
    fn too_long_icon_code_fails_like_the_original() {
        let items = ItemEquipmentBody {
            preset_no: Some(1),
            item_equipment: vec![ItemEquipment {
                item_icon: Some("https://x/icon/KLMNOPQRS".into()),
                ..Default::default()
            }],
        };
        let err = loaded_avatar(
            &items,
            &CashItemEquipmentBody::default(),
            &BeautyEquipmentBody::default(),
        )
        .unwrap_err();
        assert_eq!(err.code, "KLMNOPQRS");
    }

    #[test]
    fn eighteen_char_icon_code_uses_its_first_eight() {
        let short = "LFPBLHOA";
        let long = format!("{short}KLKLKLKLKL");
        let cash = CashItemEquipmentBody {
            cash_item_equipment_base: vec![CashItemEquipment {
                cash_item_icon: Some(format!("https://x/item/icon/{long}")),
                ..Default::default()
            }],
            ..Default::default()
        };
        let loaded = loaded_avatar(
            &ItemEquipmentBody::default(),
            &cash,
            &BeautyEquipmentBody::default(),
        )
        .unwrap();
        assert_eq!(
            loaded.cash_base_item_list,
            [crate::get_item_id(short).unwrap()]
        );
        assert_eq!(item_part("KLMNOPQRS"), "KLMNOPQRS", "18자만 자른다");
    }
}
