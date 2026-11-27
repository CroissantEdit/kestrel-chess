"""Optional developer profiler for one complete training step."""
import argparse
import torch
from common import bucket_layout, load_records
from model import Kestrel
from train import BatchStream, make_optimizer

if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("data")
    p.add_argument("--hl", type=int, default=256)
    p.add_argument("--buckets", default="1")
    args = p.parse_args()
    torch.set_num_threads(4)
    model = Kestrel(args.hl, bucket_layout(args.buckets)).cuda()
    opt = make_optimizer(model, .001, 0, torch.device("cuda"))
    stream = BatchStream(load_records([args.data]), 16384, torch.device("cuda"))
    def step():
        opt.zero_grad(set_to_none=True)
        prediction, score, result = model(next(stream))
        loss = (prediction.sigmoid() - (.7 * (score / 400).sigmoid() + .3 * result)).abs().pow(2.5).mean()
        loss.backward()
        opt.step()
        model.clamp_weights()
    try:
        for _ in range(10):
            step()
        torch.cuda.synchronize()
        with torch.profiler.profile(activities=[torch.profiler.ProfilerActivity.CPU, torch.profiler.ProfilerActivity.CUDA]) as prof:
            for _ in range(10):
                step()
            torch.cuda.synchronize()
        print(prof.key_averages().table(sort_by="self_cuda_time_total", row_limit=25))
        print(prof.key_averages().table(sort_by="self_cpu_time_total", row_limit=15))
    finally:
        stream.close()
