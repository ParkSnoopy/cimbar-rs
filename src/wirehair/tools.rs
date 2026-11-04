//! Helpers mirroring `WirehairTools.cpp`/`.h`: GF(256), PCG random, deck shuffle,
//! prime search, dense/peel seed tables, and per-row column generation.

use super::tables::{
    DENSE_POINTS, DENSE_SEEDS, INVERTIBLE_MATRIX_SEEDS, PEEL_COUNT_DISTRIBUTION, PEEL_SEEDS,
    PRIMES_UNDER_256_FROM_11, SIEVE_TABLE, SMALL_DENSE_SEEDS, SMALL_PEEL_SEEDS,
    SQUARE_ROOT_TABLE, TINY_DENSE_COUNTS, TINY_DENSE_SEEDS,
};

pub const HEAVY_ROWS: usize = 6;
pub const HEAVY_COLS: usize = 18;
pub const MAX_EXTRA_ROWS: usize = 32;
pub const MIN_N: usize = 2;
pub const MAX_N: usize = 64000;

const TINY_TABLE_COUNT: usize = 65;
const SMALL_TABLE_COUNT: usize = 2048 - TINY_TABLE_COUNT;
const SIEVE_SIZE: usize = 2 * 3 * 5 * 7;
const PEEL_SEED_SUBDIVISIONS: usize = 2048;

// GF(256) generator polynomial used by gf256.cpp: (0xa6 << 1) | 1.
const GF_POLY: u32 = 0x14d;

/// GF(256) log/exp tables for the wirehair field.
pub struct Gf {
    exp: [u8; 512],
    log: [u8; 256],
}

impl Gf {
    const fn build() -> Gf {
        let mut exp = [0u8; 512];
        let mut log = [0u8; 256];
        let mut x: u32 = 1;
        let mut i = 0;
        while i < 255 {
            exp[i] = x as u8;
            log[x as usize] = i as u8;
            x <<= 1;
            if x >= 256 {
                x ^= GF_POLY;
            }
            i += 1;
        }
        let mut j = 255;
        while j < 512 {
            exp[j] = exp[j - 255];
            j += 1;
        }
        Gf { exp, log }
    }

    #[inline]
    pub fn mul(&self, a: u8, b: u8) -> u8 {
        if a == 0 || b == 0 {
            return 0;
        }
        self.exp[self.log[a as usize] as usize + self.log[b as usize] as usize]
    }

    /// Multiplicative inverse. `a` must be non-zero.
    #[inline]
    pub fn inv(&self, a: u8) -> u8 {
        self.exp[255 - self.log[a as usize] as usize]
    }
}

pub static GF: Gf = Gf::build();

/// PCG32 generator, same state update as `PCGRandom` in `WirehairTools.h`.
pub struct Pcg {
    state: u64,
    inc: u64,
}

impl Pcg {
    pub fn seed(y: u64, x: u64) -> Pcg {
        let mut p = Pcg { state: 0, inc: (y << 1) | 1 };
        p.next();
        p.state = p.state.wrapping_add(x);
        p.next();
        p
    }

    pub fn next(&mut self) -> u32 {
        let old = self.state;
        self.state = old
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(self.inc);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        let rot = (old >> 59) as u32;
        xorshifted.rotate_right(rot)
    }

    pub fn next64(&mut self) -> u64 {
        let rv1 = self.next() as u64;
        let rv2 = self.next() as u64;
        (rv2 << 32) | rv1
    }
}

/// Fisher-Yates-like deck shuffle, identical to `ShuffleDeck16` (byte draws for counts <= 256).
pub fn shuffle_deck16(prng: &mut Pcg, deck: &mut [u16], count: usize) {
    deck[0] = 0;
    if count <= 256 {
        let mut ii = 1usize;
        loop {
            let rv = prng.next();
            let rem = count - ii;
            if rem >= 4 {
                for k in 0..4 {
                    let jj = ((rv >> (8 * k)) as u8 as usize) % ii;
                    deck[ii] = deck[jj];
                    deck[jj] = ii as u16;
                    ii += 1;
                }
                continue;
            }
            for k in (3 - rem)..3 {
                let jj = ((rv >> (8 * k)) as u8 as usize) % ii;
                deck[ii] = deck[jj];
                deck[jj] = ii as u16;
                ii += 1;
            }
            return;
        }
    } else {
        let mut ii = 1usize;
        loop {
            let rv = prng.next();
            let rem = count - ii;
            if rem >= 2 {
                let jj = ((rv & 0xffff) as usize) % ii;
                deck[ii] = deck[jj];
                deck[jj] = ii as u16;
                ii += 1;
                let jj = ((rv >> 16) as usize) % ii;
                deck[ii] = deck[jj];
                deck[jj] = ii as u16;
                ii += 1;
                continue;
            }
            if rem == 1 {
                let jj = ((rv & 0xffff) as usize) % ii;
                deck[ii] = deck[jj];
                deck[jj] = ii as u16;
            }
            return;
        }
    }
}

fn floor_square_root16(x: u32) -> u32 {
    let nonzero_bits = if x < 0x100 { 6 } else { 31 - x.leading_zeros() };
    let table_shift = (nonzero_bits - 6) & 0xfe;
    let result_shift = (15 - nonzero_bits) / 2;
    let mut r = (SQUARE_ROOT_TABLE[(x >> table_shift) as usize] as u32) >> result_shift;
    if r * r > x {
        r -= 1;
    }
    r
}

/// Smallest prime >= n (`NextPrime16`). Returns 0 for n > 65521.
pub fn next_prime16(n0: u32) -> u32 {
    let mut n = n0;
    match n {
        0 | 1 => return 1,
        2 => return 2,
        3 => return 3,
        4 | 5 => return 5,
        6 | 7 => return 7,
        _ => {}
    }
    if n > 65521 {
        return 0;
    }
    let mut offset = (n as usize) % SIEVE_SIZE;
    let mut next = SIEVE_TABLE[offset] as u32;
    offset += next as usize + 1;
    n += next;
    let mut p_max = floor_square_root16(n);
    let mut p_max2 = p_max * p_max;
    'try_next: loop {
        for &p in PRIMES_UNDER_256_FROM_11.iter() {
            let p = p as u32;
            if p > p_max {
                return n;
            }
            if n % p == 0 {
                if offset >= SIEVE_SIZE {
                    offset -= SIEVE_SIZE;
                }
                next = SIEVE_TABLE[offset] as u32;
                offset += next as usize + 1;
                n += next + 1;
                if p_max2 < n {
                    p_max += 1;
                    p_max2 = p_max * p_max;
                }
                continue 'try_next;
            }
        }
        return n;
    }
}

fn linear_interpolate(n0: i64, n1: i64, c0: i64, c1: i64, n: i64) -> u16 {
    let numerator = (n - n0) * (c1 - c0);
    let denominator = n1 - n0;
    (c0 + numerator / denominator) as u16
}

/// Number of dense rows for block count `n` (`GetDenseCount`).
pub fn get_dense_count(n: usize) -> u16 {
    let (low, high): ((i64, i64), (i64, i64));
    if n < TINY_TABLE_COUNT + SMALL_TABLE_COUNT {
        if n < TINY_TABLE_COUNT {
            return TINY_DENSE_COUNTS[n] as u16;
        } else if n <= 500 {
            low = (64, 26);
            high = (500, 35);
        } else if n <= 1000 {
            low = (500, 35);
            high = (1000, 48);
        } else {
            low = (1000, 48);
            high = (2048, 62);
        }
    } else {
        let mut lo = 0usize;
        let mut hi = DENSE_POINTS.len() - 1;
        loop {
            let mid = (hi + lo) / 2;
            if mid == lo {
                break;
            }
            if n as i64 > DENSE_POINTS[mid].0 as i64 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let (a, b) = (DENSE_POINTS[lo], DENSE_POINTS[lo + 1]);
        low = (a.0 as i64, a.1 as i64);
        high = (b.0 as i64, b.1 as i64);
    }
    let mut dense = linear_interpolate(low.0, high.0, low.1, high.1, n as i64);
    match dense % 4 {
        0 => dense += 2,
        1 => dense += 1,
        2 => {}
        _ => dense += 3,
    }
    dense
}

/// Dense-row seed for block count `n` and dense count (`GetDenseSeed`).
pub fn get_dense_seed(n: usize, dense_count: u16) -> u32 {
    if n < TINY_TABLE_COUNT {
        TINY_DENSE_SEEDS[n] as u32
    } else if n < TINY_TABLE_COUNT + SMALL_TABLE_COUNT {
        SMALL_DENSE_SEEDS[n - TINY_TABLE_COUNT] as u32
    } else {
        DENSE_SEEDS[dense_count as usize / 4] as u32
    }
}

/// Peel seed for block count `n` (`GetPeelSeed`).
pub fn get_peel_seed(n: usize) -> u32 {
    if n < TINY_TABLE_COUNT + SMALL_TABLE_COUNT {
        SMALL_PEEL_SEEDS[n] as u32
    } else {
        PEEL_SEEDS[n % PEEL_SEED_SUBDIVISIONS] as u32
    }
}

const P1: u32 = 0x01ff_ffff; // (uint32_t)((1. / 128) * 0xffffffff)
const P2: u32 = PEEL_COUNT_DISTRIBUTION[1];
const P3: u32 = PEEL_COUNT_DISTRIBUTION[2];

fn generate_peel_row_weight(mut rv: u32, block_count: u32) -> u32 {
    if block_count <= 2048 {
        if rv < P1 {
            return 1;
        }
        rv -= P1;
    }
    if rv <= P2 {
        return 2;
    }
    if rv <= P3 {
        return 3;
    }
    let mut weight = 3usize;
    loop {
        let d = PEEL_COUNT_DISTRIBUTION[weight];
        weight += 1;
        if rv <= d {
            break;
        }
    }
    weight as u32
}

/// Per-row generator parameters (`PeelRowParameters`).
pub struct PeelRowParams {
    pub peel_count: u32,
    pub peel_first: u32,
    pub peel_add: u32,
    pub mix_first: u32,
    pub mix_add: u32,
}

impl PeelRowParams {
    pub fn new(row_seed: u32, p_seed: u32, peel_column_count: u32, mix_column_count: u32) -> Self {
        let mut prng = Pcg::seed(row_seed as u64, p_seed as u64);
        let weight = generate_peel_row_weight(prng.next(), peel_column_count);
        let max_weight = peel_column_count / 2;
        let peel_count = weight.min(max_weight);
        let rv_peel = prng.next();
        let peel_add = ((rv_peel & 0xffff) % (peel_column_count - 1)) + 1;
        let peel_first = ((rv_peel >> 16) & 0xffff) % peel_column_count;
        let rv_mix = prng.next();
        let mix_add = ((rv_mix & 0xffff) % (mix_column_count - 1)) + 1;
        let mix_first = ((rv_mix >> 16) & 0xffff) % mix_column_count;
        PeelRowParams { peel_count, peel_first, peel_add, mix_first, mix_add }
    }

    /// Peel columns in iteration order (`PeelRowIterator`); duplicates are kept.
    pub fn peel_columns(&self, column_count: u32, next_prime: u32) -> Vec<u32> {
        let mut out = Vec::with_capacity(self.peel_count as usize);
        let mut x = self.peel_first;
        out.push(x);
        for _ in 1..self.peel_count {
            iterate_next_column(&mut x, column_count, next_prime, self.peel_add);
            out.push(x);
        }
        out
    }

    /// Three mix columns (`RowMixIterator`).
    pub fn mix_columns(&self, column_count: u32, next_prime: u32) -> [u32; 3] {
        let mut x = self.mix_first;
        let c0 = x;
        iterate_next_column(&mut x, column_count, next_prime, self.mix_add);
        let c1 = x;
        iterate_next_column(&mut x, column_count, next_prime, self.mix_add);
        [c0, c1, x]
    }
}

fn iterate_next_column(x: &mut u32, b: u32, p: u32, a: u32) {
    *x = (*x + a) % p;
    if *x >= b {
        let distance_to_p = p - *x;
        if a >= distance_to_p {
            *x = a - distance_to_p;
        } else {
            *x = ((((a as u64) << 16) - distance_to_p as u64) % a as u64) as u32;
        }
    }
}

/// Adds the invertible GF(2) matrix for `n` dense rows at bit `offset` (`AddInvertibleGF2Matrix`).
/// `matrix` holds rows of `pitch_words` u64 words each.
pub fn add_invertible_gf2_matrix(matrix: &mut [u64], offset: usize, pitch: usize, n: usize) {
    if n >= 512 {
        for ii in 0..n {
            let row = ii * pitch;
            let column_i = offset + ii;
            matrix[row + (column_i >> 6)] ^= 1u64 << (column_i & 63);
            if ii + 1 < n {
                let column_j = column_i + 1;
                matrix[row + (column_j >> 6)] ^= 1u64 << (column_j & 63);
            }
        }
        return;
    }
    let seed = INVERTIBLE_MATRIX_SEEDS[n] as u64;
    let mut prng = Pcg::seed(seed, 0);
    let shift = offset & 63;
    for row_i in 0..n {
        let mut dest = (offset >> 6) + row_i * pitch;
        let mut target = n;
        let word0 = prng.next64();
        let mut temp0 = word0;
        let mut written0 = 64 - shift;
        if target < 64 {
            temp0 &= (1u64 << target) - 1;
            if written0 > target {
                written0 = target;
            }
        }
        matrix[dest] ^= temp0 << shift;
        dest += 1;
        target -= written0;
        if target == 0 {
            continue;
        }
        let mut prev = word0;
        loop {
            let mut temp = 0u64;
            if shift != 0 {
                temp = prev >> (64 - shift);
            }
            let mut word = 0u64;
            if target > shift {
                word = prng.next64();
                temp |= word << shift;
            }
            if target < 64 {
                temp &= (1u64 << target) - 1;
            }
            matrix[dest] ^= temp;
            if target <= 64 {
                break;
            }
            target -= 64;
            dest += 1;
            prev = word;
        }
    }
}
