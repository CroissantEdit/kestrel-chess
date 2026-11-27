use crate::{attacks, board::Board, types::*};
#[inline]
fn emit<const N: bool, const Q: bool>(l: &mut MoveList, m: Move) {
    if (m.noisy() && N) || (!m.noisy() && Q) {
        l.push(m)
    }
}
pub fn generate<const NOISY: bool, const QUIET: bool>(b: &Board) -> MoveList {
    let mut list = MoveList::new();
    let us = b.stm;
    let them = us ^ 1;
    let own = b.colors[us];
    let enemy = b.colors[them];
    let occ = b.occ();
    let k = b.king(us);
    let t = attacks::get();
    let check = b.checkers.count_ones();
    let target = if check == 1 {
        let c = b.checkers.trailing_zeros() as usize;
        t.between[k][c] | b.checkers
    } else {
        u64::MAX
    };
    let mut kings = t.king[k] & !own;
    while kings != 0 {
        let to = pop(&mut kings);
        emit::<NOISY, QUIET>(
            &mut list,
            Move::new(k, to, if enemy & (1 << to) != 0 { 4 } else { 0 }),
        );
    }
    if check >= 2 {
        return list;
    }
    for p in KNIGHT..=QUEEN {
        let mut bb = b.pieces[p] & own;
        while bb != 0 {
            let from = pop(&mut bb);
            let mut tobb = attacks::piece(p, from, occ) & !own & target;
            while tobb != 0 {
                let to = pop(&mut tobb);
                emit::<NOISY, QUIET>(
                    &mut list,
                    Move::new(from, to, if enemy & (1 << to) != 0 { 4 } else { 0 }),
                );
            }
        }
    }
    let mut pawns = b.pieces[PAWN] & own;
    while pawns != 0 {
        let from = pop(&mut pawns);
        let to = if us == 0 {
            from + 8
        } else {
            from.wrapping_sub(8)
        };
        if to >= 64 {
            continue;
        }
        let promo = to / 8 == if us == 0 { 7 } else { 0 };
        if occ & (1 << to) == 0 {
            if target & (1 << to) != 0 {
                if promo {
                    for f in 8..12 {
                        emit::<NOISY, QUIET>(&mut list, Move::new(from, to, f));
                    }
                } else {
                    emit::<NOISY, QUIET>(&mut list, Move::new(from, to, 0));
                }
            }
            if from / 8 == if us == 0 { 1 } else { 6 } {
                let to2 = if us == 0 { to + 8 } else { to - 8 };
                if occ & (1 << to2) == 0 && target & (1 << to2) != 0 {
                    emit::<NOISY, QUIET>(&mut list, Move::new(from, to2, 1));
                }
            }
        }
        let mut caps = t.pawn[us][from] & enemy & target;
        while caps != 0 {
            let to = pop(&mut caps);
            if promo {
                for f in 12..16 {
                    emit::<NOISY, QUIET>(&mut list, Move::new(from, to, f));
                }
            } else {
                emit::<NOISY, QUIET>(&mut list, Move::new(from, to, 4));
            }
        }
        if b.ep < 64 && t.pawn[us][from] & (1 << b.ep) != 0 {
            emit::<NOISY, QUIET>(&mut list, Move::new(from, b.ep as usize, 5));
        }
    }
    if QUIET && check == 0 {
        let home = if us == 0 { 4 } else { 60 };
        if k == home {
            for (right, rf, trans, to, empty, flag) in [
                (
                    1u8,
                    home + 3,
                    home + 1,
                    home + 2,
                    (1u64 << (home + 1)) | (1u64 << (home + 2)),
                    2u16,
                ),
                (
                    2,
                    home - 4,
                    home - 1,
                    home - 2,
                    (1u64 << (home - 1)) | (1u64 << (home - 2)) | (1u64 << (home - 3)),
                    3,
                ),
            ] {
                if b.castling & (right << (2 * us)) != 0
                    && b.mailbox[rf] == (us * 6 + ROOK) as u8
                    && occ & empty == 0
                    && !b.attacked(trans, them, occ ^ (1 << k))
                    && !b.attacked(to, them, occ ^ (1 << k))
                {
                    list.push(Move::new(k, to, flag));
                }
            }
        }
    }
    list
}
pub fn perft(b: &Board, depth: u32) -> u64 {
    if depth == 0 {
        return 1;
    }
    let mut n = 0;
    for m in generate::<true, true>(b).iter() {
        let mut c = *b;
        if c.make_move(m) {
            n += if depth == 1 { 1 } else { perft(&c, depth - 1) };
        }
    }
    n
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn standard_perft() {
        for (fen, d, n) in [
            (START_FEN, 4, 197281),
            (
                "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
                3,
                97862,
            ),
            ("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1", 4, 43238),
        ] {
            assert_eq!(perft(&Board::fen(fen).unwrap(), d), n)
        }
    }
    #[test]
    fn hash_and_fen() {
        let mut b = Board::start();
        let mut rng = 17;
        for _ in 0..500 {
            let moves = b.legal_moves();
            if moves.len == 0 {
                b = Board::start();
                continue;
            }
            let m = moves.moves[crate::zobrist::random(&mut rng) as usize % moves.len];
            assert!(b.make_move(m));
            let c = Board::fen(&b.to_fen()).unwrap();
            assert_eq!(b.hash, c.hash);
            assert_eq!(b.pawn_hash, c.pawn_hash);
            assert_eq!(b.nonpawn_hash, c.nonpawn_hash);
        }
    }
}
