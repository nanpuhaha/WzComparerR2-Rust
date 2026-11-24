//! CRC32 implementation using the standard IEEE 802.3 polynomial (0xEDB88320).

const CRC32_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut c = i as u32;
        let mut j = 0;
        while j < 8 {
            if c & 1 != 0 {
                c = 0xEDB8_8320 ^ (c >> 1);
            } else {
                c >>= 1;
            }
            j += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

/// Compute the IEEE 802.3 CRC32 checksum of a byte slice.
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        let table_idx = ((crc ^ (b as u32)) & 0xFF) as usize;
        crc = (crc >> 8) ^ CRC32_TABLE[table_idx];
    }
    !crc
}

/// Streaming CRC32 digest calculator.
#[derive(Debug, Clone, Copy)]
pub struct Crc32Hasher {
    state: u32,
}

impl Default for Crc32Hasher {
    fn default() -> Self {
        Self::new()
    }
}

impl Crc32Hasher {
    /// Create a new CRC32 hasher initialized to 0xFFFFFFFF.
    pub fn new() -> Self {
        Self { state: 0xFFFF_FFFF }
    }

    /// Feed byte slice into the hasher.
    pub fn update(&mut self, bytes: &[u8]) {
        for &b in bytes {
            let table_idx = ((self.state ^ (b as u32)) & 0xFF) as usize;
            self.state = (self.state >> 8) ^ CRC32_TABLE[table_idx];
        }
    }

    /// Finalize and return the computed CRC32 checksum.
    pub fn finalize(self) -> u32 {
        !self.state
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_crc32_known_vectors() {
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b"MapleStory"), 2535228488);
    }

    #[test]
    fn test_streaming_hasher() {
        let mut hasher = Crc32Hasher::new();
        hasher.update(b"Maple");
        hasher.update(b"Story");
        assert_eq!(hasher.finalize(), 2535228488);
    }
}
