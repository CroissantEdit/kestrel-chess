use crate::{
    board::Board,
    eval_hce,
    history::{Histories, SENTINEL},
    movepick::Picker,
    nnue::{Accumulators, Network},
    see::see_ge,
    time::Control,
    tt::{Table, EXACT, LOWER, UPPER},
    types::*,
};
use std::sync::{atomic::Ordering::*, Arc};
#[derive(Clone, Copy)]
struct Stack {
    static_eval: i32,
    in_check: bool,
    prev: usize,
    mv: Move,
    killer: Move,
    excluded: Move,
    double_ext: u8,
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::Limits;
    #[test]
    fn mates_and_stalemate_after_history() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let tt = Arc::new(Table::new(8));
                let control = Arc::new(Control::new(
                    Limits {
                        depth: 12,
                        ..Limits::default()
                    },
                    1,
                    false,
                ));
                let mut s = Searcher::new(tt, None, control, 0);
                let start = Board::start();
                s.iterative(&start, &[start.hash]);
                for _ in 0..4 {
                    for (fen, plies) in [
                        ("7k/8/5K2/8/8/8/4Q3/8 w - - 0 1", 3),
                        ("7k/8/Q3K3/8/8/8/8/8 w - - 0 1", 5),
                    ] {
                        s.control = Arc::new(Control::new(
                            Limits {
                                depth: 10,
                                ..Limits::default()
                            },
                            1,
                            false,
                        ));
                        let b = Board::fen(fen).unwrap();
                        let r = s.iterative(&b, &[b.hash]);
                        assert_eq!(r.score, MATE - plies, "{fen}");
                        let mut b = b;
                        for m in r.pv {
                            assert!(b.is_pseudo_legal(m));
                            assert!(b.make_move(m));
                        }
                        assert!(b.checkers != 0 && b.legal_moves().len == 0);
                    }
                }
                // Stalemate is detected by the main search (qsearch skips the check for speed).
                let b = Board::fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").unwrap();
                assert!(!b.has_legal_move());
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
const EMPTY: Stack = Stack {
    static_eval: 0,
    in_check: false,
    prev: SENTINEL,
    mv: Move::NULL,
    killer: Move::NULL,
    excluded: Move::NULL,
    double_ext: 0,
};
pub struct Result {
    pub best: Move,
    pub score: i32,
    pub depth: i32,
    pub nodes: u64,
    pub pv: Vec<Move>,
}
pub struct Searcher {
    pub histories: Histories,
    pub tt: Arc<Table>,
    pub net: Option<Arc<Network>>,
    acc: Option<Accumulators>,
    pub control: Arc<Control>,
    pub id: usize,
    pub nodes: u64,
    seldepth: usize,
    stack: [Stack; MAX_PLY + 8],
    hashes: Vec<u64>,
    pv: [[Move; MAX_PLY]; MAX_PLY],
    pv_len: [usize; MAX_PLY],
    quiet_lmr: [[i32; 256]; MAX_PLY],
    noisy_lmr: [[i32; 256]; MAX_PLY],
    root_nodes: [u64; 4096],
}
impl Searcher {
    pub fn new(
        tt: Arc<Table>,
        net: Option<Arc<Network>>,
        control: Arc<Control>,
        id: usize,
    ) -> Self {
        let acc = net.as_ref().map(|n| Accumulators::new(n));
        let mut q = [[0; 256]; MAX_PLY];
        let mut n = q;
        for d in 1..MAX_PLY {
            for m in 1..256 {
                let x = (d as f64).ln() * (m as f64).ln();
                q[d][m] = (0.8 + x / 2.4) as i32;
                n[d][m] = (0.2 + x / 3.3) as i32;
            }
        }
        Self {
            histories: Histories::new(),
            tt,
            net,
            acc,
            control,
            id,
            nodes: 0,
            seldepth: 0,
            stack: [EMPTY; MAX_PLY + 8],
            hashes: Vec::new(),
            pv: [[Move::NULL; MAX_PLY]; MAX_PLY],
            pv_len: [0; MAX_PLY],
            quiet_lmr: q,
            noisy_lmr: n,
            root_nodes: [0; 4096],
        }
    }
    fn tick(&mut self, ply: usize) -> bool {
        self.nodes += 1;
        self.seldepth = self.seldepth.max(ply);
        if self.nodes & 2047 == 0 {
            self.control.counters[self.id].store(self.nodes, Relaxed);
            if self.control.aborted() {
                self.control.stop.store(true, Relaxed);
            }
        }
        self.control.stop.load(Relaxed)
    }
    fn raw_eval(&mut self, b: &Board, ply: usize) -> i32 {
        let eval = if let (Some(net), Some(acc)) = (&self.net, &mut self.acc) {
            acc.evaluate(net, ply)
        } else {
            eval_hce::evaluate(b)
        };
        eval * (200 - b.halfmove.min(200) as i32) / 200
    }
    fn prepare(&mut self, b: &Board, ply: usize) {
        if let Some(a) = &mut self.acc {
            a.set(ply, b)
        }
    }
    fn prevs(&self, ply: usize) -> [usize; 3] {
        [
            self.stack[ply + 4].prev,
            self.stack[ply + 3].prev,
            self.stack[ply + 1].prev,
        ]
    }
    fn repetition(&self, b: &Board) -> bool {
        if self.hashes.len() < 3 {
            return false;
        }
        let current = self.hashes.len() - 1;
        let lower = current.saturating_sub(b.halfmove as usize);
        let mut i = current;
        while i >= lower + 2 {
            if self.hashes[i - 1] == 0 {
                break;
            }
            i -= 2;
            if self.hashes[i] == 0 {
                break;
            }
            if self.hashes[i] == b.hash {
                return true;
            }
        }
        false
    }
    fn draw(&self, b: &Board) -> bool {
        b.insufficient()
            || self.repetition(b)
            || b.halfmove >= 100 && (b.checkers == 0 || b.legal_moves().len > 0)
    }
    fn draw_score(&self) -> i32 {
        2 - (self.nodes & 3) as i32
    }
    fn child_setup(&mut self, b: &Board, m: Move, ply: usize, doubles: u8) {
        self.stack[ply + 5].prev = Histories::key(b, m);
        self.stack[ply + 5].mv = m;
        self.stack[ply + 5].excluded = Move::NULL;
        self.stack[ply + 5].double_ext = doubles;
    }
    fn update_pv(&mut self, ply: usize, m: Move) {
        self.pv[ply][ply] = m;
        let end = self.pv_len[ply + 1].max(ply + 1);
        for i in ply + 1..end {
            self.pv[ply][i] = self.pv[ply + 1][i]
        }
        self.pv_len[ply] = end;
    }
    fn qsearch(&mut self, b: &Board, mut alpha: i32, beta: i32, ply: usize, pvnode: bool) -> i32 {
        self.pv_len[ply] = ply;
        if self.tick(ply) {
            return 0;
        }
        self.prepare(b, ply);
        if self.draw(b) {
            return self.draw_score();
        }
        if ply >= MAX_PLY - 2 {
            return if b.checkers != 0 {
                0
            } else {
                self.raw_eval(b, ply)
            };
        }
        let in_check = b.checkers != 0;
        let old_alpha = alpha;
        let hit = self.tt.probe(b.hash, ply);
        if !pvnode && b.halfmove < 90 {
            if let Some(h) = hit {
                if h.bound == EXACT
                    || h.bound == LOWER && h.score >= beta
                    || h.bound == UPPER && h.score <= alpha
                {
                    return h.score;
                }
            }
        }
        let prev = self.stack[ply + 4].prev;
        let raw = if in_check {
            0
        } else {
            hit.map_or_else(|| self.raw_eval(b, ply), |h| h.eval)
        };
        let mut eval = if in_check {
            -INF
        } else {
            self.histories.corrected(b, raw, prev)
        };
        if let Some(h) = hit {
            if !in_check
                && (h.bound == EXACT
                    || h.bound == LOWER && h.score > eval
                    || h.bound == UPPER && h.score < eval)
            {
                eval = h.score
            }
        }
        let mut best = eval;
        let mut best_move = Move::NULL;
        if !in_check {
            if best >= beta {
                return best;
            }
            alpha = alpha.max(best)
        }
        let prevs = self.prevs(ply);
        let mut picker = Picker::new(b, hit.map_or(Move::NULL, |h| h.mv), Move::NULL, true);
        let mut legal = 0;
        while let Some(m) = picker.next(b, &self.histories, prevs) {
            if !in_check {
                if best > -MATE_BOUND {
                    if eval
                        + 150
                        + if m.capture() {
                            if b.mailbox[m.to()] < NONE {
                                VALUES[b.mailbox[m.to()] as usize % 6]
                            } else {
                                100
                            }
                        } else {
                            0
                        }
                        <= alpha
                        && !see_ge(b, m, 1)
                    {
                        continue;
                    }
                    if !see_ge(b, m, -50) {
                        continue;
                    }
                }
            }
            let mut child = *b;
            if !child.make_move(m) {
                continue;
            }
            legal += 1;
            self.tt.prefetch(child.hash);
            self.child_setup(b, m, ply, self.stack[ply + 4].double_ext);
            self.hashes.push(child.hash);
            let score = -self.qsearch(&child, -beta, -alpha, ply + 1, pvnode);
            self.hashes.pop();
            if self.control.stop.load(Relaxed) {
                return 0;
            }
            if score > best {
                best = score;
                best_move = m;
                if score > alpha {
                    alpha = score;
                    if pvnode {
                        self.update_pv(ply, m)
                    }
                    if score >= beta {
                        break;
                    }
                }
            }
        }
        if in_check && legal == 0 {
            return -MATE + ply as i32;
        }
        let bound = if best >= beta {
            LOWER
        } else if best > old_alpha {
            EXACT
        } else {
            UPPER
        };
        self.tt
            .store(b.hash, best_move, best, raw, 0, bound, pvnode, ply);
        best
    }
    fn search(
        &mut self,
        b: &Board,
        mut depth: i32,
        mut alpha: i32,
        mut beta: i32,
        ply: usize,
        pvnode: bool,
        cutnode: bool,
    ) -> i32 {
        if depth <= 0 {
            return self.qsearch(b, alpha, beta, ply, pvnode);
        }
        self.pv_len[ply] = ply;
        if self.tick(ply) {
            return 0;
        }
        self.prepare(b, ply);
        let root = ply == 0;
        let in_check = b.checkers != 0;
        let si = ply + 4;
        let excluded = self.stack[si].excluded;
        if !root {
            if self.draw(b) {
                return self.draw_score();
            }
            alpha = alpha.max(-MATE + ply as i32);
            beta = beta.min(MATE - ply as i32 - 1);
            if alpha >= beta {
                return alpha;
            }
        }
        if ply >= MAX_PLY - 2 {
            return if in_check { 0 } else { self.raw_eval(b, ply) };
        }
        let old_alpha = alpha;
        let hit = if excluded == Move::NULL {
            self.tt.probe(b.hash, ply)
        } else {
            None
        };
        let ttm = hit.map_or(Move::NULL, |h| h.mv);
        let ttpv = pvnode || hit.is_some_and(|h| h.pv);
        if !root && !pvnode && b.halfmove < 90 {
            if let Some(h) = hit {
                if h.depth >= depth
                    && (h.bound == EXACT
                        || h.bound == LOWER && h.score >= beta
                        || h.bound == UPPER && h.score <= alpha)
                {
                    return h.score;
                }
            }
        }
        let raw = if in_check {
            0
        } else {
            hit.map_or_else(|| self.raw_eval(b, ply), |h| h.eval)
        };
        let static_eval = if in_check {
            0
        } else {
            self.histories.corrected(b, raw, self.stack[si].prev)
        };
        let mut eval = static_eval;
        if let Some(h) = hit {
            if !in_check
                && (h.bound == EXACT
                    || h.bound == LOWER && h.score > eval
                    || h.bound == UPPER && h.score < eval)
            {
                eval = h.score
            }
        }
        self.stack[si].static_eval = static_eval;
        self.stack[si].in_check = in_check;
        let improving = !in_check
            && if !self.stack[si - 2].in_check {
                static_eval > self.stack[si - 2].static_eval
            } else {
                static_eval > self.stack[si - 4].static_eval
            };
        // Static-evaluation margins cannot prove a bound in the mate range.
        // In particular, razoring there can hide a quiet mating move.
        if !root
            && !pvnode
            && !in_check
            && excluded == Move::NULL
            && alpha.abs() < MATE_BOUND
            && beta.abs() < MATE_BOUND
        {
            if depth <= 8
                && eval.abs() < MATE_BOUND
                && eval - 75 * (depth - i32::from(improving)) >= beta
            {
                return (eval + beta) / 2;
            }
            if depth <= 4 && eval + 280 * depth < alpha {
                let score = self.qsearch(b, alpha - 1, alpha, ply, false);
                if score <= alpha {
                    return score;
                }
            }
            if depth >= 3
                && eval >= beta
                && static_eval >= beta - 20 * depth + 160
                && self.stack[si].mv != Move::NULL
                && (b.colors[b.stm] & !(b.pieces[PAWN] | b.pieces[KING])) != 0
                && beta.abs() < MATE_BOUND
            {
                let r = 4 + depth / 3 + ((eval - beta) / 200).clamp(0, 3);
                let child = b.null_move();
                self.child_setup(b, Move::NULL, ply, self.stack[si].double_ext);
                self.hashes.push(0);
                let score = -self.search(
                    &child,
                    depth - r,
                    -beta,
                    -beta + 1,
                    ply + 1,
                    false,
                    !cutnode,
                );
                self.hashes.pop();
                if self.control.stop.load(Relaxed) {
                    return 0;
                }
                if score >= beta {
                    return if score >= MATE_BOUND { beta } else { score };
                }
            }
            if depth >= 5
                && beta.abs() < MATE_BOUND
                && !hit.is_some_and(|h| h.depth >= depth - 3 && h.score < beta + 200)
            {
                let pcbeta = beta + 200;
                let prevs = self.prevs(ply);
                let mut picker = Picker::new(b, ttm, Move::NULL, true);
                while let Some(m) = picker.next(b, &self.histories, prevs) {
                    if !m.noisy() || !see_ge(b, m, pcbeta - static_eval) {
                        continue;
                    }
                    let mut child = *b;
                    if !child.make_move(m) {
                        continue;
                    }
                    self.child_setup(b, m, ply, self.stack[si].double_ext);
                    self.hashes.push(child.hash);
                    let mut score = -self.qsearch(&child, -pcbeta, -pcbeta + 1, ply + 1, false);
                    if score >= pcbeta {
                        score = -self.search(
                            &child,
                            depth - 4,
                            -pcbeta,
                            -pcbeta + 1,
                            ply + 1,
                            false,
                            !cutnode,
                        )
                    }
                    self.hashes.pop();
                    if self.control.stop.load(Relaxed) {
                        return 0;
                    }
                    if score >= pcbeta {
                        self.tt
                            .store(b.hash, m, score, raw, depth - 3, LOWER, ttpv, ply);
                        return score;
                    }
                }
            }
        }
        if depth >= 4 && ttm == Move::NULL && (pvnode || cutnode) {
            depth -= 1
        }
        let prevs = self.prevs(ply);
        let mut picker = Picker::new(b, ttm, self.stack[si].killer, false);
        let threats = b.threats();
        picker.set_threats(threats);
        let mut best = -INF;
        let mut best_move = Move::NULL;
        let mut legal = 0usize;
        let mut tried = [Move::NULL; 256];
        let mut ntried = 0;
        let mut quiets = 0;
        let doubles = self.stack[si].double_ext;
        while let Some(m) = picker.next(b, &self.histories, prevs) {
            if m == excluded {
                continue;
            }
            let noisy = m.noisy();
            let hist = if noisy {
                self.histories.capture(b, m)
            } else {
                self.histories.quiet(b, m, threats, prevs)
            };
            let lmr_depth =
                (depth - self.quiet_lmr[depth.min(245) as usize][(legal + 1).min(255)]).max(0);
            if !root
                && !in_check
                && best > -MATE_BOUND
                && legal > 0
                && alpha.abs() < MATE_BOUND
                && beta.abs() < MATE_BOUND
            {
                if !noisy {
                    quiets += 1;
                    if depth <= 8 && quiets > (3 + depth * depth) / (2 - i32::from(improving)) {
                        continue;
                    }
                    if lmr_depth <= 8 && static_eval + 100 + 100 * lmr_depth <= alpha {
                        continue;
                    }
                    if depth <= 4 && hist < -2500 * depth {
                        continue;
                    }
                }
                if depth <= 8
                    && !see_ge(
                        b,
                        m,
                        if noisy {
                            -100 * depth
                        } else {
                            -25 * lmr_depth * lmr_depth
                        },
                    )
                {
                    continue;
                }
            }
            let mut child = *b;
            if !child.make_move(m) {
                continue;
            }
            let gives_check = child.checkers != 0;
            legal += 1;
            let before = self.nodes;
            let mut extension = 0;
            if !root && m == ttm && excluded == Move::NULL && depth >= 7 {
                if let Some(h) = hit {
                    if h.depth >= depth - 3
                        && (h.bound == LOWER || h.bound == EXACT)
                        && h.score.abs() < MATE_BOUND
                    {
                        let sbeta = h.score - depth;
                        self.stack[si].excluded = m;
                        let singular =
                            self.search(b, (depth - 1) / 2, sbeta - 1, sbeta, ply, false, cutnode);
                        self.stack[si].excluded = Move::NULL;
                        self.prepare(b, ply);
                        if self.control.stop.load(Relaxed) {
                            return 0;
                        }
                        if singular < sbeta {
                            extension = 1;
                            if !pvnode && singular < sbeta - 20 && doubles < 6 {
                                extension = 2
                            }
                        } else if sbeta >= beta {
                            return sbeta;
                        } else if h.score >= beta {
                            extension = if pvnode { -1 } else { -2 }
                        } else if cutnode {
                            extension = -2
                        }
                    }
                }
            }
            if in_check && depth <= 3 {
                extension = extension.max(1)
            }
            let mut newdepth = depth - 1 + extension;
            self.child_setup(b, m, ply, doubles + u8::from(extension == 2));
            self.hashes.push(child.hash);
            self.tt.prefetch(child.hash);
            let mut score;
            if legal == 1 {
                score = -self.search(&child, newdepth, -beta, -alpha, ply + 1, pvnode, false)
            } else {
                let mut reduction = 0;
                if depth >= 2
                    && newdepth > 0
                    && beta.abs() < MATE_BOUND
                    && legal > if pvnode { 2 } else { 1 }
                {
                    reduction = if noisy {
                        self.noisy_lmr[depth.min(245) as usize][legal.min(255)]
                    } else {
                        self.quiet_lmr[depth.min(245) as usize][legal.min(255)]
                    };
                    reduction += i32::from(!pvnode) - i32::from(ttpv)
                        + i32::from(cutnode) * (1 + i32::from(!noisy))
                        + i32::from(!improving)
                        - i32::from(gives_check)
                        - hist / 8192;
                    reduction = reduction.clamp(1, newdepth.max(1));
                }
                score = -self.search(
                    &child,
                    newdepth - reduction,
                    -alpha - 1,
                    -alpha,
                    ply + 1,
                    false,
                    true,
                );
                if reduction > 0 && score > alpha {
                    if score > best + 40 + 2 * newdepth {
                        newdepth += 1
                    } else if score < best + newdepth {
                        newdepth -= 1
                    }
                    score = -self.search(
                        &child,
                        newdepth,
                        -alpha - 1,
                        -alpha,
                        ply + 1,
                        false,
                        !cutnode,
                    );
                }
                if pvnode && score > alpha {
                    score = -self.search(&child, newdepth, -beta, -alpha, ply + 1, true, false)
                }
            }
            self.hashes.pop();
            if root {
                self.root_nodes[m.from() * 64 + m.to()] += self.nodes - before
            }
            if self.control.stop.load(Relaxed) {
                return 0;
            }
            tried[ntried] = m;
            ntried += 1;
            if score > best {
                best = score;
                best_move = m;
                if score > alpha {
                    alpha = score;
                    if pvnode {
                        self.update_pv(ply, m)
                    }
                    if score >= beta {
                        let bonus = (300 * depth - 150).clamp(0, 2500);
                        self.histories.update(b, m, threats, prevs, bonus);
                        if !noisy {
                            self.stack[si].killer = m
                        }
                        for &bad in &tried[..ntried - 1] {
                            self.histories.update(b, bad, threats, prevs, -bonus)
                        }
                        break;
                    }
                }
            }
        }
        if legal == 0 {
            return if excluded != Move::NULL {
                alpha
            } else if in_check {
                -MATE + ply as i32
            } else {
                self.draw_score()
            };
        }
        if excluded == Move::NULL {
            let bound = if best >= beta {
                LOWER
            } else if best > old_alpha {
                EXACT
            } else {
                UPPER
            };
            self.tt
                .store(b.hash, best_move, best, raw, depth, bound, ttpv, ply);
            if !in_check
                && !best_move.noisy()
                && best.abs() < MATE_BOUND
                && (bound == EXACT
                    || bound == LOWER && best > static_eval
                    || bound == UPPER && best < static_eval)
            {
                self.histories
                    .correction_update(b, self.stack[si].prev, best - static_eval, depth)
            }
        }
        best
    }
    pub fn iterative(&mut self, b: &Board, game_hashes: &[u64]) -> Result {
        self.nodes = 0;
        self.seldepth = 0;
        self.stack.fill(EMPTY);
        self.hashes = game_hashes.to_vec();
        if self.hashes.last() != Some(&b.hash) {
            self.hashes.push(b.hash)
        }
        self.root_nodes.fill(0);
        let legal = b.legal_moves();
        let mut result = Result {
            best: legal.moves[0],
            score: 0,
            depth: 0,
            nodes: 0,
            pv: Vec::new(),
        };
        if legal.len == 0 {
            result.best = Move::NULL;
            result.score = if b.checkers != 0 { -MATE } else { 0 };
            return result;
        }
        let mut stable = 0usize;
        let mut last_score = 0;
        let maxdepth = self.control.limits.depth;
        for depth in 1..=maxdepth {
            if self.control.stop.load(Relaxed) {
                break;
            }
            let mut delta = 12;
            let mut alpha = if depth >= 4 {
                result.score - delta
            } else {
                -INF
            };
            let mut beta = if depth >= 4 {
                result.score + delta
            } else {
                INF
            };
            let mut search_depth = depth;
            let score = loop {
                let score = self.search(b, search_depth, alpha, beta, 0, true, false);
                if self.control.stop.load(Relaxed) {
                    break 0;
                }
                if score <= alpha {
                    beta = (alpha + beta) / 2;
                    alpha = (score - delta).max(-INF);
                    search_depth = depth;
                } else if score >= beta {
                    beta = (score + delta).min(INF);
                    search_depth = (search_depth - 1).max(depth - 2).max(1);
                } else {
                    break score;
                }
                delta = (delta * 2).min(INF);
            };
            if self.control.stop.load(Relaxed) {
                break;
            }
            let best = self.pv[0][0];
            if best == result.best {
                stable = (stable + 1).min(4)
            } else {
                stable = 0
            }
            let old_score = result.score;
            result = Result {
                best,
                score,
                depth,
                nodes: self.nodes,
                pv: self.pv[0][..self.pv_len[0]].to_vec(),
            };
            self.control.counters[self.id].store(self.nodes, Relaxed);
            if self.id == 0 {
                if let Ok(mut pv) = self.control.last_pv.lock() {
                    *pv = result.pv.clone();
                }
                if self.control.output {
                    let time = self.control.elapsed().max(1);
                    let nodes = self.control.total_nodes();
                    let sc = if score.abs() > MATE_BOUND {
                        format!(
                            "mate {}",
                            if score > 0 {
                                (MATE - score + 1) / 2
                            } else {
                                -(MATE + score + 1) / 2
                            }
                        )
                    } else {
                        format!("cp {score}")
                    };
                    println!("info depth {depth} seldepth {} multipv 1 score {sc} nodes {nodes} nps {} hashfull {} time {time} pv {}",self.seldepth,nodes*1000/time,self.tt.hashfull(),result.pv.iter().map(|m|m.uci()).collect::<Vec<_>>().join(" "));
                }
                if !self.control.limits.infinite {
                    let frac = self.root_nodes[best.from() * 64 + best.to()] as f64
                        / self.nodes.max(1) as f64;
                    let stability = [2.5, 1.2, 0.9, 0.8, 0.75][stable];
                    let drop = (1.0 + (last_score - score).max(0) as f64 / 100.0).min(1.8);
                    let soft =
                        self.control.limits.soft_ms as f64 * (1.5 - frac) * 1.35 * stability * drop;
                    // Pondering time counts toward the soft limit; if it is already used up,
                    // keep searching but move immediately on ponderhit (Stockfish-style).
                    let time_up = self.control.elapsed_total() as f64 >= soft;
                    if self.control.pondering.load(SeqCst) {
                        if time_up {
                            self.control.stop_on_ponderhit.store(true, SeqCst);
                            if !self.control.pondering.load(SeqCst) {
                                break; // ponderhit raced with the store above
                            }
                        }
                    } else if time_up
                        || self.nodes >= self.control.limits.nodes
                        || (self.control.limits.mate > 0
                            && score.abs() > MATE_BOUND
                            && MATE - score.abs() <= 2 * self.control.limits.mate)
                    {
                        break;
                    }
                }
            }
            last_score = old_score;
        }
        self.control.counters[self.id].store(self.nodes, Relaxed);
        result.nodes = self.nodes;
        result
    }
}
