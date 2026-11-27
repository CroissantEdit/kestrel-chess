# Kestrel trainer

A from-scratch PyTorch trainer for the exact records, features, SCReLU network,
targets and quantized files defined in `../docs/FORMATS.md`.
Production scripts require only PyTorch and NumPy. `python-chess` is used only by
the random-legal test-data generator in `test_trainer.py`.

## Environment

Run these PowerShell commands from the `trainer` folder.
The isolated environment is already installed and CUDA was verified. Global
Python packages were not changed.

```powershell
py -3 -m venv .venv
& '.venv\Scripts\python.exe' -m pip install -r requirements.txt
& '.venv\Scripts\python.exe' -m pip install python-chess
& '.venv\Scripts\python.exe' -c "import torch; print(torch.__version__); print(torch.cuda.is_available()); print(torch.cuda.get_device_name(0))"
```

Verified: Python 3.13, PyTorch `2.11.0+cu128`, CUDA available, NVIDIA RTX 3060 Ti.
The venv Python is
`trainer\.venv\Scripts\python.exe`.

## Training

Small single-input-bucket network:

```powershell
& '.venv\Scripts\python.exe' train.py --data 'D:\chess-data\train.kbin' --hl 256 --buckets 1 --output-buckets 1 --batch-size 16384 --batches-per-superbatch 6104 --superbatches 100 --lr 0.001 --final-lr-frac 0.001 --warmup-batches 1000 --wdl 0.3 --save-every 5 --out checkpoints --name kestrel-h256
```

Large network, several input files, scheduled WDL target:

```powershell
& '.venv\Scripts\python.exe' train.py --data 'D:\chess-data\train-a.kbin' 'D:\chess-data\train-b.kbin' --hl 1024 --buckets kb16 --output-buckets 8 --batch-size 16384 --batches-per-superbatch 6104 --superbatches 100 --lr 0.001 --final-lr-frac 0.001 --warmup-batches 1000 --wdl 0.3 --wdl-end 0.6 --save-every 5 --out checkpoints --name kestrel-h1024
```

`--buckets` accepts `1`, `kb4`, `kb8`, `kb16`, or a JSON file containing exactly
64 integers in [0,255]. The built-in presets mirror files e–h to files d–a,
as specified. `--output-buckets` accepts 1 or 8. Use `--loss mse` for MSE;
the default is the mean absolute probability error raised to 2.5.

The LR follows cosine decay across the entire requested run, ending at
`lr * final_lr_frac`. `--warmup-batches` optionally ramps from `lr / warmup` to
`lr`. `--wdl-end` linearly interpolates the WDL lambda across the entire run.
AdamW uses zero FT weight decay and `--weight-decay 0.00001` for the output layer.
All learned parameters are clamped to [-1.98,1.98] after each update.

Each superbatch logs mean loss, end-to-end positions/s, elapsed seconds, LR and
WDL lambda. One default superbatch contains 100,007,936 positions. Checkpoints
are saved every `--save-every` superbatches and always at the end:

```text
checkpoints/kestrel-h1024-sb5.pt
checkpoints/kestrel-h1024-sb5.knn
```

The `.pt` includes float parameters, AdamW moments, architecture, completed
superbatch and batch counters, training options, and the consumed sampler
cursor. Save files are committed at superbatch boundaries; resuming starts at
the next superbatch. `--superbatches` specifies the total desired number, not
an additional count. For example:

```powershell
& '.venv\Scripts\python.exe' train.py --data 'D:\chess-data\train-a.kbin' 'D:\chess-data\train-b.kbin' --resume checkpoints/kestrel-h1024-sb50.pt --superbatches 100 --save-every 5 --out checkpoints --name kestrel-h1024
```

Architecture, optimizer and schedule options are restored from the checkpoint.
Use the same dataset bytes and file order to preserve the shuffled sequence.
The dataset record count is checked. Extending the total superbatches changes
the remaining LR/WDL schedule to use the extended horizon.

## Data path and memory

All input files are read into one contiguous uint8 RAM allocation with no
concatenation copy. A reproducible shuffled int32 permutation costs four bytes
per position. It is reshuffled on each complete pass; batches can cross pass
boundaries. At 150M records, data plus permutation occupies about 5.4 GB.

A background thread gathers raw records directly into three bounded pinned
buffers. A separate CUDA stream uploads these raw 32-byte records, and events
protect buffers until their copy completes. Every feature is decoded on the
GPU using vectorized torch bit operations, cumsum, scatter, and gathers.

`embedding_bag(mode='sum', padding_idx=...)` sums the two perspectives without
allocating a batch × pieces × hidden tensor. Feature indices are reordered by
side to move before the transformer. The output layer projects to its 1 or 8
buckets with a small dense matrix multiplication, then selects the correct
bucket. This avoids expensive repeated weight gathers and contended output
gradient atomics. Training remains FP32; export performs the specified QA/QB
rounding. CUDA is the default; `--device cpu` supports small debugging runs.

## Export and exact integer verification

Standalone export uses exactly the same function as training:

```powershell
& '.venv\Scripts\python.exe' export.py checkpoints/kestrel-h1024-sb100.pt --out checkpoints/kestrel.knn
& '.venv\Scripts\python.exe' verify.py checkpoints/kestrel.knn 'rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1' --checkpoint checkpoints/kestrel-h1024-sb100.pt
& '.venv\Scripts\python.exe' verify.py checkpoints/kestrel.knn --file positions.txt --checkpoint checkpoints/kestrel-h1024-sb100.pt
```

`positions.txt` contains one FEN per nonempty, non-comment line. Evaluations are
centipawns relative to the side to move. Integer verification uses the actual
quantized i16 parameters, integer accumulator sums, [0,255] clamping, squared
activations and int64 output accumulation. It divides by QA with truncation
toward zero, adds quantized output bias, then scales and divides again with
truncation toward zero. It does not approximate this with float inference.
The int64 sum also handles cases exceeding the i32 range at HL=1024.

The 96-byte header, little-endian row-major body, and omission of the training
padding row exactly match `FORMATS.md`. `np.rint` performs nearest-even rounding
when a scaled float is exactly halfway between two integers.

## FEN conversion and sanity checks

Input lines for the helper:

```text
rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1 | 12 | 1
4k3/8/8/8/8/8/4P3/4K3 b - - 0 1 | 100 | 2
```

Scores are WHITE-relative i16 centipawns. Results are 0 black win, 1 draw,
2 white win. Conversion validates packed-piece limits, king counts, scores,
and results; it does not attempt full chess legality checking.

```powershell
& '.venv\Scripts\python.exe' fen2kbin.py positions-with-scores.txt positions.kbin
& '.venv\Scripts\python.exe' kbin_stats.py positions.kbin
& '.venv\Scripts\python.exe' kbin_stats.py 'D:\chess-data\train-a.kbin' 'D:\chess-data\train-b.kbin'
```

Statistics stream in bounded chunks, reporting record count, WHITE score
histogram, result distribution, piece-count distribution and sanity violations.
They check one king per side, <=32 occupied squares, legal piece nibbles, zero
padding nibbles, no back-rank pawns, and valid result/STM/reserved fields.
The occupancy popcount determines how many nibbles exist; an independent
nibble-length check cannot distinguish zero padding from a white pawn nibble
because both are encoded as zero. Nonzero nibbles after the occupancy count
are rejected. The process exits with code 1 if any sanity violation is found.

## Reproduce the tests and benchmark

```powershell
& '.venv\Scripts\python.exe' test_trainer.py
& '.venv\Scripts\python.exe' test_trainer.py --generate 6000
& '.venv\Scripts\python.exe' kbin_stats.py test-artifacts/synthetic.kbin
& '.venv\Scripts\python.exe' train.py --data test-artifacts/synthetic.kbin --hl 64 --buckets kb16 --output-buckets 8 --batch-size 512 --batches-per-superbatch 16 --superbatches 2 --out test-artifacts/smoke --name smoke
& '.venv\Scripts\python.exe' export.py test-artifacts/smoke/smoke-sb2.pt --out test-artifacts/smoke/standalone.knn
& '.venv\Scripts\python.exe' verify.py test-artifacts/smoke/smoke-sb2.knn --checkpoint test-artifacts/smoke/smoke-sb2.pt --file test-artifacts/fens.txt
& '.venv\Scripts\python.exe' train.py --data test-artifacts/synthetic.kbin --resume test-artifacts/smoke/smoke-sb2.pt --superbatches 3 --out test-artifacts/smoke --name resumed
& '.venv\Scripts\python.exe' benchmark.py --data test-artifacts/synthetic.kbin --records 4194304 --warmup 20 --batches 200 --out test-artifacts/benchmark.json
```

Measured on this i5-11400 / RTX 3060 Ti, 2026-11-27, using FP32, batch 16384:

| Configuration | Full training positions/s | Timed batches | Allocated GPU peak |
|---|---:|---:|---:|
| HL=256, one input bucket, one output bucket | 1,268,360 | 200 | 0.239 GB |
| HL=1024, kb16, eight output buckets | 420,001 | 200 | 0.993 GB |

Both requested throughput targets were met. These timings include CPU random
sampling, pinned H2D, GPU decoding, forward, loss, backward, AdamW, and clamps;
they exclude one-time loading, warmup and checkpoint serialization. The RAM
benchmark dataset repeats 6,000 generated legal positions to 4,194,304 records
(134 MB), then uses shuffled sampling. Larger, more diverse production data
can change throughput. `benchmark.py --records 0` benchmarks the supplied
dataset directly. `--hl`, `--buckets`, and `--output-buckets` select one custom
configuration; by default it runs both target configurations.

Validation completed:

- Seven unit tests passed. GPU feature indices matched a straightforward
  per-record Python reference on 512 random legal positions across five bucket
  layouts and both output-bucket counts (5,120 decoded positions, both views).
  Both sides to move and kings on each side of the horizontal mirror were covered.
- A known starting-position record matched a fixed 32-byte hexadecimal fixture;
  header offsets and specific perspective feature indices were checked.
- Generated 6,000 legal records; all sanity checks passed.
- HL=64/kb16/8 trained for two 16-batch superbatches. Loss fell from
  0.0625724 to 0.0604129. All 20 sampled FENs, covering both sides to move,
  had float/integer evaluation differences <=3.000 cp.
- Standalone export was byte-identical to training's export.
- Resume successfully restored optimizer/model/sampler and completed superbatch
  3 with step 48 and consumed-record cursor 24,576.
- Integer tests cover negative division and an output sum exceeding i32.

`profile_step.py` is an optional PyTorch CPU/CUDA profiler for investigating
throughput changes. Test artifacts and checkpoints are ignored by Git.
