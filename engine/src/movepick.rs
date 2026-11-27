use crate::{board::Board, history::Histories, movegen, see::see_ge, types::*};
use std::mem::MaybeUninit;
#[derive(Copy, Clone)]
struct Scored {
    mv: Move,
    score: i32,
}
pub struct Picker {
    tt: Move,
    killer: Move,
    stage: u8,
    good: [MaybeUninit<Scored>; 256],
    ng: usize,
    quiets: [MaybeUninit<Scored>; 256],
    nq: usize,
    bad: [MaybeUninit<Scored>; 256],
    nb: usize,
    threats: Option<u64>,
    noisy_only: bool,
}
#[inline(always)]
fn take(list: &mut [MaybeUninit<Scored>; 256], len: &mut usize) -> Option<Move> {
    if *len == 0 {
        return None;
    }
    // SAFETY: entries [0, len) are always initialized before use.
    unsafe {
        let mut best = 0;
        let mut best_score = list[0].assume_init_ref().score;
        for i in 1..*len {
            let sc = list[i].assume_init_ref().score;
            if sc > best_score {
                best = i;
                best_score = sc;
            }
        }
        let m = list[best].assume_init_ref().mv;
        *len -= 1;
        list[best] = list[*len];
        Some(m)
    }
}
impl Picker {
    pub fn new(b: &Board, tt: Move, killer: Move, noisy_only: bool) -> Self {
        let tt = if b.is_pseudo_legal(tt) && (!noisy_only || tt.noisy() || b.checkers != 0) {
            tt
        } else {
            Move::NULL
        };
        Self {
            tt,
            killer,
            stage: 0,
            good: [MaybeUninit::uninit(); 256],
            ng: 0,
            quiets: [MaybeUninit::uninit(); 256],
            nq: 0,
            bad: [MaybeUninit::uninit(); 256],
            nb: 0,
            threats: None,
            noisy_only,
        }
    }
    pub fn set_threats(&mut self, threats: u64) {
        self.threats = Some(threats);
    }
    pub fn next(&mut self, b: &Board, h: &Histories, prev: [usize; 3]) -> Option<Move> {
        loop {
            match self.stage {
                0 => {
                    self.stage = 1;
                    if self.tt != Move::NULL {
                        return Some(self.tt);
                    }
                }
                1 => {
                    for m in movegen::generate::<true, false>(b).iter() {
                        if m == self.tt {
                            continue;
                        }
                        let victim = if m.flag() == 5 {
                            PAWN
                        } else if b.mailbox[m.to()] < NONE {
                            b.mailbox[m.to()] as usize % 6
                        } else {
                            PAWN
                        };
                        let score = VALUES[victim] * 16
                            + h.capture(b, m)
                            + if m.promotion() == Some(QUEEN) {
                                10000
                            } else {
                                0
                            };
                        let x = Scored { mv: m, score };
                        if see_ge(b, m, -score / 32) {
                            self.good[self.ng] = MaybeUninit::new(x);
                            self.ng += 1
                        } else {
                            self.bad[self.nb] = MaybeUninit::new(x);
                            self.nb += 1
                        }
                    }
                    self.stage = 2;
                }
                2 => {
                    if let Some(m) = take(&mut self.good, &mut self.ng) {
                        return Some(m);
                    }
                    self.stage = 3;
                }
                3 => {
                    self.stage = 4;
                    if !self.noisy_only
                        && self.killer != self.tt
                        && self.killer != Move::NULL
                        && !self.killer.noisy()
                        && b.is_pseudo_legal(self.killer)
                    {
                        return Some(self.killer);
                    }
                }
                4 => {
                    self.stage = 5;
                    if !self.noisy_only || b.checkers != 0 {
                        let threats = *self.threats.get_or_insert_with(|| b.threats());
                        for m in movegen::generate::<false, true>(b).iter() {
                            if m == self.tt || m == self.killer && !self.noisy_only {
                                continue;
                            }
                            self.quiets[self.nq] = MaybeUninit::new(Scored {
                                mv: m,
                                score: h.quiet(b, m, threats, prev),
                            });
                            self.nq += 1
                        }
                    }
                }
                5 => {
                    if let Some(m) = take(&mut self.quiets, &mut self.nq) {
                        return Some(m);
                    }
                    self.stage = 6;
                }
                6 => {
                    if let Some(m) = take(&mut self.bad, &mut self.nb) {
                        return Some(m);
                    }
                    self.stage = 7;
                }
                _ => return None,
            }
        }
    }
}
