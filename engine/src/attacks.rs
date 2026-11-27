use crate::types::pop;
use std::sync::OnceLock;
pub struct Tables {
    pub knight: [u64; 64],
    pub king: [u64; 64],
    pub pawn: [[u64; 64]; 2],
    pub between: [[u64; 64]; 64],
    pub line: [[u64; 64]; 64],
    rook_mask: [u64; 64],
    bishop_mask: [u64; 64],
    rook_offset: [usize; 64],
    bishop_offset: [usize; 64],
    rook: Vec<u64>,
    bishop: Vec<u64>,
    #[cfg(not(target_feature = "bmi2"))]
    rook_magic: [u64; 64],
    #[cfg(not(target_feature = "bmi2"))]
    bishop_magic: [u64; 64],
}
static TABLES: OnceLock<Tables> = OnceLock::new();
const RD: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
const BD: [(i32, i32); 4] = [(1, 1), (-1, 1), (1, -1), (-1, -1)];
fn step(s: usize, df: i32, dr: i32) -> Option<usize> {
    let f = (s & 7) as i32 + df;
    let r = (s >> 3) as i32 + dr;
    if (0..8).contains(&f) && (0..8).contains(&r) {
        Some((r * 8 + f) as usize)
    } else {
        None
    }
}
fn ray(s: usize, occ: u64, dirs: &[(i32, i32)]) -> u64 {
    let mut a = 0;
    for &(df, dr) in dirs {
        let mut q = s;
        while let Some(t) = step(q, df, dr) {
            a |= 1 << t;
            if occ & (1 << t) != 0 {
                break;
            }
            q = t;
        }
    }
    a
}
fn mask(s: usize, dirs: &[(i32, i32)]) -> u64 {
    let mut a = 0;
    for &(df, dr) in dirs {
        let mut q = s;
        while let Some(t) = step(q, df, dr) {
            if step(t, df, dr).is_none() {
                break;
            }
            a |= 1 << t;
            q = t;
        }
    }
    a
}
fn deposit(mut i: usize, mut mask: u64) -> u64 {
    let mut o = 0;
    while mask != 0 {
        let s = pop(&mut mask);
        if i & 1 != 0 {
            o |= 1 << s
        }
        i >>= 1;
    }
    o
}
#[cfg(target_feature = "bmi2")]
#[inline(always)]
fn index(occ: u64, mask: u64, _magic: u64) -> usize {
    unsafe { std::arch::x86_64::_pext_u64(occ, mask) as usize }
}
#[cfg(not(target_feature = "bmi2"))]
#[inline(always)]
fn index(occ: u64, mask: u64, magic: u64) -> usize {
    (occ & mask)
        .wrapping_mul(magic)
        .wrapping_shr(64 - mask.count_ones()) as usize
}
#[cfg(not(target_feature = "bmi2"))]
fn find_magic(mask: u64, occs: &[u64], attacks: &[u64], seed: &mut u64) -> u64 {
    let mut used = vec![0; occs.len()];
    let mut stamps = vec![0u32; occs.len()];
    let mut stamp = 0u32;
    loop {
        let m = crate::zobrist::random(seed)
            & crate::zobrist::random(seed)
            & crate::zobrist::random(seed);
        if (mask.wrapping_mul(m) & 0xff00000000000000).count_ones() < 6 {
            continue;
        }
        stamp += 1;
        let mut ok = true;
        for i in 0..occs.len() {
            let x = index(occs[i], mask, m);
            if stamps[x] == stamp && used[x] != attacks[i] {
                ok = false;
                break;
            }
            stamps[x] = stamp;
            used[x] = attacks[i];
        }
        if ok {
            return m;
        }
    }
}
pub fn init() {
    let _ = get();
}
pub fn get() -> &'static Tables {
    TABLES.get_or_init(|| {
        let mut t = Tables {
            knight: [0; 64],
            king: [0; 64],
            pawn: [[0; 64]; 2],
            between: [[0; 64]; 64],
            line: [[0; 64]; 64],
            rook_mask: [0; 64],
            bishop_mask: [0; 64],
            rook_offset: [0; 64],
            bishop_offset: [0; 64],
            rook: Vec::new(),
            bishop: Vec::new(),
            #[cfg(not(target_feature = "bmi2"))]
            rook_magic: [0; 64],
            #[cfg(not(target_feature = "bmi2"))]
            bishop_magic: [0; 64],
        };
        #[cfg(not(target_feature = "bmi2"))]
        let mut seed = 0x4b65737472656c;
        for s in 0..64 {
            for &(df, dr) in &[
                (1, 2),
                (2, 1),
                (-1, 2),
                (-2, 1),
                (1, -2),
                (2, -1),
                (-1, -2),
                (-2, -1),
            ] {
                if let Some(q) = step(s, df, dr) {
                    t.knight[s] |= 1 << q
                }
            }
            for df in -1..=1 {
                for dr in -1..=1 {
                    if (df, dr) != (0, 0) {
                        if let Some(q) = step(s, df, dr) {
                            t.king[s] |= 1 << q
                        }
                    }
                }
            }
            for c in 0..2 {
                for df in [-1, 1] {
                    if let Some(q) = step(s, df, if c == 0 { 1 } else { -1 }) {
                        t.pawn[c][s] |= 1 << q
                    }
                }
            }
            for bishop in [false, true] {
                let dirs = if bishop { &BD } else { &RD };
                let m = mask(s, dirs);
                let n = 1usize << m.count_ones();
                let occs: Vec<u64> = (0..n).map(|i| deposit(i, m)).collect();
                let at: Vec<u64> = occs.iter().map(|&o| ray(s, o, dirs)).collect();
                #[cfg(not(target_feature = "bmi2"))]
                let magic = find_magic(m, &occs, &at, &mut seed);
                #[cfg(target_feature = "bmi2")]
                let magic = 0;
                let table = if bishop {
                    t.bishop_mask[s] = m;
                    t.bishop_offset[s] = t.bishop.len();
                    #[cfg(not(target_feature = "bmi2"))]
                    {
                        t.bishop_magic[s] = magic;
                    }
                    &mut t.bishop
                } else {
                    t.rook_mask[s] = m;
                    t.rook_offset[s] = t.rook.len();
                    #[cfg(not(target_feature = "bmi2"))]
                    {
                        t.rook_magic[s] = magic;
                    }
                    &mut t.rook
                };
                let off = table.len();
                table.resize(off + n, 0);
                for i in 0..n {
                    table[off + index(occs[i], m, magic)] = at[i];
                }
            }
            for &(df, dr) in RD.iter().chain(BD.iter()) {
                let mut q = s;
                let mut b = 0;
                while let Some(v) = step(q, df, dr) {
                    t.between[s][v] = b;
                    let mut l = (1u64 << s) | ray(s, 0, &[(df, dr), (-df, -dr)]);
                    l |= 1 << v;
                    t.line[s][v] = l;
                    b |= 1 << v;
                    q = v;
                }
            }
        }
        t
    })
}
#[inline(always)]
pub fn rook(s: usize, o: u64) -> u64 {
    let t = get();
    #[cfg(target_feature = "bmi2")]
    let magic = 0;
    #[cfg(not(target_feature = "bmi2"))]
    let magic = t.rook_magic[s];
    t.rook[t.rook_offset[s] + index(o, t.rook_mask[s], magic)]
}
#[inline(always)]
pub fn bishop(s: usize, o: u64) -> u64 {
    let t = get();
    #[cfg(target_feature = "bmi2")]
    let magic = 0;
    #[cfg(not(target_feature = "bmi2"))]
    let magic = t.bishop_magic[s];
    t.bishop[t.bishop_offset[s] + index(o, t.bishop_mask[s], magic)]
}
#[inline(always)]
pub fn piece(p: usize, s: usize, o: u64) -> u64 {
    match p {
        1 => get().knight[s],
        2 => bishop(s, o),
        3 => rook(s, o),
        4 => bishop(s, o) | rook(s, o),
        5 => get().king[s],
        _ => 0,
    }
}
