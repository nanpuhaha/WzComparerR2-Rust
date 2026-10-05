//! SNOW 2.0 stream cipher, as used by MapleStory `.ms` / `.mn` containers.
//!
//! The cipher is a 16-word LFSR with a 4-table S-box. MapleStory derives a
//! per-file key from the lowercased file name plus a per-file salt read out of
//! the (encrypted) header, so there is no reusable key material here.
//!
//! Ported from `Snow2CryptoTransform` in WzComparerR2, which itself is a port
//! of the ECRYPT reference implementation.

/// The four 256-entry S-box tables (`T0`..`T3`), indexed one per byte of `r1`.
mod tables;

/// SNOW 2.0 in decrypt mode.
#[derive(Clone, Debug)]
pub struct Snow2 {
    /// 16-word internal state `s0`..`s15`.
    s: [u32; 16],
    /// Feedback words `r1`, `r2`.
    r1: u32,
    r2: u32,
    /// 16 words of keystream.
    ks: [u32; 16],
    /// Index into `ks`.
    cur: usize,
}

#[inline]
fn byte_of(w: u32, n: usize) -> usize {
    ((w >> (n * 8)) & 0xFF) as usize
}

impl Snow2 {
    /// Create a cipher from a 16 or 32 byte key and an optional 4 byte IV.
    ///
    /// Only decryption is exposed: MapleStory never encrypts on the client side.
    pub fn new(key: &[u8], iv: Option<[u8; 4]>) -> Snow2 {
        assert!(
            key.len() == 16 || key.len() == 32,
            "SNOW2 key must be 16 or 32 bytes"
        );
        let mut c = Snow2 {
            s: [0u32; 16],
            r1: 0,
            r2: 0,
            ks: [0u32; 16],
            cur: 0,
        };
        c.load_key(key, iv);
        c.refresh_keystream();
        c
    }

    fn load_key(&mut self, key: &[u8], iv: Option<[u8; 4]>) {
        // Words are read big-endian out of the key. The C# casts the key bytes
        // to *signed* bytes first, which only matters for the shift-in sign bit;
        // the result is the same as an unsigned big-endian read because the
        // cast happens before the shift and `(sbyte)0x80 << 24` wraps to
        // 0x8000_0000 either way.
        let w = |i: usize| -> u32 {
            ((key[i * 4] as u32) << 24)
                | ((key[i * 4 + 1] as u32) << 16)
                | ((key[i * 4 + 2] as u32) << 8)
                | (key[i * 4 + 3] as u32)
        };

        if key.len() == 16 {
            let s15 = w(0);
            let s14 = w(1);
            let s13 = w(2);
            let s12 = w(3);
            self.s[15] = s15;
            self.s[14] = s14;
            self.s[13] = s13;
            self.s[12] = s12;
            self.s[11] = !s15;
            self.s[10] = !s14;
            self.s[9] = !s13;
            self.s[8] = !s12;
            self.s[7] = s15;
            self.s[6] = s14;
            self.s[5] = s13;
            self.s[4] = s12;
            self.s[3] = !s15;
            self.s[2] = !s14;
            self.s[1] = !s13;
            self.s[0] = !s12;
        } else {
            for i in 0..8 {
                self.s[15 - i] = w(i);
            }
            for i in 8..16 {
                self.s[15 - i] = !self.s[23 - i];
            }
        }

        if let Some(iv) = iv {
            self.s[15] ^= iv[0] as u32;
            self.s[12] ^= iv[1] as u32;
            self.s[10] ^= iv[2] as u32;
            self.s[9] ^= iv[3] as u32;
        }

        self.r1 = 0;
        self.r2 = 0;

        // Two rounds of the clocking function, i.e. 32 initial clocks.
        for _ in 0..2 {
            for i in 0..16 {
                self.clock(i, true);
            }
        }
    }

    /// `A` multiplication in GF(2^8) with the SNOW reduction polynomial.
    #[inline]
    fn a_mul(w: u32) -> u32 {
        (w << 8) ^ tables::SNOW_ALPHA_MUL[(w >> 24) as usize]
    }

    /// Inverse of [`Snow2::a_mul`].
    #[inline]
    fn ainv_mul(w: u32) -> u32 {
        (w >> 8) ^ tables::SNOW_ALPHAINV_MUL[(w & 0xFF) as usize]
    }

    /// One clocking step for word index `i` (0..16).
    ///
    /// With `with_feedback` set (the initial 32 clocks) the FSM output is mixed
    /// back into the word, as the spec requires; during keystream generation it
    /// is not.
    fn clock(&mut self, i: usize, with_feedback: bool) {
        let out_from_fsm = (self.r1.wrapping_add(self.s[i])) ^ self.r2;
        self.s[i] =
            Self::a_mul(self.s[i]) ^ self.s[(i + 2) % 16] ^ Self::ainv_mul(self.s[(i + 11) % 16]);
        if with_feedback {
            self.s[i] ^= out_from_fsm;
        }

        let fsm_in = self.r2.wrapping_add(self.s[(i + 5) % 16]);
        self.r2 = tables::SNOW_T0[byte_of(self.r1, 0)]
            ^ tables::SNOW_T1[byte_of(self.r1, 1)]
            ^ tables::SNOW_T2[byte_of(self.r1, 2)]
            ^ tables::SNOW_T3[byte_of(self.r1, 3)];
        self.r1 = fsm_in;
    }

    /// Regenerate the 16 word keystream block.
    fn refresh_keystream(&mut self) {
        for i in 0..16 {
            self.clock(i, false);
            self.ks[i] = (self.r1.wrapping_add(self.s[i])) ^ self.r2 ^ self.s[(i + 1) % 16];
        }
    }

    /// Decrypt `buf` in place.
    ///
    /// The cipher is a stream cipher over 32-bit little-endian words, so a
    /// trailing partial word is left untouched — the callers always feed
    /// multiples of 4, but being explicit beats silently corrupting bytes.
    pub fn decrypt(&mut self, buf: &mut [u8]) {
        let words = buf.len() / 4;
        for w in 0..words {
            let v =
                u32::from_le_bytes([buf[w * 4], buf[w * 4 + 1], buf[w * 4 + 2], buf[w * 4 + 3]]);
            let d = v.wrapping_sub(self.ks[self.cur]);
            buf[w * 4..w * 4 + 4].copy_from_slice(&d.to_le_bytes());
            self.cur += 1;
            if self.cur >= 16 {
                self.refresh_keystream();
                self.cur = 0;
            }
        }
    }

    /// Encrypt `buf` in place. Present for round-trip tests; MapleStory never
    /// needs it, but a stream cipher without its inverse is hard to test.
    pub fn encrypt(&mut self, buf: &mut [u8]) {
        let words = buf.len() / 4;
        for w in 0..words {
            let v =
                u32::from_le_bytes([buf[w * 4], buf[w * 4 + 1], buf[w * 4 + 2], buf[w * 4 + 3]]);
            let e = v.wrapping_add(self.ks[self.cur]);
            buf[w * 4..w * 4 + 4].copy_from_slice(&e.to_le_bytes());
            self.cur += 1;
            if self.cur >= 16 {
                self.refresh_keystream();
                self.cur = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_the_declared_size() {
        assert_eq!(tables::SNOW_T0.len(), 256);
        assert_eq!(tables::SNOW_T1.len(), 256);
        assert_eq!(tables::SNOW_T2.len(), 256);
        assert_eq!(tables::SNOW_T3.len(), 256);
        assert_eq!(tables::SNOW_ALPHA_MUL.len(), 256);
        assert_eq!(tables::SNOW_ALPHAINV_MUL.len(), 256);
    }

    #[test]
    fn encrypt_then_decrypt_round_trips() {
        let key: Vec<u8> = (0u8..16).collect();
        let plain: Vec<u8> = (0u8..64).collect();

        let mut buf = plain.clone();
        Snow2::new(&key, None).encrypt(&mut buf);
        assert_ne!(buf, plain, "encryption must change the buffer");

        Snow2::new(&key, None).decrypt(&mut buf);
        assert_eq!(buf, plain);
    }

    #[test]
    fn keystream_spans_multiple_refreshes() {
        // 16 words is exactly one keystream block; 17 words forces a refresh.
        let key = [0xAAu8; 16];
        let mut buf = vec![0u8; 17 * 4];
        let before = buf.clone();
        Snow2::new(&key, None).decrypt(&mut buf);
        assert_ne!(buf, before);
    }

    #[test]
    fn different_keys_give_different_output() {
        let mut a = vec![0u8; 32];
        let mut b = vec![0u8; 32];
        Snow2::new(&[1u8; 16], None).decrypt(&mut a);
        Snow2::new(&[2u8; 16], None).decrypt(&mut b);
        assert_ne!(a, b);
    }

    #[test]
    fn trailing_partial_word_is_left_alone() {
        let mut buf = vec![0x5Au8; 18];
        Snow2::new(&[3u8; 16], None).decrypt(&mut buf);
        assert_eq!(buf[16], 0x5A);
        assert_eq!(buf[17], 0x5A);
    }

    #[test]
    fn thirty_two_byte_key_is_accepted() {
        let mut buf = vec![0u8; 16];
        let before = buf.clone();
        Snow2::new(&[7u8; 32], None).decrypt(&mut buf);
        assert_ne!(buf, before);
    }

    #[test]
    fn iv_changes_the_stream() {
        let mut a = vec![0u8; 16];
        let mut b = vec![0u8; 16];
        Snow2::new(&[9u8; 16], None).decrypt(&mut a);
        Snow2::new(&[9u8; 16], Some([1, 2, 3, 4])).decrypt(&mut b);
        assert_ne!(a, b);
    }
}
