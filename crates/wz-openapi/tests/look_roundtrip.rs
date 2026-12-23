//! 외형 코드 왕복: 값 → 비트팩 → AES 암호화 → `look/<DATA>` 문자열 →
//! `LookData::from_look_code` 가 원본 `Decrypt`·`CheckVer`·`Unpack`·`SetProperties`
//! 순서로 같은 값을 돌려주는지 본다. 암호화 쪽은 시험에서만 쓰는 역연산이다.

use aes::cipher::{BlockCipherEncrypt, KeyInit};
use aes::Aes128;
use std::collections::HashMap;
use wz_openapi::avatar::{structure, DataInfo};
use wz_openapi::look::LookData;

const AES_KEY: [u8; 16] = [
    0x10, 0x04, 0x3F, 0x11, 0x17, 0xCD, 0x12, 0x15, 0x5D, 0x8E, 0x7A, 0x19, 0x80, 0x11, 0x4F, 0x14,
];
const IV: [u8; 16] = [
    0x11, 0x17, 0xCD, 0x10, 0x04, 0x3F, 0x8E, 0x7A, 0x12, 0x15, 0x80, 0x11, 0x5D, 0x19, 0x4F, 0x10,
];

/// `Unpack` 의 역: 같은 순서·같은 펼치기 규칙으로 비트를 쓴다.
fn pack(version: i32, values: &HashMap<&str, i32>, len: usize) -> Vec<u8> {
    let mut items: Vec<DataInfo> = structure(version).unwrap().to_vec();
    let mut out = vec![0u8; len];
    let mut offset = 0usize;
    let mut index = 0;
    while index < items.len() {
        let value = values.get(items[index].name.as_str()).copied().unwrap_or(0);
        let bits = items[index].bits as usize;
        for i in 0..bits {
            if value & (1 << i) != 0 {
                out[(offset + i) / 8] |= 1 << ((offset + i) % 8);
            }
        }
        offset += bits;
        if value != 0 && !items[index].subitems.is_empty() {
            let at = (index + items[index].expand_offset as usize).min(items.len());
            let subs = items[index].subitems.clone();
            items.splice(at..at, subs);
        }
        index += 1;
    }
    assert!(
        offset < (len - len / 16 - 1) * 8,
        "version byte overlaps fields"
    );
    out[len - len / 16 - 1] = version as u8;
    out
}

fn encrypt_to_look(plain: &[u8]) -> String {
    let cipher = Aes128::new((&AES_KEY).into());
    let mut prev = IV;
    let mut text = String::new();
    for chunk in plain.chunks(16) {
        let mut block = aes::cipher::Block::<Aes128>::default();
        for i in 0..16 {
            block[i] = chunk[i] ^ prev[i];
        }
        cipher.encrypt_block(&mut block);
        prev.copy_from_slice(&block);
        for byte in block.iter() {
            text.push((b'A' + (byte >> 4)) as char);
            text.push((b'A' + (byte & 0xF)) as char);
        }
    }
    text
}

#[test]
fn look_code_round_trips_through_set_properties() {
    let values: HashMap<&str, i32> = [
        ("gender", 1),
        ("skinID", 12),
        ("faceID", 41),
        ("face10k", 0),
        ("faceGender", 1),
        ("hairID", 278),
        ("hair10k", 4),
        ("hairGender", 1),
        ("capID", 902),
        ("capGender", 1),
        ("hasCapPrism", 1),
        ("capPrismColorType", 3),
        ("capPrismHue", 40),
        ("capPrismSaturation", 110),
        ("capPrismBrightness", 95),
        ("weaponID", 77),
        ("weaponType", 2),
        ("weaponGender", 0),
        ("mixHairRatio", 30),
        ("mixHairColor", 5),
        ("showEffectFlags", 0b1001),
    ]
    .into_iter()
    .collect();
    let plain = pack(44, &values, 176);
    let code = encrypt_to_look(&plain);

    let look = LookData::from_look_code(&code).expect("decrypts");
    assert_eq!(look.version, 44);
    assert!(!look.unknown_ver);
    assert_eq!(look.gender, 1);
    assert_eq!(look.skin, "12");
    assert_eq!(look.face, "21041");
    assert_eq!(look.hair, "41278");
    assert_eq!(look.cap, "1001902");
    // WeaponsKMS[2] = 131 → 성별을 붙인다.
    assert_eq!(look.weapon, "1310077");
    assert!(look.cap_prism.prism1.valid);
    assert_eq!(look.cap_prism.prism1.hue, 40);
    assert!(look.show_weapon_effect());
    assert!(look.show_cape_effect());
    assert!(!look.show_weapon_jump_effect());

    let avatar_code = look.avatar_code().unwrap();
    // 프리즘2 값이 0 이면 원본처럼 "+0h0s100v100". ID 가 0 인 칸도 원본처럼 "접두어+0+000" 이다.
    assert_eq!(
        avatar_code,
        "2012, 12012, 21041, 41278+5*30,1001902+3h40s110v95+0h0s100v100,\
         1010000,1020000,1030000,1040000,1060000,1070000,1080000,1100000,,1310077,,,,,,"
    );
}
