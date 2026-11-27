"""Export a Kestrel floating checkpoint to the authoritative .knn format."""
import argparse
from pathlib import Path
import torch
from common import export_network

if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("checkpoint")
    p.add_argument("--out", help="defaults to checkpoint path with .knn suffix")
    args = p.parse_args()
    destination = args.out or str(Path(args.checkpoint).with_suffix(".knn"))
    checkpoint = torch.load(args.checkpoint, map_location="cpu", weights_only=False)
    export_network(checkpoint, destination)
    print(destination)
