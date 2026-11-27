use crate::{board::Board, types::*};
use std::sync::Arc;
include!(concat!(env!("OUT_DIR"), "/hl.rs"));
pub const QA: i32 = 255;
pub struct Network {
    pub inputs: usize,
    pub outputs: usize,
    pub layout: [u8; 64],
    pub ft: Vec<i16>,
    pub bias: [i16; HL],
    pub out: Vec<i16>,
    pub out_bias: Vec<i32>,
}
impl Network {
    pub fn load(bytes: &[u8]) -> Result<Arc<Self>, String> {
        if bytes.len() < 96 || &bytes[..8] != b"KSTRLNN1" {
            return Err("invalid KSTRLNN1 header".into());
        }
        let u = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
        let inputs = u(8);
        let outputs = u(16);
        if inputs == 0 || u(12) != HL || outputs == 0 || u(20) != 255 || u(24) != 64 || u(28) != 400
        {
            return Err(format!(
                "unsupported network dimensions/quantization (engine HL={HL})"
            ));
        }
        let mut layout = [0; 64];
        layout.copy_from_slice(&bytes[32..96]);
        if layout.iter().any(|&b| b as usize >= inputs) {
            return Err("king bucket outside input range".into());
        }
        let expected = 96 + inputs * 768 * HL * 2 + HL * 2 + outputs * 2 * HL * 2 + outputs * 4;
        if bytes.len() != expected {
            return Err(format!(
                "network length {} expected {expected}",
                bytes.len()
            ));
        }
        let mut pos = 96;
        let mut read16 = |n: usize| {
            let v = bytes[pos..pos + n * 2]
                .chunks_exact(2)
                .map(|c| i16::from_le_bytes([c[0], c[1]]))
                .collect::<Vec<_>>();
            pos += n * 2;
            v
        };
        let ft = read16(inputs * 768 * HL);
        let bias: [i16; HL] = read16(HL).try_into().unwrap();
        let out = read16(outputs * 2 * HL);
        let out_bias = bytes[pos..]
            .chunks_exact(4)
            .map(|c| i32::from_le_bytes(c.try_into().unwrap()))
            .collect();
        if out.iter().any(|&v| i32::from(v).abs() > 127)
            || ft
                .iter()
                .chain(bias.iter())
                .any(|v| i32::from(*v).abs() > 505)
        {
            return Err("quantized weight outside supported range".into());
        }
        Ok(Arc::new(Self {
            inputs,
            outputs,
            layout,
            ft,
            bias,
            out,
            out_bias,
        }))
    }
    pub fn embedded() -> Option<Arc<Self>> {
        let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/net.bin"));
        if bytes.is_empty() {
            None
        } else {
            match Self::load(bytes) {
                Ok(n) => Some(n),
                Err(e) => {
                    eprintln!("info string embedded net rejected: {e}");
                    None
                }
            }
        }
    }
    fn descriptor(&self, b: &Board, p: usize) -> usize {
        let k = b.king(p) ^ if p == 1 { 56 } else { 0 };
        let mirror = usize::from(k & 7 >= 4);
        let k = k ^ if mirror == 1 { 7 } else { 0 };
        self.layout[k] as usize * 2 + mirror
    }
    fn feature(&self, pc: usize, sq: usize, p: usize, d: usize) -> usize {
        (d / 2) * 768
            + usize::from(pc / 6 != p) * 384
            + (pc % 6) * 64
            + (sq ^ if p == 1 { 56 } else { 0 } ^ if d & 1 == 1 { 7 } else { 0 })
    }
    fn adjust(&self, a: &mut [i16; HL], pc: usize, sq: usize, p: usize, d: usize, add: bool) {
        let f = self.feature(pc, sq, p, d) * HL;
        let w = &self.ft[f..f + HL];
        if add {
            for (v, &x) in a.iter_mut().zip(w) {
                *v = v.wrapping_add(x)
            }
        } else {
            for (v, &x) in a.iter_mut().zip(w) {
                *v = v.wrapping_sub(x)
            }
        }
    }
    fn refresh(&self, b: &Board, p: usize) -> [i16; HL] {
        let mut a = self.bias;
        let d = self.descriptor(b, p);
        let mut bb = b.occ();
        while bb != 0 {
            let s = pop(&mut bb);
            self.adjust(&mut a, b.mailbox[s] as usize, s, p, d, true)
        }
        a
    }
    pub fn infer(&self, b: &Board, acc: &[[i16; HL]; 2]) -> i32 {
        let div = 32usize.div_ceil(self.outputs);
        let ob = ((b.occ().count_ones() as usize).saturating_sub(2) / div).min(self.outputs - 1);
        let w = &self.out[ob * 2 * HL..(ob + 1) * 2 * HL];
        let mut sum = 0i64;
        for half in 0..2 {
            let a = &acc[b.stm ^ half];
            let wh = &w[half * HL..(half + 1) * HL];
            #[cfg(target_feature = "avx512bw")]
            {
                sum += unsafe { dot_avx512(a, wh) };
            }
            #[cfg(all(target_feature = "avx2", not(target_feature = "avx512bw")))]
            {
                sum += unsafe { dot_avx2(a, wh) };
            }
            #[cfg(not(target_feature = "avx2"))]
            {
                sum += dot_scalar(a, wh);
            }
        }
        let raw = (sum / QA as i64 + self.out_bias[ob] as i64) * 400 / (QA as i64 * 64);
        (raw as i32).clamp(-MATE_BOUND + 1, MATE_BOUND - 1)
    }
}
#[cfg(any(test, not(target_feature = "avx2")))]
fn dot_scalar(a: &[i16; HL], w: &[i16]) -> i64 {
    a.iter()
        .zip(w)
        .map(|(&v, &w)| {
            let v = (v as i32).clamp(0, QA) as i64;
            v * v * w as i64
        })
        .sum()
}
#[cfg(all(target_feature = "avx2", any(test, not(target_feature = "avx512bw"))))]
#[target_feature(enable = "avx2")]
unsafe fn dot_avx2(a: &[i16; HL], w: &[i16]) -> i64 {
    use std::arch::x86_64::*;
    let zero = _mm256_setzero_si256();
    let cap = _mm256_set1_epi16(QA as i16);
    let mut sums = _mm256_setzero_si256();
    for i in (0..HL / 16 * 16).step_by(16) {
        let v = _mm256_min_epi16(
            cap,
            _mm256_max_epi16(zero, _mm256_loadu_si256(a.as_ptr().add(i).cast())),
        );
        let weights = _mm256_loadu_si256(w.as_ptr().add(i).cast());
        let vw = _mm256_mullo_epi16(v, weights);
        sums = _mm256_add_epi32(sums, _mm256_madd_epi16(vw, v));
    }
    let mut lanes = [0i32; 8];
    _mm256_storeu_si256(lanes.as_mut_ptr().cast(), sums);
    let mut sum = lanes.iter().map(|&x| x as i64).sum::<i64>();
    for i in HL / 16 * 16..HL {
        let v = (a[i] as i64).clamp(0, QA as i64);
        sum += v * v * w[i] as i64;
    }
    sum
}
#[cfg(target_feature = "avx512bw")]
#[target_feature(enable = "avx512bw")]
unsafe fn dot_avx512(a: &[i16; HL], w: &[i16]) -> i64 {
    use std::arch::x86_64::*;
    let zero = _mm512_setzero_si512();
    let cap = _mm512_set1_epi16(QA as i16);
    let mut sums = _mm512_setzero_si512();
    for i in (0..HL / 32 * 32).step_by(32) {
        let v = _mm512_min_epi16(
            cap,
            _mm512_max_epi16(zero, _mm512_loadu_si512(a.as_ptr().add(i).cast())),
        );
        let weights = _mm512_loadu_si512(w.as_ptr().add(i).cast());
        let vw = _mm512_mullo_epi16(v, weights);
        sums = _mm512_add_epi32(sums, _mm512_madd_epi16(vw, v));
    }
    let mut lanes = [0i32; 16];
    _mm512_storeu_si512(lanes.as_mut_ptr().cast(), sums);
    let mut sum = lanes.iter().map(|&x| x as i64).sum::<i64>();
    for i in HL / 32 * 32..HL {
        let v = (a[i] as i64).clamp(0, QA as i64);
        sum += v * v * w[i] as i64;
    }
    sum
}
#[derive(Clone, Copy)]
struct Dirty {
    adds: [u16; 4],
    subs: [u16; 4],
    na: usize,
    ns: usize,
}
impl Dirty {
    fn between(a: &Board, b: &Board) -> Self {
        let mut d = Self {
            adds: [0; 4],
            subs: [0; 4],
            na: 0,
            ns: 0,
        };
        let changed = (a.colors[0] ^ b.colors[0])
            | (a.colors[1] ^ b.colors[1])
            | a.pieces
                .iter()
                .zip(b.pieces)
                .fold(0, |v, (&x, y)| v | (x ^ y));
        let mut bb = changed;
        while bb != 0 {
            let s = pop(&mut bb);
            if a.mailbox[s] != NONE {
                d.subs[d.ns] = (a.mailbox[s] as u16) * 64 + s as u16;
                d.ns += 1
            }
            if b.mailbox[s] != NONE {
                d.adds[d.na] = (b.mailbox[s] as u16) * 64 + s as u16;
                d.na += 1
            }
        }
        d
    }
}
#[derive(Clone)]
struct Frame {
    board: Board,
    acc: [[i16; HL]; 2],
    computed: [bool; 2],
    dirty: Dirty,
}
#[derive(Clone)]
struct Cache {
    acc: [i16; HL],
    pieces: [[u64; 6]; 2],
}
pub struct Accumulators {
    frames: Vec<Frame>,
    cache: Vec<Cache>,
}
impl Accumulators {
    pub fn new(net: &Network) -> Self {
        let frame = Frame {
            board: Board::empty(),
            acc: [[0; HL]; 2],
            computed: [false; 2],
            dirty: Dirty {
                adds: [0; 4],
                subs: [0; 4],
                na: 0,
                ns: 0,
            },
        };
        Self {
            frames: vec![frame; MAX_PLY + 2],
            cache: vec![
                Cache {
                    acc: net.bias,
                    pieces: [[0; 6]; 2]
                };
                net.inputs * 4
            ],
        }
    }
    pub fn set(&mut self, ply: usize, b: &Board) {
        let dirty = if ply == 0 {
            Dirty {
                adds: [0; 4],
                subs: [0; 4],
                na: 0,
                ns: 0,
            }
        } else {
            Dirty::between(&self.frames[ply - 1].board, b)
        };
        self.frames[ply].board = *b;
        self.frames[ply].computed = [false; 2];
        self.frames[ply].dirty = dirty;
    }
    fn ensure(&mut self, net: &Network, ply: usize, p: usize) {
        if self.frames[ply].computed[p] {
            return;
        }
        let d = net.descriptor(&self.frames[ply].board, p);
        let mut base = ply;
        while base > 0
            && !self.frames[base].computed[p]
            && net.descriptor(&self.frames[base - 1].board, p) == d
        {
            base -= 1;
        }
        if !self.frames[base].computed[p] {
            let b = self.frames[base].board;
            let cache = &mut self.cache[p * net.inputs * 2 + d];
            for c in 0..2 {
                for pc in 0..6 {
                    let old = cache.pieces[c][pc];
                    let new = b.pieces[pc] & b.colors[c];
                    let mut sub = old & !new;
                    while sub != 0 {
                        let sq = pop(&mut sub);
                        net.adjust(&mut cache.acc, c * 6 + pc, sq, p, d, false)
                    }
                    let mut add = new & !old;
                    while add != 0 {
                        let sq = pop(&mut add);
                        net.adjust(&mut cache.acc, c * 6 + pc, sq, p, d, true)
                    }
                    cache.pieces[c][pc] = new;
                }
            }
            self.frames[base].acc[p] = cache.acc;
            self.frames[base].computed[p] = true;
        }
        for i in base + 1..=ply {
            let dirty = self.frames[i].dirty;
            let (lo, hi) = self.frames.split_at_mut(i);
            let src = &lo[i - 1].acc[p];
            let dst = &mut hi[0].acc[p];
            let row = |v: u16| -> &[i16; HL] {
                let f = net.feature((v / 64) as usize, (v % 64) as usize, p, d) * HL;
                net.ft[f..f + HL].try_into().unwrap()
            };
            // Fused copy + update in a single pass over the accumulator.
            match (dirty.ns, dirty.na) {
                (1, 1) => {
                    let (s0, a0) = (row(dirty.subs[0]), row(dirty.adds[0]));
                    for j in 0..HL {
                        dst[j] = src[j].wrapping_sub(s0[j]).wrapping_add(a0[j]);
                    }
                }
                (2, 1) => {
                    let (s0, s1, a0) = (row(dirty.subs[0]), row(dirty.subs[1]), row(dirty.adds[0]));
                    for j in 0..HL {
                        dst[j] = src[j].wrapping_sub(s0[j]).wrapping_sub(s1[j]).wrapping_add(a0[j]);
                    }
                }
                (2, 2) => {
                    let (s0, s1) = (row(dirty.subs[0]), row(dirty.subs[1]));
                    let (a0, a1) = (row(dirty.adds[0]), row(dirty.adds[1]));
                    for j in 0..HL {
                        dst[j] = src[j]
                            .wrapping_sub(s0[j])
                            .wrapping_sub(s1[j])
                            .wrapping_add(a0[j])
                            .wrapping_add(a1[j]);
                    }
                }
                _ => {
                    *dst = *src;
                    for &v in &dirty.subs[..dirty.ns] {
                        net.adjust(dst, (v / 64) as usize, (v % 64) as usize, p, d, false)
                    }
                    for &v in &dirty.adds[..dirty.na] {
                        net.adjust(dst, (v / 64) as usize, (v % 64) as usize, p, d, true)
                    }
                }
            }
            hi[0].computed[p] = true;
        }
    }
    pub fn evaluate(&mut self, net: &Network, ply: usize) -> i32 {
        self.ensure(net, ply, 0);
        self.ensure(net, ply, 1);
        net.infer(&self.frames[ply].board, &self.frames[ply].acc)
    }
}
pub fn evaluate_fresh(net: &Network, b: &Board) -> i32 {
    net.infer(b, &[net.refresh(b, 0), net.refresh(b, 1)])
}
#[cfg(test)]
mod tests {
    use super::*;
    fn random_net(buckets: usize, outputs: usize) -> Vec<u8> {
        let mut bytes = b"KSTRLNN1".to_vec();
        for n in [buckets as u32, HL as u32, outputs as u32, 255, 64, 400] {
            bytes.extend(n.to_le_bytes())
        }
        for k in 0..64 {
            bytes.push(((k / 16) % buckets) as u8)
        }
        let mut seed = 13;
        for _ in 0..buckets * 768 * HL + HL {
            let n = (crate::zobrist::random(&mut seed) % 15) as i16 - 7;
            bytes.extend(n.to_le_bytes())
        }
        for _ in 0..outputs * 2 * HL {
            let n = (crate::zobrist::random(&mut seed) % 255) as i16 - 127;
            bytes.extend(n.to_le_bytes())
        }
        for _ in 0..outputs {
            bytes.extend(97i32.to_le_bytes())
        }
        bytes
    }
    #[test]
    fn random_network_incremental() {
        for (buckets, outputs) in [(1, 1), (4, 3)] {
            let bytes = random_net(buckets, outputs);
            let path = std::env::temp_dir()
                .join(format!("kestrel-test-{}-{buckets}.knn", std::process::id()));
            std::fs::write(&path, &bytes).unwrap();
            let net = Network::load(&std::fs::read(&path).unwrap()).unwrap();
            let _ = std::fs::remove_file(path);
            let mut a = Accumulators::new(&net);
            let mut rng = 421;
            let mut kings = 0;
            let mut bucket_changes = 0;
            let mut mirror_changes = 0;
            for game in 0..20 {
                let mut b = if game % 2 == 0 {
                    Board::start()
                } else {
                    Board::fen("8/4k3/8/8/8/8/3K4/8 w - - 0 1").unwrap()
                };
                a.set(0, &b);
                for ply in 1..200 {
                    let moves = b.legal_moves();
                    if moves.len == 0 {
                        break;
                    }
                    let m = moves.moves[crate::zobrist::random(&mut rng) as usize % moves.len];
                    if b.mailbox[m.from()] as usize % 6 == KING {
                        kings += 1
                    }
                    let before = [net.descriptor(&b, 0), net.descriptor(&b, 1)];
                    assert!(b.make_move(m));
                    for (p, &d) in before.iter().enumerate() {
                        let new = net.descriptor(&b, p);
                        bucket_changes += usize::from(d / 2 != new / 2);
                        mirror_changes += usize::from(d % 2 != new % 2);
                    }
                    a.set(ply, &b);
                    if ply % 7 == 0 {
                        let ev = a.evaluate(&net, ply);
                        for p in 0..2 {
                            assert_eq!(a.frames[ply].acc[p], net.refresh(&b, p));
                        }
                        assert_eq!(ev, evaluate_fresh(&net, &b));
                    }
                }
            }
            assert!(kings > 100);
            assert!(mirror_changes > 0);
            if buckets > 1 {
                assert!(bucket_changes > 0);
            }
        }
    }
    #[test]
    fn vector_dot() {
        let mut a = [0; HL];
        let mut w = vec![0; HL];
        for i in 0..HL {
            a[i] = (i * 17) as i16 - 1000;
            w[i] = (i % 255) as i16 - 127;
        }
        #[cfg(target_feature = "avx2")]
        assert_eq!(unsafe { dot_avx2(&a, &w) }, dot_scalar(&a, &w));
        #[cfg(target_feature = "avx512bw")]
        assert_eq!(unsafe { dot_avx512(&a, &w) }, dot_scalar(&a, &w));
    }
    #[test]
    fn special_move_deltas() {
        let net = Network::load(&random_net(4, 3)).unwrap();
        let mut acc = Accumulators::new(&net);
        for (fen, moves) in [
            ("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1", vec!["e1g1", "e8c8"]),
            ("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1", vec!["e5d6", "e8d7"]),
            ("r3k3/1P6/8/8/8/8/8/4K3 w - - 0 1", vec!["b7a8n", "e8d7"]),
            ("4k3/P7/8/8/8/8/8/4K3 w - - 0 1", vec!["a7a8q", "e8d7"]),
        ] {
            let mut b = Board::fen(fen).unwrap();
            acc.set(0, &b);
            for (i, m) in moves.into_iter().enumerate() {
                let m = b.parse_move(m).unwrap();
                assert!(b.make_move(m));
                acc.set(i + 1, &b);
            }
            let ply = 2;
            assert_eq!(acc.evaluate(&net, ply), evaluate_fresh(&net, &b));
            let null = b.null_move();
            acc.set(ply + 1, &null);
            assert_eq!(acc.evaluate(&net, ply + 1), evaluate_fresh(&net, &null));
        }
    }
}
