use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering::*},
    Mutex,
};
use std::time::Instant;
#[derive(Clone, Debug)]
pub struct Limits {
    pub depth: i32,
    pub nodes: u64,
    pub hard_nodes: u64,
    pub soft_ms: u64,
    pub hard_ms: u64,
    pub infinite: bool,
    pub ponder: bool,
    pub mate: i32,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            depth: 245,
            nodes: u64::MAX,
            hard_nodes: u64::MAX,
            soft_ms: u64::MAX,
            hard_ms: u64::MAX,
            infinite: false,
            ponder: false,
            mate: 0,
        }
    }
}
pub struct Control {
    pub stop: AtomicBool,
    pub pondering: AtomicBool,
    /// Set while pondering once the soft limit is used up: stop as soon as ponderhit arrives.
    pub stop_on_ponderhit: AtomicBool,
    pub counters: Vec<AtomicU64>,
    pub origin: Instant,
    pub epoch: AtomicU64,
    pub limits: Limits,
    pub output: bool,
    pub last_pv: Mutex<Vec<crate::types::Move>>,
}
impl Control {
    pub fn new(limits: Limits, threads: usize, output: bool) -> Self {
        Self {
            stop: AtomicBool::new(false),
            pondering: AtomicBool::new(limits.ponder),
            stop_on_ponderhit: AtomicBool::new(false),
            counters: (0..threads).map(|_| AtomicU64::new(0)).collect(),
            origin: Instant::now(),
            epoch: AtomicU64::new(0),
            limits,
            output,
            last_pv: Mutex::new(Vec::new()),
        }
    }
    pub fn elapsed(&self) -> u64 {
        (self.origin.elapsed().as_millis() as u64).saturating_sub(self.epoch.load(Relaxed))
    }
    /// Milliseconds since `go`, including time spent pondering (used for the soft limit:
    /// a ponder search on the move actually played is real thinking on this position).
    pub fn elapsed_total(&self) -> u64 {
        self.origin.elapsed().as_millis() as u64
    }
    pub fn ponderhit(&self) {
        self.epoch
            .store(self.origin.elapsed().as_millis() as u64, Relaxed);
        self.pondering.store(false, SeqCst);
        if self.stop_on_ponderhit.load(SeqCst) {
            self.stop.store(true, Release);
        }
    }
    pub fn total_nodes(&self) -> u64 {
        self.counters.iter().map(|a| a.load(Relaxed)).sum()
    }
    pub fn aborted(&self) -> bool {
        self.stop.load(Relaxed)
            || self.total_nodes() >= self.limits.hard_nodes
            || (!self.limits.infinite
                && !self.pondering.load(Acquire)
                && self.elapsed() >= self.limits.hard_ms)
    }
}
pub fn parse(tokens: &[&str], stm: usize, overhead: u64) -> Limits {
    let mut l = Limits::default();
    let mut time = [0u64; 2];
    let mut inc = [0u64; 2];
    let mut mtg = 0;
    let mut movetime = None;
    let mut i = 0;
    while i < tokens.len() {
        let val = tokens
            .get(i + 1)
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        match tokens[i] {
            "wtime" => time[0] = val,
            "btime" => time[1] = val,
            "winc" => inc[0] = val,
            "binc" => inc[1] = val,
            "movestogo" => mtg = val,
            "movetime" => movetime = Some(val),
            "depth" => l.depth = (val as i32).clamp(1, 245),
            "nodes" => {
                l.nodes = val.max(1);
                l.hard_nodes = val.max(1)
            }
            "mate" => {
                // Reductions make nominal depth differ from proof distance.
                // Continue until the requested mate is proved or stop is sent.
                l.mate = val.min(122) as i32;
            }
            "infinite" => l.infinite = true,
            "ponder" => l.ponder = true,
            _ => (),
        }
        i += 1;
    }
    if let Some(ms) = movetime {
        l.soft_ms = ms.saturating_sub(overhead).max(1);
        l.hard_ms = l.soft_ms;
    } else if time[stm] > 0 {
        let t = time[stm] as f64;
        // Network/GUI latency is paid on every move, so only the rest of the increment is usable.
        let inc = inc[stm].saturating_sub(overhead) as f64;
        let soft = if mtg > 0 {
            t / mtg as f64 * 0.8 + 0.85 * inc
        } else {
            0.054 * t + 0.85 * inc
        };
        let hard = if mtg > 0 {
            t / mtg as f64 * 3.0 + 0.85 * inc
        } else {
            0.3 * t + 0.85 * inc
        };
        l.soft_ms = (soft as u64).saturating_sub(overhead).max(1);
        // Never plan to use more than 80% of what is left on the clock (latency safety).
        let left = time[stm].saturating_sub(overhead);
        l.hard_ms = (hard as u64).min(left * 4 / 5).max(1);
        // Short clock relative to the increment: never plan more than half of what is left
        // (stops repeated hard-limit moves from draining the clock in e.g. 1+2 endgames).
        l.hard_ms = l.hard_ms.min((left / 2).max(l.soft_ms)).max(1);
        l.soft_ms = l.soft_ms.min(l.hard_ms);
    }
    l
}
