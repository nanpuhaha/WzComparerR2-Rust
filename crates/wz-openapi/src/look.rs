//! 원본 `UnpackedAvatarData.SetProperties` — 외형 코드(캐릭터 이미지 URL의
//! `look/<DATA>`)를 풀어 아이템 ID·프리즘·커스텀 원점을 얻는다.
//!
//! [`LookData::avatar_code`]는 AvatarForm `Type1`(외형 기준 불러오기)이
//! `LoadCode`에 넘기는 문자열을 그대로 만든다. C#의 문자열 이어 붙이기
//! (`-1` 이 그대로 붙는 것, `PadLeft`)까지 같게 맞췄다.

use crate::avatar::UnpackedField;
use serde::Serialize;

/// 원본 `Utils.WeaponsKMS`.
pub const WEAPONS_KMS: [i32; 40] = [
    -1, 130, 131, 132, 133, 137, 138, 140, 141, 142, 143, 144, 145, 146, 147, 148, 149, -1, 134,
    152, 153, -1, 136, 121, 122, 123, 124, 156, 157, 126, 158, 127, 128, 159, 129, 121, 1214, 1404,
    1215, 1216,
];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PrismInfo {
    pub valid: bool,
    /// 원본은 `byte` 로 자른다(`-1` → 255).
    pub r#type: u8,
    pub color_type: u8,
    pub hue: i32,
    pub saturation: i32,
    pub brightness: i32,
    pub convert_pure_black: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PrismInfoCollection {
    pub prism1: PrismInfo,
    pub prism2: PrismInfo,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CustomOriginInfo {
    pub valid: bool,
    pub x: i16,
    pub y: i16,
}

/// 원본 `UnpackedAvatarData` 의 속성들.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct LookData {
    pub version: i32,
    pub unknown_ver: bool,
    pub gender: i32,
    pub skin: String,
    pub face: String,
    pub hair: String,
    pub cap: String,
    pub face_acc: String,
    pub eye_acc: String,
    pub ear_acc: String,
    pub coat: String,
    pub pants: String,
    pub shoes: String,
    pub gloves: String,
    pub cape: String,
    pub shield: String,
    pub cash_weapon: String,
    pub weapon: String,
    pub emotion_face_acc: String,
    pub ring1: String,
    pub ring2: String,
    pub ring3: String,
    pub ring4: String,
    pub ear_type: u8,
    pub job_wing_tail_type: u8,
    pub job_wing_tail_type_detail: u8,
    pub event_job: u8,
    pub weapon_motion_type: u8,
    pub mix_hair_ratio: String,
    pub mix_hair_color: String,
    pub mix_face_ratio: String,
    pub mix_face_color: String,
    pub show_effect_flags: i32,
    pub cap_prism: PrismInfoCollection,
    pub face_acc_prism: PrismInfoCollection,
    pub eye_acc_prism: PrismInfoCollection,
    pub ear_acc_prism: PrismInfoCollection,
    pub coat_prism: PrismInfoCollection,
    pub pants_prism: PrismInfoCollection,
    pub shoes_prism: PrismInfoCollection,
    pub gloves_prism: PrismInfoCollection,
    pub cape_prism: PrismInfoCollection,
    pub shield_prism: PrismInfoCollection,
    pub weapon_prism: PrismInfoCollection,
    pub skin_prism: PrismInfo,
    pub custom_origin: [CustomOriginInfo; 2],
}

/// C# `string.PadLeft(n, '0')`.
fn pad(text: String, width: usize) -> String {
    let len = text.chars().count();
    if len >= width {
        text
    } else {
        format!("{}{}", "0".repeat(width - len), text)
    }
}

struct Fields<'a>(&'a [UnpackedField]);

impl Fields<'_> {
    /// 원본 `GetValue`: 첫 번째 같은 이름. 값이 0x3FF 이거나 없으면 -1.
    fn get(&self, name: &str) -> i32 {
        match self.0.iter().find(|f| f.name == name) {
            Some(f) if (f.value ^ 0x3FF) != 0 => f.value,
            _ => -1,
        }
    }

    /// `ret += GetValue(..)` 처럼 붙일 문자열.
    fn s(&self, name: &str) -> String {
        self.get(name).to_string()
    }

    /// 접두어 + 성별 + 3자리 ID. ID 가 없으면 빈 문자열.
    fn item(&self, prefix: &str, id: &str, gender: &str) -> String {
        let id = self.get(id);
        if id == -1 {
            return String::new();
        }
        format!("{prefix}{}{}", self.s(gender), pad(id.to_string(), 3))
    }

    fn prism(&self, ty: &str, index: &str) -> PrismInfo {
        if self.get(&format!("has{ty}Prism")) != 1 {
            return PrismInfo::default();
        }
        let lower = ty.to_lowercase();
        let v = |suffix: &str| self.get(&format!("{lower}Prism{index}{suffix}"));
        PrismInfo {
            valid: true,
            r#type: v("Type") as u8,
            color_type: v("ColorType") as u8,
            brightness: v("Brightness"),
            saturation: v("Saturation"),
            hue: v("Hue"),
            convert_pure_black: v("ConvertPureBlack") == 1,
        }
    }

    fn prisms(&self, ty: &str) -> PrismInfoCollection {
        PrismInfoCollection {
            prism1: self.prism(ty, ""),
            prism2: self.prism(ty, "2"),
        }
    }

    fn face(&self) -> String {
        let id = self.get("faceID");
        if id == -1 {
            return String::new();
        }
        let head = match self.get("face10k") {
            0 => "2".to_string(),
            1 => "5".to_string(),
            other => other.to_string(),
        };
        format!("{head}{}{}", self.s("faceGender"), pad(id.to_string(), 3))
    }

    fn hair(&self) -> String {
        let id = self.get("hairID");
        if id == -1 {
            return String::new();
        }
        format!(
            "{}{}{}",
            self.s("hair10k"),
            self.s("hairGender"),
            pad(id.to_string(), 3)
        )
    }

    fn coat(&self) -> String {
        let prefix = if self.get("isLongCoat") == 1 {
            "105"
        } else {
            "104"
        };
        self.item(prefix, "coatID", "coatGender")
    }

    fn shield(&self) -> String {
        let zero = self.get("zeroSubWeaponID");
        if zero > 0 {
            return format!(
                "172{}{}",
                self.s("zeroSubWeaponGender"),
                pad(zero.to_string(), 3)
            );
        }
        let id = self.get("shieldID");
        if id == -1 {
            return String::new();
        }
        let prefix = match self.get("subWeaponType") {
            0 | 1 => "109",
            2 => "134",
            3 => "135",
            4 => "172",
            _ => "",
        };
        format!(
            "{prefix}{}{}",
            self.s("shieldGender"),
            pad(id.to_string(), 3)
        )
    }

    fn cash_weapon(&self) -> String {
        if self.get("isCashWeapon") == 0 {
            return String::new();
        }
        let mut id = self.get("cashWeaponID");
        if id == -1 {
            id = self.get("weaponID");
        }
        let mut gender = self.get("cashWeaponGender");
        if gender == -1 {
            gender = self.get("weaponGender");
        }
        format!("170{gender}{}", pad(id.to_string(), 3))
    }

    fn weapon(&self) -> String {
        let id = self.get("weaponID");
        let ty = self.get("weaponType");
        if id == -1 {
            return String::new();
        }
        // 원본은 범위를 벗어난 색인을 예외로 잡아 빈 문자열을 돌려준다.
        let Some(prefix) = usize::try_from(ty).ok().and_then(|i| WEAPONS_KMS.get(i)) else {
            return String::new();
        };
        let mut ret = prefix.to_string();
        if ret.chars().count() == 3 {
            ret.push_str(&self.s("weaponGender"));
        }
        ret.push_str(&pad(id.to_string(), 3));
        ret
    }

    fn ring(&self, n: u8) -> String {
        let id = self.get(&format!("ringID{n}"));
        if id == -1 {
            return String::new();
        }
        let gender = self.get(&format!("ringGender{n}"));
        if id <= 0 && gender <= 0 {
            return String::new();
        }
        format!("111{gender}{}", pad(id.to_string(), 3))
    }

    fn custom_origin(&self, i: usize) -> CustomOriginInfo {
        if self.get(&format!("customOrigin{i}")) != 1 {
            return CustomOriginInfo::default();
        }
        CustomOriginInfo {
            valid: true,
            x: (self.get(&format!("customOrigin{i}X")) & 0xFFFF) as u16 as i16,
            y: (self.get(&format!("customOrigin{i}Y")) & 0xFFFF) as u16 as i16,
        }
    }
}

impl LookData {
    /// 원본 생성자 + `Unpack` 다음의 `SetProperties`.
    pub fn from_fields(version: i32, unknown_ver: bool, fields: &[UnpackedField]) -> Self {
        let f = Fields(fields);
        let mix_face = pad(f.s("mixFaceInfo"), 3);
        LookData {
            version,
            unknown_ver,
            gender: i32::from(f.get("gender") != 0),
            skin: pad(f.s("skinID"), 2),
            face: f.face(),
            hair: f.hair(),
            cap: f.item("100", "capID", "capGender"),
            face_acc: f.item("101", "faceAccID", "faceAccGender"),
            eye_acc: f.item("102", "eyeAccID", "eyeAccGender"),
            ear_acc: f.item("103", "earAccID", "earAccGender"),
            coat: f.coat(),
            pants: f.item("106", "pantsID", "pantsGender"),
            shoes: f.item("107", "shoesID", "shoesGender"),
            gloves: f.item("108", "glovesID", "glovesGender"),
            cape: f.item("110", "capeID", "capeGender"),
            shield: f.shield(),
            cash_weapon: f.cash_weapon(),
            weapon: f.weapon(),
            emotion_face_acc: f.item("101", "emotionFaceAccID", "emotionFaceAccGender"),
            ring1: f.ring(1),
            ring2: f.ring(2),
            ring3: f.ring(3),
            ring4: f.ring(4),
            ear_type: f.get("earType") as u8,
            job_wing_tail_type: f.get("jobWingTailType") as u8,
            job_wing_tail_type_detail: f.get("jobWingTailTypeDetail") as u8,
            event_job: f.get("eventJob") as u8,
            weapon_motion_type: f.get("weaponMotionType") as u8,
            mix_hair_ratio: pad(f.s("mixHairRatio"), 2),
            mix_hair_color: f.s("mixHairColor"),
            mix_face_ratio: mix_face.chars().skip(1).take(2).collect(),
            mix_face_color: mix_face.chars().take(1).collect(),
            show_effect_flags: f.get("showEffectFlags"),
            cap_prism: f.prisms("Cap"),
            face_acc_prism: f.prisms("FaceAcc"),
            eye_acc_prism: f.prisms("EyeAcc"),
            ear_acc_prism: f.prisms("EarAcc"),
            coat_prism: f.prisms("Coat"),
            pants_prism: f.prisms("Pants"),
            shoes_prism: f.prisms("Shoes"),
            gloves_prism: f.prisms("Gloves"),
            cape_prism: f.prisms("Cape"),
            shield_prism: f.prisms("Shield"),
            weapon_prism: f.prisms("Weapon"),
            skin_prism: f.prism("Skin", ""),
            custom_origin: [f.custom_origin(0), f.custom_origin(1)],
        }
    }

    /// 캐릭터 이미지 URL의 `look/<DATA>` 문자열에서 바로 푼다.
    pub fn from_look_code(code: &str) -> Option<Self> {
        crate::decrypt(code).map(|pack| Self::from_pack(&pack))
    }

    /// 복호화한 팩에서 푼다(원본 `GetAvatarResult` 의 `CheckVer` 이후).
    pub fn from_pack(pack: &[u8]) -> Self {
        let version = crate::check_ver(pack);
        let (effective, unknown, fields) = crate::avatar::unpack(version, pack);
        let mut data = Self::from_fields(effective, unknown, &fields);
        // 원본은 생성자에서 받은(보정 전) 버전을 `Version` 에 남긴다.
        data.version = version;
        data
    }

    pub fn show_weapon_effect(&self) -> bool {
        self.show_effect_flags & 1 != 0
    }
    pub fn show_weapon_jump_effect(&self) -> bool {
        self.show_effect_flags & (1 << 1) != 0
    }
    pub fn show_weapon_special_effect(&self) -> bool {
        self.show_effect_flags & (1 << 2) != 0
    }
    pub fn show_cape_effect(&self) -> bool {
        self.show_effect_flags & (1 << 3) != 0
    }

    /// AvatarForm `Type1` 이 `LoadCode` 에 넘기는 문자열.
    ///
    /// 원본처럼 `MixFaceRatio`·`MixHairRatio` 가 숫자가 아니면 `None`(C# `int.Parse` 예외).
    pub fn avatar_code(&self) -> Option<String> {
        let mix_face = if self.mix_face_ratio.parse::<i32>().ok()? != 0 {
            format!("+{}*{}", self.mix_face_color, self.mix_face_ratio)
        } else {
            String::new()
        };
        let mix_hair = if self.mix_hair_ratio.parse::<i32>().ok()? != 0 {
            format!("+{}*{}", self.mix_hair_color, self.mix_hair_ratio)
        } else {
            String::new()
        };
        let p = prism_codes;
        let mut code = format!(
            "20{}, 120{}{}, {}{}, {}{},",
            self.skin,
            self.skin,
            prism_code(&self.skin_prism),
            self.face,
            mix_face,
            self.hair,
            mix_hair
        );
        for (item, prism) in [
            (&self.cap, &self.cap_prism),
            (&self.face_acc, &self.face_acc_prism),
            (&self.eye_acc, &self.eye_acc_prism),
            (&self.ear_acc, &self.ear_acc_prism),
            (&self.coat, &self.coat_prism),
            (&self.pants, &self.pants_prism),
            (&self.shoes, &self.shoes_prism),
            (&self.gloves, &self.gloves_prism),
            (&self.cape, &self.cape_prism),
            (&self.shield, &self.shield_prism),
            (&self.weapon, &self.weapon_prism),
            (&self.cash_weapon, &self.weapon_prism),
        ] {
            code.push_str(item);
            code.push_str(&p(prism));
            code.push(',');
        }
        code.push_str(&format!(
            "{},{},{},{},",
            self.ring1, self.ring2, self.ring3, self.ring4
        ));
        let origins: Vec<String> = self
            .custom_origin
            .iter()
            .enumerate()
            .filter(|(_, o)| o.valid)
            .map(|(i, o)| format!("co{i}x{}y{}", o.x, o.y))
            .collect();
        code.push_str(&origins.join(","));
        Some(code)
    }
}

/// AvatarForm `GetPrismCode(PrismInfo)`.
pub fn prism_code(prism: &PrismInfo) -> String {
    if !prism.valid {
        return String::new();
    }
    if prism.brightness > 0 && prism.saturation > 0 && prism.hue >= 0 {
        format!(
            "+{}h{}s{}v{}{}",
            prism.color_type,
            prism.hue,
            prism.saturation,
            prism.brightness,
            if prism.convert_pure_black { "PB" } else { "" }
        )
    } else {
        "+0h0s100v100".to_string()
    }
}

/// AvatarForm `GetPrismCode(PrismInfoCollection)`.
pub fn prism_codes(prisms: &PrismInfoCollection) -> String {
    format!(
        "{}{}",
        prism_code(&prisms.prism1),
        prism_code(&prisms.prism2)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(name: &str, value: i32) -> UnpackedField {
        UnpackedField {
            name: name.into(),
            bits: 10,
            value,
        }
    }

    #[test]
    fn empty_fields_follow_csharp_string_rules() {
        let data = LookData::from_fields(26, false, &[]);
        // GetValue 가 -1 이면 "-1" 이 그대로 붙고 PadLeft 는 앞에 0 을 채운다.
        assert_eq!(data.skin, "-1");
        assert_eq!(data.face, "");
        assert_eq!(data.mix_hair_ratio, "-1");
        assert_eq!(data.mix_face_ratio, "-1");
        assert_eq!(data.mix_face_color, "0");
        assert_eq!(data.ear_type, 255);
        assert_eq!(data.gender, 1);
        assert!(!data.cap_prism.prism1.valid);
    }

    #[test]
    fn builds_item_ids_like_the_original() {
        let fields = [
            field("gender", 0),
            field("skinID", 3),
            field("faceID", 7),
            field("face10k", 1),
            field("faceGender", 0),
            field("hairID", 12),
            field("hair10k", 3),
            field("hairGender", 1),
            field("capID", 140),
            field("capGender", 2),
            field("coatID", 5),
            field("isLongCoat", 1),
            field("coatGender", 0),
            field("weaponID", 9),
            field("weaponType", 36),
            field("weaponGender", 0),
            field("isCashWeapon", 1),
            field("cashWeaponID", 0x3FF),
            field("cashWeaponGender", 0x3FF),
            field("ringID2", 0),
            field("ringGender2", 0),
            field("ringID3", 4),
            field("ringGender3", 1),
            field("capID_unused", 0x3FF),
        ];
        let data = LookData::from_fields(26, false, &fields);
        assert_eq!(data.gender, 0);
        assert_eq!(data.skin, "03");
        assert_eq!(data.face, "50007");
        assert_eq!(data.hair, "31012");
        assert_eq!(data.cap, "1002140");
        assert_eq!(data.coat, "1050005");
        // WeaponsKMS[36] = 1214 (네 자리라 성별을 붙이지 않는다).
        assert_eq!(data.weapon, "1214009");
        // 캐시 무기 ID·성별이 0x3FF 면 일반 무기 값을 쓴다.
        assert_eq!(data.cash_weapon, "1700009");
        assert_eq!(data.ring2, "");
        assert_eq!(data.ring3, "1111004");
        assert_eq!(data.ring1, "");
    }

    #[test]
    fn out_of_range_weapon_type_is_empty() {
        let data =
            LookData::from_fields(26, false, &[field("weaponID", 1), field("weaponType", 40)]);
        assert_eq!(data.weapon, "");
        let data = LookData::from_fields(
            26,
            false,
            &[
                field("weaponID", 1),
                field("weaponType", 0),
                field("weaponGender", 0),
            ],
        );
        // WeaponsKMS[0] = -1 → "-1" 은 두 자리라 성별 없이 ID 만 붙는다.
        assert_eq!(data.weapon, "-1001");
    }

    #[test]
    fn prisms_and_custom_origins() {
        let fields = [
            field("hasCapPrism", 1),
            field("capPrismColorType", 2),
            field("capPrismHue", 30),
            field("capPrismSaturation", 120),
            field("capPrismBrightness", 90),
            field("capPrismConvertPureBlack", 1),
            field("capPrism2Hue", 0),
            field("capPrism2Saturation", 0),
            field("capPrism2Brightness", 0),
            field("customOrigin1", 1),
            field("customOrigin1X", 0xFFFE),
            field("customOrigin1Y", 5),
        ];
        let data = LookData::from_fields(26, false, &fields);
        assert_eq!(prism_codes(&data.cap_prism), "+2h30s120v90PB+0h0s100v100");
        assert!(!data.custom_origin[0].valid);
        assert_eq!(
            data.custom_origin[1],
            CustomOriginInfo {
                valid: true,
                x: -2,
                y: 5
            }
        );
    }

    #[test]
    fn avatar_code_layout() {
        let fields = [
            field("skinID", 3),
            field("mixHairRatio", 50),
            field("mixHairColor", 2),
            field("mixFaceInfo", 0),
            field("hasSkinPrism", 0),
        ];
        let data = LookData::from_fields(26, false, &fields);
        assert_eq!(
            data.avatar_code().unwrap(),
            // isCashWeapon 이 없으면 GetValue 가 -1 이라 원본도 "170-10-1" 을 만든다.
            "2003, 12003, , +2*50,,,,,,,,,,,,170-10-1,,,,,"
        );
    }
}
