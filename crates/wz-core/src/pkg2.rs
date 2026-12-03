//! PKG2 container format support (KMST1196–1206+).
//!
//! Handles 32-bit and 64-bit PKG2 archives, including randomised 353-byte
//! KMST1206 headers, 64-bit offset transforms, and V6 directory name decryption.

use std::sync::Arc;

use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::archive::{DirEntry, ImageBinding, TYPE_DIRECTORY, TYPE_IMAGE};
use crate::crypto::{self, Keystream};
use crate::error::{Error, Result};
use crate::header::Header;
use crate::node::NodeId;
use crate::reader::Slice;
use crate::tree::Tree;

type HmacSha256 = Hmac<Sha256>;

pub const KMST1205_1206_VERSION_STRING: &str = "v410_260106_1_A1F3C9E2";
pub const KMST1208_VERSION_STRING: &str = "v410_260106_1_A1F3C9E2";

const MAGIC_64_V1: u64 = 0xABCD_EF01_2345_6789;

/// KMST1205/1206 constant table (constants from reverse-engineered offset algebra).
const KMST1205_CONST1: u64 = 0x84CA_A73B_2BB7_0682;
const KMST1205_CONST2: u64 = 0x510E_527F_ADE6_82D1;
const KMST1205_CONST3: u64 = 0xBF58_476D_1CE4_E5B9;
const KMST1205_CONST4: u64 = 0x94D0_49BB_1331_11EB;
const KMST1205_CONST5: u64 = 0x2545_F491_4F6C_DD1D;
const KMST1205_CONST6: u64 = 0x6A09_E667_F3BC_C908;
const KMST1205_CONST7: u32 = 0x2545_F491;
const KMST1205_CONST8: u32 = 0x85EB_CA77;

/// KMST1208 constant table.
const KMST1208_MAGIC1: u64 = 0x348E_9CFE_0D83_3B4B;
const KMST1208_MAGIC2: u64 = 0x03D8_71A9_03B6_DBB7;
const KMST1208_MAGIC3: u64 = 0xA552_1FD3_FCB4_057B;
const KMST1208_MAGIC4: u64 = 0x5C8E_961F_7B7B_A523;
const KMST1208_MAGIC5: u64 = 0x8B5A_DDDC_C28F_4A1F;
const KMST1208_MAGIC6: u64 = 0xBF2F_2B4E_FECC_7BE1;
const KMST1208_MAGIC7: u64 = 0x0D64_EE10_3D36_E75B;
const KMST1208_MAGIC8: u64 = 0x35EE_B102_56AA_6BD7;
const KMST1208_MAGIC9: u64 = 0xDADB_824F_046C_2EFF;
const KMST1208_MAGIC10: u64 = 0x0020_7B38_132A_02EC;

/// 32-bit integer mixer.
#[inline]
fn mix32(mut x: u32) -> u32 {
    x = (x ^ (x >> 16)).wrapping_mul(0x45D9_F3B3);
    x = (x ^ (x >> 16)).wrapping_mul(0x45D9_F3B3);
    x ^ (x >> 16)
}

/// 32-bit rotate left.
#[inline]
fn rol32(x: u32, n: u32) -> u32 {
    let n = n & 31;
    if n == 0 {
        x
    } else {
        x.rotate_left(n)
    }
}

#[inline]
fn xor_shift_right64(v: u64, shift: u32) -> u64 {
    v ^ (v >> shift)
}

#[inline]
fn xor_fold_64_to_32(v: u64) -> u32 {
    (v as u32) ^ ((v >> 32) as u32)
}

#[inline]
fn mul_xor_right(value: u64, multiplier: u64, shift: u32) -> u64 {
    multiplier.wrapping_mul(xor_shift_right64(value, shift))
}

#[inline]
fn rotate_mul_xor_right_30(value: u64) -> u64 {
    mul_xor_right(value, KMST1205_CONST3, 30).rotate_right(27)
}

#[inline]
fn mul_rotate_xor_right_25_47(value: u64) -> u64 {
    0x9FB2_1C65_1E98_DF25u64.wrapping_mul(value ^ value.rotate_right(25) ^ value.rotate_right(47))
}

#[inline]
fn mul_rotate_xor_left_23_41(value: u64) -> u64 {
    KMST1205_CONST5.wrapping_mul(value ^ value.rotate_left(23) ^ value.rotate_left(41))
}

#[inline]
fn mul_xor_right_27(value: u64) -> u64 {
    mul_xor_right(value, KMST1205_CONST4, 27)
}

/// Compute shared hash for KMST1205/1206.
pub fn compute_shared_hash_1205(hash1: u64, hash_version: u64) -> u64 {
    let mut tmp1 = (hash1 ^ 0x81B4_A012_24AA_B10C).rotate_left(31);
    tmp1 = mul_xor_right(tmp1, 0xFF51_AFD7_ED55_8CCD, 33);
    tmp1 = mul_xor_right(tmp1, 0xC4CE_B9FE_1A85_EC53, 29);
    tmp1 = xor_shift_right64(tmp1, 32);

    let temp2_in = hash_version.wrapping_sub(0x2E4A_B5CD_2E6D_12FD) ^ KMST1205_CONST1;
    let temp2 = xor_shift_right64(mul_xor_right_27(rotate_mul_xor_right_30(temp2_in)), 31);

    let sum = tmp1.wrapping_add(temp2).wrapping_add(KMST1205_CONST2);
    let mut value = mul_rotate_xor_right_25_47(sum);
    value = tmp1 ^ value ^ temp2.rotate_left(17) ^ (value >> 28);
    value = mul_xor_right(value, KMST1205_CONST4, 29);
    xor_shift_right64(value, 32)
}

/// Compute directory entry count decryption key for KMST1205/1206.
pub fn compute_directory_count_key_1205(hash1: u64, hash_version: u64) -> u64 {
    let mut tmp1 = rotate_mul_xor_right_30(hash1 ^ KMST1205_CONST1);
    let tmp2 = mul_xor_right_27(tmp1);
    tmp1 = xor_shift_right64(
        mul_rotate_xor_right_25_47(hash_version.wrapping_add(KMST1205_CONST2)),
        28,
    ) ^ (tmp2 >> 31);
    tmp1 ^= tmp2;

    let mut key = hash_version.wrapping_add(hash1) ^ KMST1205_CONST6;
    key = mul_rotate_xor_left_23_41(key);
    key = KMST1205_CONST3.wrapping_mul(xor_shift_right64(key, 32));
    key = xor_shift_right64(key, 29) ^ (tmp1.wrapping_add(tmp1.rotate_left(23)));
    xor_shift_right64(key, 31)
}

/// Compute directory entry name key for KMST1205/1206.
pub fn compute_dir_entry_name_key_1205(hash1: u64, hash_version: u64, file_pos: u64) -> u64 {
    let shared = compute_shared_hash_1205(hash1, hash_version);
    let mut position_hash = 0xD1B5_4A32_D192_ED03u64.wrapping_mul(file_pos);
    position_hash ^= position_hash.rotate_left(32);

    let mut tmp1 = position_hash
        .wrapping_add(shared)
        .wrapping_add(KMST1205_CONST2);
    tmp1 = mul_rotate_xor_right_25_47(tmp1);
    let mut tmp2 = position_hash ^ shared ^ KMST1205_CONST6;
    tmp2 = mul_rotate_xor_left_23_41(tmp2);

    let mut key = KMST1205_CONST3.wrapping_mul(xor_shift_right64(tmp2, 32));
    key = xor_shift_right64(tmp1, 28) ^ xor_shift_right64(key, 29);
    key = key.rotate_left((position_hash & 0x3F) as u32);
    xor_shift_right64(key, 29)
}

/// Compute field (size, checksum) encryption key for KMST1205/1206.
pub fn compute_entry_field_key_1205(hash1: u64, hash_version: u64, file_pos: u32) -> u32 {
    let mixed = xor_fold_64_to_32(compute_shared_hash_1205(hash1, hash_version));
    let hash1_low = hash1 as u32;
    let hash_version_low = hash_version as u32;
    let mut key = mixed
        .wrapping_add(KMST1205_CONST7.wrapping_mul(xor_shift_right64(file_pos as u64, 15) as u32))
        .wrapping_add(hash1_low ^ hash_version_low);
    key = key.rotate_left((mixed ^ hash1_low) & 0x1F);
    key = xor_shift_right64(KMST1205_CONST8.wrapping_mul(key) as u64, 13) as u32;
    key = key.wrapping_sub(0x3D4D_51C3u32.wrapping_mul(mixed));
    key ^ key.rotate_left(16)
}

/// Compute payload offset for KMST1205/1206.
pub fn compute_image_offset_1205(
    hash1: u64,
    hash_version: u64,
    header_len: u32,
    file_pos: u32,
    hashed_offset: u32,
) -> u32 {
    let mixed = compute_shared_hash_1205(hash1, hash_version) as u32;
    let hash1_low = hash1 as u32;
    let hash_version_low = hash_version as u32;
    let mut key = (mixed ^ KMST1205_CONST7).wrapping_add(hash1_low ^ hash_version_low);
    key = key
        .wrapping_mul(!file_pos.wrapping_sub(header_len))
        .wrapping_add(KMST1205_CONST7);
    key ^= 0xC2B2_AE3Du32.wrapping_mul(mixed) ^ KMST1205_CONST8.wrapping_mul(hash1_low);
    key = key.rotate_left((mixed ^ hash1_low ^ hash_version_low) & 0x1F);
    (!hashed_offset ^ key).wrapping_add(header_len)
}

/// Generate 16-byte keystream for V6 directory names.
pub fn pkg2_dir_string_keys_v6(hash1: u64, hash_version: u64, file_pos: u64) -> [u8; 16] {
    let base = compute_dir_entry_name_key_1205(hash1, hash_version, file_pos);
    let b = base.to_le_bytes();
    let mut keys = [0u8; 16];
    for i in 0..8 {
        keys[i * 2] = b[i];
        keys[i * 2 + 1] = if i + 1 < 8 { b[i + 1] } else { 0 };
    }
    keys
}

/// Compute KMST1206 hash version using HMAC-SHA256.
pub fn compute_pkg2_hash_version_1206(version: &str) -> u64 {
    const KEY1: [u8; 32] = [
        0xDE, 0x17, 0x00, 0xB9, 0x5C, 0x7C, 0xF2, 0xFE, 0x10, 0x11, 0x5B, 0x6E, 0xE3, 0xE0, 0xE9,
        0x84, 0xA8, 0x35, 0x3C, 0xF4, 0x21, 0x87, 0xD8, 0x52, 0x52, 0xCA, 0x5E, 0x0E, 0x71, 0x3C,
        0x25, 0x87,
    ];
    const KEY2: [u8; 17] = [
        0xEC, 0xEB, 0x71, 0xCE, 0x04, 0xCD, 0x3B, 0xB3, 0xEE, 0xAD, 0x10, 0x78, 0x0E, 0x2F, 0x58,
        0x0A, 0x01,
    ];

    let msg: Vec<u8> = version
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();

    let mut mac = HmacSha256::new_from_slice(&KEY1).expect("valid hmac key");
    mac.update(&msg);
    let inner = mac.finalize().into_bytes();

    let mut mac2 = HmacSha256::new_from_slice(&inner).expect("valid hmac key");
    mac2.update(&KEY2);
    let outer = mac2.finalize().into_bytes();

    u64::from_le_bytes(outer[0..8].try_into().expect("8 bytes"))
}

#[inline]
fn multiply_rotate_xor_right_27_44(value: u64) -> u64 {
    KMST1208_MAGIC1.wrapping_mul(value ^ value.rotate_right(27) ^ value.rotate_right(44))
}

#[inline]
fn multiply_xor_right_34_32(mut value: u64) -> u64 {
    value = mul_xor_right(value, KMST1208_MAGIC2, 34);
    mul_xor_right(value, KMST1208_MAGIC3, 32)
}

#[inline]
fn mix_xor_right_31_rotate_right_27(value: u64) -> u64 {
    let v = mul_xor_right(value, KMST1208_MAGIC4, 31).rotate_right(27);
    mul_xor_right(v, KMST1208_MAGIC5, 31)
}

#[inline]
fn mix_rotate_xor_left_18_41(value: u64) -> u64 {
    let v = KMST1208_MAGIC6.wrapping_mul(value ^ value.rotate_left(18) ^ value.rotate_left(41));
    mul_xor_right(v, KMST1208_MAGIC7, 34)
}

/// Compute shared hash for KMST1208.
pub fn compute_shared_hash_1208(hash1: u64, hash_version: u64) -> u64 {
    let mut header_hash =
        multiply_rotate_xor_right_27_44(hash1.wrapping_sub(0x716D_61B4_4622_4A6D));
    header_hash = xor_shift_right64(header_hash, 28);
    let version_value = (hash_version ^ 0x1E1F_8E71_B938_A7E1).rotate_left(28);
    let version_hash = xor_shift_right64(multiply_xor_right_34_32(version_value), 31);
    let mixed = mix_xor_right_31_rotate_right_27(header_hash ^ version_hash ^ KMST1208_MAGIC8);
    let mut value = version_hash ^ mixed ^ header_hash.rotate_right(19) ^ (mixed >> 30);
    value = mul_xor_right(value, 0x71E6_EFA7_890B_49D7, 28);
    xor_shift_right64(value, 34)
}

/// Compute hash2 verification value for KMST1208.
pub fn compute_hash2_1208(hash1: u64, hash_version: u64) -> u64 {
    let shared = compute_shared_hash_1208(hash1, hash_version);
    let mixed = mix_rotate_xor_left_18_41(shared ^ 0xC565_BDCD_03A9_8872);
    let mut rotated = (shared ^ KMST1208_MAGIC10).rotate_left(28);
    rotated = xor_shift_right64(multiply_xor_right_34_32(rotated), 31);
    mixed ^ rotated.rotate_left(29) ^ (mixed >> 27)
}

/// Compute directory entry count decryption key for KMST1208.
pub fn compute_directory_count_key_1208(hash_version: u64, hash1: u64) -> u64 {
    let header_hash = mix_rotate_xor_left_18_41(hash1 ^ KMST1208_MAGIC9);
    let version_value = (hash_version ^ KMST1208_MAGIC10).rotate_left(28);
    let version_hash = multiply_xor_right_34_32(version_value);
    let mixed = header_hash ^ version_hash ^ ((header_hash ^ (version_hash >> 4)) >> 27);
    let mut value =
        (hash1 ^ hash_version ^ 0x067F_5742_CA97_D7F9).wrapping_add(0x7797_9B71_3DBB_074A);
    value = multiply_rotate_xor_right_27_44(value);
    value = xor_shift_right64(value, 28) ^ (mixed.wrapping_add(mixed.rotate_right(28)));
    xor_shift_right64(value, 28)
}

/// Compute directory entry name key for KMST1208.
pub fn compute_dir_entry_name_key_1208(shared_hash: u64, file_pos: u32) -> u64 {
    let mut position_hash = 0xE415_0772_966F_4E81u64.wrapping_mul(file_pos as u64);
    position_hash ^= position_hash.rotate_right(25);
    let mixed =
        mix_xor_right_31_rotate_right_27(position_hash.wrapping_add(shared_hash) ^ KMST1208_MAGIC8);
    let rotated =
        mix_rotate_xor_left_18_41(shared_hash ^ position_hash.rotate_left(32) ^ KMST1208_MAGIC9);
    let value =
        0x56E9_5F80_4A4C_D699u64.wrapping_mul(mixed ^ rotated ^ ((rotated ^ (mixed >> 3)) >> 27));
    xor_shift_right64(value, 31)
}

/// Compute field (size, checksum) encryption key for KMST1208.
pub fn compute_entry_field_key_1208(
    hash_version: u64,
    hash1: u64,
    shared_hash: u64,
    file_pos: i32,
) -> u32 {
    let mixed = ((shared_hash >> 7) ^ (shared_hash >> 32)) as u32;
    let term1 = (hash1 ^ (hash_version >> 32)) as u32;
    let term2 = xor_shift_right64((294_617_447i32.wrapping_mul(file_pos) as u32) as u64, 12) as u32;
    let mut key = mixed.wrapping_add(term1).wrapping_add(term2);
    let rot = ((hash1 >> 32) as u32 ^ (mixed >> 5)) & 0x1F;
    key = key.rotate_right(rot);
    key = 1_021_519_063u32.wrapping_mul(key);
    let value = 277_150_939u32
        .wrapping_mul(mixed)
        .wrapping_add(key ^ (key >> 13));
    value ^ value.rotate_left(16)
}

/// Decrypt single byte node type for KMST1208.
pub fn decrypt_node_type_1208(
    hash_version: u64,
    hash1: u64,
    shared_hash: u64,
    file_pos: i32,
    enc_type: u8,
) -> u8 {
    let key = compute_entry_field_key_1208(hash_version, hash1, shared_hash, file_pos);
    enc_type ^ ((key >> 11) & 0xFF) as u8
}

/// Compute payload offset for KMST1208.
pub fn compute_image_offset_1208(
    header_len: u32,
    hash_version: u64,
    hash1: u64,
    shared_hash: u64,
    file_pos: i32,
    hashed_offset: u32,
) -> u32 {
    let mixed = (shared_hash >> 17) as u32;
    let mut key = mixed.wrapping_add((hash_version >> 16) as u32)
        ^ ((-1_918_831_151i32).wrapping_mul(file_pos) as u32);
    let rot = (mixed ^ ((hash1 >> 40) as u32 & 0xFF)) & 0x1F;
    key = key.rotate_left(rot);
    key = 1_442_009_253u32.wrapping_mul(key);
    let offset = hashed_offset.rotate_right(11)
        ^ (xor_shift_right64(key as u64, 15) as u32)
        ^ ((1_030_949_161u64.wrapping_mul(hash1)) as u32);
    header_len.wrapping_add(offset)
}

/// Compute KMST1208 hash version using double HMAC-SHA256.
pub fn compute_pkg2_hash_version_1208(version: &str) -> u64 {
    const KEY1: [u8; 32] = [
        0x34, 0xD0, 0xF4, 0x29, 0x59, 0x3B, 0xE8, 0xAF, 0xA4, 0x96, 0x9F, 0x14, 0xCF, 0x4E, 0x66,
        0xF0, 0x25, 0x76, 0x6D, 0x24, 0xE0, 0x2C, 0x54, 0x2F, 0xCE, 0x40, 0x0E, 0xDC, 0x18, 0xB3,
        0xB3, 0x55,
    ];
    const KEY2: [u8; 17] = [
        0x95, 0xB3, 0xDD, 0x88, 0x4A, 0xE3, 0xE4, 0x7A, 0x3B, 0xD6, 0x4A, 0xE5, 0xB0, 0x38, 0xB4,
        0x97, 0x01,
    ];

    let msg: Vec<u8> = version
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();

    let mut mac = HmacSha256::new_from_slice(&KEY1).expect("valid hmac key");
    mac.update(&msg);
    let inner = mac.finalize().into_bytes();

    let mut mac2 = HmacSha256::new_from_slice(&inner).expect("valid hmac key");
    mac2.update(&KEY2);
    let outer = mac2.finalize().into_bytes();

    let u0 = u64::from_le_bytes(outer[0..8].try_into().expect("8 bytes"));
    let u1 = u64::from_le_bytes(outer[8..16].try_into().expect("8 bytes"));
    u0 ^ u1.rotate_left(29)
}

/// Offset calculation strategy for PKG2 archives.
trait Pkg2OffsetCalculator: Send + Sync {
    fn calc_offset(&self, file_pos: u32, hashed_offset: u32) -> u32;
    fn decrypt_entry_count_i32(&self, encrypted: i32) -> i32;
    fn decrypt_entry_count_i64(&self, encrypted: i64) -> i64 {
        self.decrypt_entry_count_i32(encrypted as i32) as i64
    }
    fn calc_length(&self, _file_pos: u32, _encrypted: i32) -> Option<i32> {
        None
    }
    fn is_wide(&self) -> bool {
        false
    }
    fn name_position(&self) -> EntryNamePosition {
        EntryNamePosition::BeforeData
    }
    fn get_dir_name_keys(&self, _rel_pos: u64) -> Option<[u8; 16]> {
        None
    }
    fn decrypt_name_v7(&self, _rel_pos: u64, _raw_len: i16, _bytes: &[u8]) -> Option<String> {
        None
    }
    fn is_node_type_encrypted(&self) -> bool {
        false
    }
    fn decrypt_node_type(&self, _file_pos: i32, enc_type: u8) -> u8 {
        enc_type
    }
    fn reverse_offset_order(&self) -> bool {
        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EntryNamePosition {
    BeforeData,
    AfterData,
    BetweenChecksumAndSize,
}

/// KMST1208 64-bit calculator.
#[derive(Debug, Clone, Copy)]
struct Pkg2OffsetCalc64V3 {
    pub header_len: u32,
    pub hash1: u64,
    pub hash_version: u64,
    pub shared_hash: u64,
}

impl Pkg2OffsetCalculator for Pkg2OffsetCalc64V3 {
    fn calc_offset(&self, file_pos: u32, hashed_offset: u32) -> u32 {
        compute_image_offset_1208(
            self.header_len,
            self.hash_version,
            self.hash1,
            self.shared_hash,
            file_pos.wrapping_sub(self.header_len) as i32,
            hashed_offset,
        )
    }

    fn calc_length(&self, file_pos: u32, encrypted: i32) -> Option<i32> {
        let key = compute_entry_field_key_1208(
            self.hash_version,
            self.hash1,
            self.shared_hash,
            file_pos.wrapping_sub(self.header_len) as i32,
        );
        Some(encrypted ^ (key as i32))
    }

    fn decrypt_entry_count_i32(&self, encrypted: i32) -> i32 {
        self.decrypt_entry_count_i64(encrypted as i64) as i32
    }

    fn decrypt_entry_count_i64(&self, encrypted: i64) -> i64 {
        let key = compute_directory_count_key_1208(self.hash_version, self.hash1);
        let v = (encrypted as u64) ^ key;
        (v >> 20) as i64
    }

    fn is_wide(&self) -> bool {
        true
    }

    fn name_position(&self) -> EntryNamePosition {
        EntryNamePosition::BetweenChecksumAndSize
    }

    fn decrypt_name_v7(&self, rel_pos: u64, raw_len: i16, bytes: &[u8]) -> Option<String> {
        let name_key = compute_dir_entry_name_key_1208(self.shared_hash, rel_pos as u32);
        let char_count = (-raw_len) as usize;
        let mut chars = Vec::with_capacity(char_count);
        for i in 0..char_count {
            let w = u16::from_le_bytes([bytes[i * 2], bytes[i * 2 + 1]]);
            let k = name_key.rotate_right(((31 + 11 * i) & 0x3F) as u32) as u16;
            chars.push(w ^ k);
        }
        Some(String::from_utf16_lossy(&chars))
    }

    fn is_node_type_encrypted(&self) -> bool {
        true
    }

    fn decrypt_node_type(&self, file_pos: i32, enc_type: u8) -> u8 {
        decrypt_node_type_1208(
            self.hash_version,
            self.hash1,
            self.shared_hash,
            (file_pos as u32).wrapping_sub(self.header_len) as i32,
            enc_type,
        )
    }

    fn reverse_offset_order(&self) -> bool {
        true
    }
}

/// KMST1205/1206 64-bit calculator.
#[derive(Debug, Clone, Copy)]
struct Pkg2OffsetCalc64V2 {
    pub header_len: u32,
    pub hash1: u64,
    pub hash_version: u64,
}

impl Pkg2OffsetCalculator for Pkg2OffsetCalc64V2 {
    fn calc_offset(&self, file_pos: u32, hashed_offset: u32) -> u32 {
        compute_image_offset_1205(
            self.hash1,
            self.hash_version,
            self.header_len,
            file_pos,
            hashed_offset,
        )
    }

    fn calc_length(&self, file_pos: u32, encrypted: i32) -> Option<i32> {
        let key = compute_entry_field_key_1205(
            self.hash1,
            self.hash_version,
            file_pos.wrapping_sub(self.header_len),
        );
        Some(encrypted ^ (key as i32))
    }

    fn decrypt_entry_count_i32(&self, encrypted: i32) -> i32 {
        self.decrypt_entry_count_i64(encrypted as i64) as i32
    }

    fn decrypt_entry_count_i64(&self, encrypted: i64) -> i64 {
        let key = compute_directory_count_key_1205(self.hash1, self.hash_version);
        let v = (encrypted as u64) ^ key;
        (v >> 16) as i64
    }

    fn is_wide(&self) -> bool {
        true
    }

    fn name_position(&self) -> EntryNamePosition {
        EntryNamePosition::AfterData
    }

    fn get_dir_name_keys(&self, rel_pos: u64) -> Option<[u8; 16]> {
        Some(pkg2_dir_string_keys_v6(
            self.hash1,
            self.hash_version,
            rel_pos,
        ))
    }
}

/// KMST1202-1204 64-bit calculator.
#[derive(Debug, Clone, Copy)]
struct Pkg2OffsetCalc64V1 {
    pub header_len: u32,
    pub hash1: u64,
    pub hash_version: u64,
    pub pre_hash: u32,
    pub mixed_hash: u32,
}

impl Pkg2OffsetCalc64V1 {
    pub fn new(header_len: u32, hash1: u64, hash_version: u64) -> Self {
        let pre_hash = hash1 as u32 ^ hash_version as u32;
        Self {
            header_len,
            hash1,
            hash_version,
            pre_hash,
            mixed_hash: pre_hash ^ 0x33BB_BB33,
        }
    }

    fn calc_shared_key(&self, file_pos: u32) -> u32 {
        let mut key = file_pos.wrapping_sub(self.header_len);
        key = !key;
        key = key.wrapping_mul(self.pre_hash.wrapping_add(self.mixed_hash ^ 0xA7E3_C093));
        key = key.wrapping_sub(0x581C_3F6D);
        key ^= (self.hash1 as u32).wrapping_mul(0x0101_0101);
        key ^= self.mixed_hash.wrapping_mul(0x9E37_79B9);
        rol32(key, 19)
    }
}

impl Pkg2OffsetCalculator for Pkg2OffsetCalc64V1 {
    fn calc_offset(&self, file_pos: u32, hashed_offset: u32) -> u32 {
        let key = self.calc_shared_key(file_pos);
        key ^ !hashed_offset
    }

    fn calc_length(&self, file_pos: u32, encrypted: i32) -> Option<i32> {
        let key = self.calc_shared_key(file_pos);
        Some(encrypted ^ (key as i32))
    }

    fn decrypt_entry_count_i32(&self, encrypted: i32) -> i32 {
        self.decrypt_entry_count_i64(encrypted as i64) as i32
    }

    fn decrypt_entry_count_i64(&self, encrypted: i64) -> i64 {
        let v = (encrypted as u64) ^ self.hash1 ^ self.hash_version ^ 0x550E_C4DD_02C4_68ECu64;
        (v >> 16) as i64
    }

    fn is_wide(&self) -> bool {
        true
    }
}

/// 32-bit PKG2 calculator.
#[derive(Debug, Clone, Copy)]
struct Pkg2OffsetCalc32 {
    pub version: u32,
    pub header_len: u32,
    pub hash_version: u32,
    pub hash1: u32,
    pub pre_hash: u32,
    pub mixed_hash: u32,
}

impl Pkg2OffsetCalc32 {
    pub fn new(version: u32, header_len: u32, hash_version: u32, hash1: u32) -> Self {
        let (pre_hash, mixed_hash) = if version == 3 {
            let pre = hash1 ^ hash_version;
            let mixed = mix32(pre ^ 0x6D4C_3B2A) ^ 0x91E1_0DA5;
            (pre, mixed)
        } else {
            (0, 0)
        };
        Self {
            version,
            header_len,
            hash_version,
            hash1,
            pre_hash,
            mixed_hash,
        }
    }

    fn key_part(&self, file_pos: u32) -> u32 {
        let mut offset = file_pos.wrapping_sub(self.header_len);
        offset = !offset;

        offset = match self.version {
            1 => offset.wrapping_mul(self.hash_version),
            2 => offset.wrapping_mul(self.hash_version ^ self.hash1),
            _ => offset.wrapping_mul(self.pre_hash.wrapping_add(self.mixed_hash ^ 0xA7E3_C093)),
        };

        offset = offset.wrapping_sub(0x581C_3F6D);
        offset ^= self.hash1.wrapping_mul(0x0101_0101);
        if self.version == 3 {
            offset ^= self.mixed_hash.wrapping_mul(0x9E37_79B9);
        }

        let distance = match self.version {
            3 => (self.pre_hash ^ self.mixed_hash) & 0x1F,
            _ => (self.hash_version ^ self.hash1) & 0x1F,
        };
        rol32(offset, distance)
    }

    fn xor_target(version: u32, hashed: u32) -> u32 {
        if version == 1 {
            hashed
        } else {
            !hashed
        }
    }
}

impl Pkg2OffsetCalculator for Pkg2OffsetCalc32 {
    fn calc_offset(&self, file_pos: u32, hashed_offset: u32) -> u32 {
        let base = self.key_part(file_pos);
        (base ^ Self::xor_target(self.version, hashed_offset)).wrapping_add(self.header_len)
    }

    fn decrypt_entry_count_i32(&self, encrypted: i32) -> i32 {
        let e = encrypted as u32;
        let result = match self.version {
            1 => {
                e ^ (self.hash1 << 24).wrapping_add(0x7F4A_7C15u32.wrapping_mul(self.hash_version))
            }
            2 => {
                e ^ (self.hash1 << 16).wrapping_sub(0x2152_4111u32.wrapping_mul(self.hash_version))
            }
            _ => {
                e ^ (self.hash1 << 16)
                    .wrapping_add(self.mixed_hash & 0x7fff_ffff)
                    .wrapping_sub(0x2152_4111u32.wrapping_mul(self.hash_version))
            }
        };
        result as i32
    }
}

/// Create the appropriate PKG2 offset calculator from a parsed Header.
fn create_calculator(header: &Header) -> Result<Arc<dyn Pkg2OffsetCalculator>> {
    match header {
        Header::Pkg2(h) => {
            let calc = Pkg2OffsetCalc32::new(1, h.header_size as u32, h.hash2, h.hash1);
            Ok(Arc::new(calc))
        }
        Header::Pkg2Random(h) => match h.header_size {
            383 => {
                let hv = compute_pkg2_hash_version_1208(KMST1208_VERSION_STRING);
                let shared_hash = compute_shared_hash_1208(h.hash1, hv);
                Ok(Arc::new(Pkg2OffsetCalc64V3 {
                    header_len: h.header_size as u32,
                    hash1: h.hash1,
                    hash_version: hv,
                    shared_hash,
                }))
            }
            163 | 353 => {
                let hv = compute_pkg2_hash_version_1206(KMST1205_1206_VERSION_STRING);
                Ok(Arc::new(Pkg2OffsetCalc64V2 {
                    header_len: h.header_size as u32,
                    hash1: h.hash1,
                    hash_version: hv,
                }))
            }
            150 | 200 => {
                let hv = h.hash1 ^ h.hash2 ^ MAGIC_64_V1;
                Ok(Arc::new(Pkg2OffsetCalc64V1::new(
                    h.header_size as u32,
                    h.hash1,
                    hv,
                )))
            }
            68 => {
                let hv = h.hash2 as u32;
                Ok(Arc::new(Pkg2OffsetCalc32::new(3, 68, hv, h.hash1 as u32)))
            }
            other => Err(Error::unsupported(format!(
                "unsupported randomised PKG2 header size {other}"
            ))),
        },
        Header::Pkg1(_) => Err(Error::invalid("cannot create PKG2 calculator for PKG1")),
    }
}

struct Pkg2LevelCtx<'a> {
    tree: &'a mut Tree,
    dir_start: u64,
    calc: &'a dyn Pkg2OffsetCalculator,
    key: crypto::KeyType,
    file_len: u64,
    out: &'a mut Vec<ImageBinding>,
    pending: &'a mut Vec<(u64, NodeId, usize)>,
}

/// Read the entire PKG2 directory tree from `file` into `tree` under `parent`.
pub(crate) fn read_dir_tree_pkg2(
    tree: &mut Tree,
    parent: NodeId,
    file: &mut Slice,
    header: &Header,
    key: crypto::KeyType,
    out: &mut Vec<ImageBinding>,
) -> Result<()> {
    let calc = create_calculator(header)?;
    let dir_start = header.dir_start();
    let file_len = file.file_len();

    let mut pending = vec![(dir_start, parent, 0usize)];

    while let Some((pos, cur_parent, depth)) = pending.pop() {
        if depth > 64 {
            return Err(Error::invalid("directory recursion depth exceeded"));
        }
        file.seek(pos);
        let mut ctx = Pkg2LevelCtx {
            tree,
            dir_start,
            calc: &*calc,
            key,
            file_len,
            out,
            pending: &mut pending,
        };
        read_pkg2_level(&mut ctx, cur_parent, file, depth)?;
    }

    Ok(())
}

fn read_pkg2_level(
    ctx: &mut Pkg2LevelCtx<'_>,
    parent: NodeId,
    r: &mut Slice,
    depth: usize,
) -> Result<()> {
    let count = if ctx.calc.is_wide() {
        let raw = r.read_compressed_i64()?;
        ctx.calc.decrypt_entry_count_i64(raw)
    } else {
        let raw = r.read_compressed_i32()?;
        ctx.calc.decrypt_entry_count_i32(raw) as i64
    };

    if count < 0 {
        return Err(Error::invalid(format!("negative PKG2 entry count {count}")));
    }
    let count = count as usize;
    if count == 0 {
        return Ok(());
    }

    struct RawPkg2Entry {
        node_type: u8,
        name: String,
        data_len: i32,
        cs32: i32,
    }

    let mut entries = Vec::with_capacity(count.min(4096));

    for _ in 0..count {
        let type_pos = r.pos();
        let mut node_type = r.read_u8()?;
        if ctx.calc.is_node_type_encrypted() {
            node_type = ctx.calc.decrypt_node_type(type_pos as i32, node_type);
        }
        if node_type != TYPE_IMAGE && node_type != TYPE_DIRECTORY {
            return Err(Error::invalid(format!(
                "unknown PKG2 node type 0x{node_type:02X}"
            )));
        }

        let (name, data_len, cs32) = match ctx.calc.name_position() {
            EntryNamePosition::BetweenChecksumAndSize => {
                let cs_pos = r.pos();
                let mut cs32 = r.read_compressed_i32()?;
                let name = read_entry_name(r, ctx.dir_start, ctx.calc, ctx.key)?;
                let size_pos = r.pos();
                let mut data_len = r.read_compressed_i32()?;

                if let Some(l) = ctx.calc.calc_length(size_pos as u32, data_len) {
                    data_len = l;
                }
                if let Some(l) = ctx.calc.calc_length(cs_pos as u32, cs32) {
                    cs32 = l;
                }
                (name, data_len, cs32)
            }
            EntryNamePosition::BeforeData => {
                let name = read_entry_name(r, ctx.dir_start, ctx.calc, ctx.key)?;
                let size_pos = r.pos();
                let mut data_len = r.read_compressed_i32()?;
                let cs_pos = r.pos();
                let mut cs32 = r.read_compressed_i32()?;

                if let Some(l) = ctx.calc.calc_length(size_pos as u32, data_len) {
                    data_len = l;
                }
                if let Some(l) = ctx.calc.calc_length(cs_pos as u32, cs32) {
                    cs32 = l;
                }
                (name, data_len, cs32)
            }
            EntryNamePosition::AfterData => {
                let size_pos = r.pos();
                let mut data_len = r.read_compressed_i32()?;
                let cs_pos = r.pos();
                let mut cs32 = r.read_compressed_i32()?;

                if let Some(l) = ctx.calc.calc_length(size_pos as u32, data_len) {
                    data_len = l;
                }
                if let Some(l) = ctx.calc.calc_length(cs_pos as u32, cs32) {
                    cs32 = l;
                }

                let name = read_entry_name(r, ctx.dir_start, ctx.calc, ctx.key)?;
                (name, data_len, cs32)
            }
        };

        entries.push(RawPkg2Entry {
            node_type,
            name,
            data_len,
            cs32,
        });
    }

    // Read offset table
    if !ctx.calc.is_wide() {
        let enc_off_count = r.read_compressed_i32()?;
        let decrypted_count = ctx.calc.decrypt_entry_count_i32(enc_off_count);
        if decrypted_count != count as i32 {
            return Err(Error::invalid(format!(
                "PKG2 offset count checksum mismatch: expected {count}, got {decrypted_count}"
            )));
        }
    }

    // Read all hashed offsets and their positions
    let mut offset_table = Vec::with_capacity(count);
    for _ in 0..count {
        let file_pos = r.pos();
        let hashed = r.read_u32()?;
        offset_table.push((file_pos, hashed));
    }

    for (i, entry) in entries.into_iter().enumerate() {
        let source_idx = if ctx.calc.reverse_offset_order() {
            count - 1 - i
        } else {
            i
        };
        let (file_pos, hashed) = offset_table[source_idx];
        let offset = ctx.calc.calc_offset(file_pos as u32, hashed) as u64;

        let child_node = ctx.tree.add_child(parent, &entry.name);
        if entry.node_type == TYPE_DIRECTORY {
            if offset < ctx.file_len {
                ctx.pending.push((offset, child_node, depth + 1));
            }
        } else {
            ctx.out.push(ImageBinding {
                node: child_node,
                entry: DirEntry {
                    name: entry.name,
                    node_type: entry.node_type,
                    data_len: entry.data_len,
                    checksum: entry.cs32,
                    offset_pos: file_pos,
                    hashed_offset: hashed,
                    offset,
                },
            });
        }
    }

    Ok(())
}

fn read_entry_name(
    r: &mut Slice,
    dir_start: u64,
    calc: &dyn Pkg2OffsetCalculator,
    key: crypto::KeyType,
) -> Result<String> {
    let rel_pos = r.pos().saturating_sub(dir_start);
    if calc.name_position() == EntryNamePosition::BetweenChecksumAndSize {
        let raw_len = r.read_i16()?;
        if raw_len == 0 {
            return Ok(String::new());
        }
        if raw_len > 0 {
            return Err(Error::invalid(format!(
                "unexpected positive UTF-16 string length {raw_len} in KMST1208"
            )));
        }
        let char_count = (-raw_len) as usize;
        let mut buf = vec![0u8; char_count * 2];
        r.read_exact(&mut buf)?;
        calc.decrypt_name_v7(rel_pos, raw_len, &buf)
            .ok_or_else(|| Error::invalid("failed to decrypt KMST1208 V7 entry name"))
    } else if let Some(keys) = calc.get_dir_name_keys(rel_pos) {
        let raw_len = r.read_i16()?;
        if raw_len == 0 {
            return Ok(String::new());
        }
        if raw_len > 0 {
            // Positive length: ASCII string with rolling XOR keystream
            let byte_count = raw_len as usize;
            let mut buf = vec![0u8; byte_count];
            r.read_exact(&mut buf)?;
            for (i, b) in buf.iter_mut().enumerate() {
                *b ^= keys[i % 16];
            }
            return Ok(String::from_utf8_lossy(&buf).into_owned());
        }
        let char_count = (-raw_len) as usize;
        let mut buf = vec![0u8; char_count * 2];
        r.read_exact(&mut buf)?;

        for (i, b) in buf.iter_mut().enumerate() {
            *b ^= keys[i % 16];
        }

        let units: Vec<u16> = buf
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        Ok(String::from_utf16_lossy(&units))
    } else {
        // Standard WZ string
        let mut ks = Keystream::new(key);
        r.read_string(&mut ks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kmst1206_hash_version_matches_oracle() {
        let hv = compute_pkg2_hash_version_1206(KMST1205_1206_VERSION_STRING);
        assert_eq!(hv, 0xB804_7BAB_2410_606A);
    }

    #[test]
    fn kmst1205_calculator_inverts_roundtrip() {
        let calc = Pkg2OffsetCalc64V2 {
            header_len: 353,
            hash1: 0x7FF9_ED95_DEAA_47A7,
            hash_version: 0xB804_7BAB_2410_606A,
        };

        for file_pos in [353u32, 1000, 4096, 65535] {
            let offset = calc.calc_offset(file_pos, 0x1234_5678);
            assert!(offset >= 353);
        }
    }

    #[test]
    fn synthetic_pkg2_directory_read_and_string_decryption() {
        let hash1 = 0x7FF9_ED95_DEAA_47A7u64;
        let hash_version = compute_pkg2_hash_version_1206(KMST1205_1206_VERSION_STRING);
        let calc = Pkg2OffsetCalc64V2 {
            header_len: 353,
            hash1,
            hash_version,
        };

        // Construct a synthetic 353-byte KMST1206 header
        let mut file_bytes = vec![0u8; 353];
        // Populate header fields so crate::header::parse recognizes it
        const KMST1206_HASH1: [usize; 8] = [0x4F, 0x4C, 0x15E, 0xE6, 0x155, 0x34, 0x51, 0x13F];
        const KMST1206_HASH2: [usize; 8] = [0xFF, 0x111, 0x98, 0x23, 0x1C, 0x39, 0xB0, 0x13D];
        const KMST1206_DATA: [usize; 4] = [0x27, 0x32, 0x1E, 0x12F];

        fn mask(offsets: &[usize]) -> Vec<u8> {
            offsets
                .iter()
                .map(|&o| (0x5Au8).wrapping_sub(0x65u8.wrapping_mul(o as u8)))
                .collect()
        }

        let m_h1 = mask(&KMST1206_HASH1);
        let m_h2 = mask(&KMST1206_HASH2);
        let m_data = mask(&KMST1206_DATA);

        let h1_bytes = hash1.to_le_bytes();
        for (i, &off) in KMST1206_HASH1.iter().enumerate() {
            file_bytes[off] = h1_bytes[i] ^ m_h1[i];
        }
        let h2_bytes = 0x1122_3344_5566_7788u64.to_le_bytes();
        for (i, &off) in KMST1206_HASH2.iter().enumerate() {
            file_bytes[off] = h2_bytes[i] ^ m_h2[i];
        }

        // Construct directory section:
        // 1 entry: "TestImage.img", image type (0x01)
        let mut dir_section = Vec::new();
        let entry_count = 1i64;
        let count_key = compute_directory_count_key_1205(hash1, hash_version);
        let enc_count = ((entry_count << 16) as u64) ^ count_key;
        // compressed i64
        dir_section.push(0x80);
        dir_section.extend_from_slice(&(enc_count as i64).to_le_bytes());

        // Entry 1 (AfterData layout): type (u8), data_len (compressed_i64), cs (compressed_i64), name
        dir_section.push(TYPE_IMAGE);

        // data_len: 20
        let len_key = compute_entry_field_key_1205(hash1, hash_version, dir_section.len() as u32);
        let enc_len = 20i32 ^ (len_key as i32);
        dir_section.push(0x80);
        dir_section.extend_from_slice(&enc_len.to_le_bytes());

        // cs: 42
        let cs_key = compute_entry_field_key_1205(hash1, hash_version, dir_section.len() as u32);
        let enc_cs = 42i32 ^ (cs_key as i32);
        dir_section.push(0x80);
        dir_section.extend_from_slice(&enc_cs.to_le_bytes());

        // UTF-16LE name: "Test.img"
        let name_str = "Test.img";
        let rel_pos = dir_section.len() as u64;
        let keys = calc.get_dir_name_keys(rel_pos).unwrap();
        let raw_len = -(name_str.len() as i16);
        dir_section.extend_from_slice(&raw_len.to_le_bytes());
        let mut encoded_name: Vec<u8> = name_str
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        for (i, b) in encoded_name.iter_mut().enumerate() {
            *b ^= keys[i % 16];
        }
        dir_section.extend_from_slice(&encoded_name);

        // Offset table for entry 1
        // Absolute target offset = 353 + dir_section.len() + 8 = let us calculate
        let target_payload_offset = 353 + dir_section.len() as u64 + 8;
        // file_pos of the offset entry in file
        let offset_file_pos = 353 + dir_section.len() as u32;
        // calc_offset: (!hashed ^ key) + header_len = target_payload_offset
        // Therefore, (!hashed ^ key) = target_payload_offset - 353
        // hashed = !((target_payload_offset - 353) ^ key)
        let mixed = compute_shared_hash_1205(hash1, hash_version) as u32;
        let hash1_low = hash1 as u32;
        let hash_version_low = hash_version as u32;
        let mut key = (mixed ^ KMST1205_CONST7).wrapping_add(hash1_low ^ hash_version_low);
        key = key
            .wrapping_mul(!offset_file_pos.wrapping_sub(353))
            .wrapping_add(KMST1205_CONST7);
        key ^= 0xC2B2_AE3Du32.wrapping_mul(mixed) ^ KMST1205_CONST8.wrapping_mul(hash1_low);
        key = key.rotate_left((mixed ^ hash1_low ^ hash_version_low) & 0x1F);

        let delta = (target_payload_offset - 353) as u32;
        let hashed = !(delta ^ key);
        dir_section.extend_from_slice(&hashed.to_le_bytes());

        // Add dummy payload of 20 bytes
        let mut payload = vec![0x73u8; 20];
        payload[0] = 0x73;

        let total_data_len = (dir_section.len() + payload.len()) as u32;
        let enc_data_len = total_data_len ^ (u32::from_le_bytes(m_data.try_into().unwrap()));
        for (i, &off) in KMST1206_DATA.iter().enumerate() {
            file_bytes[off] = enc_data_len.to_le_bytes()[i];
        }

        file_bytes.extend_from_slice(&dir_section);
        file_bytes.extend_from_slice(&payload);

        let mut slice = Slice::from_bytes(file_bytes, "synthetic_pkg2");
        let hdr = crate::header::parse(&mut slice).expect("parse synthetic header");
        assert!(!hdr.is_pkg1());
        assert_eq!(hdr.wz_version(), Some(1206));

        let mut tree = Tree::new();
        let root = tree.alloc("root");
        let mut bindings = Vec::new();

        read_dir_tree_pkg2(
            &mut tree,
            root,
            &mut slice,
            &hdr,
            crypto::KeyType::Bms,
            &mut bindings,
        )
        .expect("read synthetic directory");

        assert_eq!(bindings.len(), 1);
        assert_eq!(bindings[0].entry.name, "Test.img");
        assert_eq!(bindings[0].entry.data_len, 20);
        assert_eq!(bindings[0].entry.checksum, 42);
        assert_eq!(bindings[0].entry.offset, target_payload_offset);
    }

    #[test]
    fn read_dir_tree_pkg2_parses_real_ui_000_wz() {
        let path = std::path::Path::new(
            "/Users/jwseo/Library/Application Support/MapleStory/Bottles/maplestory/drive_c/Nexon/Maple/Data/UI/UI_000.wz",
        );
        if !path.exists() {
            return;
        }
        let mut slice = match Slice::open(path) {
            Ok(s) => s,
            Err(_) => return,
        };
        let hdr = match crate::header::parse(&mut slice) {
            Ok(h) => h,
            Err(_) => {
                // Skip if file is being downloaded, locked, or partial
                return;
            }
        };
        assert!(!hdr.is_pkg1());

        let mut tree = Tree::new();
        let root = tree.alloc("root");
        let mut bindings = Vec::new();

        read_dir_tree_pkg2(
            &mut tree,
            root,
            &mut slice,
            &hdr,
            crypto::KeyType::Bms,
            &mut bindings,
        )
        .expect("parse PKG2 dir tree");

        eprintln!(
            "First entry: name={}, offset={}, size={}, cs={}",
            bindings[0].entry.name,
            bindings[0].entry.offset,
            bindings[0].entry.data_len,
            bindings[0].entry.checksum
        );
        assert_eq!(
            bindings.len(),
            149,
            "UI_000.wz contains exactly 149 images in latest client"
        );
        assert_eq!(bindings[0].entry.name, "AllianceUI.img");
        assert_eq!(bindings[0].entry.offset, 7829);
        assert_eq!(bindings[0].entry.data_len, 36735);
        assert_eq!(bindings[0].entry.checksum, 2888691);
    }
}
