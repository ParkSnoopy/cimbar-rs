//! Port of extractor/EdgeScanState.h: two-transition run-length state machine. It reports the length of
//! the first active run after an inactive one, which is how edges are located.

use std::collections::VecDeque;

pub const NOOP: i32 = -1;

pub struct EdgeScanState {
    state: i32,
    tally: VecDeque<i32>,
}

impl Default for EdgeScanState {
    fn default() -> Self {
        Self { state: 0, tally: VecDeque::from([0]) }
    }
}

impl EdgeScanState {
    pub fn process(&mut self, active: bool) -> i32 {
        let is_transition = (self.state == 0 && active) || (self.state == 1 && !active);
        if is_transition {
            self.state += 1;
            self.tally.push_back(0);
            *self.tally.back_mut().unwrap() += 1;
            if self.state == 2 {
                let res = self.tally[1];
                self.pop_state();
                return res;
            }
            return NOOP;
        }
        if self.state == 1 && active {
            *self.tally.back_mut().unwrap() += 1;
        }
        if self.state == 0 && !active {
            *self.tally.back_mut().unwrap() += 1;
        }
        NOOP
    }

    fn pop_state(&mut self) {
        self.state -= 2;
        self.tally.pop_front();
        self.tally.pop_front();
    }
}
