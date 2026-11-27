"""Print exact engine integer evaluations and optional floating checkpoint evals."""
import argparse
import torch
from common import float_eval, integer_eval, parse_fen, read_network

if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("network")
    p.add_argument("fens", nargs="*")
    p.add_argument("--file", help="one FEN per nonempty, non-comment line")
    p.add_argument("--checkpoint")
    args = p.parse_args()
    fens = list(args.fens)
    if args.file:
        with open(args.file, encoding="utf-8") as f:
            fens.extend(line.strip() for line in f if line.strip() and not line.lstrip().startswith("#"))
    if not fens:
        p.error("supply FEN arguments or --file")
    net = read_network(args.network)
    checkpoint = torch.load(args.checkpoint, map_location="cpu", weights_only=False) if args.checkpoint else None
    if checkpoint and any(checkpoint["config"][key] != net[key]
                          for key in ("hl", "layout", "output_buckets")):
        p.error("checkpoint architecture differs from network")
    for fen in fens:
        record, _ = parse_fen(fen)
        integer = integer_eval(net, record)
        if checkpoint:
            floating = float_eval(checkpoint, record)
            print(f"float_cp={floating:+.3f} integer_cp={integer:+d} delta_cp={integer - floating:+.3f} | {fen}")
        else:
            print(f"integer_cp={integer:+d} | {fen}")
