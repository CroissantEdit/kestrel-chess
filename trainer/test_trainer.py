"""Correctness tests and deterministic random-legal synthetic data generator.

Only generation uses python-chess; production code depends on torch/numpy only.
"""
import argparse
from pathlib import Path
import random
import struct
import tempfile
import unittest

import numpy as np
import torch

from common import (bucket_layout, export_network, float_eval, integer_eval, load_records,
                    parse_fen, read_network, reference_features, trunc_div, unpack_record)
from model import Decoder, Kestrel
from train import BatchStream, rate_at


def synthetic(count, seed=73):
    import chess
    rng = random.Random(seed)
    board = chess.Board()
    records, fens = [], []
    values = [0, 100, 320, 330, 500, 900, 0]
    for i in range(count):
        if board.is_game_over() or i % 170 == 0:
            board.reset()
        board.push(rng.choice(list(board.legal_moves)))
        fen = board.fen()
        _, raw = parse_fen(fen)
        raw = bytearray(raw)
        score = sum(values[p.piece_type] * (1 if p.color else -1) for p in board.piece_map().values())
        struct.pack_into("<h", raw, 24, score)
        # A noisy material-derived game result, deterministic for this test seed.
        raw[26] = 2 if score > 200 else 0 if score < -200 else 1
        records.append(bytes(raw))
        fens.append(fen)
    return np.frombuffer(b"".join(records), dtype=np.uint8).reshape(-1, 32).copy(), fens


class TrainerTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data, cls.fens = synthetic(512)

    def test_layout(self):
        for name, buckets in [("1", 1), ("kb4", 4), ("kb8", 8), ("kb16", 16)]:
            layout = bucket_layout(name)
            self.assertEqual(len(layout), 64)
            self.assertEqual(max(layout) + 1, buckets)
            for row in range(8):
                self.assertEqual(layout[row * 8:row * 8 + 4], layout[row * 8 + 4:row * 8 + 8][::-1])

    def test_known_record_bytes_and_feature_orientation(self):
        record, raw = parse_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1")
        self.assertEqual(raw, bytes.fromhex(
            "ffff00000000ffff 1342253100000000888888889bcaadb9 0000010000000100"))
        features, ob = reference_features(record, bucket_layout("kb16"), 8)
        self.assertEqual(ob, 7)
        self.assertEqual(features[0][0], 2503)   # white a1 rook, white view
        self.assertEqual(features[1][0], 2943)   # white a1 rook, black view
        self.assertEqual(features[0][-1], 2936)  # black h8 rook, white view
        self.assertEqual(features[1][-1], 2496)  # black h8 rook, black view

    def test_gpu_decoder_matches_reference(self):
        if not torch.cuda.is_available():
            self.skipTest("CUDA required")
        data = torch.from_numpy(self.data).cuda()
        seen = set()
        for layout in [bucket_layout(n) for n in ("1", "kb4", "kb8", "kb16")] + [[i % 7 for i in range(64)]]:
            for outputs in (1, 8):
                decoder = Decoder(layout, outputs).cuda()
                features, ob, stm, score, result = [x.cpu().numpy() for x in decoder(data)]
                for i, raw in enumerate(self.data):
                    record = unpack_record(raw)
                    reference, expected_ob = reference_features(record, layout, outputs)
                    seen.add(record["stm"])
                    for p in range(2):
                        seen.add((p, record["kings"][p] % 8 >= 4))
                        n = record["count"]
                        np.testing.assert_array_equal(features[i, p, :n], reference[p])
                        self.assertTrue((features[i, p, n:] == decoder.padding).all())
                    self.assertEqual(ob[i], expected_ob)
                    self.assertEqual(stm[i], record["stm"])
                    self.assertEqual(score[i], record["score"] * (1 if record["stm"] == 0 else -1))
                    target = record["result"] / 2
                    self.assertEqual(result[i], target if record["stm"] == 0 else 1 - target)
        self.assertTrue({0, 1, (0, True), (0, False), (1, True), (1, False)} <= seen)

    def test_export_forward_integer_and_file_size(self):
        torch.manual_seed(34)
        for buckets, outputs in [("1", 1), ("kb16", 8)]:
            model = Kestrel(64, bucket_layout(buckets), outputs)
            checkpoint = {"config": model.config, "model": model.state_dict()}
            with tempfile.TemporaryDirectory(dir=Path(__file__).parent) as tmp:
                path = Path(tmp) / "test.knn"
                export_network(checkpoint, path)
                net = read_network(path)
                header = path.read_bytes()[:96]
                self.assertEqual(header[:8], b"KSTRLNN1")
                self.assertEqual(struct.unpack_from("<6I", header, 8),
                                 (model.inputs // 768, 64, outputs, 255, 64, 400))
                self.assertEqual(list(header[32:]), model.config["layout"])
                self.assertEqual(path.stat().st_size, 96 + model.inputs * 64 * 2 + 64 * 2 + outputs * 128 * 2 + outputs * 4)
                with torch.no_grad():
                    actual = model(torch.from_numpy(self.data[:20]))[0].numpy() * 400
                for i in range(20):
                    record = unpack_record(self.data[i])
                    floating = float_eval(checkpoint, record)
                    self.assertAlmostEqual(float(actual[i]), floating, places=4)
                    self.assertLess(abs(integer_eval(net, record) - floating), 4.0)

    def test_integer_negative_division_and_large_accumulator(self):
        record, _ = parse_fen("4k3/8/8/8/8/8/8/4K3 b - - 0 1")
        hl = 1024
        net = {"hl": hl, "layout": [0] * 64, "output_buckets": 1,
               "ft_w": np.zeros((768, hl), dtype=np.int16),
               "ft_b": np.full(hl, 255, dtype=np.int16),
               "out_w": np.full((1, 2 * hl), -127, dtype=np.int16),
               "out_b": np.array([-3], dtype=np.int32)}
        total = 2 * hl * 255 * 255 * -127
        self.assertGreater(abs(total), 2**31)
        expected = trunc_div((trunc_div(total, 255) - 3) * 400, 255 * 64)
        self.assertEqual(integer_eval(net, record), expected)
        self.assertEqual(trunc_div(-7, 3), -2)

    def test_sampler_resume_and_multiple_file_loading(self):
        with tempfile.TemporaryDirectory(dir=Path(__file__).parent) as tmp:
            a, b = Path(tmp) / "a.kbin", Path(tmp) / "b.kbin"
            self.data[:100].tofile(a)
            self.data[100:].tofile(b)
            np.testing.assert_array_equal(load_records([str(a), str(b)]), self.data)
        original = BatchStream(self.data, 311, torch.device("cpu"), seed=54)
        resumed = None
        try:
            next(original)
            next(original)
            resumed = BatchStream(self.data, 311, torch.device("cpu"), seed=54, state=original.state_dict())
            for _ in range(4):
                np.testing.assert_array_equal(next(original).numpy(), next(resumed).numpy())
        finally:
            original.close()
            if resumed:
                resumed.close()

    def test_schedule_endpoints(self):
        self.assertEqual(rate_at(0, 100, .001, .001, 0), .001)
        self.assertAlmostEqual(rate_at(99, 100, .001, .001, 0), .000001)
        self.assertAlmostEqual(rate_at(0, 100, .001, .001, 10), .0001)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--generate", type=int)
    p.add_argument("--out", default="test-artifacts")
    args = p.parse_args()
    if args.generate:
        out = Path(args.out)
        out.mkdir(parents=True, exist_ok=True)
        data, fens = synthetic(args.generate)
        data.tofile(out / "synthetic.kbin")
        (out / "fens.txt").write_text("\n".join(fens[::max(1, len(fens) // 20 + 1)]) + "\n", encoding="utf-8")
        print(f"Generated {len(data)} random legal positions in {out}")
    else:
        unittest.main(argv=[__file__], verbosity=2)
