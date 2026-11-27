# Kestrel

Kestrel is an original Rust UCI chess engine with no external crates. It implements copy-make bitboards, PEXT sliding attacks (deterministic startup magics in portable builds), PVS search, a shared lock-free transposition table, lazy SMP, and a quantized perspective NNUE evaluator. Without a network, it uses a tapered handcrafted evaluator for bootstrap self-play.

The 3000+ CCRL goal requires a trained network and measured matches. The bootstrap evaluator and the smoke tests below do not establish that rating.

## Build

Use Rust 1.94 or later with the Windows MSVC toolchain:

```powershell
cd engine
cargo build --release
cargo test --release -- --nocapture
.\target\release\kestrel.exe
```

The existing `.cargo/config.toml` uses `target-cpu=native`. The resulting executable targets the build machine. A portable build selects startup magics and scalar NNUE automatically:

```powershell
$env:RUSTFLAGS='-C target-cpu=x86-64'
cargo build --release
Remove-Item Env:RUSTFLAGS
```

`build.rs` embeds `../nets/default.knn` when present. `KESTREL_NET` can select a different embedded network. An empty embedded file selects HCE. Stop running engine processes before rebuilding on Windows.

## UCI

Options:

| Option | Default | Meaning |
| --- | --- | --- |
| Hash | 64 | Shared transposition-table size in MiB |
| Threads | 1 | Lazy SMP search threads, each with a 64 MiB stack |
| EvalFile | `<empty>` | Load a `.knn` file; empty restores the embedded net/HCE |
| Move Overhead | 30 | Milliseconds reserved for communication and scheduling |
| Ponder | false | Advertised GUI preference; `go ponder` starts pondering |

Example session:

```text
uci
setoption name Hash value 128
setoption name Threads value 4
isready
ucinewgame
position startpos moves e2e4 e7e5
go wtime 10000 btime 10000 winc 100 binc 100
```

`go` supports `depth`, `nodes`, `movetime`, `mate`, `wtime/btime`, `winc/binc`, `movestogo`, `infinite`, and `ponder`. `isready` answers during search. `stop` returns the last completed iteration's legal move, or a legal fallback if stopped immediately. Infinite and ponder searches withhold `bestmove` until `stop` or `ponderhit`. Ponder clock accounting starts at `ponderhit`.

`go mate N` searches until a mate within N moves is proved, another explicit limit is reached, or `stop` is received. It does not equate nominal reduced search depth with proof distance.

Additional commands:

| Command | Action |
| --- | --- |
| `perft 6` | Count legal move tree leaves and print timing/Mnps |
| `divide 5` / `go perft 5` | Per-root-move perft breakdown |
| `perftall` | Assert all six full-depth spec perft positions |
| `bench [depth]` | Deterministic single-threaded 20-position benchmark; default depth 10 |
| `eval` | Print side-to-move evaluation, raw evaluation, and NNUE/HCE selection |
| `d` | Print FEN, hash and board |
| `datagen ...` | Generate self-play training records |

Command-line benchmark usage is `kestrel.exe bench 10`; the final line is `N nodes M nps`.

## NNUE and byte formats

The authoritative layouts are in [FORMATS.md](../docs/FORMATS.md). `.knn` loading validates magic, dimensions, quantization constants, bucket layout, exact file length and supported weight ranges. `HL` is the single compile-time constant in `src/nnue.rs`, currently 256; input/output bucket counts and king layouts come from the file.

Each thread keeps a lazy accumulator stack and Finny caches indexed by perspective, king bucket and mirror half. Dirty piece deltas cover captures, en passant, promotions, castling and null moves. Native inference selects explicit AVX-512BW, then AVX2, with scalar fallback. The integer SCReLU path uses `mullo(v,w)` followed by `madd(v*w,v)` and truncating divisions in the specified order.

For trainer cross-checking:

```text
setoption name EvalFile value C:\path\test.knn
position fen rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1
eval
```

Output is `info string eval S cp raw R cp evaluator NNUE`. Both values are side-to-move relative. `R` is integer network inference before fifty-move scaling; `S = R * (200-halfmove) / 200` with halfmove capped at 200 and division truncating toward zero. Raw inference is clamped away from the mate range.

Training records are exactly 32 bytes, little-endian, without a header. Scores are white-relative and results are black/draw/white = 0/1/2. Castling and en-passant state are absent from this evaluation record format; decoding reconstructs the piece placement, side and counters with those rights cleared.

## Datagen

From the executable or the interactive command loop:

```powershell
.\target\release\kestrel.exe datagen threads=10 games=200 nodes=5000 out=..\data\smoke.kbin
```

Optional arguments are `seed=S` and `randply=8`. Each worker owns a 16 MiB TT and histories, cleared per game. Openings contain `randply` or `randply+1` uniformly random legal moves; terminal and grossly imbalanced openings are retried. A separate shallow search filters openings before full-budget self-play starts. The move budget is soft, with a hard abort at 20 times the requested nodes.

The writer filters checked positions, noisy best moves and mate scores. It adjudicates sustained wins/draws and handles checkmate, stalemate, fifty-move, threefold and insufficient-material endings. It fills each game's result before writing records and flushes after every game. Output files are `out_t0`, `out_t1`, etc.; each invocation creates fresh files, so use a new prefix to preserve previous runs. Interactive datagen uses the currently loaded `EvalFile`; command-line datagen uses the embedded net or HCE.

## Verification

Rust tests cover hashes/FEN, legal move counts, packed TT/mate scores, NNUE scalar/SIMD agreement, random network files, lazy/full-refresh accumulator agreement, explicit special moves and null moves, mate-in-2/3 after prior history, terminal quiescence stalemate, and binary record round-trips. Both native and portable test builds passed.

Independent protocol/format checks require Python with `python-chess` (a verification dependency only):

```powershell
python tests\verify_uci.py
python tests\verify_formats.py
```

The format harness creates temporary random 1-input/1-output and 4-input/3-output networks, independently computes integer inference, checks 240 positions through runtime `EvalFile`, searches with both random networks, and validates every smoke record with python-chess.

Full perft results on the specified six FENs:

| Position | Depth | Nodes |
| --- | ---: | ---: |
| Startpos | 6 | 119,060,324 |
| Kiwipete | 5 | 193,690,690 |
| Rook/pawn endgame | 6 | 11,030,083 |
| Promotions/castling | 5 | 15,833,292 |
| Promotion tactics | 5 | 89,941,194 |
| Middlegame | 5 | 164,075,551 |

All passed. Startpos d6 took 3.690 s (32.264 Mnps). Final HCE bench depth 10 repeated at 312,543 nodes, with 993,319 and 1,046,392 nps. Startpos depth 20 completed in 0.881 s at 748,812 nodes. The 10-second clock test returned in 0.549 s; readiness and stop responses were below 1 ms in the recorded run. Ponderhit started a fresh clock budget, and Threads=4 completed without errors.

Final datagen smoke: 200 games, 17,795 records, 52.779 s, 337.2 positions/s using ten workers and HCE. All 569,440 bytes were validated in Rust and independently in Python. Fastchess self-play at `2+0.02`, four concurrent games, completed 20 games / 2,613 legal plies with no illegal moves, crashes or time losses. Game results were 9 wins / 7 losses / 4 draws for the first engine instance; these identical-engine smoke games are not a strength estimate.

Evidence is retained under `tests/`: `perft-results.txt`, `bench-results.txt`, `uci-results.json`, `format-results.json`, `datagen-results.txt`, `selfplay-results.txt`, `selfplay-summary.json`, and `selfplay.pgn`.

Search constants follow the approximate tuning ranges in the spec. Additional mate-window pruning guards and explicit quiescence stalemate detection preserve tactical correctness. There are no binary-format deviations. No trained net is shipped with this implementation, and external strength testing remains necessary.

## Source map

`types`, `attacks`, `zobrist`, `board`, `movegen`, `see`, `eval_hce`, `nnue`, `tt`, `history`, `movepick`, `search`, `time`, `uci`, `datagen`, and `bench` live in separate files under `src/`; `main.rs` handles executable command dispatch. The original Cargo manifest, build script and native compiler configuration are retained.
