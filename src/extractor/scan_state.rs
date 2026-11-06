//! Port of extractor/ScanState.h: six-transition run-length state machine used to find finder-pattern ratios.
//! `process` takes one active/inactive sample and returns the total size of a matched 1:1:N:1:1 run, or `NOOP`.

use std::collections::VecDeque;

pub const NOOP: i32 = -1;

/// Allowed (min, max) ratio of the centre run to each of the five runs, indexed 1..=5 (index 0 unused).
pub type LimitList = [(f32, f32); 6];

pub struct ScanState {
    state: i32,
    tally: VecDeque<i32>,
    limits: LimitList,
}

impl ScanState {
    fn new(limits: LimitList) -> Self {
        Self { state: 0, tally: VecDeque::from([0]), limits }
    }

    /// C++ `ScanState_114`: 1:1:4:1:1-ish (outer ratios 3..6).
    pub fn new_114() -> Self {
        Self::new([(0.0, 0.0), (3.0, 6.0), (3.0, 6.0), (0.0, 0.0), (3.0, 6.0), (3.0, 6.0)])
    }

    /// C++ `ScanState_122`: 1:2:2:2:1-ish ratios.
    pub fn new_122() -> Self {
        Self::new([(0.0, 0.0), (1.0, 3.0), (0.5, 1.5), (0.0, 0.0), (0.5, 1.5), (1.0, 3.0)])
    }

    pub fn process(&mut self, active: bool) -> i32 {
        let even = matches!(self.state, 0 | 2 | 4);
        let odd = matches!(self.state, 1 | 3 | 5);
        if (even && active) || (odd && !active) {
            self.state += 1;
            self.tally.push_back(1);
            if self.state == 6 {
                let res = self.evaluate();
                self.pop_state();
                return res;
            }
            return NOOP;
        }
        if odd && active {
            *self.tally.back_mut().unwrap() += 1;
        }
        if !active && (self.state == 2 || self.state == 4) {
            *self.tally.back_mut().unwrap() += 1;
        }
        NOOP
    }

    fn pop_state(&mut self) {
        self.state -= 2;
        self.tally.pop_front();
        self.tally.pop_front();
    }

    fn evaluate(&self) -> i32 {
        if self.state != 6 {
            return NOOP;
        }
        for i in 1..=5 {
            if self.tally[i] == 0 {
                return NOOP;
            }
        }
        let center = self.tally[3] as f32;
        for i in 1..=5 {
            if i == 3 {
                continue;
            }
            let ratio_min = center / (self.tally[i] + 1) as f32;
            let ratio_max = center / (self.tally[i] - 1).max(1) as f32;
            if ratio_max < self.limits[i].0 || ratio_min > self.limits[i].1 {
                return NOOP;
            }
        }
        (1..=5).map(|i| self.tally[i]).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ScanStateTest/testScan: runs (value, length) that the C++ test feeds, ending in a 24-sample match
    #[test]
    fn finds_114_match_like_cpp() {
        let runs = [(false, 6), (true, 1), (false, 1), (true, 1), (false, 2), (true, 3), (false, 3), (true, 12), (false, 3), (true, 3), (false, 1)];
        let mut st = ScanState::new_114();
        let mut hits = Vec::new();
        let mut k = 0;
        for (active, n) in runs {
            for _ in 0..n {
                let r = st.process(active);
                if r != NOOP {
                    hits.push((k, r));
                }
                k += 1;
            }
        }
        assert_eq!(hits, vec![(k - 1, 24)]);
    }
}
