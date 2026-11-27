//! Import externally evaluated positions (e.g. the CC0 Lichess evaluation database)
//! into .kbin records. Input on stdin, either raw Lichess eval-DB JSON lines
//! (`convertjson`) or "FEN \t white_cp \t best_uci_move" lines (`convert`).
//! Records get result = 255 ("unknown"): the trainer uses WDL weight 0 for them.
use crate::{board::Board, datagen::Record, types::*};
use std::io::{BufRead, BufWriter, Write};

/// Deepest centipawn evaluation (fen, cp, first move) of one eval-DB JSON line,
/// parsed without a JSON library (the format is fixed).
fn parse_json(line: &str) -> Option<(&str, &str, &str)> {
    let f0 = line.find("\"fen\":\"")? + 7;
    let fen = &line[f0..f0 + line[f0..].find('"')?];
    let mut best: Option<(i64, &str, &str)> = None;
    let mut rest = &line[f0..];
    while let Some(p) = rest.find("{\"pvs\":[{") {
        rest = &rest[p + 9..];
        let end = rest.find("\"depth\":")?;
        let digits: String = rest[end + 8..].chars().take_while(|c| c.is_ascii_digit()).collect();
        let depth: i64 = digits.parse().ok()?;
        let first = &rest[..rest.find('}')?];
        if let Some(c) = first.strip_prefix("\"cp\":") {
            let cp = &c[..c.find(',')?];
            let l0 = first.find("\"line\":\"")? + 8;
            let mv = first[l0..].split(|ch| ch == ' ' || ch == '"').next()?;
            if best.map_or(true, |b| depth > b.0) {
                best = Some((depth, cp, mv));
            }
        }
        rest = &rest[end..];
    }
    let (_, cp, mv) = best?;
    Some((fen, cp, mv))
}

fn convert_line(line: &str, json: bool) -> Option<[u8; 32]> {
    let (fen, cp, mv) = if json {
        parse_json(line)?
    } else {
        let mut it = line.split(char::from(9u8));
        (it.next()?, it.next()?, it.next()?)
    };
    let cp = cp.trim().parse::<i32>().ok()?;
    if cp.abs() > 4000 {
        return None;
    }
    let full = if fen.split_whitespace().count() <= 4 { format!("{fen} 0 1") } else { fen.to_string() };
    let b = Board::fen(&full).ok()?;
    // Reject analysis-board oddities: >32 pieces, extra kings, pawns on back ranks.
    let kings = b.pieces[KING];
    if b.checkers != 0
        || b.occ().count_ones() > 32
        || (kings & b.colors[0]).count_ones() != 1
        || (kings & b.colors[1]).count_ones() != 1
        || b.pieces[PAWN] & 0xff00_0000_0000_00ff != 0
    {
        return None;
    }
    let m = b.parse_move(mv.trim())?;
    if m.noisy() {
        return None;
    }
    let mut c = b;
    if !c.make_move(m) {
        return None;
    }
    Some(Record::encode(&b, cp, 255).0)
}

pub fn run(out: &str, json: bool) {
    use std::sync::mpsc::sync_channel;
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).saturating_sub(2).max(1);
    let (out_tx, out_rx) = sync_channel::<Vec<[u8; 32]>>(64);
    let out_path = out.to_string();
    let writer = std::thread::spawn(move || {
        let mut w = BufWriter::with_capacity(1 << 22, std::fs::File::create(out_path).expect("create out"));
        let mut kept = 0u64;
        for batch in out_rx {
            for r in &batch {
                w.write_all(r).unwrap();
            }
            kept += batch.len() as u64;
        }
        w.flush().unwrap();
        kept
    });
    let mut senders = Vec::new();
    let mut workers = Vec::new();
    for _ in 0..threads {
        let (tx, rx) = sync_channel::<Vec<String>>(8);
        let out_tx = out_tx.clone();
        senders.push(tx);
        workers.push(std::thread::spawn(move || {
            for batch in rx {
                let recs: Vec<[u8; 32]> = batch.iter().filter_map(|l| convert_line(l, json)).collect();
                out_tx.send(recs).unwrap();
            }
        }));
    }
    drop(out_tx);
    let stdin = std::io::stdin();
    let mut seen = 0u64;
    let mut batch = Vec::with_capacity(16384);
    let mut next = 0usize;
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        batch.push(line);
        seen += 1;
        if batch.len() == 16384 {
            senders[next % threads].send(std::mem::replace(&mut batch, Vec::with_capacity(16384))).unwrap();
            next += 1;
        }
        if seen % 10_000_000 == 0 {
            eprintln!("convert: seen {seen}");
        }
    }
    if !batch.is_empty() {
        senders[next % threads].send(batch).unwrap();
    }
    drop(senders);
    for w in workers {
        w.join().unwrap();
    }
    let kept = writer.join().unwrap();
    eprintln!("convert done: seen {seen} kept {kept}");
}
