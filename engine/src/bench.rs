use crate::{
    board::Board,
    movegen,
    nnue::Network,
    search::Searcher,
    time::{Control, Limits},
    tt::Table,
    types::START_FEN,
};
use std::sync::Arc;
pub const PERFT: [(&str, u32, u64); 6] = [
    (START_FEN, 6, 119060324),
    (
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        5,
        193690690,
    ),
    ("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1", 6, 11030083),
    (
        "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
        5,
        15833292,
    ),
    (
        "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8",
        5,
        89941194,
    ),
    (
        "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
        5,
        164075551,
    ),
];
pub fn perft_all() {
    for (i, (fen, d, expected)) in PERFT.iter().enumerate() {
        let b = Board::fen(fen).unwrap();
        let start = std::time::Instant::now();
        let n = movegen::perft(&b, *d);
        let t = start.elapsed().as_secs_f64();
        println!(
            "perft {} d{} {} expected {} {} {:.3}s {:.3} Mnps",
            i + 1,
            d,
            n,
            expected,
            if n == *expected { "PASS" } else { "FAIL" },
            t,
            n as f64 / t / 1e6
        );
        assert_eq!(n, *expected);
    }
}
pub const FENS: [&str; 20] = [
    START_FEN,
    "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
    "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
    "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
    "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8",
    "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
    "8/8/4k3/8/4K3/8/4P3/8 w - - 0 1",
    "8/8/8/4k3/3p4/8/3K4/8 b - - 0 1",
    "r1bq1rk1/ppp2ppp/2np1n2/2b1p3/2B1P3/2NP1N2/PPP2PPP/R1BQ1RK1 w - - 4 7",
    "rnbq1rk1/pp2bppp/2p1pn2/3p4/2PP4/2N1PN2/PP2BPPP/R1BQK2R w KQ - 4 6",
    "2r3k1/5ppp/p2r4/1p2p3/4P3/1P2R1P1/P4P1P/3R2K1 w - - 0 25",
    "8/2b5/3k4/8/3K4/2B5/8/8 w - - 0 1",
    "6k1/5pp1/7p/8/3Q4/8/6PP/6K1 w - - 0 1",
    "r1bqkbnr/pppp1ppp/2n5/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 2 3",
    "rnbqkb1r/ppp1pppp/5n2/3p4/3P4/2N5/PPP1PPPP/R1BQKBNR w KQkq - 2 3",
    "8/6k1/3p4/2pP4/2P1K3/8/8/8 w - - 0 1",
    "4rrk1/pp3ppp/2p2n2/8/2B5/2P2Q2/PP3PPP/3RR1K1 w - - 0 20",
    "r3k2r/ppp2ppp/2n5/3qp3/8/2N2N2/PPP2PPP/R2Q1RK1 w kq - 0 12",
    "8/8/8/2k5/8/2K5/3R4/8 w - - 0 1",
    "7k/5Q2/6K1/8/8/8/8/8 w - - 0 1",
];
pub fn run(depth: i32) {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            let mut nodes = 0;
            let start = std::time::Instant::now();
            let tt = Arc::new(Table::new(16));
            let net = Network::embedded();
            for (i, fen) in FENS.iter().enumerate() {
                tt.clear();
                let control = Arc::new(Control::new(
                    Limits {
                        depth,
                        ..Limits::default()
                    },
                    1,
                    false,
                ));
                let mut s = Searcher::new(tt.clone(), net.clone(), control, 0);
                let b = Board::fen(fen).unwrap();
                let r = s.iterative(&b, &[b.hash]);
                nodes += r.nodes;
                println!(
                    "bench {} depth {} score {} best {} nodes {}",
                    i + 1,
                    r.depth,
                    r.score,
                    r.best.uci(),
                    r.nodes
                );
            }
            let secs = start.elapsed().as_secs_f64();
            println!("{nodes} nodes {} nps", (nodes as f64 / secs) as u64);
        })
        .unwrap()
        .join()
        .unwrap();
}
