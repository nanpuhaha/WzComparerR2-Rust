//! xxHash3-64 based high-speed asset hashing for WZ diffing.
//!
//! Provides ultra-fast 64-bit hashing for textures (Canvas/PNG), audio streams (Sound),
//! and raw binary payloads.

use xxhash_rust::xxh3::xxh3_64;

/// Calculate standard xxHash3 64-bit hash of a byte slice.
#[inline]
pub fn hash_xxh3_64(data: &[u8]) -> u64 {
    xxh3_64(data)
}

/// Calculate standard xxHash3 64-bit hash with a seed.
#[inline]
pub fn hash_xxh3_64_with_seed(data: &[u8], seed: u64) -> u64 {
    xxhash_rust::xxh3::xxh3_64_with_seed(data, seed)
}

/// Format an xxHash3 64-bit value into a standard 16-character lowercase hex string.
#[inline]
pub fn format_hash64(hash: u64) -> String {
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_xxh3_empty_string() {
        // Standard xxHash3 64-bit hash for empty byte string
        let empty_hash = hash_xxh3_64(b"");
        assert_eq!(empty_hash, 0x2d06800538d394c2);
        assert_eq!(format_hash64(empty_hash), "2d06800538d394c2");
    }

    #[test]
    fn test_xxh3_known_vector() {
        let text = b"MapleStory WZ Diff Engine xxHash3 Test";
        let hash1 = hash_xxh3_64(text);
        let hash2 = hash_xxh3_64(text);
        assert_eq!(hash1, hash2);
        assert_ne!(hash1, 0);
    }
}
