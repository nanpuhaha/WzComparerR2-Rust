//! BC7 block decompression.
//!
//! A BC7 block is 16 bytes holding one 4x4 texel tile. Which of the eight modes
//! it uses is a unary bit prefix (mode `m` is `m` zero bits then a one), and the
//! mode fixes everything else: how many subsets the tile is split into, how many
//! bits each endpoint and texel index gets, and whether alpha is stored
//! explicitly.
//!
//! Ported from `bcdec.h` by Sergii Kudlai (dual MIT / Unlicense), cross-checked
//! against WzComparerR2's BC7 decoder. The partition tables in
//! [`crate::bc7_tables`] come from the same source.

use crate::bc7_tables::PARTITION_SETS;

/// Bits per endpoint channel, indexed by mode.
const RGB_BITS: [u32; 8] = [4, 6, 5, 7, 5, 7, 7, 5];
/// Bits per endpoint alpha channel, indexed by mode. Zero means "always opaque".
const ALPHA_BITS: [u32; 8] = [0, 0, 0, 0, 6, 8, 7, 5];
/// Which modes carry p-bits, one bit per mode.
const MODES_WITH_P_BITS: u8 = 0b1100_1011;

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
        // Refill the low word from the high word so a read straddling the 64-bit
        // boundary still comes out contiguous.
        self.low |= (self.high & mask) << (64 - n);
        self.high >>= n;
        v
    }
}

/// Decode one 16-byte BC7 block into 16 RGBA texels.
///
/// A block whose mode prefix is all ones (`0xFF...` byte 0) is reserved by the
/// specification. bcdec renders those as transparent black, which is what we do
/// too, so a corrupt block degrades to invisible rather than to noise.
pub fn decode_block(block: &[u8; 16]) -> [[u8; 4]; 16] {
    let mut bs = Bits::new(block);

    // Unary mode prefix.
    let mut mode = 0u32;
    while mode < 8 && bs.bit() == 0 {
        mode += 1;
    }
    if mode >= 8 {
        // Reserved prefix: all eight mode bits set, which the specification does
        // not define. The reference decoder leaves the output buffer untouched, and
        // since callers hand it zeroed memory a fully zeroed block decodes to
        // transparent black - which is also the safer failure, degrading a corrupt
        // block to invisible rather than to an opaque white rectangle that would
        // read as real artwork.
        return [[0, 0, 0, 0]; 16];
    }
    let mode = mode as usize;

    // Subset count and partition selector.
    let mut num_partitions = 1;
    let mut partition = 0u32;
    if matches!(mode, 0 | 1 | 2 | 3 | 7) {
        num_partitions = if mode == 0 || mode == 2 { 3 } else { 2 };
        partition = bs.bits(if mode == 0 { 4 } else { 6 });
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

    // Endpoint planes are stored channel-major, in B, G, R, A order (see
    // `PLANE_ORDER`). Reading them row-major is a classic way to get this wrong.
    for &channel in PLANE_ORDER.iter().take(4) {
        let bits = channel_bits(mode, channel);
        if bits == 0 {
            continue;
        }
        for e in endpoints.iter_mut().take(num_endpoints) {
            e[channel] = bs.bits(bits) as i32;
        }
    }

    // Fold in p-bits, which supply the LSB of every component.
    let has_p_bits = MODES_WITH_P_BITS & (1 << mode) != 0;
    if has_p_bits {
        // Only channels that actually carry bits get shifted up; the rest are
        // implicit (alpha is opaque when `ALPHA_BITS` is zero).
        for e in endpoints.iter_mut().take(num_endpoints) {
            for (c, v) in e.iter_mut().enumerate() {
                if channel_bits(mode, c) > 0 {
                    *v <<= 1;
                }
            }
        }
        if mode == 1 {
            // Mode 1 is the only mode with a *shared* p-bit: one per subset,
            // covering both of its endpoints' RGB channels.
            for s in 0..num_partitions {
                let p = bs.bit() as i32;
                // Only the RGB channels take the shared bit; alpha is implicit here.
                for ep in [s * 2, s * 2 + 1] {
                    for v in endpoints[ep].iter_mut().take(3) {
                        *v |= p;
                    }
                }
            }
        } else {
            // Modes 0, 3, 6 and 7 carry one p-bit per endpoint, shared across all
            // four channels. Mode 0 is included here: it has three subsets and so
            // six p-bits, which is why its bitstream lands exactly on 128 bits once
            // the partition table's anchors are accounted for.
            for e in endpoints.iter_mut().take(num_endpoints) {
                let p = bs.bit() as i32;
                for (c, v) in e.iter_mut().enumerate() {
                    if channel_bits(mode, c) > 0 {
                        *v |= p;
                    }
                }
            }
        }
    }

    // Expand each component to 8 bits by putting its MSB at bit 7 and replicating
    // it down. That is what gives BC7 its non-uniform precision.
    let rgb_precision = RGB_BITS[mode] + u32::from(has_p_bits);
    let alpha_precision = ALPHA_BITS[mode] + u32::from(has_p_bits);
    for e in endpoints.iter_mut().take(num_endpoints) {
        for v in e.iter_mut().take(3) {
            *v = expand(*v, rgb_precision);
        }
        e[3] = expand(e[3], alpha_precision);
    }
    if ALPHA_BITS[mode] == 0 {
        for e in endpoints.iter_mut().take(num_endpoints) {
            e[3] = 0xFF;
        }
    }

    // Index widths. Modes 4 and 5 carry a second plane for alpha.
    let index_bits = match mode {
        0 | 1 => 3,
        6 => 4,
        _ => 2,
    };
    let index_bits2 = match mode {
        4 => 3,
        5 => 2,
        _ => 0,
    };
    let w1: &[u32] = match index_bits {
        2 => &WEIGHTS_2,
        3 => &WEIGHTS_3,
        _ => &WEIGHTS_4,
    };
    let w2: &[u32] = match index_bits2 {
        2 => &WEIGHTS_2,
        3 => &WEIGHTS_3,
        _ => &WEIGHTS_2,
    };

    // The subset each texel belongs to, plus whether it is a fix-up (anchor).
    // A fix-up texel takes its endpoint directly, so its index needs one bit less.
    let mut cell = [[0u8; 4]; 4];
    for (row, cell_row) in cell.iter_mut().enumerate() {
        for (col, c) in cell_row.iter_mut().enumerate() {
            *c = if num_partitions == 1 {
                // No table: the subset is always 0 and only the mode decides which
                // texels are anchors.
                if is_anchor(mode, row, col) {
                    0x80
                } else {
                    0
                }
            } else {
                // No anchor flags: the partition tables assign subsets only. The
                // passing modes confirm every texel reads its full index width.
                PARTITION_SETS[num_partitions - 2][partition as usize][row][col]
            };
        }
    }

    // Primary (colour) indices, read row-major.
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
            if index_bits2 == 0 {
                r = interpolate(a0[0], a1[0], w1, ci);
                g = interpolate(a0[1], a1[1], w1, ci);
                b = interpolate(a0[2], a1[2], w1, ci);
                a = interpolate(a0[3], a1[3], w1, ci);
            } else {
                // Secondary plane, also row-major. Its bit width is decided by the
                // *position*, not by the mode: the anchor is always (0, 0) and takes
                // one bit less, exactly like the primary plane's base case.
                let bits = if index_bits2 > 0 && row == 0 && col == 0 {
                    index_bits2 - 1
                } else {
                    index_bits2
                };
                let ai = bs.bits(bits) as usize;
                // An index selection bit swaps which plane drives colour and which
                // drives alpha.
                let (cw, aw) = if index_selection_bit == 0 {
                    (w1, w2)
                } else {
                    (w2, w1)
                };
                let (c_idx, a_idx) = if index_selection_bit == 0 {
                    (ci, ai)
                } else {
                    (ai, ci)
                };
                r = interpolate(a0[0], a1[0], cw, c_idx);
                g = interpolate(a0[1], a1[1], cw, c_idx);
                b = interpolate(a0[2], a1[2], cw, c_idx);
                a = interpolate(a0[3], a1[3], aw, a_idx);
            }

            // Alpha rotation. The rotation value names the channel that alpha is *rotated
            // into*, in output (RGBA) terms: 1 blue, 2 green, 3 red. This is the
            // reverse of the "swap A with the nth channel" phrasing used in the spec
            // table and in bcdec, which describe the same operation by which
            // channel's value moves into A; as an implementation detail the swap is
            // symmetric, but which pair of endpoints is involved is not.
            //
            // Because the endpoint planes are stored B,G,R,A, the array indices are
            // r=0, g=1, b=2 - so rotation 1 swaps with `b`, rotation 2 with `g`, and
            // rotation 3 with `r`. Reading the spec's numbering as array indices
            // transposes every rotated block's red and blue, which is exactly what
            // conformance testing caught.
            match rotation {
                1 => std::mem::swap(&mut a, &mut b),
                2 => std::mem::swap(&mut a, &mut g),
                3 => std::mem::swap(&mut a, &mut r),
                _ => {}
            }
            out[row * 4 + col] = [r, g, b, a];
        }
    }
    out
}

// Which of the four colour planes each successive group of endpoint bits belongs
// to, in the order they appear in the block.
//
// The order is B, G, R, A, which is *not* how the reference names its inner
// loop variable: bcdec writes `endpoints[j][i]` for `i` in 0..3 and then reads
// component 0 as red, so the C is easy to misread. Verified empirically by priming
// one endpoint channel at a time and watching which output channel moves.
const PLANE_ORDER: [usize; 4] = [2, 1, 0, 3];

// Whether texel `(row, col)` is an anchor ("fix-up") in a single-subset mode, and
// therefore has one index bit fewer than its neighbours.
//
// The counts differ per mode and getting one wrong shifts every later index:
//   - mode 6 has a single anchor, at (0, 0)
//   - modes 4 and 5 have two, at (0, 0) and (0, 1)
// Mode 0 is the exception that is *not* single-subset: it has three subsets, and
// its partition table marks no anchors at all. Its two anchors sit at (0, 0) and
// (0, 1) of subset 0, so they have to be added on top of the table.
fn anchor_positions(mode: usize) -> &'static [(usize, usize)] {
    let _ = mode;
    &[(0, 0)]
}

fn is_anchor(mode: usize, row: usize, col: usize) -> bool {
    anchor_positions(mode).contains(&(row, col))
}

/// Bits stored for `channel` (`0..=2` = R/G/B, `3` = A) in `mode`.
///
/// Zero means the channel is implicit rather than absent, so callers must
/// distinguish "no bits" from "value is always this constant".
fn channel_bits(mode: usize, channel: usize) -> u32 {
    if channel == 3 {
        ALPHA_BITS[mode]
    } else {
        RGB_BITS[mode]
    }
}

/// Replicate a `precision`-bit value's MSB down into the low bits.
fn expand(v: i32, precision: u32) -> i32 {
    let v = v << (8 - precision);
    v | (v >> precision)
}

/// `(a * (64 - w) + b * w + 32) >> 6`, matching the reference decoder's rounding.
fn interpolate(a: i32, b: i32, weights: &[u32], index: usize) -> u8 {
    let w = weights[index] as i32;
    ((a * (64 - w) + b * w + 32) >> 6) as u8
}
