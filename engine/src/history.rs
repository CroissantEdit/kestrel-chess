use crate::{board::Board, types::*};
pub const SENTINEL: usize = 768;
fn gravity(v: &mut i16, b: i32, limit: i32) {
    let b = b.clamp(-limit, limit);
    *v = (*v as i32 + b - *v as i32 * b.abs() / limit).clamp(-limit, limit) as i16;
}
pub struct Histories {
    butterfly: Vec<i16>,
    capture: Vec<i16>,
    continuation: Vec<i16>,
    pawn: Vec<i16>,
    nonpawn: [Vec<i16>; 2],
    cont_corr: Vec<i16>,
}
impl Histories {
    pub fn new() -> Self {
        Self {
            butterfly: vec![0; 2 * 4 * 4096],
            capture: vec![0; 12 * 64 * 6],
            continuation: vec![0; 769 * 768],
            pawn: vec![0; 2 * 16384],
            nonpawn: [vec![0; 2 * 16384], vec![0; 2 * 16384]],
            cont_corr: vec![0; 2 * 769],
        }
    }
    pub fn clear(&mut self) {
        self.butterfly.fill(0);
        self.capture.fill(0);
        self.continuation.fill(0);
        self.pawn.fill(0);
        for x in &mut self.nonpawn {
            x.fill(0)
        }
        self.cont_corr.fill(0);
    }
    fn bi(b: &Board, m: Move, threat: u64) -> usize {
        let f = usize::from(threat & (1 << m.from()) != 0);
        let t = usize::from(threat & (1 << m.to()) != 0);
        ((b.stm * 4 + f * 2 + t) * 64 + m.from()) * 64 + m.to()
    }
    pub fn key(b: &Board, m: Move) -> usize {
        if m == Move::NULL {
            SENTINEL
        } else {
            b.mailbox[m.from()] as usize * 64 + m.to()
        }
    }
    fn ci(b: &Board, m: Move) -> usize {
        let victim = if m.flag() == 5 {
            PAWN
        } else if b.mailbox[m.to()] != NONE {
            b.mailbox[m.to()] as usize % 6
        } else {
            PAWN
        };
        (b.mailbox[m.from()] as usize * 64 + m.to()) * 6 + victim
    }
    pub fn quiet(&self, b: &Board, m: Move, threat: u64, prev: [usize; 3]) -> i32 {
        let key = Self::key(b, m);
        let mut v = self.butterfly[Self::bi(b, m, threat)] as i32;
        for (i, p) in prev.into_iter().enumerate() {
            v += self.continuation[p * 768 + key] as i32 / if i == 2 { 2 } else { 1 }
        }
        v
    }
    pub fn capture(&self, b: &Board, m: Move) -> i32 {
        self.capture[Self::ci(b, m)] as i32
    }
    pub fn update(&mut self, b: &Board, m: Move, threat: u64, prev: [usize; 3], bonus: i32) {
        if m.noisy() {
            gravity(&mut self.capture[Self::ci(b, m)], bonus, 16384)
        } else {
            gravity(&mut self.butterfly[Self::bi(b, m, threat)], bonus, 16384);
            let key = Self::key(b, m);
            for p in prev {
                if p != SENTINEL {
                    gravity(&mut self.continuation[p * 768 + key], bonus, 16384)
                }
            }
        }
    }
    pub fn corrected(&self, b: &Board, raw: i32, prev: usize) -> i32 {
        let i = b.stm * 16384;
        let sum = self.pawn[i + (b.pawn_hash as usize & 16383)] as i32 * 2
            + self.nonpawn[0][i + (b.nonpawn_hash[0] as usize & 16383)] as i32
            + self.nonpawn[1][i + (b.nonpawn_hash[1] as usize & 16383)] as i32
            + self.cont_corr[b.stm * 769 + prev] as i32;
        raw + sum / 32
    }
    pub fn correction_update(&mut self, b: &Board, prev: usize, error: i32, depth: i32) {
        let bonus = (error * depth / 8).clamp(-256, 256);
        let i = b.stm * 16384;
        gravity(
            &mut self.pawn[i + (b.pawn_hash as usize & 16383)],
            bonus,
            1024,
        );
        for c in 0..2 {
            gravity(
                &mut self.nonpawn[c][i + (b.nonpawn_hash[c] as usize & 16383)],
                bonus,
                1024,
            )
        }
        if prev != SENTINEL {
            gravity(&mut self.cont_corr[b.stm * 769 + prev], bonus, 1024)
        }
    }
}
