use crate::{attacks, types::*, zobrist};
#[derive(Copy, Clone, Debug)]
pub struct Board {
    pub pieces: [u64; 6],
    pub colors: [u64; 2],
    pub mailbox: [u8; 64],
    pub stm: usize,
    pub castling: u8,
    pub ep: u8,
    pub halfmove: u16,
    pub fullmove: u16,
    pub hash: u64,
    pub pawn_hash: u64,
    pub nonpawn_hash: [u64; 2],
    pub checkers: u64,
}
impl Board {
    pub fn empty() -> Self {
        Self {
            pieces: [0; 6],
            colors: [0; 2],
            mailbox: [NONE; 64],
            stm: 0,
            castling: 0,
            ep: 64,
            halfmove: 0,
            fullmove: 1,
            hash: 0,
            pawn_hash: 0,
            nonpawn_hash: [0; 2],
            checkers: 0,
        }
    }
    pub fn start() -> Self {
        Self::fen(START_FEN).unwrap()
    }
    pub fn fen(fen: &str) -> Result<Self, String> {
        let f: Vec<&str> = fen.split_whitespace().collect();
        if f.len() < 4 {
            return Err("FEN needs at least four fields".into());
        }
        let mut b = Self::empty();
        let mut r = 7usize;
        let mut file = 0;
        for c in f[0].chars() {
            if c == '/' {
                if file != 8 || r == 0 {
                    return Err("invalid FEN rank".into());
                }
                r -= 1;
                file = 0;
            } else if let Some(n) = c.to_digit(10) {
                file += n as usize;
            } else {
                let p = "pnbrqk"
                    .find(c.to_ascii_lowercase())
                    .ok_or("invalid piece")?;
                if file >= 8 {
                    return Err("invalid FEN file".into());
                }
                let color = usize::from(c.is_lowercase());
                b.add((color * 6 + p) as u8, r * 8 + file);
                file += 1;
            }
        }
        if r != 0 || file != 8 {
            return Err("invalid FEN board".into());
        }
        b.stm = match f[1] {
            "w" => 0,
            "b" => 1,
            _ => return Err("invalid side".into()),
        };
        for (c, flag) in [('K', 1), ('Q', 2), ('k', 4), ('q', 8)] {
            if f[2].contains(c) {
                b.castling |= flag
            }
        }
        if f[3] != "-" {
            b.ep = parse_square(f[3]).ok_or("invalid ep")? as u8;
        }
        b.halfmove = f.get(4).and_then(|s| s.parse().ok()).unwrap_or(0);
        b.fullmove = f.get(5).and_then(|s| s.parse().ok()).unwrap_or(1);
        for c in 0..2 {
            if (b.pieces[KING] & b.colors[c]).count_ones() != 1 {
                return Err("one king per side required".into());
            }
        }
        if b.ep < 64
            && (attacks::get().pawn[b.stm ^ 1][b.ep as usize] & b.pieces[PAWN] & b.colors[b.stm])
                == 0
        {
            b.ep = 64
        }
        b.hash ^= zobrist::castle(b.castling);
        if b.stm == 1 {
            b.hash ^= zobrist::SIDE
        }
        if b.ep < 64 {
            b.hash ^= zobrist::ep(b.ep as usize)
        }
        b.checkers = b.attackers(b.king(b.stm), b.occ()) & b.colors[b.stm ^ 1];
        Ok(b)
    }
    #[inline(always)]
    pub fn occ(&self) -> u64 {
        self.colors[0] | self.colors[1]
    }
    #[inline(always)]
    pub fn king(&self, c: usize) -> usize {
        (self.pieces[KING] & self.colors[c]).trailing_zeros() as usize
    }
    #[inline(always)]
    pub fn add(&mut self, pc: u8, s: usize) {
        let bit = 1 << s;
        let p = pc as usize % 6;
        let c = pc as usize / 6;
        self.pieces[p] |= bit;
        self.colors[c] |= bit;
        self.mailbox[s] = pc;
        let h = zobrist::piece(pc, s);
        self.hash ^= h;
        if p == PAWN {
            self.pawn_hash ^= h
        } else {
            self.nonpawn_hash[c] ^= h
        }
    }
    #[inline(always)]
    pub fn remove(&mut self, s: usize) {
        let pc = self.mailbox[s];
        debug_assert!(pc < NONE);
        let bit = 1 << s;
        let p = pc as usize % 6;
        let c = pc as usize / 6;
        self.pieces[p] ^= bit;
        self.colors[c] ^= bit;
        self.mailbox[s] = NONE;
        let h = zobrist::piece(pc, s);
        self.hash ^= h;
        if p == PAWN {
            self.pawn_hash ^= h
        } else {
            self.nonpawn_hash[c] ^= h
        }
    }
    #[inline(always)]
    pub fn attackers(&self, s: usize, o: u64) -> u64 {
        let t = attacks::get();
        (t.pawn[1][s] & self.pieces[PAWN] & self.colors[0])
            | (t.pawn[0][s] & self.pieces[PAWN] & self.colors[1])
            | (t.knight[s] & self.pieces[KNIGHT])
            | (t.king[s] & self.pieces[KING])
            | (attacks::bishop(s, o) & (self.pieces[BISHOP] | self.pieces[QUEEN]))
            | (attacks::rook(s, o) & (self.pieces[ROOK] | self.pieces[QUEEN]))
    }
    pub fn attacked(&self, s: usize, c: usize, o: u64) -> bool {
        self.attackers(s, o) & self.colors[c] & o != 0
    }
    pub fn threats(&self) -> u64 {
        let c = self.stm ^ 1;
        let o = self.occ();
        let mut a = 0;
        let mut all = self.colors[c];
        while all != 0 {
            let s = pop(&mut all);
            let p = self.mailbox[s] as usize % 6;
            a |= if p == PAWN {
                attacks::get().pawn[c][s]
            } else {
                attacks::piece(p, s, o)
            }
        }
        a
    }
    #[inline]
    pub fn make_move(&mut self, m: Move) -> bool {
        let us = self.stm;
        let from = m.from();
        let to = m.to();
        let pc = self.mailbox[from];
        if pc == NONE || pc as usize / 6 != us {
            return false;
        }
        let p = pc as usize % 6;
        if self.ep < 64 {
            self.hash ^= zobrist::ep(self.ep as usize)
        }
        self.ep = 64;
        self.hash ^= zobrist::castle(self.castling);
        if self.mailbox[to] != NONE {
            if self.mailbox[to] as usize % 6 == KING {
                return false;
            }
            self.remove(to);
        }
        if m.flag() == 5 {
            self.remove(to ^ 8);
        }
        self.remove(from);
        self.add((us * 6 + m.promotion().unwrap_or(p)) as u8, to);
        if m.flag() == 2 || m.flag() == 3 {
            let (rf, rt) = if m.flag() == 2 {
                (to + 1, to - 1)
            } else {
                (to - 2, to + 1)
            };
            self.remove(rf);
            self.add((us * 6 + ROOK) as u8, rt);
        }
        let rights = |s: usize| -> u8 {
            match s {
                0 => !2,
                4 => !3,
                7 => !1,
                56 => !8,
                60 => !12,
                63 => !4,
                _ => 15,
            }
        };
        self.castling &= rights(from) & rights(to);
        self.hash ^= zobrist::castle(self.castling);
        if m.flag() == 1 {
            let e = (from + to) / 2;
            if attacks::get().pawn[us][e] & self.pieces[PAWN] & self.colors[us ^ 1] != 0 {
                self.ep = e as u8;
                self.hash ^= zobrist::ep(e)
            }
        }
        self.halfmove = if p == PAWN || m.capture() {
            0
        } else {
            self.halfmove.saturating_add(1)
        };
        self.fullmove = self.fullmove.saturating_add(us as u16);
        self.stm ^= 1;
        self.hash ^= zobrist::SIDE;
        if self.attacked(self.king(us), self.stm, self.occ()) {
            return false;
        }
        self.checkers = self.attackers(self.king(self.stm), self.occ()) & self.colors[us];
        true
    }
    pub fn null_move(&self) -> Self {
        let mut b = *self;
        if b.ep < 64 {
            b.hash ^= zobrist::ep(b.ep as usize)
        }
        b.ep = 64;
        b.stm ^= 1;
        b.hash ^= zobrist::SIDE;
        b.halfmove = b.halfmove.saturating_add(1);
        b.checkers = 0;
        b
    }
    pub fn legal_moves(&self) -> MoveList {
        let mut out = MoveList::new();
        let list = crate::movegen::generate::<true, true>(self);
        for m in list.iter() {
            let mut b = *self;
            if b.make_move(m) {
                out.push(m)
            }
        }
        out
    }
    /// Usually resolved by one king attack lookup; the full generator is needed
    /// only when every adjacent king square is occupied or controlled.
    pub fn has_legal_move(&self) -> bool {
        let k = self.king(self.stm);
        let mut targets = attacks::get().king[k] & !self.colors[self.stm] & !self.pieces[KING];
        let occ = self.occ() & !(1 << k);
        while targets != 0 {
            let to = pop(&mut targets);
            if !self.attacked(to, self.stm ^ 1, occ & !(1 << to)) {
                return true;
            }
        }
        for m in crate::movegen::generate::<true, true>(self).iter() {
            let mut child = *self;
            if child.make_move(m) {
                return true;
            }
        }
        false
    }
    pub fn parse_move(&self, s: &str) -> Option<Move> {
        self.legal_moves().iter().find(|m| m.uci() == s)
    }
    pub fn is_pseudo_legal(&self, m: Move) -> bool {
        m != Move::NULL
            && crate::movegen::generate::<true, true>(self)
                .iter()
                .any(|x| x == m)
    }
    pub fn insufficient(&self) -> bool {
        if self.pieces[PAWN] | self.pieces[ROOK] | self.pieces[QUEEN] != 0 {
            return false;
        }
        let n = (self.pieces[KNIGHT] | self.pieces[BISHOP]).count_ones();
        if n <= 1 {
            return true;
        }
        if self.pieces[KNIGHT] == 0 {
            let dark = 0xaa55aa55aa55aa55;
            let b = self.pieces[BISHOP];
            return b & dark == 0 || b & !dark == 0;
        }
        false
    }
    pub fn to_fen(&self) -> String {
        let mut s = String::new();
        for r in (0..8).rev() {
            let mut empty = 0;
            for f in 0..8 {
                let pc = self.mailbox[r * 8 + f];
                if pc == NONE {
                    empty += 1
                } else {
                    if empty > 0 {
                        s.push(char::from(b'0' + empty));
                        empty = 0
                    }
                    let c = b"PNBRQKpnbrqk"[pc as usize];
                    s.push(c as char)
                }
            }
            if empty > 0 {
                s.push(char::from(b'0' + empty))
            }
            if r > 0 {
                s.push('/')
            }
        }
        s.push_str(if self.stm == 0 { " w " } else { " b " });
        if self.castling == 0 {
            s.push('-')
        } else {
            for (c, b) in [('K', 1), ('Q', 2), ('k', 4), ('q', 8)] {
                if self.castling & b != 0 {
                    s.push(c)
                }
            }
        }
        format!(
            "{} {} {} {}",
            s,
            if self.ep < 64 {
                square_name(self.ep as usize)
            } else {
                "-".into()
            },
            self.halfmove,
            self.fullmove
        )
    }
}
