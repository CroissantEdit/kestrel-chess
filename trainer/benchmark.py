"""Measure complete training throughput, including pinned CPU sampling and H2D."""
import argparse
import gc
import json
import time
from pathlib import Path
import numpy as np
import torch
from common import bucket_layout, load_records
from model import Kestrel
from train import BatchStream, make_optimizer


def benchmark(data, hl, buckets, outputs, batch_size, warmup, batches):
    device = torch.device("cuda")
    torch.manual_seed(42)
    model = Kestrel(hl, bucket_layout(buckets), outputs).to(device)
    optimizer = make_optimizer(model, .001, .00001, device)
    stream = BatchStream(data, batch_size, device)
    try:
        def step():
            raw = next(stream)
            optimizer.zero_grad(set_to_none=True)
            prediction, score, result = model(raw)
            target = .7 * torch.sigmoid(score / 400) + .3 * result
            loss = (torch.sigmoid(prediction) - target).abs().pow(2.5).mean()
            loss.backward()
            optimizer.step()
            model.clamp_weights()
            return loss
        for _ in range(warmup):
            step()
        torch.cuda.synchronize()
        torch.cuda.reset_peak_memory_stats()
        start = time.perf_counter()
        for _ in range(batches):
            loss = step()
        torch.cuda.synchronize()
        elapsed = time.perf_counter() - start
        result = {"hl": hl, "buckets": buckets, "output_buckets": outputs,
                  "batch_size": batch_size, "batches": batches, "seconds": elapsed,
                  "positions_per_second": batch_size * batches / elapsed,
                  "loss": loss.item(), "peak_allocated_GB": torch.cuda.max_memory_allocated() / 1e9}
        print(json.dumps(result), flush=True)
        return result
    finally:
        stream.close()


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--data", nargs="+", required=True)
    p.add_argument("--records", type=int, default=1048576, help="repeat input to this RAM dataset size; 0 keeps original")
    p.add_argument("--batch-size", type=int, default=16384)
    p.add_argument("--warmup", type=int, default=10)
    p.add_argument("--batches", type=int, default=100)
    p.add_argument("--hl", type=int, help="benchmark one configuration instead of both")
    p.add_argument("--buckets", default="1")
    p.add_argument("--output-buckets", type=int, default=1, choices=[1, 8])
    p.add_argument("--out", default="test-artifacts/benchmark.json")
    args = p.parse_args()
    torch.set_num_threads(4)
    data = load_records(args.data)
    if args.records:
        data = np.resize(data, (args.records, 32))
    print(f"torch={torch.__version__} GPU={torch.cuda.get_device_name(0)} records={len(data):,}", flush=True)
    results = []
    configs = [(args.hl, args.buckets, args.output_buckets)] if args.hl else [(256, "1", 1), (1024, "kb16", 8)]
    for hl, buckets, outputs in configs:
        results.append(benchmark(data, hl, buckets, outputs, args.batch_size, args.warmup, args.batches))
        gc.collect()
        torch.cuda.empty_cache()
    destination = Path(args.out)
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_text(json.dumps({"torch": torch.__version__, "gpu": torch.cuda.get_device_name(0),
                                      "records": len(data), "results": results}, indent=2), encoding="utf-8")
