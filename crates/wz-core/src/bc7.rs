//! BC7 block decompression.
//!
//! A BC7 block is 16 bytes holding one 4x4 texel tile. Which of the eight modes
//! it uses is a unary bit prefix (mode `m` is `m` zero bits then a one), and the
//! mode fixes everything else: how many subsets the tile is split into, how many
//! bits each endpoint and texel index gets, and whether alpha is stored
//! explicitly.
//!
//! Ported from `bcdec.h` by Sergii Kudlai (dual MIT / Unlicense). The mode
//! tables below were cross-checked against `basis_universal`'s BC7 *encoder*,
//! which is the other half of the format: it writes endpoint planes as R, G, B,
//! A in that order, and its subset, partition-width and index-width tables match
//! the ones here.
//!
//! The plane order matters and is easy to get wrong. `basis_universal` stores a
//! colour as `color_rgba(sr, sg, sb, sa)`, so `m_comps[0]` is red, and its
//! encoder emits `comp` 0, 1, 2, 3 in order. The first endpoint plane in the
//! bitstream is therefore **red**.
//!
//! The partition tables in [`crate::bc7_tables`] come from the same reference.

use crate::bc7_tables::PARTITION_SETS;

/// Endpoint bits per RGB channel, indexed by mode.
const RGB_BITS: [u32; 8] = [4, 6, 5, 7, 5, 7, 7, 5];
/// Endpoint bits per alpha channel, indexed by mode. Zero means "always opaque".
const ALPHA_BITS: [u32; 8] = [0, 0, 0, 0, 6, 8, 7, 5];
/// Subsets per block, indexed by mode.
const NUM_SUBSETS: [usize; 8] = [3, 2, 3, 2, 1, 1, 1, 2];
/// Bits in the partition selector, indexed by mode. Zero means no selector.
const PARTITION_BITS: [u32; 8] = [4, 6, 6, 6, 0, 0, 0, 6];
/// Colour index bits, indexed by mode.
const INDEX_BITS: [u32; 8] = [3, 3, 2, 2, 2, 2, 4, 2];
/// Alpha index bits, indexed by mode. Zero means the colour index also drives
/// alpha. Modes 4 and 5 are the only ones with a second index plane.
const ALPHA_INDEX_BITS: [u32; 8] = [0, 0, 0, 0, 3, 2, 0, 0];
/// Which modes carry p-bits, one bit per mode.
const PBIT_MODES: u8 = 0b1100_1011;

/// Interpolation weights for 2, 3 and 4 index bits, scaled to 64.
const WEIGHTS_2: [u32; 4] = [0, 21, 43, 64];
const WEIGHTS_3: [u32; 8] = [0, 9, 18, 27, 37, 46, 55, 64];
const WEIGHTS_4: [u32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];

/// LSB-first reader over the 128-bit block.
struct Bits {
    low: u64,
    high: u64,
}

impl Bits {
    fn new(block: &[u8; 16]) -> Bits {
        let mut low = [0u8; 8];
        let mut high = [0u8; 8];
        low.copy_from_slice(&block[0..8]);
        high.copy_from_slice(&block[8..16]);
        Bits {
            low: u64::from_le_bytes(low),
            high: u64::from_le_bytes(high),
        }
    }

    fn bit(&mut self) -> u32 {
        self.bits(1)
    }

    /// Read `n` bits (n <= 32), LSB first.
    fn bits(&mut self, n: u32) -> u32 {
        debug_assert!(n <= 32);
        if n == 0 {
            return 0;
        }
        let mask = (1u64 << n) - 1;
        let v = (self.low & mask) as u32;
        self.low >>= n;
        // Refill the low word from the high word, so a read that straddles the
        // 64-bit boundary still comes out contiguous.
        self.low |= (self.high & mask) << (64 - n);
        self.high >>= n;
        v
    }
}

/// Decode one 16-byte BC7 block into 16 RGBA texels.
///
/// A block whose mode prefix is eight one bits is reserved by the specification.
/// The reference decoder renders those as transparent black, and so does this:
/// a corrupt block degrades to invisible rather than to noise.
pub fn decode_block(block: &[u8; 16]) -> [[u8; 4]; 16] {
    let mut bs = Bits::new(block);

    // Unary mode prefix.
    let mut mode = 0u32;
    while mode < 8 && bs.bit() == 0 {
        mode += 1;
    }
    if mode >= 8 {
        return [[0, 0, 0, 0]; 16];
    }
    let mode = mode as usize;

    let num_partitions = NUM_SUBSETS[mode];
    let mut partition = 0usize;
    if PARTITION_BITS[mode] > 0 {
        partition = bs.bits(PARTITION_BITS[mode]) as usize;
    }

    // Alpha channel rotation, and mode 4's index selection bit.
    let mut rotation = 0u32;
    let mut index_selection_bit = 0u32;
    if mode == 4 || mode == 5 {
        rotation = bs.bits(2);
        if mode == 4 {
            index_selection_bit = bs.bit();
        }
    }

    let num_endpoints = num_partitions * 2;
    let mut endpoints = [[0i32; 4]; 6];

    // Endpoint planes are stored channel-major in R, G, B, A order: all reds
    // first, then all greens, and so on. The inner loop is endpoints, not
    // channels, or every endpoint after the first picks up the wrong plane.
    for channel in 0..4usize {
        let bits = if channel == 3 {
            ALPHA_BITS[mode]
        } else {
            RGB_BITS[mode]
        };
        if bits == 0 {
            continue;
        }
        for e in endpoints.iter_mut().take(num_endpoints) {
            e[channel] = bs.bits(bits) as i32;
        }
    }

    // Fold in p-bits, which supply the LSB of every component. The shift comes
    // first so the p-bit lands in bit 0 rather than overwriting the low bit of
    // the value itself.
    let has_p_bits = PBIT_MODES & (1 << mode) != 0;
    if has_p_bits {
        for e in endpoints.iter_mut().take(num_endpoints) {
            for v in e.iter_mut() {
                *v <<= 1;
            }
        }
        if mode == 1 {
            // The one mode with a *shared* p-bit: one per subset, covering both of
            // its endpoints' RGB channels. Alpha is implicit here.
            for s in 0..num_partitions {
                let p = bs.bit() as i32;
                for ep in [s * 2, s * 2 + 1] {
                    for v in endpoints[ep].iter_mut().take(3) {
                        *v |= p;
                    }
                }
            }
        } else {
            // One p-bit per endpoint, shared across all four channels.
            for e in endpoints.iter_mut().take(num_endpoints) {
                let p = bs.bit() as i32;
                for v in e.iter_mut() {
                    *v |= p;
                }
            }
        }
    }

    // Expand to 8 bits by putting the MSB at bit 7 and replicating it down. That
    // is what gives BC7 its non-uniform precision.
    for e in endpoints.iter_mut().take(num_endpoints) {
        let rgb_precision = RGB_BITS[mode] + u32::from(has_p_bits);
        for v in e.iter_mut().take(3) {
            *v = expand(*v, rgb_precision);
        }
        let alpha_precision = ALPHA_BITS[mode] + u32::from(has_p_bits);
        e[3] = expand(e[3], alpha_precision);
    }
    if ALPHA_BITS[mode] == 0 {
        for e in endpoints.iter_mut().take(num_endpoints) {
            e[3] = 0xFF;
        }
    }

    let index_bits = INDEX_BITS[mode];
    let alpha_index_bits = ALPHA_INDEX_BITS[mode];
    let color_weights: &[u32] = match index_bits {
        2 => &WEIGHTS_2,
        3 => &WEIGHTS_3,
        _ => &WEIGHTS_4,
    };
    let alpha_weights: &[u32] = match alpha_index_bits {
        2 => &WEIGHTS_2,
        3 => &WEIGHTS_3,
        _ => color_weights,
    };

    // Which subset each texel belongs to, and whether it is an anchor. An anchor
    // takes an endpoint directly, so its index is stored one bit narrower.
    let mut cell = [[0u8; 4]; 4];
    for (row, cell_row) in cell.iter_mut().enumerate() {
        for (col, c) in cell_row.iter_mut().enumerate() {
            *c = if num_partitions == 1 {
                // No table for a single subset: only the origin is an anchor.
                if row | col != 0 {
                    0
                } else {
                    0x80
                }
            } else {
                PARTITION_SETS[num_partitions - 2][partition][row][col]
            };
        }
    }

    // Colour indices, read row-major. Alpha indices come later, in a second
    // pass, because the two planes are not interleaved.
    let mut color_index = [[0u32; 4]; 4];
    for row in 0..4 {
        for col in 0..4 {
            let bits = if cell[row][col] & 0x80 != 0 {
                index_bits - 1
            } else {
                index_bits
            };
            color_index[row][col] = bs.bits(bits);
        }
    }

    let mut out = [[0u8; 4]; 16];
    for row in 0..4 {
        for col in 0..4 {
            let subset = (cell[row][col] & 0x03) as usize;
            let (a0, a1) = (&endpoints[subset * 2], &endpoints[subset * 2 + 1]);
            let ci = color_index[row][col] as usize;

            let (mut r, mut g, mut b, mut a);
            if alpha_index_bits == 0 {
                r = interpolate(a0[0], a1[0], color_weights, ci);
                g = interpolate(a0[1], a1[1], color_weights, ci);
                b = interpolate(a0[2], a1[2], color_weights, ci);
                a = interpolate(a0[3], a1[3], color_weights, ci);
            } else {
                let bits = if row | col != 0 {
                    alpha_index_bits
                } else {
                    alpha_index_bits - 1
                };
                let ai = bs.bits(bits) as usize;
                // The index selection bit swaps which plane drives colour and
                // which drives alpha.
                let (cw, aw, c_idx, a_idx) = if index_selection_bit == 0 {
                    (color_weights, alpha_weights, ci, ai)
                } else {
                    (alpha_weights, color_weights, ai, ci)
                };
                r = interpolate(a0[0], a1[0], cw, c_idx);
                g = interpolate(a0[1], a1[1], cw, c_idx);
                b = interpolate(a0[2], a1[2], cw, c_idx);
                a = interpolate(a0[3], a1[3], aw, a_idx);
            }

            // The rotation field names which channel is the scalar one:
            // 0 = RGB|A, 1 = AGB|R, 2 = RAB|G, 3 = RGA|B.
            match rotation {
                1 => std::mem::swap(&mut a, &mut r),
                2 => std::mem::swap(&mut a, &mut g),
                3 => std::mem::swap(&mut a, &mut b),
                _ => {}
            }
            out[row * 4 + col] = [r, g, b, a];
        }
    }
    out
}

/// Replicate a `precision`-bit value's MSB down into the bits the shift exposed.
fn expand(v: i32, precision: u32) -> i32 {
    let v = v << (8 - precision);
    v | (v >> precision)
}

/// `(a * (64 - w) + b * w + 32) >> 6`, matching the reference decoder's rounding.
fn interpolate(a: i32, b: i32, weights: &[u32], index: usize) -> u8 {
    let w = weights[index] as i32;
    ((a * (64 - w) + b * w + 32) >> 6) as u8
}
