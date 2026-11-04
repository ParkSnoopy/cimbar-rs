//! Reed-Solomon over GF(2^8), mirroring libcorrect's `correct_reed_solomon` as used by
//! `src/lib/encoder/ReedSolomon.h`: primitive polynomial 0x187, first consecutive root 1,
//! generator root gap 1. Systematic: message bytes first, then `parity` check bytes,
//! highest-order coefficient first.

const PRIM_POLY: u16 = 0x187;

/// GF(2^8) log/exp tables, built once per codec.
struct Gf {
    exp: [u8; 512],
    log: [u8; 256],
}

impl Gf {
    fn new() -> Self {
        let mut exp = [0u8; 512];
        let mut log = [0u8; 256];
        let mut x: u16 = 1;
        for i in 0..255 {
            exp[i] = x as u8;
            log[x as usize] = i as u8;
            x <<= 1;
            if x > 255 {
                x ^= PRIM_POLY;
            }
        }
        for i in 255..512 {
            exp[i] = exp[i - 255];
        }
        Gf { exp, log }
    }

    #[inline]
    fn mul(&self, a: u8, b: u8) -> u8 {
        if a == 0 || b == 0 {
            return 0;
        }
        self.exp[self.log[a as usize] as usize + self.log[b as usize] as usize]
    }

    #[inline]
    fn div(&self, a: u8, b: u8) -> u8 {
        if a == 0 || b == 0 {
            return 0;
        }
        self.exp[255 + self.log[a as usize] as usize - self.log[b as usize] as usize]
    }

    #[inline]
    fn pow_alpha(&self, p: usize) -> u8 {
        self.exp[p % 255]
    }
}

/// Reed-Solomon codec with `parity` check bytes. `parity` must be in 1..=254.
pub struct ReedSolomon {
    parity: usize,
    gf: Gf,
    /// Generator polynomial taps g_{parity-1} .. g_0 (monic leading term omitted).
    gen_taps: Vec<u8>,
}

impl ReedSolomon {
    // libcorrect: correct_reed_solomon_create(prim, 1, 1, num_roots)
    pub fn new(parity: usize) -> Self {
        assert!((1..=254).contains(&parity), "parity out of range");
        let gf = Gf::new();
        // g(x) = prod_{i=1..=parity} (x + alpha^i), built lowest-order first.
        let mut g = vec![1u8];
        for i in 1..=parity {
            let root = gf.pow_alpha(i);
            let mut next = vec![0u8; g.len() + 1];
            for (j, &c) in g.iter().enumerate() {
                next[j + 1] ^= c;
                next[j] ^= gf.mul(c, root);
            }
            g = next;
        }
        let gen_taps = (0..parity).rev().map(|k| g[k]).collect();
        ReedSolomon { parity, gf, gen_taps }
    }

    pub fn parity(&self) -> usize {
        self.parity
    }

    /// Returns `msg ++ parity bytes` (`msg.len() + parity` bytes, as `ReedSolomon::encode`
    /// writes them in C++).
    // libcorrect: correct_reed_solomon_encode
    pub fn encode(&self, msg: &[u8]) -> Vec<u8> {
        let p = self.parity;
        let mut reg = vec![0u8; p];
        for &m in msg {
            let fb = m ^ reg[0];
            reg.copy_within(1.., 0);
            reg[p - 1] = 0;
            if fb != 0 {
                for (r, &g) in reg.iter_mut().zip(self.gen_taps.iter()) {
                    *r ^= self.gf.mul(g, fb);
                }
            }
        }
        let mut out = Vec::with_capacity(msg.len() + p);
        out.extend_from_slice(msg);
        out.extend_from_slice(&reg);
        out
    }

    /// Syndromes S_j = r(alpha^(j+1)) for j in 0..parity, `codeword` highest-order first.
    fn syndromes(&self, codeword: &[u8]) -> Vec<u8> {
        (0..self.parity)
            .map(|j| {
                let root = self.gf.pow_alpha(j + 1);
                codeword.iter().fold(0u8, |acc, &c| self.gf.mul(acc, root) ^ c)
            })
            .collect()
    }

    /// Corrects up to `parity / 2` byte errors in `codeword` (message ++ parity, the length
    /// passed to `encode`). Returns the message bytes, or `None` if uncorrectable.
    // libcorrect: correct_reed_solomon_decode
    pub fn decode(&self, codeword: &[u8]) -> Option<Vec<u8>> {
        let n = codeword.len();
        if n <= self.parity || n > 255 {
            return None;
        }
        let msg_len = n - self.parity;
        let mut word = codeword.to_vec();
        let synd = self.syndromes(&word);
        if synd.iter().all(|&s| s == 0) {
            word.truncate(msg_len);
            return Some(word);
        }

        // Berlekamp-Massey: error locator Lambda(x), lowest-order first.
        let t = self.parity;
        let mut lambda = vec![0u8; t + 1];
        let mut prev = vec![0u8; t + 1];
        lambda[0] = 1;
        prev[0] = 1;
        let mut l = 0usize;
        let mut m = 1usize;
        let mut b = 1u8;
        for k in 0..t {
            let mut d = synd[k];
            for i in 1..=l {
                d ^= self.gf.mul(lambda[i], synd[k - i]);
            }
            if d == 0 {
                m += 1;
                continue;
            }
            let coef = self.gf.div(d, b);
            let old = lambda.clone();
            for i in 0..=t - m {
                lambda[i + m] ^= self.gf.mul(coef, prev[i]);
            }
            if 2 * l <= k {
                l = k + 1 - l;
                prev = old;
                b = d;
                m = 1;
            } else {
                m += 1;
            }
        }
        if l == 0 || 2 * l > t {
            return None;
        }
        let deg = lambda.iter().rposition(|&c| c != 0).unwrap_or(0);
        if deg != l {
            return None;
        }

        // Chien search: position i (0-based, highest-order first) has power p = n-1-i,
        // and an error there is a root of Lambda at alpha^{-p}.
        let mut locs: Vec<usize> = Vec::new();
        for i in 0..n {
            let p = n - 1 - i;
            let x = self.gf.pow_alpha((255 - p % 255) % 255);
            let mut acc = 0u8;
            let mut xp = 1u8;
            for &c in lambda.iter().take(deg + 1) {
                acc ^= self.gf.mul(c, xp);
                xp = self.gf.mul(xp, x);
            }
            if acc == 0 {
                locs.push(i);
            }
        }
        if locs.len() != deg {
            return None;
        }

        // Error evaluator Omega(x) = S(x) * Lambda(x) mod x^t, with S(x) = sum S_j x^j.
        let mut omega = vec![0u8; t];
        for (i, &li) in lambda.iter().enumerate().take(deg + 1) {
            for (j, &sj) in synd.iter().enumerate() {
                if i + j < t {
                    omega[i + j] ^= self.gf.mul(li, sj);
                }
            }
        }

        // Forney with fcr = 1 (X^(1-fcr) = 1): e = Omega(X^-1) / Lambda'(X^-1).
        for &i in &locs {
            let p = n - 1 - i;
            let xinv = self.gf.pow_alpha((255 - p % 255) % 255);
            let mut om = 0u8;
            let mut xp = 1u8;
            for &c in omega.iter() {
                om ^= self.gf.mul(c, xp);
                xp = self.gf.mul(xp, xinv);
            }
            // Formal derivative in characteristic 2 keeps odd-order terms only.
            let x2 = self.gf.mul(xinv, xinv);
            let mut der = 0u8;
            let mut xp = 1u8;
            for k in (1..=deg).step_by(2) {
                der ^= self.gf.mul(lambda[k], xp);
                xp = self.gf.mul(xp, x2);
            }
            if der == 0 {
                return None;
            }
            word[i] ^= self.gf.div(om, der);
        }

        // A real correction leaves zero syndromes; otherwise the block was uncorrectable.
        if self.syndromes(&word).iter().any(|&s| s != 0) {
            return None;
        }
        word.truncate(msg_len);
        Some(word)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcg(seed: &mut u32) -> u8 {
        *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (*seed >> 24) as u8
    }

    #[test]
    fn roundtrip_clean_and_with_errors() {
        for &(parity, block) in &[(30usize, 155usize), (36, 179), (33, 168), (40, 216), (35, 182)] {
            let rs = ReedSolomon::new(parity);
            let mut seed = 7u32;
            let msg: Vec<u8> = (0..block - parity).map(|_| lcg(&mut seed)).collect();
            let enc = rs.encode(&msg);
            assert_eq!(enc.len(), block);
            assert_eq!(rs.decode(&enc).as_deref(), Some(&msg[..]));

            // parity/2 byte errors at distinct positions
            let mut bad = enc.clone();
            for k in 0..parity / 2 {
                let pos = (k * 37 + 11) % block;
                bad[pos] ^= lcg(&mut seed) | 1;
            }
            assert_eq!(rs.decode(&bad).as_deref(), Some(&msg[..]), "parity {parity}");
        }
    }

    #[test]
    fn short_block_roundtrip() {
        let rs = ReedSolomon::new(30);
        let msg = b"hello cimbar".to_vec();
        let mut enc = rs.encode(&msg);
        enc[3] ^= 0x55;
        assert_eq!(rs.decode(&enc).as_deref(), Some(&msg[..]));
    }
}
