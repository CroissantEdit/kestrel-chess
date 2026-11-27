use crate::{
    board::Board,
    nnue::{self, Network},
    search::Searcher,
    time::{self, Control},
    tt::Table,
    types::*,
};
use std::{
    io::{self, BufRead, Write},
    sync::{atomic::Ordering::*, Arc},
    thread::JoinHandle,
};
struct Engine {
    board: Board,
    hashes: Vec<u64>,
    tt: Arc<Table>,
    net: Option<Arc<Network>>,
    threads: usize,
    overhead: u64,
    control: Option<Arc<Control>>,
    worker: Option<JoinHandle<Vec<Searcher>>>,
    pool: Vec<Searcher>,
}
impl Engine {
    fn new() -> Self {
        let b = Board::start();
        Self {
            board: b,
            hashes: vec![b.hash],
            tt: Arc::new(Table::new(64)),
            net: Network::embedded(),
            threads: 1,
            overhead: 50,
            control: None,
            worker: None,
            pool: Vec::new(),
        }
    }
    fn finish(&mut self, stop: bool) {
        if stop {
            if let Some(c) = &self.control {
                c.stop.store(true, Relaxed)
            }
        }
        if let Some(w) = self.worker.take() {
            match w.join() {
                Ok(p) => self.pool = p,
                Err(_) => eprintln!("info string search thread panicked"),
            }
        }
        self.control = None;
    }
    fn go(&mut self, tokens: &[&str]) {
        self.finish(true);
        self.tt.age();
        let limits = time::parse(tokens, self.board.stm, self.overhead);
        let control = Arc::new(Control::new(limits, self.threads, true));
        let ctrl = control.clone();
        self.control = Some(control);
        let tt = self.tt.clone();
        let net = self.net.clone();
        let b = self.board;
        let hashes = self.hashes.clone();
        let threads = self.threads;
        let mut pool = std::mem::take(&mut self.pool);
        self.worker = Some(
            std::thread::Builder::new()
                .name("kestrel-main".into())
                .stack_size(64 * 1024 * 1024)
                .spawn(move || {
                    while pool.len() < threads {
                        pool.push(Searcher::new(
                            tt.clone(),
                            net.clone(),
                            ctrl.clone(),
                            pool.len(),
                        ))
                    }
                    pool.truncate(threads);
                    for (id, s) in pool.iter_mut().enumerate() {
                        s.control = ctrl.clone();
                        s.id = id;
                    }
                    let mut main = pool.remove(0);
                    let mut workers = Vec::new();
                    for mut s in pool {
                        let h = hashes.clone();
                        workers.push(
                            std::thread::Builder::new()
                                .name(format!("kestrel-{}", s.id))
                                .stack_size(64 * 1024 * 1024)
                                .spawn(move || {
                                    s.iterative(&b, &h);
                                    s
                                })
                                .expect("spawn helper"),
                        );
                    }
                    let result = main.iterative(&b, &hashes);
                    while !ctrl.stop.load(Relaxed)
                        && (ctrl.pondering.load(Acquire) || ctrl.limits.infinite)
                    {
                        std::thread::sleep(std::time::Duration::from_millis(1))
                    }
                    ctrl.stop.store(true, Relaxed);
                    let mut out = vec![main];
                    for w in workers {
                        out.push(w.join().expect("helper search panicked"))
                    }
                    let ponder = result.pv.get(1).copied().unwrap_or(Move::NULL);
                    if ponder != Move::NULL {
                        println!("bestmove {} ponder {}", result.best.uci(), ponder.uci())
                    } else {
                        println!("bestmove {}", result.best.uci())
                    }
                    out
                })
                .expect("spawn main search"),
        );
    }
    fn position(&mut self, args: &[&str]) {
        self.finish(true);
        let end = args
            .iter()
            .position(|&s| s == "moves")
            .unwrap_or(args.len());
        let b = if args.first() == Some(&"startpos") {
            Ok(Board::start())
        } else if args.first() == Some(&"fen") {
            Board::fen(&args[1..end].join(" "))
        } else {
            Err("expected startpos or fen".into())
        };
        match b {
            Ok(mut b) => {
                let mut hashes = vec![b.hash];
                if end < args.len() {
                    for s in &args[end + 1..] {
                        if let Some(m) = b.parse_move(s) {
                            b.make_move(m);
                            hashes.push(b.hash);
                        } else {
                            println!("info string illegal move {s}");
                            break;
                        }
                    }
                }
                self.board = b;
                self.hashes = hashes;
            }
            Err(e) => println!("info string invalid position: {e}"),
        }
    }
    fn option(&mut self, args: &[&str]) {
        let value = args
            .iter()
            .position(|&s| s == "value")
            .unwrap_or(args.len());
        let name = args[usize::from(args.first() == Some(&"name"))..value]
            .join(" ")
            .to_lowercase();
        let val = if value < args.len() {
            args[value + 1..].join(" ")
        } else {
            String::new()
        };
        self.finish(true);
        match name.as_str() {
            "hash" => {
                if let Ok(mb) = val.parse::<usize>() {
                    self.tt = Arc::new(Table::new(mb.clamp(1, 65536)));
                    self.pool.clear();
                }
            }
            "threads" => {
                if let Ok(n) = val.parse::<usize>() {
                    self.threads = n.clamp(1, 128);
                }
            }
            "move overhead" => {
                if let Ok(n) = val.parse() {
                    self.overhead = n
                }
            }
            "evalfile" => {
                if val.is_empty() || val == "<empty>" {
                    self.net = Network::embedded();
                    self.pool.clear();
                    self.tt.clear();
                } else {
                    match std::fs::read(&val)
                        .map_err(|e| e.to_string())
                        .and_then(|v| Network::load(&v))
                    {
                        Ok(net) => {
                            println!(
                                "info string loaded network {} input buckets {} output buckets",
                                net.inputs, net.outputs
                            );
                            self.net = Some(net);
                            self.pool.clear();
                            self.tt.clear();
                        }
                        Err(e) => println!("info string EvalFile: {e}"),
                    }
                }
            }
            _ => (),
        }
    }
}
pub fn run() {
    let mut e = Engine::new();
    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let tokens: Vec<&str> = line.split_whitespace().collect();
        let Some((&cmd, args)) = tokens.split_first() else {
            continue;
        };
        match cmd {
            "uci" => {
                println!("id name Kestrel 1.0\nid author Kestrel developers\noption name Hash type spin default 64 min 1 max 65536\noption name Threads type spin default 1 min 1 max 128\noption name EvalFile type string default <empty>\noption name Move Overhead type spin default 50 min 0 max 5000\noption name Ponder type check default false\nuciok");
            }
            "isready" => println!("readyok"),
            "setoption" => e.option(args),
            "ucinewgame" => {
                e.finish(true);
                e.tt.clear();
                for s in &mut e.pool {
                    s.histories.clear();
                }
            }
            "position" => e.position(args),
            "go" => {
                if args.first() == Some(&"perft") {
                    perft(
                        &e.board,
                        args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1),
                        true,
                    )
                } else {
                    e.go(args)
                }
            }
            "stop" => e.finish(true),
            "ponderhit" => {
                if let Some(c) = &e.control {
                    c.ponderhit()
                }
            }
            "quit" => {
                e.finish(true);
                return;
            }
            "perft" | "divide" => {
                e.finish(true);
                perft(
                    &e.board,
                    args.first().and_then(|s| s.parse().ok()).unwrap_or(1),
                    cmd == "divide",
                )
            }
            "perftall" => {
                e.finish(true);
                crate::bench::perft_all();
            }
            "bench" => {
                e.finish(true);
                crate::bench::run(args.first().and_then(|s| s.parse().ok()).unwrap_or(10));
            }
            "eval" => {
                let raw = e.net.as_ref().map_or_else(
                    || crate::eval_hce::evaluate(&e.board),
                    |n| nnue::evaluate_fresh(n, &e.board),
                );
                println!(
                    "info string eval {} cp raw {} cp evaluator {}",
                    raw * (200 - e.board.halfmove.min(200) as i32) / 200,
                    raw,
                    if e.net.is_some() { "NNUE" } else { "HCE" }
                );
            }
            "d" => {
                println!(
                    "info string fen {} hash {:016x}",
                    e.board.to_fen(),
                    e.board.hash
                );
                for r in (0..8).rev() {
                    let row: String = (0..8)
                        .map(|f| {
                            let pc = e.board.mailbox[r * 8 + f];
                            if pc == NONE {
                                '.'
                            } else {
                                b"PNBRQKpnbrqk"[pc as usize] as char
                            }
                        })
                        .collect();
                    println!("info string {row}");
                }
            }
            "datagen" => {
                e.finish(true);
                crate::datagen::run_with_net(&args.join(" "), e.net.clone());
            }
            _ => (),
        }
        let _ = io::stdout().flush();
    }
    e.finish(true);
}
fn perft(b: &Board, d: u32, divide: bool) {
    let start = std::time::Instant::now();
    let nodes = if divide && d > 0 {
        let mut n = 0;
        for m in b.legal_moves().iter() {
            let mut child = *b;
            child.make_move(m);
            let v = crate::movegen::perft(&child, d - 1);
            println!("{}: {}", m.uci(), v);
            n += v;
        }
        n
    } else {
        crate::movegen::perft(b, d)
    };
    let secs = start.elapsed().as_secs_f64();
    println!(
        "perft {d}: {nodes} nodes in {:.3}s {:.3} Mnps",
        secs,
        nodes as f64 / secs / 1e6
    );
}
