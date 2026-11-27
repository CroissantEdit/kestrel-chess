"""Kestrel's byte-exact records, features, checkpoints and quantized networks."""
from __future__ import annotations

import json
import math
from pathlib import Path
import struct

import numpy as np

QA, QB, EVAL_SCALE = 255, 64, 400
MAGIC = b"KSTRLNN1"
RECORD = np.dtype([("occ", "<u8"), ("pieces", "u1", (16,)),
                   ("score", "<i2"), ("result", "u1"), ("stm", "u1"),
                   ("halfmove", "u1"), ("reserved", "u1"), ("fullmove", "<u2")])
assert RECORD.itemsize == 32


def bucket_layout(spec: str) -> list[int]:
    rows = {
        "1": [[0] * 4] * 8,
        "kb4": [[0, 0, 1, 1], [2] * 4] + [[3] * 4] * 6,
        "kb8": [[0, 1, 2, 3], [4, 4, 5, 5], [6] * 4] + [[7] * 4] * 5,
        "kb16": [[0, 1, 2, 3], [4, 5, 6, 7], [8, 8, 9, 9],
                 [10, 10, 11, 11], [12, 12, 13, 13], [12, 12, 13, 13],
                 [14, 14, 15, 15], [14, 14, 15, 15]],
    }
    if spec in rows:
        return [x for row in rows[spec] for x in row + row[::-1]]
    layout = json.loads(Path(spec).read_text(encoding="utf-8"))
    if (not isinstance(layout, list) or len(layout) != 64 or
            any(type(x) is not int or not 0 <= x <= 255 for x in layout)):
        raise ValueError("bucket JSON must contain exactly 64 integers in [0,255]")
    return layout


def load_records(paths: list[str]) -> np.ndarray:
    """One allocation, no concatenation or whole-dataset temporary copies."""
    sizes = [Path(p).stat().st_size for p in paths]
    if any(s % 32 for s in sizes):
        raise ValueError("all .kbin sizes must be multiples of 32 bytes")
    data = np.empty((sum(sizes) // 32, 32), dtype=np.uint8)
    if not len(data):
        raise ValueError("empty dataset")
    offset = 0
    for path, size in zip(paths, sizes):
        view = memoryview(data[offset:offset + size // 32]).cast("B")
        with open(path, "rb", buffering=0) as f:
            while len(view):
                n = f.readinto(view)
                if not n:
                    raise IOError(f"short read: {path}")
                view = view[n:]
        offset += size // 32
    return data


def unpack_record(raw) -> dict:
    raw = bytes(raw)
    if len(raw) != 32:
        raise ValueError("record must be 32 bytes")
    occ = int.from_bytes(raw[:8], "little")
    squares = [s for s in range(64) if (occ >> s) & 1]
    if len(squares) > 32:
        raise ValueError("more than 32 occupied squares")
    pieces = [(s, (raw[8 + i // 2] >> (4 * (i % 2))) & 15)
              for i, s in enumerate(squares)]
    if any((n & 7) > 5 for _, n in pieces):
        raise ValueError("invalid piece nibble")
    kings = [[s for s, n in pieces if n == c * 8 + 5] for c in range(2)]
    if any(len(k) != 1 for k in kings):
        raise ValueError("record must have exactly one king of each color")
    if raw[26] > 2 or raw[27] > 1:
        raise ValueError("invalid result/side to move")
    return {"pieces": pieces, "kings": [k[0] for k in kings],
            "score": struct.unpack_from("<h", raw, 24)[0], "result": raw[26],
            "stm": raw[27], "count": len(pieces)}


def reference_features(record: dict, layout: list[int], outputs: int):
    result = []
    for p in range(2):
        flip = (56 if p else 0)
        king = record["kings"][p] ^ flip
        mirror = 7 if (king & 7) >= 4 else 0
        bucket = layout[king ^ mirror]
        result.append([bucket * 768 + (int(n // 8 != p)) * 384 +
                       (n & 7) * 64 + (s ^ flip ^ mirror)
                       for s, n in record["pieces"]])
    ob = max(0, min(outputs - 1, (record["count"] - 2) // math.ceil(32 / outputs)))
    return result, ob


def parse_fen(fen: str) -> tuple[dict, bytes]:
    """Small dependency-free FEN reader; position legality is not inferred."""
    fields = fen.split()
    if len(fields) < 2 or fields[1] not in ("w", "b"):
        raise ValueError(f"invalid FEN: {fen}")
    ranks = fields[0].split("/")
    if len(ranks) != 8:
        raise ValueError("FEN must have eight ranks")
    entries = []
    for rank, row in enumerate(reversed(ranks)):
        file = 0
        for ch in row:
            if ch in "12345678":
                file += int(ch)
            elif ch.lower() in "pnbrqk":
                if file >= 8:
                    raise ValueError("FEN rank exceeds eight files")
                entries.append((rank * 8 + file, (8 if ch.islower() else 0) +
                                "pnbrqk".index(ch.lower())))
                file += 1
            else:
                raise ValueError(f"invalid FEN piece {ch}")
        if file != 8:
            raise ValueError("FEN rank must have eight files")
    if len(entries) > 32:
        raise ValueError("FEN has more than 32 pieces")
    raw = bytearray(32)
    struct.pack_into("<Q", raw, 0, sum(1 << s for s, _ in entries))
    for i, (_, n) in enumerate(entries):
        raw[8 + i // 2] |= n << (4 * (i % 2))
    raw[26], raw[27] = 1, int(fields[1] == "b")
    raw[28] = min(255, max(0, int(fields[4]))) if len(fields) > 4 else 0
    fullmove = min(65535, max(1, int(fields[5]))) if len(fields) > 5 else 1
    struct.pack_into("<H", raw, 30, fullmove)
    return unpack_record(raw), bytes(raw)


def export_network(checkpoint: dict, path: str | Path):
    config, state = checkpoint["config"], checkpoint["model"]
    layout, hl, outputs = config["layout"], config["hl"], config["output_buckets"]
    inputs = (max(layout) + 1) * 768
    with open(path, "wb") as f:
        f.write(struct.pack("<8s6I64B", MAGIC, inputs // 768, hl, outputs,
                            QA, QB, EVAL_SCALE, *layout))
        for name, scale, dtype in [("ft.weight", QA, "<i2"), ("ft_bias", QA, "<i2"),
                                   ("out_weight", QB, "<i2"), ("out_bias", QA * QB, "<i4")]:
            a = state[name].detach().cpu().float().numpy()
            if name == "ft.weight":
                a = a[:inputs]  # padding row is a training implementation detail
            q = np.rint(a * scale)
            lim = np.iinfo(dtype)
            if not np.isfinite(q).all() or (q < lim.min).any() or (q > lim.max).any():
                raise ValueError(f"{name} cannot be represented by {dtype}")
            if name == "out_weight" and np.abs(q).max() > 127:
                raise ValueError("quantized output weights exceed 127")
            f.write(q.astype(dtype).tobytes())


def read_network(path: str | Path):
    with open(path, "rb") as f:
        header = f.read(96)
        if len(header) != 96:
            raise ValueError("truncated .knn header")
        magic, buckets, hl, outputs, qa, qb, scale, *layout = struct.unpack("<8s6I64B", header)
        if (magic != MAGIC or qa != QA or qb != QB or scale != EVAL_SCALE or
                outputs not in (1, 8) or buckets != max(layout) + 1 or hl < 1):
            raise ValueError("unsupported or inconsistent .knn header")
        expected = buckets * 768 * hl * 2 + hl * 2 + outputs * hl * 4 + outputs * 4
        if Path(path).stat().st_size != 96 + expected:
            raise ValueError(".knn length does not match its header")
        def read(dtype, shape):
            return np.fromfile(f, dtype=dtype, count=math.prod(shape)).reshape(shape)
        return {"layout": layout, "hl": hl, "output_buckets": outputs,
                "ft_w": read("<i2", (buckets * 768, hl)), "ft_b": read("<i2", (hl,)),
                "out_w": read("<i2", (outputs, 2 * hl)), "out_b": read("<i4", (outputs,))}


def trunc_div(a: int, b: int) -> int:
    return (1 if a >= 0 else -1) * (abs(int(a)) // b)


def integer_eval(net: dict, record: dict) -> int:
    features, ob = reference_features(record, net["layout"], net["output_buckets"])
    acc = [net["ft_b"].astype(np.int64) + net["ft_w"][f].sum(0, dtype=np.int64)
           for f in features]
    stm = record["stm"]
    v = np.clip(np.concatenate([acc[stm], acc[stm ^ 1]]), 0, QA)
    total = int((v * v * net["out_w"][ob].astype(np.int64)).sum(dtype=np.int64))
    total = trunc_div(total, QA) + int(net["out_b"][ob])
    return trunc_div(total * EVAL_SCALE, QA * QB)


def float_eval(checkpoint: dict, record: dict) -> float:
    config, state = checkpoint["config"], checkpoint["model"]
    features, ob = reference_features(record, config["layout"], config["output_buckets"])
    w = state["ft.weight"].detach().cpu().numpy()
    b = state["ft_bias"].detach().cpu().numpy()
    acc = [b + w[f].sum(0) for f in features]
    stm = record["stm"]
    h = np.clip(np.concatenate([acc[stm], acc[stm ^ 1]]), 0, 1) ** 2
    return float(h @ state["out_weight"][ob].cpu().numpy() +
                 state["out_bias"][ob].cpu().numpy()) * EVAL_SCALE
