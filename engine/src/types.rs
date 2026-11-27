pub const PAWN: usize = 0;
pub const KNIGHT: usize = 1;
pub const BISHOP: usize = 2;
pub const ROOK: usize = 3;
pub const QUEEN: usize = 4;
pub const KING: usize = 5;
pub const NONE: u8 = 12;
pub const MAX_PLY: usize = 246;
pub const INF: i32 = 32000;
pub const MATE: i32 = 31000;
pub const MATE_BOUND: i32 = MATE - MAX_PLY as i32;
pub const VALUES: [i32; 6] = [100, 300, 300, 500, 900, 20000];
pub const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
#[derive(Copy, Clone, Default, PartialEq, Eq, Debug)]
pub struct Move(pub u16);
impl Move {
    pub const NULL: Self = Self(0);
    pub fn new(from: usize, to: usize, flag: u16) -> Self {
        Self(from as u16 | (to as u16) << 6 | flag << 12)
    }
    pub fn from(self) -> usize {
        (self.0 & 63) as usize
    }
    pub fn to(self) -> usize {
        ((self.0 >> 6) & 63) as usize
    }
    pub fn flag(self) -> u16 {
        self.0 >> 12
    }
    pub fn capture(self) -> bool {
        self.flag() & 4 != 0
    }
    pub fn promotion(self) -> Option<usize> {
        if self.flag() & 8 != 0 {
            Some((self.flag() & 3) as usize + 1)
        } else {
            None
        }
    }
    pub fn noisy(self) -> bool {
        self.promotion().map_or(self.capture(), |p| p == QUEEN)
    }
    pub fn uci(self) -> String {
        if self == Self::NULL {
            return "0000".into();
        }
        let mut s = format!("{}{}", square_name(self.from()), square_name(self.to()));
        if let Some(p) = self.promotion() {
            s.push([b' ', b'n', b'b', b'r', b'q'][p] as char);
        }
        s
    }
}
pub fn square_name(s: usize) -> String {
    format!(
        "{}{}",
        (b'a' + (s & 7) as u8) as char,
        (b'1' + (s >> 3) as u8) as char
    )
}
pub fn parse_square(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if b.len() == 2 && (b'a'..=b'h').contains(&b[0]) && (b'1'..=b'8').contains(&b[1]) {
        Some((b[0] - b'a') as usize + 8 * (b[1] - b'1') as usize)
    } else {
        None
    }
}
pub fn pop(bb: &mut u64) -> usize {
    let s = bb.trailing_zeros() as usize;
    *bb &= *bb - 1;
    s
}
#[derive(Clone)]
pub struct MoveList {
    pub moves: [Move; 256],
    pub len: usize,
}
impl MoveList {
    pub fn new() -> Self {
        Self {
            moves: [Move::NULL; 256],
            len: 0,
        }
    }
    pub fn push(&mut self, m: Move) {
        self.moves[self.len] = m;
        self.len += 1;
    }
    pub fn iter(&self) -> impl Iterator<Item = Move> + '_ {
        self.moves[..self.len].iter().copied()
    }
}
