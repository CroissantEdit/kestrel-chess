use crate::{
    board::Board,
    nnue::Network,
    search::Searcher,
    time::{Control, Limits},
    tt::Table,
    types::*,
    zobrist,
};
use std::{
    fs::File,
    io::{BufWriter, Write},
    sync::{
        atomic::{AtomicU64, Ordering::*},
        Arc,
    },
    time::Instant,
};
#[derive(Clone, Debug)]
pub struct Record(pub [u8; 32]);
impl Record {
    pub fn encode(b: &Board, score: i32, result: u8) -> Self {
        let mut r = [0; 32];
        r[..8].copy_from_slice(&b.occ().to_le_bytes());
        let mut occ = b.occ();
        let mut i = 0;
        while occ != 0 {
            let sq = pop(&mut occ);
            let pc = b.mailbox[sq] as usize;
            let nibble = (pc / 6 * 8 + pc % 6) as u8;
            r[8 + i / 2] |= nibble << ((i % 2) * 4);
            i += 1;
        }
        r[24..26]
            .copy_from_slice(&(score.clamp(i16::MIN as i32, i16::MAX as i32) as i16).to_le_bytes());
        r[26] = result;
        r[27] = b.stm as u8;
        r[28] = b.halfmove.min(255) as u8;
        r[30..32].copy_from_slice(&b.fullmove.to_le_bytes());
        Self(r)
    }
    pub fn decode(&self) -> Result<Board, String> {
        let r = &self.0;
        let mut occ = u64::from_le_bytes(r[..8].try_into().unwrap());
        if occ.count_ones() > 32 || r[26] > 2 || r[27] > 1 || r[29] != 0 {
            return Err("invalid record".into());
        }
        let mut b = Board::empty();
        let mut i = 0;
        while occ != 0 {
            let sq = pop(&mut occ);
            let n = (r[8 + i / 2] >> ((i % 2) * 4)) & 15;
            if n & 7 > 5 {
                return Err("invalid packed piece".into());
            }
            b.add((n / 8) * 6 + (n & 7), sq);
            i += 1;
        }
        for c in 0..2 {
            if (b.pieces[KING] & b.colors[c]).count_ones() != 1 {
                return Err("record needs both kings".into());
            }
        }
        b.stm = r[27] as usize;
        b.halfmove = r[28] as u16;
        b.fullmove = u16::from_le_bytes(r[30..32].try_into().unwrap());
        let fen = b.to_fen();
        Board::fen(&fen)
    }
}
fn opt(args: &str, key: &str, default: u64) -> u64 {
    args.split_whitespace()
        .find_map(|s| {
            s.strip_prefix(&format!("{key}="))
                .and_then(|s| s.parse().ok())
        })
        .unwrap_or(default)
}
pub fn run(args: &str) {
    run_with_net(args, Network::embedded());
}
pub fn run_with_net(args: &str, net: Option<Arc<Network>>) {
    let threads = opt(args, "threads", 1).clamp(1, 128) as usize;
    let games = opt(args, "games", 100);
    let nodes = opt(args, "nodes", 5000).max(1);
    let randply = opt(args, "randply", 8) as usize;
    let seed = opt(args, "seed", 0x4b65737472656c);
    let out = args
        .split_whitespace()
        .find_map(|s| s.strip_prefix("out="))
        .unwrap_or("selfplay.kbin")
        .to_string();
    let next = Arc::new(AtomicU64::new(0));
    let done = Arc::new(AtomicU64::new(0));
    let positions = Arc::new(AtomicU64::new(0));
    let start = Instant::now();
    let mut workers = Vec::new();
    for id in 0..threads {
        let next = next.clone();
        let done = done.clone();
        let positions = positions.clone();
        let out = out.clone();
        let net = net.clone();
        workers.push(
            std::thread::Builder::new()
                .name(format!("datagen-{id}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || -> std::io::Result<()> {
                    let file = format!("{out}_t{id}");
                    if let Some(parent) = std::path::Path::new(&file).parent() {
                        if !parent.as_os_str().is_empty() {
                            std::fs::create_dir_all(parent)?;
                        }
                    }
                    let mut writer = BufWriter::new(File::create(file)?);
                    let tt = Arc::new(Table::new(16));
                    let mut s = Searcher::new(
                        tt.clone(),
                        net,
                        Arc::new(Control::new(Limits::default(), 1, false)),
                        0,
                    );
                    let mut rng = seed.wrapping_add(id as u64 * 0x9e3779b9);
                    let mut last_report = Instant::now();
                    loop {
                        let game = next.fetch_add(1, Relaxed);
                        if game >= games {
                            break;
                        }
                        tt.clear();
                        s.histories.clear();
                        let (mut b, mut hashes) = loop {
                            let mut b = Board::start();
                            let mut hashes = vec![b.hash];
                            let mut failed = false;
                            let opening = randply + (zobrist::random(&mut rng) & 1) as usize;
                            for _ in 0..opening {
                                let list = b.legal_moves();
                                if list.len == 0 {
                                    failed = true;
                                    break;
                                }
                                let m = list.moves[zobrist::random(&mut rng) as usize % list.len];
                                b.make_move(m);
                                hashes.push(b.hash);
                            }
                            if failed || b.legal_moves().len == 0 || b.insufficient() {
                                continue;
                            }
                            s.control = Arc::new(Control::new(
                                Limits {
                                    depth: 5,
                                    nodes: 1000,
                                    hard_nodes: 20000,
                                    ..Limits::default()
                                },
                                1,
                                false,
                            ));
                            if s.iterative(&b, &hashes).score.abs() > 1000 {
                                continue;
                            }
                            break (b, hashes);
                        };
                        let mut records = Vec::new();
                        let mut win_run = 0;
                        let mut last_winner = 2;
                        let mut draw_run = 0;
                        let mut result = 1;
                        loop {
                            let list = b.legal_moves();
                            if list.len == 0 {
                                result = if b.checkers == 0 {
                                    1
                                } else if b.stm == 0 {
                                    0
                                } else {
                                    2
                                };
                                break;
                            }
                            if b.halfmove >= 100
                                || b.insufficient()
                                || hashes.iter().filter(|&&h| h == b.hash).count() >= 3
                            {
                                break;
                            }
                            s.control = Arc::new(Control::new(
                                Limits {
                                    nodes,
                                    hard_nodes: nodes.saturating_mul(20),
                                    ..Limits::default()
                                },
                                1,
                                false,
                            ));
                            tt.age();
                            let search = s.iterative(&b, &hashes);
                            if search.best == Move::NULL {
                                break;
                            }
                            let white = if b.stm == 0 {
                                search.score
                            } else {
                                -search.score
                            };
                            if b.checkers == 0
                                && !search.best.noisy()
                                && search.score.abs() < MATE_BOUND
                            {
                                records.push(Record::encode(&b, white, 1));
                            }
                            if search.score.abs() >= 2500 {
                                let winner = usize::from(white < 0);
                                if winner == last_winner {
                                    win_run += 1
                                } else {
                                    win_run = 1;
                                    last_winner = winner
                                }
                                if win_run >= 4 {
                                    result = if winner == 0 { 2 } else { 0 };
                                    break;
                                }
                            } else {
                                win_run = 0
                            }
                            if b.fullmove >= 40 && search.score.abs() <= 10 {
                                draw_run += 1;
                                if draw_run >= 12 {
                                    break;
                                }
                            } else {
                                draw_run = 0
                            }
                            if !b.make_move(search.best) {
                                return Err(std::io::Error::other("search produced illegal move"));
                            }
                            hashes.push(b.hash);
                        }
                        for r in &mut records {
                            r.0[26] = result;
                            debug_assert!(r.decode().is_ok());
                            writer.write_all(&r.0)?;
                        }
                        writer.flush()?;
                        positions.fetch_add(records.len() as u64, Relaxed);
                        let n = done.fetch_add(1, Relaxed) + 1;
                        if last_report.elapsed().as_secs() >= 30 {
                            let pos = positions.load(Relaxed);
                            println!(
                                "info string datagen games {n}/{games} positions {pos} {:.1} pos/s",
                                pos as f64 / start.elapsed().as_secs_f64()
                            );
                            last_report = Instant::now();
                        }
                    }
                    writer.flush()?;
                    Ok(())
                })
                .expect("spawn datagen"),
        );
    }
    let mut ok = true;
    for w in workers {
        match w.join() {
            Ok(Ok(())) => (),
            Ok(Err(e)) => {
                eprintln!("datagen IO error: {e}");
                ok = false
            }
            Err(_) => {
                eprintln!("datagen worker panicked");
                ok = false
            }
        }
    }
    let pos = positions.load(Relaxed);
    println!(
        "datagen {} games {} positions {} seconds {:.3} pos/s {:.1}",
        if ok { "complete" } else { "FAILED" },
        done.load(Relaxed),
        pos,
        start.elapsed().as_secs_f64(),
        pos as f64 / start.elapsed().as_secs_f64()
    );
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn records_roundtrip() {
        let mut b = Board::start();
        let mut rng = 931;
        for _ in 0..2000 {
            let r = Record::encode(&b, 123, 2);
            let d = r.decode().unwrap();
            assert_eq!(d.occ(), b.occ());
            assert_eq!(d.mailbox, b.mailbox);
            assert_eq!(d.colors, b.colors);
            assert_eq!(d.stm, b.stm);
            assert_eq!(d.halfmove, b.halfmove.min(255));
            assert_eq!(d.fullmove, b.fullmove);
            let moves = b.legal_moves();
            if moves.len == 0 {
                b = Board::start()
            } else {
                b.make_move(moves.moves[zobrist::random(&mut rng) as usize % moves.len]);
            }
        }
    }
    #[test]
    fn smoke_file_roundtrip() {
        let path = std::path::Path::new("../data");
        if let Ok(files) = std::fs::read_dir(path) {
            let mut count = 0;
            for f in files.flatten() {
                if f.file_name().to_string_lossy().starts_with("smoke.kbin_t") {
                    let bytes = std::fs::read(f.path()).unwrap();
                    assert_eq!(bytes.len() % 32, 0);
                    for c in bytes.chunks_exact(32) {
                        let r = Record(c.try_into().unwrap());
                        let b = r.decode().unwrap();
                        assert_eq!(
                            b.occ().count_ones(),
                            u64::from_le_bytes(c[..8].try_into().unwrap()).count_ones()
                        );
                        assert_eq!(b.stm, c[27] as usize);
                        count += 1;
                    }
                }
            }
            println!("decoded {count} smoke records");
        }
    }
}
