# Kestrel data & network formats (authoritative spec)

Square indexing: a1=0, b1=1, ..., h1=7, a2=8, ..., h8=63. Colors: 0=white, 1=black.
Piece types: 0=pawn, 1=knight, 2=bishop, 3=rook, 4=queen, 5=king.

## Training record (`.kbin`) — 32 bytes, little endian, packed, no file header

| offset | size | field     | meaning |
|--------|------|-----------|---------|
| 0      | 8    | occ       | u64 occupancy; bit i set => a piece stands on square i |
| 8      | 16   | pieces    | 32 nibbles. Nibble k describes the k-th set bit of `occ` (LSB first). Nibble k is the LOW nibble of byte k/2 when k is even, the HIGH nibble when k is odd. Nibble value = color*8 + piece_type |
| 24     | 2    | score     | i16, search score in centipawns from WHITE's point of view |
| 26     | 1    | result    | u8 game result: 0 = black won, 1 = draw, 2 = white won |
| 27     | 1    | stm       | u8 side to move: 0 white, 1 black |
| 28     | 1    | halfmove  | u8 fifty-move counter (clamped to 255) |
| 29     | 1    | reserved  | 0 |
| 30     | 2    | fullmove  | u16 fullmove number |

Files are simple concatenations of records; several files may be concatenated.

## Network architecture

Perspective network, "(INPUTS -> HL) x 2 -> OUTPUT_BUCKETS", SCReLU activation.

Feature index of a piece for perspective `p` (p = 0 white, 1 black), where `ksq` is the square of p's own king:
```
flip     = 56 if p == 1 else 0
s        = sq  ^ flip
k        = ksq ^ flip
if (k % 8) >= 4:            # horizontal mirroring: king on files e..h
    s ^= 7; k ^= 7
bucket   = BUCKET_LAYOUT[k]  # 64-entry table (only entries with file a..d are used)
side     = 0 if piece_color == p else 1
feature  = bucket*768 + side*384 + piece_type*64 + s
INPUTS   = NUM_INPUT_BUCKETS * 768
```
Output bucket: `ob = (popcount(occ) - 2) // DIV` with `DIV = ceil(32 / OUTPUT_BUCKETS)`, clamped to [0, OUTPUT_BUCKETS-1].

Float forward pass (stm = side to move, nstm = the other side):
```
acc_stm  = ft_b + sum(ft_w[f] for f in features(stm))
acc_nstm = ft_b + sum(ft_w[f] for f in features(nstm))
h        = concat(screlu(acc_stm), screlu(acc_nstm))      # screlu(x) = clamp(x,0,1)^2, length 2*HL
out      = dot(h, out_w[ob]) + out_b[ob]
eval_cp  = out * 400                                       # EVAL_SCALE = 400
```
Training target (stm-relative): `score_stm = score if stm==0 else -score`, `wdl_stm = result/2 if stm==0 else 1-result/2`,
`target = (1-WDL_LAMBDA)*sigmoid(score_stm/400) + WDL_LAMBDA*wdl_stm`, loss = mean(|sigmoid(out) - target|^2.5) (MSE also acceptable).

## Quantized network file (`.knn`) — little endian

Header (96 bytes):
| offset | size | field |
|--------|------|-------|
| 0  | 8  | magic `b"KSTRLNN1"` |
| 8  | 4  | u32 NUM_INPUT_BUCKETS |
| 12 | 4  | u32 HL |
| 16 | 4  | u32 OUTPUT_BUCKETS |
| 20 | 4  | u32 QA (=255) |
| 24 | 4  | u32 QB (=64) |
| 28 | 4  | u32 EVAL_SCALE (=400) |
| 32 | 64 | u8[64] BUCKET_LAYOUT |

Body, in order:
1. `ft_w`  : i16[INPUTS][HL]   = round(w * QA)   (row-major: all HL weights of feature 0, then feature 1, ...)
2. `ft_b`  : i16[HL]           = round(b * QA)
3. `out_w` : i16[OUTPUT_BUCKETS][2*HL] = round(w * QB)  (first HL entries multiply the stm half, next HL the nstm half)
4. `out_b` : i32[OUTPUT_BUCKETS] = round(b * QA * QB)

Constraint during training: clamp out_w to [-1.98, 1.98] after each optimizer step (so |round(w*QB)| <= 127);
clamp ft_w/ft_b to [-1.98, 1.98] as well.

Integer inference (engine side):
```
v      = clamp(acc_i16, 0, QA)
sum    = Σ v*v*w  over both halves (i32)
sum    = sum / QA + out_b[ob]
eval   = sum * EVAL_SCALE / (QA*QB)
```
