use crate::{attacks, board::Board, types::*};
pub fn evaluate(b: &Board) -> i32 {
    let mgv = [100, 320, 335, 500, 960, 0];
    let egv = [120, 305, 325, 525, 930, 0];
    let phases = [0, 1, 1, 2, 4, 0];
    let mut mg = [0; 2];
    let mut eg = [0; 2];
    let mut phase = 0;
    for c in 0..2 {
        let mut bb = b.colors[c];
        while bb != 0 {
            let s = pop(&mut bb);
            let p = b.mailbox[s] as usize % 6;
            let sq = s ^ if c == 1 { 56 } else { 0 };
            let f = (sq & 7) as i32;
            let r = (sq >> 3) as i32;
            let center = 7 - ((2 * f - 7).abs() + (2 * r - 7).abs()) / 2;
            phase += phases[p];
            mg[c] += mgv[p];
            eg[c] += egv[p];
            match p {
                PAWN => {
                    mg[c] += r * 7 + center * 3;
                    eg[c] += r * 12 + center * 2;
                    let mut passed = true;
                    let mut enemy = b.pieces[PAWN] & b.colors[c ^ 1];
                    while enemy != 0 {
                        let es = pop(&mut enemy) ^ if c == 1 { 56 } else { 0 };
                        if ((es & 7) as i32 - f).abs() <= 1 && (es >> 3) > (sq >> 3) {
                            passed = false;
                            break;
                        }
                    }
                    if passed {
                        mg[c] += r * r * 2;
                        eg[c] += r * r * 5;
                    }
                }
                KNIGHT => {
                    mg[c] += center * 12 - 20;
                    eg[c] += center * 6;
                }
                BISHOP => {
                    mg[c] += center * 6;
                    eg[c] += center * 5;
                }
                ROOK => {
                    mg[c] += r * 3;
                    eg[c] += center * 2;
                }
                QUEEN => {
                    mg[c] += center * 2;
                    eg[c] += center * 4;
                }
                KING => {
                    mg[c] += -center * 9 - r * 10;
                    if r < 2 {
                        let shield = attacks::get().pawn[c][s] & b.pieces[PAWN] & b.colors[c];
                        mg[c] += shield.count_ones() as i32 * 18;
                    }
                    eg[c] += center * 14;
                }
                _ => (),
            }
            if (KNIGHT..=QUEEN).contains(&p) {
                let mobility = (attacks::piece(p, s, b.occ()) & !b.colors[c]).count_ones() as i32;
                mg[c] += mobility * if p == QUEEN { 1 } else { 3 };
                eg[c] += mobility * 2;
            }
        }
        if (b.pieces[BISHOP] & b.colors[c]).count_ones() >= 2 {
            mg[c] += 28;
            eg[c] += 45;
        }
    }
    phase = phase.min(24);
    ((mg[b.stm] - mg[b.stm ^ 1]) * phase + (eg[b.stm] - eg[b.stm ^ 1]) * (24 - phase)) / 24 + 15
}
