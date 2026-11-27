use crate::types::*;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering::*};
pub const EXACT: u8 = 0;
pub const LOWER: u8 = 1;
pub const UPPER: u8 = 2;
#[repr(C, align(64))]
struct Bucket {
    entries: [Entry; 4],
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packed_scores_and_mates() {
        let t = Table::new(1);
        assert_eq!(std::mem::size_of::<Bucket>(), 64);
        assert_eq!(std::mem::align_of::<Bucket>(), 64);
        for (i, score) in [123, -456, MATE - 10, -MATE + 10].into_iter().enumerate() {
            let hash = 0x123456789abcdefu64 + i as u64 * 3456789;
            let m = Move::new(12, 28, 1);
            t.store(hash, m, score, -91, 22, LOWER, true, 4);
            let h = t.probe(hash, 4).unwrap();
            assert_eq!(h.score, score);
            assert_eq!(h.mv, m);
            assert_eq!(h.eval, -91);
            assert_eq!(h.depth, 22);
            assert_eq!(h.bound, LOWER);
            assert!(h.pv);
            let expected = if score > MATE_BOUND {
                score - 3
            } else if score < -MATE_BOUND {
                score + 3
            } else {
                score
            };
            assert_eq!(t.probe(hash, 7).unwrap().score, expected);
            t.store(hash, Move::NULL, score, 11, 23, EXACT, false, 4);
            assert_eq!(t.probe(hash, 4).unwrap().mv, m);
        }
        t.clear();
        assert_eq!(t.hashfull(), 0);
    }
}
struct Entry {
    key: AtomicU64,
    data: AtomicU64,
}
#[derive(Copy, Clone)]
pub struct Hit {
    pub mv: Move,
    pub score: i32,
    pub eval: i32,
    pub depth: i32,
    pub bound: u8,
    pub pv: bool,
}
pub struct Table {
    buckets: Vec<Bucket>,
    generation: AtomicU8,
}
impl Table {
    pub fn new(mb: usize) -> Self {
        let n = (mb.max(1) * 1024 * 1024 / 64).max(1);
        Self {
            buckets: (0..n)
                .map(|_| Bucket {
                    entries: std::array::from_fn(|_| Entry {
                        key: AtomicU64::new(0),
                        data: AtomicU64::new(0),
                    }),
                })
                .collect(),
            generation: AtomicU8::new(0),
        }
    }
    #[inline]
    fn bucket(&self, h: u64) -> &Bucket {
        &self.buckets[((h as u128 * self.buckets.len() as u128) >> 64) as usize]
    }
    pub fn age(&self) {
        self.generation.fetch_add(8, Relaxed);
    }
    pub fn clear(&self) {
        if self.buckets.len() > 1000000 {
            std::thread::scope(|scope| {
                for chunk in self.buckets.chunks(self.buckets.len().div_ceil(8)) {
                    scope.spawn(move || {
                        for b in chunk {
                            for e in &b.entries {
                                e.key.store(0, Relaxed);
                                e.data.store(0, Relaxed);
                            }
                        }
                    });
                }
            })
        } else {
            for b in &self.buckets {
                for e in &b.entries {
                    e.key.store(0, Relaxed);
                    e.data.store(0, Relaxed);
                }
            }
        }
        self.generation.store(0, Relaxed);
    }
    #[inline]
    pub fn probe(&self, hash: u64, ply: usize) -> Option<Hit> {
        for e in &self.bucket(hash).entries {
            let data = e.data.load(Relaxed);
            let key = e.key.load(Relaxed);
            if data != 0 && key ^ data == hash {
                let gb = (data >> 56) as u8;
                let mut score = (data >> 16) as i16 as i32;
                if score > MATE_BOUND {
                    score -= ply as i32
                } else if score < -MATE_BOUND {
                    score += ply as i32
                }
                return Some(Hit {
                    mv: Move(data as u16),
                    score,
                    eval: (data >> 32) as i16 as i32,
                    depth: ((data >> 48) & 255) as i32,
                    bound: gb & 3,
                    pv: gb & 4 != 0,
                });
            }
        }
        None
    }
    pub fn store(
        &self,
        hash: u64,
        mut mv: Move,
        mut score: i32,
        eval: i32,
        depth: i32,
        bound: u8,
        pv: bool,
        ply: usize,
    ) {
        let generation = self.generation.load(Relaxed) & 0xf8;
        let bucket = self.bucket(hash);
        let mut slot = 0;
        let mut worst = i32::MAX;
        for (i, e) in bucket.entries.iter().enumerate() {
            let data = e.data.load(Relaxed);
            if data != 0 && e.key.load(Relaxed) ^ data == hash {
                slot = i;
                if mv == Move::NULL {
                    mv = Move(data as u16)
                }
                let old_depth = ((data >> 48) & 255) as i32;
                if depth + 4 < old_depth && bound != EXACT {
                    return;
                }
                break;
            }
            let age = generation.wrapping_sub((data >> 56) as u8 & 0xf8) as i32 / 8;
            let quality = if data == 0 {
                -10000
            } else {
                ((data >> 48) & 255) as i32 - 8 * age
            };
            if quality < worst {
                worst = quality;
                slot = i
            }
        }
        if score > MATE_BOUND {
            score += ply as i32
        } else if score < -MATE_BOUND {
            score -= ply as i32
        }
        let gb = generation | bound | if pv { 4 } else { 0 };
        let data = mv.0 as u64
            | ((score as i16 as u16 as u64) << 16)
            | ((eval as i16 as u16 as u64) << 32)
            | ((depth.clamp(0, 255) as u64) << 48)
            | ((gb as u64) << 56);
        let e = &bucket.entries[slot];
        e.data.store(data, Relaxed);
        e.key.store(hash ^ data, Relaxed);
    }
    pub fn hashfull(&self) -> usize {
        let generation = self.generation.load(Relaxed) & 0xf8;
        self.buckets
            .iter()
            .take(250)
            .flat_map(|b| &b.entries)
            .filter(|e| {
                let d = e.data.load(Relaxed);
                d != 0 && (d >> 56) as u8 & 0xf8 == generation
            })
            .count()
    }
    #[inline]
    pub fn prefetch(&self, h: u64) {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            std::arch::x86_64::_mm_prefetch(
                self.bucket(h) as *const Bucket as *const i8,
                std::arch::x86_64::_MM_HINT_T0,
            );
        }
    }
}
