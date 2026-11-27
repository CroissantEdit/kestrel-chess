# Kestrel — a from-scratch NNUE chess engine

Kestrel is a UCI chess engine written from scratch in **Rust** (no external crates): bitboard move generation,
a modern alpha-beta (PVS) search with Lazy SMP, and an **NNUE** evaluation network trained by our own
PyTorch trainer on the GPU. Built to play on **Lichess** (via lichess-bot) and to be submitted to rating
lists such as CCRL (computerchess.org.uk).

* **Play it:** [Kestrel-NNUE on Lichess](https://lichess.org/@/Kestrel-NNUE)
* **Download:** Windows binaries on the [Releases](../../releases) page — `kestrel-x86-64-v3.exe` (any CPU with AVX2)
  or `kestrel-x86-64-v4.exe` (AVX-512). The network is embedded; no extra files needed. Any UCI GUI works
  (Arena, Cute Chess, BanksiaGUI, En Croissant…).
* **Bench:** `kestrel.exe bench` → `274639` nodes.

## Measured strength

All matches on this PC (i5-11400, 1 thread per engine unless noted), balanced `8moves_v3` openings,
reference ratings from the CCRL Blitz list dated 2026-11-21. Fast time controls stretch Elo gaps, so read
these as estimates with roughly ±50 Elo uncertainty.

| Test | Result | Implied CCRL-Blitz level |
|---|---|---|
| Kestrel-n1 vs 5 engines rated 2910–3318 (10+0.1, 400 games) | 90.1% | far above 3300 |
| Kestrel-n1 vs Halogen 11 (3454), 10+0.1, 100 games | 67.0% (+51 −17 =32) | ≈3577 |
| Kestrel-n2 vs 6 engines rated 3485–3653 (20+0.2, 240 games) | 36.5% | ≈3505 |
| Kestrel-n2 vs same 6 engines (60+0.6, 120 games) | 39.2% | ≈3525 |
| **Kestrel-n3** vs same 6 engines (20+0.2, 240 games) | **44.2%** | **≈3560** |
| n2 vs n1 SPRT (8+0.08) | +57 ± 21 Elo, H1 accepted | |
| n3 vs n2 SPRT (8+0.08) | +54 ± 18 Elo, H1 accepted | |
| n4 (8 king buckets, data subset) vs n3 SPRT | −82 ± 27 Elo, H0 accepted → rejected | |
| Release binaries (AVX2 vs AVX-512, 2 threads, 40 games) | 0 crashes / illegal moves / time losses | |
| Threads=4 vs Threads=1 (10+0.1, 60 games) | +199 Elo | (Lichess setup uses 4 threads) |
| Lichess-like sim (pondering, 1+2, 0.25 s lag) vs Stormphrax 5, 8+8 games | lowest clock: 1.0 s (old) → 16 s median (ponder-aware time fix), no flags | |

**Release network: n3** (`nets/n3/n3-sb20.knn`, embedded in every binary; bench signature `274639` nodes).

Reference engines used: Stormphrax 3.0.0 (3485), Clover 4.1 (3585), Stormphrax 5.0.0 (3616),
Koivisto 9.0 (3631), Seer 2.8.0 (3639), Viridithas 14.0.1 (3653), plus Halogen 11 (3454), Weiss 2.0 (3318),
Altair 5.0.0, Weiss 1.1, Berserk 3.2 (see `tools/engines/REFERENCE.md`). Logs and PGNs: `tests/`.

## Layout

| Path | What |
|---|---|
| `engine/` | Rust engine (UCI). `cargo build --release`; the network in `nets/default.knn` is embedded automatically and the hidden-layer size is read from it at build time. |
| `trainer/` | From-scratch PyTorch NNUE trainer (GPU decoding of packed records, SCReLU, quantized export, exact integer verifier). |
| `docs/FORMATS.md` | Training-record and network file formats; `docs/ENGINE_SPEC.md` engine design. |
| `nets/` | `default.knn` = release net n3 (embedded in builds); `n*.log` = training logs of all nets. |
| `deploy/` | Lichess template config + setup guide, rating-list guide, release build script. |
| `tools/` | Gauntlet scripts and the list of reference engines/books used for testing (`TOOLS.md`, `engines/REFERENCE.md`); the third-party programs themselves are not in the repository. |
| `tests/` | Match logs and PGNs for every result above. |

## Engine design (summary)

* **Board/movegen:** bitboards, PEXT/magic sliders, copy-make, pseudo-legal generation + legality on make; perft-verified on 6 standard positions.
* **Search:** iterative deepening, aspiration windows, PVS, transposition table (lock-free, 4-way buckets), quiescence with SEE,
  reverse futility, razoring, null-move pruning, ProbCut, IIR, late-move pruning, futility / history / SEE pruning,
  singular + double/negative extensions and multi-cut, log-based LMR with history/cut-node/improving adjustments,
  threat-aware butterfly history, capture history, 1/2/4-ply continuation histories, killers,
  pawn / non-pawn / continuation correction histories, Lazy SMP, pondering.
* **Time management:** soft/hard limits, best-move node fraction, best-move stability and score-drop scaling, `Move Overhead`.
* **NNUE:** (768 × 4 king buckets, horizontally mirrored) → 1024 ×2 → 8 output buckets, SCReLU, int16 quantization (QA=255, QB=64),
  lazy accumulator updates with fused add/sub, per-thread "Finny" refresh cache, AVX2/AVX-512 inference.

## How the network was trained

1. **Bootstrap:** self-play with a simple hand-written evaluation (`datagen`), then a starter net.
2. **Data:** the CC0-licensed **Lichess evaluation database** (positions with deep engine evaluations) was imported with our own
   converter (`kestrel convertjson`), keeping only quiet positions (not in check, best move not a capture/promotion):
   ~252M positions, plus ~1.4M positions of Kestrel's own self-play (with game results).
   *Note for rating-list submission:* those evaluations were produced by Stockfish on Lichess's servers. The engine code,
   network architecture and trainer are entirely our own, but if you want a "self-play only" network for originality
   purposes, retrain using only `datagen` output (the pipeline supports it unchanged).
3. **Training:** `trainer/train.py`, AdamW, cosine LR, |σ(out) − target|^2.5 loss, weights clamped for quantization,
   then `trainer/verify.py` proves the engine's integer inference matches exactly.

## Build

```powershell
cd engine
cargo build --release            # target-cpu=native, embeds ..\nets\default.knn
.\target\release\kestrel.exe bench
```
Portable builds for other PCs (AVX2 / AVX-512): `deploy\build_release.ps1`.

## Play on Lichess

Run your own Kestrel bot with [lichess-bot](https://github.com/lichess-bot-devs/lichess-bot): see `deploy/lichess/SETUP.md`
(config with Threads 4, Hash 256, pondering, online opening books and tablebases; `START_LICHESS_BOT.bat` starts it).
Submitting to rating lists: `deploy/COMPUTERCHESS.md`.

## License

GPL-3.0 — see `LICENSE`. Training data: the [Lichess evaluation database](https://database.lichess.org/#evals) (CC0).

## Reproduce the pipeline

```powershell
# self-play data (any net):   kestrel.exe  then  setoption name EvalFile value nets\n3.knn ; datagen threads=10 games=100000 nodes=5000 out=data\sp.kbin
# Lichess DB import:          trainer\.venv\Scripts\python.exe trainer\tools\lichess_convert.py <part.zst> <out.kbin> engine\target\release\kestrel.exe
# train:                      trainer\.venv\Scripts\python.exe trainer\train.py --data data\*.kbin --hl 1024 --buckets kb4 --output-buckets 8 --superbatches 20 --wdl 0.3 --out nets\new --name new
# verify + embed:             copy nets\new\new-sb20.knn nets\default.knn ; cd engine ; cargo build --release
```
