//! Wirehair encoder and decoder.
//!
//! Model (equivalent to the C++ peel + Gaussian elimination, reached by solving the
//! constraint system directly). Unknowns `x` are the `n + mix` intermediate blocks.
//! Each received/encoded row `i` gives `sum(x[peel cols]) ^ sum(x[n + mix cols]) = data_i`.
//! The dense rows and heavy rows give `= 0` constraints. Packet `id` is its row's left side.

use std::collections::HashSet;

use super::tables::HEAVY_MATRIX;
use super::tools::{
    add_invertible_gf2_matrix, get_dense_count, get_dense_seed, get_peel_seed, next_prime16,
    shuffle_deck16, Pcg, PeelRowParams, GF, HEAVY_COLS, HEAVY_ROWS, MAX_EXTRA_ROWS, MAX_N, MIN_N,
};

/// Error codes, mirroring `WirehairResult` (`Success` is `Ok`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidInput,
    BadInputSmallN,
    BadInputLargeN,
    BadPeelSeed,
    NeedMore,
    ExtraInsufficient,
}

/// Matrix parameters derived from message size and block size (`ChooseMatrix`).
struct Params {
    n: usize,
    block_bytes: usize,
    dense: usize,
    mix: usize,
    d_seed: u32,
    p_seed: u32,
    n_prime: u32,
    mix_prime: u32,
}

impl Params {
    fn new(message_bytes: u64, block_bytes: usize) -> Result<Params, Error> {
        if message_bytes < 1 || block_bytes < 1 {
            return Err(Error::InvalidInput);
        }
        let n = message_bytes.div_ceil(block_bytes as u64) as usize;
        if n < MIN_N {
            return Err(Error::BadInputSmallN);
        }
        if n > MAX_N {
            return Err(Error::BadInputLargeN);
        }
        let dense = get_dense_count(n) as usize;
        Ok(Params {
            n,
            block_bytes,
            dense,
            mix: dense + HEAVY_ROWS,
            d_seed: get_dense_seed(n, dense as u16),
            p_seed: get_peel_seed(n),
            n_prime: next_prime16(n as u32),
            mix_prime: next_prime16((dense + HEAVY_ROWS) as u32),
        })
    }

    /// Number of unknowns: `n` peel blocks followed by `mix` mix blocks.
    fn unknowns(&self) -> usize {
        self.n + self.mix
    }

    /// Left side of row `id` as a coefficient vector over the unknowns.
    fn row_coefs(&self, id: u32) -> Vec<u8> {
        let pr = PeelRowParams::new(id, self.p_seed, self.n as u32, self.mix as u32);
        let mut row = vec![0u8; self.unknowns()];
        for c in pr.peel_columns(self.n as u32, self.n_prime) {
            row[c as usize] ^= 1;
        }
        for m in pr.mix_columns(self.mix as u32, self.mix_prime) {
            row[self.n + m as usize] ^= 1;
        }
        row
    }

    /// Dense rows (`MultiplyDenseRows` plus `AddInvertibleGF2Matrix`) and heavy rows.
    /// All right-hand sides are zero.
    fn constraint_rows(&self) -> Vec<Vec<u8>> {
        let (n, d, mix) = (self.n, self.dense, self.mix);
        let mut rows = vec![vec![0u8; self.unknowns()]; d + HEAVY_ROWS];
        let mut prng = Pcg::seed(self.d_seed as u64, 0);
        let mut cs = 0usize;
        let mut rowdeck = vec![0u16; d];
        let mut bits = vec![0u16; d];
        while cs < n {
            let max_x = d.min(n - cs);
            shuffle_deck16(&mut prng, &mut rowdeck, d);
            shuffle_deck16(&mut prng, &mut bits, d);
            let set_count = d.div_ceil(2);
            let mut temp = vec![0u8; n];
            for &b in &bits[..set_count] {
                if (b as usize) < max_x {
                    temp[cs + b as usize] ^= 1;
                }
            }
            xor_into(&mut rows[rowdeck[0] as usize], &temp);

            let loop_count = d >> 1;
            shuffle_deck16(&mut prng, &mut bits, d);
            let mut pos = 1usize;
            for ii in 0..loop_count {
                toggle_pair(&mut temp, cs, max_x, bits[ii], bits[set_count + ii]);
                xor_into(&mut rows[rowdeck[pos] as usize], &temp);
                pos += 1;
            }

            shuffle_deck16(&mut prng, &mut bits, d);
            let second_loop_count = loop_count - 1 + (d & 1);
            for ii in 0..second_loop_count {
                toggle_pair(&mut temp, cs, max_x, bits[ii], bits[set_count + ii]);
                xor_into(&mut rows[rowdeck[pos] as usize], &temp);
                pos += 1;
            }
            cs += d;
        }

        // Invertible GF(2) matrix over the first `d` mix unknowns (offset = defer count in C++).
        let pitch = d / 64 + 2;
        let mut matrix = vec![0u64; d * pitch];
        add_invertible_gf2_matrix(&mut matrix, 0, pitch, d);
        for k in 0..d {
            for j in 0..d {
                if (matrix[k * pitch + (j >> 6)] >> (j & 63)) & 1 == 1 {
                    rows[k][n + j] ^= 1;
                }
            }
        }

        // Heavy rows: GF(256) coefficients over the last `hc` mix unknowns.
        let hc = mix.min(HEAVY_COLS);
        for h in 0..HEAVY_ROWS {
            for col in 0..hc {
                rows[d + h][n + mix - hc + col] = HEAVY_MATRIX[h][col];
            }
        }
        rows
    }

    /// Full-width block of the unknown vector for the mix/peel sum of row `id`.
    fn sum_row(&self, id: u32, x: &[u8]) -> Vec<u8> {
        let b = self.block_bytes;
        let mut acc = vec![0u8; b];
        for (k, &c) in self.row_coefs(id).iter().enumerate() {
            if c != 0 {
                xor_into(&mut acc, &x[k * b..(k + 1) * b]);
            }
        }
        acc
    }
}

fn toggle_pair(temp: &mut [u8], cs: usize, max_x: usize, bit0: u16, bit1: u16) {
    for bit in [bit0, bit1] {
        if (bit as usize) < max_x {
            temp[cs + bit as usize] ^= 1;
        }
    }
}

fn xor_into(dst: &mut [u8], src: &[u8]) {
    for (d, s) in dst.iter_mut().zip(src) {
        *d ^= s;
    }
}

/// Solves `coef * x = rhs` over GF(256) (Gauss-Jordan). Returns `x` as `unknowns * block`
/// bytes, or `None` when the unknowns are not all determined.
fn solve(unknowns: usize, block: usize, mut rows: Vec<(Vec<u8>, Vec<u8>)>) -> Option<Vec<u8>> {
    let mut pivot_row = vec![usize::MAX; unknowns];
    let mut cur = 0usize;
    for col in 0..unknowns {
        let found = (cur..rows.len()).find(|&r| rows[r].0[col] != 0)?;
        rows.swap(cur, found);
        let inv = GF.inv(rows[cur].0[col]);
        for v in rows[cur].0[col..].iter_mut() {
            *v = GF.mul(*v, inv);
        }
        for v in rows[cur].1.iter_mut() {
            *v = GF.mul(*v, inv);
        }
        let (pc, pr) = (rows[cur].0.clone(), rows[cur].1.clone());
        for (r, row) in rows.iter_mut().enumerate() {
            if r == cur || row.0[col] == 0 {
                continue;
            }
            let f = row.0[col];
            for k in col..unknowns {
                row.0[k] ^= GF.mul(f, pc[k]);
            }
            for (d, s) in row.1.iter_mut().zip(&pr) {
                *d ^= GF.mul(f, *s);
            }
        }
        pivot_row[col] = cur;
        cur += 1;
    }
    let mut x = vec![0u8; unknowns * block];
    for (col, &r) in pivot_row.iter().enumerate() {
        x[col * block..(col + 1) * block].copy_from_slice(&rows[r].1);
    }
    Some(x)
}

/// Block `i` of `message`, zero-padded to `block` bytes.
fn padded_block(message: &[u8], i: usize, block: usize) -> Vec<u8> {
    let start = i * block;
    let end = (start + block).min(message.len());
    let mut out = vec![0u8; block];
    out[..end - start].copy_from_slice(&message[start..end]);
    out
}

/// Fountain encoder. Packets `< n` are the input blocks; packets `>= n` are repair blocks.
pub struct Encoder {
    p: Params,
    message: Vec<u8>,
    final_bytes: usize,
    x: Vec<u8>,
}

impl Encoder {
    pub fn new(message: &[u8], block_bytes: usize) -> Result<Encoder, Error> {
        let p = Params::new(message.len() as u64, block_bytes)?;
        let b = p.block_bytes;
        let mut eqs = Vec::with_capacity(p.n + p.mix);
        for i in 0..p.n {
            eqs.push((p.row_coefs(i as u32), padded_block(message, i, b)));
        }
        for c in p.constraint_rows() {
            eqs.push((c, vec![0u8; b]));
        }
        let x = solve(p.unknowns(), b, eqs).ok_or(Error::BadPeelSeed)?;
        Ok(Encoder {
            final_bytes: final_bytes(message.len(), b),
            message: message.to_vec(),
            p,
            x,
        })
    }

    pub fn block_count(&self) -> usize {
        self.p.n
    }

    /// Writes packet `block_id` into `out`. Returns the number of bytes written.
    pub fn encode(&self, block_id: u32, out: &mut [u8]) -> Result<usize, Error> {
        let n = self.p.n;
        let b = self.p.block_bytes;
        let copy_bytes = if (block_id as u16) == (n - 1) as u16 {
            self.final_bytes
        } else {
            b
        };
        if out.len() < copy_bytes {
            return Err(Error::InvalidInput);
        }
        if (block_id as usize) < n {
            let start = block_id as usize * b;
            out[..copy_bytes].copy_from_slice(&self.message[start..start + copy_bytes]);
        } else {
            let sum = self.p.sum_row(block_id, &self.x);
            out[..copy_bytes].copy_from_slice(&sum[..copy_bytes]);
        }
        Ok(copy_bytes)
    }
}

fn final_bytes(message_bytes: usize, block: usize) -> usize {
    match message_bytes % block {
        0 => block,
        r => r,
    }
}

/// Fountain decoder. Feed packets until `feed` returns `Ok`, then call `recover`.
pub struct Decoder {
    p: Params,
    message_bytes: usize,
    final_bytes: usize,
    rows: Vec<(u32, Vec<u8>)>,
    seen: HashSet<u32>,
    all_original: bool,
    /// `None` with `decoded` true means every original block arrived unchanged.
    x: Option<Vec<u8>>,
    decoded: bool,
}

impl Decoder {
    pub fn new(message_bytes: u64, block_bytes: usize) -> Result<Decoder, Error> {
        let p = Params::new(message_bytes, block_bytes)?;
        Ok(Decoder {
            message_bytes: message_bytes as usize,
            final_bytes: final_bytes(message_bytes as usize, block_bytes),
            p,
            rows: Vec::new(),
            seen: HashSet::new(),
            all_original: true,
            x: None,
            decoded: false,
        })
    }

    /// Adds packet `block_id`. Returns `Ok` once the message is decodable.
    pub fn feed(&mut self, block_id: u32, data: &[u8]) -> Result<(), Error> {
        let n = self.p.n;
        let b = self.p.block_bytes;
        let is_final = block_id as usize + 1 == n;
        if is_final {
            if data.len() < self.final_bytes {
                return Err(Error::InvalidInput);
            }
        } else if data.len() != b {
            return Err(Error::InvalidInput);
        }
        if self.decoded {
            return Ok(());
        }
        if block_id as usize >= n {
            self.all_original = false;
        }
        if !self.seen.insert(block_id) {
            return Err(Error::NeedMore);
        }
        let mut block = vec![0u8; b];
        let copy = if is_final { self.final_bytes } else { b };
        block[..copy].copy_from_slice(&data[..copy]);
        self.rows.push((block_id, block));

        if self.rows.len() < n {
            return Err(Error::NeedMore);
        }
        if self.all_original && self.rows.len() == n {
            self.decoded = true;
            return Ok(());
        }
        let mut eqs: Vec<(Vec<u8>, Vec<u8>)> = self
            .rows
            .iter()
            .map(|(id, blk)| (self.p.row_coefs(*id), blk.clone()))
            .collect();
        for c in self.p.constraint_rows() {
            eqs.push((c, vec![0u8; b]));
        }
        if let Some(x) = solve(self.p.unknowns(), b, eqs) {
            self.x = Some(x);
            self.decoded = true;
            return Ok(());
        }
        if self.rows.len() - n >= MAX_EXTRA_ROWS {
            Err(Error::ExtraInsufficient)
        } else {
            Err(Error::NeedMore)
        }
    }

    /// Writes the original message. `out` must be `message_bytes` long.
    pub fn recover(&self, out: &mut [u8]) -> Result<(), Error> {
        if out.len() != self.message_bytes {
            return Err(Error::InvalidInput);
        }
        if !self.decoded {
            return Err(Error::NeedMore);
        }
        let n = self.p.n;
        let b = self.p.block_bytes;
        for i in 0..n {
            let size = if i + 1 == n { self.final_bytes } else { b };
            let block = match &self.x {
                Some(x) => self.p.sum_row(i as u32, x),
                // all originals arrived: copy them as received
                None => self
                    .rows
                    .iter()
                    .find(|(id, _)| *id as usize == i)
                    .map(|(_, blk)| blk.clone())
                    .ok_or(Error::NeedMore)?,
            };
            out[i * b..i * b + size].copy_from_slice(&block[..size]);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(len: usize, seed: u32) -> Vec<u8> {
        let mut s = seed.wrapping_mul(2654435761).wrapping_add(12345);
        (0..len)
            .map(|_| {
                s = s.wrapping_mul(1664525).wrapping_add(1013904223);
                (s >> 24) as u8
            })
            .collect()
    }

    #[test]
    fn encode_then_decode_with_loss_and_repair() {
        for &(len, block) in &[(1000usize, 64usize), (300, 16), (5, 3)] {
            let msg = message(len, 1);
            let enc = Encoder::new(&msg, block).expect("encoder");
            let n = enc.block_count();
            let mut dec = Decoder::new(len as u64, block).expect("decoder");
            // drop the first two originals, feed repairs in a scrambled order
            let mut ids: Vec<u32> = (2..n as u32).collect();
            ids.extend((n as u32..n as u32 + 6).rev());
            let mut out = vec![0u8; block];
            let mut done = false;
            for id in ids {
                let sz = enc.encode(id, &mut out).expect("encode");
                if dec.feed(id, &out[..sz]).is_ok() {
                    done = true;
                    break;
                }
            }
            assert!(done, "len {len} block {block} not decoded");
            let mut got = vec![0u8; len];
            dec.recover(&mut got).expect("recover");
            assert_eq!(got, msg, "len {len} block {block}");
        }
    }

    // Golden vectors generated from the vendored C++ `wirehair_encode` / `wirehair_decode`
    // (see tests/data/wirehair/golden.txt for the format).
    const GOLDEN: &str = include_str!("../../tests/data/wirehair/golden.txt");

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len() / 2)
            .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).expect("hex"))
            .collect()
    }

    struct GoldenCase {
        msg_len: usize,
        block: usize,
        msg: Vec<u8>,
        pkts: Vec<(u32, Vec<u8>)>,
        rx: Vec<u32>,
    }

    fn golden_cases() -> Vec<GoldenCase> {
        let mut cases = Vec::new();
        let mut cur: Option<GoldenCase> = None;
        for line in GOLDEN.lines() {
            let mut it = line.split(' ');
            match it.next() {
                Some("case") => {
                    let msg_len = it.next().unwrap().parse().unwrap();
                    let block = it.next().unwrap().parse().unwrap();
                    cur = Some(GoldenCase { msg_len, block, msg: vec![], pkts: vec![], rx: vec![] });
                }
                Some("msg") => cur.as_mut().unwrap().msg = unhex(it.next().unwrap()),
                Some("pkt") => {
                    let id: u32 = it.next().unwrap().parse().unwrap();
                    let _len: usize = it.next().unwrap().parse().unwrap();
                    let c = cur.as_mut().unwrap();
                    c.pkts.push((id, unhex(it.next().unwrap_or(""))));
                }
                Some("rx") => {
                    cur.as_mut().unwrap().rx = it.map(|t| t.parse().unwrap()).collect();
                }
                Some("end") => cases.push(cur.take().unwrap()),
                _ => {}
            }
        }
        cases
    }

    #[test]
    fn encoder_matches_cpp_packets() {
        let cases = golden_cases();
        assert_eq!(cases.len(), 10);
        for c in &cases {
            let enc = Encoder::new(&c.msg, c.block).expect("encoder");
            for (id, want) in &c.pkts {
                let mut out = vec![0u8; c.block];
                let sz = enc.encode(*id, &mut out).expect("encode");
                assert_eq!(&out[..sz], &want[..], "len {} block {} id {id}", c.msg_len, c.block);
            }
        }
    }

    #[test]
    fn decoder_recovers_from_cpp_packets() {
        for c in &golden_cases() {
            let mut dec = Decoder::new(c.msg_len as u64, c.block).expect("decoder");
            let mut done = false;
            for id in &c.rx {
                let data = &c.pkts.iter().find(|(p, _)| p == id).expect("pkt").1;
                if dec.feed(*id, data).is_ok() {
                    done = true;
                    break;
                }
            }
            assert!(done, "len {} block {} not decoded", c.msg_len, c.block);
            let mut got = vec![0u8; c.msg_len];
            dec.recover(&mut got).expect("recover");
            assert_eq!(got, c.msg, "len {} block {}", c.msg_len, c.block);
        }
    }

    #[test]
    fn originals_are_identity() {
        let msg = message(100, 3);
        let enc = Encoder::new(&msg, 16).expect("encoder");
        let mut out = vec![0u8; 16];
        let sz = enc.encode(6, &mut out).expect("encode");
        assert_eq!(&out[..sz], &msg[96..100]);
    }
}
