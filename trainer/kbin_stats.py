"""Streaming record statistics and packed-position sanity checks."""
import argparse
from collections import Counter
import json
from pathlib import Path
import numpy as np
from common import RECORD


def statistics(paths):
    histogram_edges = np.array([-32768, -2000, -1000, -500, -200, -100, 0,
                                 100, 200, 500, 1000, 2000, 32768])
    hist = np.zeros(len(histogram_edges) - 1, dtype=np.int64)
    pieces, results, checks = Counter(), Counter(), Counter()
    total = 0
    for path in paths:
        if Path(path).stat().st_size % 32:
            raise ValueError(f"{path}: length is not a multiple of 32")
        with open(path, "rb") as f:
            while True:
                data = np.fromfile(f, dtype=RECORD, count=262144)
                if not len(data):
                    break
                raw = data.view(np.uint8).reshape(-1, 32)
                occ = np.unpackbits(raw[:, :8], axis=1, bitorder="little")
                counts = occ.sum(1)
                nibbles = ((raw[:, 8:24, None] >> np.array([0, 4], dtype=np.uint8)) & 15).reshape(-1, 32)
                valid = np.arange(32)[None, :] < counts[:, None]
                used = nibbles[valid]
                checks["too_many_pieces"] += int((counts > 32).sum())
                checks["invalid_piece_nibbles"] += int(((used & 7) > 5).sum())
                for name, value in [("white_king_count", 5), ("black_king_count", 13)]:
                    checks[name] += int((((nibbles == value) & valid).sum(1) != 1).sum())
                # Padding nibbles must be zero. A pawn nibble is zero too, so an
                # independent nibble count is impossible without occupancy.
                checks["nonzero_padding_nibbles"] += int(((nibbles != 0) & ~valid).sum())
                rank = occ.cumsum(1, dtype=np.int64) - 1
                gathered = np.take_along_axis(nibbles, np.clip(rank, 0, 31), axis=1)
                edge = np.zeros(64, dtype=bool)
                edge[:8], edge[56:] = True, True
                checks["pawns_on_back_ranks"] += int(((occ != 0) & edge & ((gathered & 7) == 0)).sum())
                checks["invalid_result"] += int((data["result"] > 2).sum())
                checks["invalid_stm"] += int((data["stm"] > 1).sum())
                checks["nonzero_reserved"] += int((data["reserved"] != 0).sum())
                hist += np.histogram(data["score"], bins=histogram_edges)[0]
                pieces.update({int(k): int(v) for k, v in zip(*np.unique(counts, return_counts=True))})
                results.update({int(k): int(v) for k, v in zip(*np.unique(data["result"], return_counts=True))})
                total += len(data)
    return {"records": total, "score_histogram": {f"[{a},{b})": int(n) for a, b, n in
            zip(histogram_edges[:-1], histogram_edges[1:], hist)},
            "result_distribution_0_black_1_draw_2_white": dict(sorted(results.items())),
            "piece_count_distribution": dict(sorted(pieces.items())), "sanity_violations": checks}


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("data", nargs="+")
    args = p.parse_args()
    stats = statistics(args.data)
    print(json.dumps(stats, indent=2))
    raise SystemExit(1 if any(stats["sanity_violations"].values()) else 0)
