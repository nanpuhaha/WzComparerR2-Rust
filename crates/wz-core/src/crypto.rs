//! WZ string/data obfuscation.
//!
//! MapleStory "encrypts" WZ strings and (since KMST 1.1xx) PNG/sound payload
//! chunks with a repeating XOR keystream. The keystream is *generated* by
//! running AES-256 in ECB mode over a fixed key, seeded with a 4 byte IV that
//! differs per region. There is no real confidentiality here — it only exists
//! to make casual hex-editing harder.
//!
//! Four legacy keystreams exist:
//!
//! | name | IV            | used by                        |
//! |------|---------------|--------------------------------|
//! | BMS  | *(none)*      | unencrypted / pre-AES builds  |
//! | KMS  | `b9 7d 63 e9` | Korean MapleStory              |
//! | GMS  | `4d 23 c7 2b` | Global MapleStory              |
//! | MSEA | `b9 7d 63 e9` | MapleStory South East Asia     |
//!
//! Ported from `Wz_Crypto` / `MathHelper` in WzComparerR2.

use aes::cipher::{Array, BlockCipherEncrypt, KeyInit};
use aes::Aes256;

/// Which keystream a WZ file (or a WZ region inside it) uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum KeyType {
    /// Not detected yet.
    #[default]
    Unknown,
    /// No obfuscation at all — the keystream is all zeroes.
    Bms,
    /// `iv = b9 7d 63 e9`
    Kms,
    /// `iv = 4d 23 c7 2b`
    Gms,
    /// `iv = b9 7d 63 e9` (MapleSEA)
    Msea,
}

impl KeyType {
    /// Human readable name, matching the strings WZ-Dumper prints.
    pub fn name(self) -> &'static str {
        match self {
            KeyType::Unknown => "Unknown",
            KeyType::Bms => "BMS",
            KeyType::Kms => "KMS",
            KeyType::Gms => "GMS",
            KeyType::Msea => "MSEA",
        }
    }

    /// The IV used to seed the keystream, if any.
    pub fn iv(self) -> Option<[u8; 4]> {
        match self {
            KeyType::Bms | KeyType::Unknown => None,
            KeyType::Kms | KeyType::Msea => Some([0xb9, 0x7d, 0x63, 0xe9]),
            KeyType::Gms => Some([0x4d, 0x23, 0xc7, 0x2b]),
        }
    }

    /// All key types in the order WzComparerR2 tries them during detection.
    pub const DETECTION_ORDER: [KeyType; 4] =
        [KeyType::Bms, KeyType::Kms, KeyType::Gms, KeyType::Msea];

    /// Parse a name as produced by [`KeyType::name`].
    pub fn from_name(s: &str) -> Option<KeyType> {
        match s.to_ascii_uppercase().as_str() {
            "BMS" => Some(KeyType::Bms),
            "KMS" => Some(KeyType::Kms),
            "GMS" => Some(KeyType::Gms),
            "MSEA" => Some(KeyType::Msea),
            _ => None,
        }
    }
}

/// The fixed AES-256 key used to expand every keystream.
const AES_KEY: [u8; 32] = [
    0x13, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00, 0x06, 0x00, 0x00, 0x00, 0xB4, 0x00, 0x00, 0x00,
    0x1B, 0x00, 0x00, 0x00, 0x0F, 0x00, 0x00, 0x00, 0x33, 0x00, 0x00, 0x00, 0x52, 0x00, 0x00, 0x00,
];

/// Keystream expander for one [`KeyType`].
///
/// The stream is generated lazily in 64 byte steps so that large PNG payloads
/// never allocate more than they actually need.
#[derive(Clone, Debug)]
pub struct Keystream {
    key_type: KeyType,
    /// AES-ECB output so far, always a multiple of 64 bytes.
    buf: Vec<u8>,
}

impl Keystream {
    /// Create a keystream expander for `key_type`.
    pub fn new(key_type: KeyType) -> Self {
        Keystream {
            key_type,
            buf: Vec::new(),
        }
    }

    /// Which keystream this expander produces.
    pub fn key_type(&self) -> KeyType {
        self.key_type
    }

    /// Ensure the internal buffer covers at least `size` bytes.
    fn ensure(&mut self, size: usize) {
        if self.key_type == KeyType::Bms || self.buf.len() >= size {
            return;
        }
        let target = (size + 63) & !63;
        let start = self.buf.len();
        self.buf.resize(target, 0);

        let iv = self.key_type.iv().unwrap_or([0, 0, 0, 0]);
        let key = Array::from(AES_KEY);
        let cipher = Aes256::new(&key);

        let mut i = start;
        while i < target {
            let mut raw = [0u8; 16];
            if i == 0 {
                // Seed: AES-encrypt one block built from the 4 byte IV, repeated.
                for (j, b) in raw.iter_mut().enumerate() {
                    *b = iv[j % 4];
                }
            } else {
                // Each block is the encryption of the previous 16 output bytes.
                raw.copy_from_slice(&self.buf[i - 16..i]);
            }
            let mut block = Array::from(raw);
            cipher.encrypt_block(&mut block);
            self.buf[i..i + 16].copy_from_slice(&block);
            i += 16;
        }
    }

    /// XOR `buf` in place with the keystream starting at absolute `key_offset`.
    pub fn apply(&mut self, buf: &mut [u8], key_offset: usize) {
        if self.key_type == KeyType::Bms || buf.is_empty() {
            return;
        }
        self.ensure(key_offset + buf.len());
        let ks = &self.buf[key_offset..key_offset + buf.len()];
        for (b, k) in buf.iter_mut().zip(ks.iter()) {
            *b ^= *k;
        }
    }

    /// Convenience: XOR a freshly allocated buffer.
    pub fn apply_owned(&mut self, buf: &mut Vec<u8>, key_offset: usize) {
        self.apply(buf.as_mut_slice(), key_offset);
    }
}

/// XOR each byte with `(0xAA + i)` and widen to `char` — the ASCII/cp1252
/// string transform applied on read.
pub fn decode_ascii_string(bytes: &[u8]) -> String {
    bytes
        .iter()
        .enumerate()
        .map(|(i, &b)| char::from(b ^ (0xAAu8).wrapping_add(i as u8)))
        .collect()
}

/// Encode an ASCII string by applying `(0xAA + i)` mask.
pub fn encode_ascii_string(text: &str) -> Vec<u8> {
    text.bytes()
        .enumerate()
        .map(|(i, b)| b ^ (0xAAu8).wrapping_add(i as u8))
        .collect()
}

/// XOR each byte with `(0xAA + i)`, in place — the raw form of
/// [`decode_ascii_string`], used during key-type detection.
pub fn apply_ascii_mask(bytes: &mut [u8]) {
    for (i, b) in bytes.iter_mut().enumerate() {
        *b ^= (0xAAu8).wrapping_add(i as u8);
    }
}

/// XOR each UTF-16 code unit with `(0xAAAA + i)` — the UTF-16 string transform
/// applied on read. Invalid unpaired surrogates become U+FFFD.
pub fn decode_utf16_string(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .enumerate()
        .map(|(i, c)| u16::from_le_bytes([c[0], c[1]]) ^ (0xAAAAu16).wrapping_add(i as u16))
        .collect();
    String::from_utf16_lossy(&units)
}

/// Encode a string as UTF-16 by applying `(0xAAAA + i)` mask.
pub fn encode_utf16_string(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, u) in text.encode_utf16().enumerate() {
        let masked = u ^ (0xAAAAu16).wrapping_add(i as u16);
        out.extend_from_slice(&masked.to_le_bytes());
    }
    out
}

/// XOR each UTF-16 code unit with `(0xAAAA + i)`, in place — the raw form of
/// [`decode_utf16_string`], used during key-type detection.
pub fn apply_utf16_mask(bytes: &mut [u8]) {
    let mut i = 0usize;
    while i + 1 < bytes.len() {
        let idx = (i / 2) as u16;
        let v = u16::from_le_bytes([bytes[i], bytes[i + 1]]) ^ (0xAAAAu16).wrapping_add(idx);
        let le = v.to_le_bytes();
        bytes[i] = le[0];
        bytes[i + 1] = le[1];
        i += 2;
    }
}

/// Which on-wire encoding a WZ string length prefix selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringEncoding {
    /// Length prefix was zero — empty string.
    Empty,
    /// Single byte per character.
    Ascii,
    /// Two bytes per character.
    Utf16,
}

/// Sanity check used to guess the key type: a decrypted node name must consist
/// of printable ASCII, or end in `.img` / `.lua`.
fn is_legal_node_name_ascii(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }
    if bytes.ends_with(b".img") || bytes.ends_with(b".lua") {
        return true;
    }
    bytes.iter().all(|&c| (0x20..=0x7f).contains(&c))
}

fn is_legal_node_name_utf16(bytes: &[u8]) -> bool {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    if units.is_empty() {
        return false;
    }
    let name = String::from_utf16_lossy(&units);
    if name.ends_with(".img") || name.ends_with(".lua") {
        return true;
    }
    name.chars().all(|c| (' '..='\u{7f}').contains(&c))
}

/// Try to work out which keystream produced `raw`.
///
/// `raw` is the still-masked, still-encrypted payload of the first directory
/// entry name; `encoding` is the wire encoding its length prefix selected.
///
/// Mirrors `WzFormatProfile.DetectPkg1CryptoKeyType`: unmask first, then brute
/// force the three legacy keys and pick the first that yields a plausible name.
pub fn detect_key_type(raw: &[u8], encoding: StringEncoding) -> KeyType {
    if raw.is_empty() {
        return KeyType::Unknown;
    }
    let mut masked = raw.to_vec();
    match encoding {
        StringEncoding::Ascii => apply_ascii_mask(&mut masked),
        StringEncoding::Utf16 => apply_utf16_mask(&mut masked),
        StringEncoding::Empty => return KeyType::Unknown,
    }

    for key in KeyType::DETECTION_ORDER {
        let mut candidate = masked.clone();
        Keystream::new(key).apply(&mut candidate, 0);
        let ok = match encoding {
            StringEncoding::Utf16 => is_legal_node_name_utf16(&candidate),
            _ => is_legal_node_name_ascii(&candidate),
        };
        if ok {
            return key;
        }
    }
    KeyType::Unknown
}

/// Guess the key type of an arbitrary blob (used for Lua payloads and for
/// `WAVEFORMATEX` blobs, which some regions encrypt with a *different* key than
/// the property names). Picks whichever key yields the most printable bytes.
pub fn detect_key_type_by_printability(raw: &[u8]) -> KeyType {
    let probe_len = raw.len().min(64);
    if probe_len == 0 {
        return KeyType::Unknown;
    }
    let mut best = KeyType::Unknown;
    let mut best_score = 0usize;
    for key in KeyType::DETECTION_ORDER {
        let mut buf = raw[..probe_len].to_vec();
        Keystream::new(key).apply(&mut buf, 0);
        let score = buf.iter().filter(|&&c| (0x20..=0x7f).contains(&c)).count();
        if score > best_score {
            best_score = score;
            best = key;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bms_keystream_is_identity() {
        let mut ks = Keystream::new(KeyType::Bms);
        let mut buf = b"hello world".to_vec();
        ks.apply(&mut buf, 0);
        assert_eq!(&buf, b"hello world");
    }

    #[test]
    fn kms_and_gms_keystreams_differ() {
        let mut a = Keystream::new(KeyType::Kms);
        let mut b = Keystream::new(KeyType::Gms);
        let mut c = Keystream::new(KeyType::Msea);
        let mut buf_a = vec![0u8; 64];
        let mut buf_b = vec![0u8; 64];
        let mut buf_c = vec![0u8; 64];
        a.apply(&mut buf_a, 0);
        b.apply(&mut buf_b, 0);
        c.apply(&mut buf_c, 0);
        assert_ne!(buf_a, buf_b);
        assert_eq!(buf_a, buf_c); // MSEA shares KMS's IV
        assert_eq!(KeyType::from_name("MSEA"), Some(KeyType::Msea));
        assert_eq!(KeyType::Msea.name(), "MSEA");
        // ...and neither is all-zero.
        assert!(buf_a.iter().any(|&x| x != 0));
    }

    #[test]
    fn kms_and_gms_keystreams_match_aes_ecb_vectors() {
        let mut kms = vec![0u8; 32];
        Keystream::new(KeyType::Kms).apply(&mut kms, 0);
        assert_eq!(
            kms,
            [
                0xab, 0x65, 0x49, 0x05, 0x67, 0xcd, 0x57, 0x0a, 0x98, 0x7b, 0x87, 0x0a, 0xec, 0x65,
                0x07, 0x8b, 0x95, 0x74, 0x36, 0x6c, 0xb3, 0x59, 0x29, 0x5e, 0xa2, 0x59, 0x03, 0x7e,
                0xbf, 0x7d, 0xcb, 0x74,
            ]
        );

        let mut gms = vec![0u8; 32];
        Keystream::new(KeyType::Gms).apply(&mut gms, 0);
        assert_eq!(
            gms,
            [
                0x96, 0xae, 0x3f, 0xa4, 0x48, 0xfa, 0xdd, 0x90, 0x46, 0x76, 0x05, 0x61, 0x97, 0xce,
                0x78, 0x68, 0x2b, 0xa0, 0x44, 0x8f, 0xc1, 0x56, 0x7e, 0x32, 0xfc, 0xe1, 0xf5, 0xb3,
                0x14, 0x14, 0xc5, 0x22,
            ]
        );
    }

    #[test]
    fn keystream_is_addressable_at_any_offset() {
        // XORing at offset 16 must produce the same bytes as slicing the stream
        // that was XORed from offset 0.
        let mut whole = vec![0u8; 128];
        Keystream::new(KeyType::Gms).apply(&mut whole, 0);

        let mut part = vec![0u8; 32];
        Keystream::new(KeyType::Gms).apply(&mut part, 16);

        assert_eq!(&whole[16..48], &part[..]);
    }

    #[test]
    fn ascii_mask_round_trips() {
        let text = "Base/Item.img";
        let masked: Vec<u8> = text
            .bytes()
            .enumerate()
            .map(|(i, b)| b ^ (0xAAu8).wrapping_add(i as u8))
            .collect();
        let mut unmasked = masked.clone();
        apply_ascii_mask(&mut unmasked);
        assert_eq!(unmasked, text.as_bytes());
        assert_eq!(decode_ascii_string(&masked), text);
    }

    #[test]
    fn utf16_mask_round_trips() {
        let text = "你好世界";
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut bytes = Vec::new();
        for u in &units {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        let mut masked = bytes.clone();
        apply_utf16_mask(&mut masked);
        let mut unmasked = masked.clone();
        apply_utf16_mask(&mut unmasked);
        assert_eq!(unmasked, bytes);
        assert_eq!(decode_utf16_string(&masked), text);
    }

    #[test]
    fn detection_prefers_bms_for_plaintext() {
        // Detection runs on bytes that are still wire-masked, so mask first.
        let raw: Vec<u8> = b"Item.img"
            .iter()
            .enumerate()
            .map(|(i, &b)| b ^ (0xAAu8).wrapping_add(i as u8))
            .collect();
        assert_eq!(detect_key_type(&raw, StringEncoding::Ascii), KeyType::Bms);
    }

    #[test]
    fn detection_finds_the_right_key() {
        // Mask the name, then XOR it with the GMS keystream: detection should
        // name GMS back.
        let mut raw: Vec<u8> = b"Item.img"
            .iter()
            .enumerate()
            .map(|(i, &b)| b ^ (0xAAu8).wrapping_add(i as u8))
            .collect();
        Keystream::new(KeyType::Gms).apply(&mut raw, 0);
        assert_eq!(detect_key_type(&raw, StringEncoding::Ascii), KeyType::Gms);
    }
}
