use crate::{board::Board, types::*};
pub fn see_ge(b: &Board, m: Move, threshold: i32) -> bool {
    if m.flag() == 2 || m.flag() == 3 {
        return threshold <= 0;
    }
    let to = m.to();
    let pc = b.mailbox[m.from()] as usize % 6;
    let captured = if m.flag() == 5 {
        100
    } else if b.mailbox[to] != NONE {
        VALUES[b.mailbox[to] as usize % 6]
    } else {
        0
    };
    let mut gain = captured + m.promotion().map_or(0, |p| VALUES[p] - 100) - threshold;
    if gain < 0 {
        return false;
    }
    gain = VALUES[m.promotion().unwrap_or(pc)] - gain;
    if gain <= 0 {
        return true;
    }
    let mut occ = b.occ() & !(1 << m.from());
    if m.flag() == 5 {
        occ &= !(1 << (to ^ 8))
    }
    let mut side = b.stm ^ 1;
    let mut result = true;
    loop {
        let attackers = b.attackers(to, occ) & b.colors[side] & occ;
        if attackers == 0 {
            break;
        }
        let mut p = 0;
        while p < 6 && attackers & b.pieces[p] == 0 {
            p += 1
        }
        let sq = (attackers & b.pieces[p]).trailing_zeros() as usize;
        occ &= !(1 << sq);
        side ^= 1;
        result = !result;
        gain = VALUES[p] - gain - 1;
        if gain < 0 {
            break;
        }
        if p == KING {
            if b.attackers(to, occ) & b.colors[side] & occ != 0 {
                result = !result
            }
            break;
        }
    }
    result
}
