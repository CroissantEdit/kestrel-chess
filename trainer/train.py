"""From-scratch Kestrel NNUE trainer. See README.md for commands."""
from __future__ import annotations

import argparse
import math
from pathlib import Path
import queue
import threading
import time
import traceback

import numpy as np
import torch
from torch.nn import functional as F

from common import bucket_layout, export_network, load_records
from model import Kestrel


class BatchStream:
    """Bounded pinned-buffer producer, shuffled passes, asynchronous CUDA copies.

    Dataset allocation is retained directly. A single int32 permutation costs 4N
    bytes. Buffer events prevent the producer overwriting an in-flight H2D copy.
    The saved cursor describes batches consumed, not producer lookahead.
    """
    def __init__(self, data, batch_size, device, seed=42, state=None):
        self.data, self.batch_size, self.device = data, batch_size, device
        self.seed = seed
        self.position = (state or {}).get("position", 0)
        self.total = self.position
        self.stop = threading.Event()
        self.free, self.ready = queue.Queue(), queue.Queue(maxsize=3)
        self.stream = torch.cuda.Stream(device=device) if device.type == "cuda" else None
        for _ in range(3):
            tensor = torch.empty((batch_size, 32), dtype=torch.uint8,
                                 pin_memory=device.type == "cuda")
            self.free.put((tensor, None))
        self.thread = threading.Thread(target=self._produce, name="kbin-prefetch", daemon=True)
        self.thread.start()

    def _put(self, q, value):
        while not self.stop.is_set():
            try:
                q.put(value, timeout=0.1)
                return True
            except queue.Full:
                pass
        return False

    def _produce(self):
        try:
            n = len(self.data)
            order = np.arange(n, dtype=np.int32 if n < 2**31 else np.int64)
            pass_number, cursor = divmod(self.position, n)
            np.random.default_rng(np.random.SeedSequence([self.seed, pass_number])).shuffle(order)
            while not self.stop.is_set():
                try:
                    tensor, event = self.free.get(timeout=0.1)
                except queue.Empty:
                    continue
                if event is not None:
                    event.synchronize()
                array = tensor.numpy()
                filled = 0
                while filled < self.batch_size:
                    take = min(n - cursor, self.batch_size - filled)
                    # mode=clip avoids numpy.take's full output safety temporary.
                    np.take(self.data, order[cursor:cursor + take], axis=0,
                            out=array[filled:filled + take], mode="clip")
                    filled += take
                    cursor += take
                    if cursor == n:
                        pass_number += 1
                        cursor = 0
                        # Regenerate before shuffling: resumes reproduce this pass exactly.
                        order[:] = np.arange(n, dtype=order.dtype)
                        np.random.default_rng(np.random.SeedSequence([self.seed, pass_number])).shuffle(order)
                if not self._put(self.ready, tensor):
                    return
        except BaseException as e:
            self._put(self.ready, (e, traceback.format_exc()))

    def __next__(self):
        tensor = self.ready.get()
        if isinstance(tensor, tuple):
            raise RuntimeError(tensor[1]) from tensor[0]
        self.total += self.batch_size
        if self.stream is None:
            # CPU mode must finish consuming before producer reuses this storage.
            result = tensor.clone()
            self.free.put((tensor, None))
            return result
        with torch.cuda.stream(self.stream):
            result = tensor.to(self.device, non_blocking=True)
            event = torch.cuda.Event()
            event.record(self.stream)
        current = torch.cuda.current_stream(self.device)
        current.wait_event(event)
        result.record_stream(current)
        self.free.put((tensor, event))
        return result

    def state_dict(self):
        return {"position": self.total}

    def close(self):
        self.stop.set()
        self.thread.join()


def rate_at(step, total, lr, final_frac, warmup):
    if warmup and step < warmup:
        return lr * (step + 1) / warmup
    progress = min(1.0, max(0.0, (step - warmup) / max(1, total - warmup - 1)))
    return lr * (final_frac + (1 - final_frac) * (1 + math.cos(math.pi * progress)) / 2)


def make_optimizer(model, lr, wd, device):
    return torch.optim.AdamW([
        {"params": [model.ft.weight, model.ft_bias], "weight_decay": 0.0},
        {"params": [model.out_weight, model.out_bias], "weight_decay": wd},
    ], lr=lr, fused=device.type == "cuda")


def train(args):
    if args.cpu_threads:
        torch.set_num_threads(args.cpu_threads)
    torch.manual_seed(args.seed)
    device = torch.device(args.device)
    if device.type == "cuda" and not torch.cuda.is_available():
        raise RuntimeError("CUDA unavailable; use the trainer venv or explicitly select --device cpu")
    print(f"torch={torch.__version__} device={device}", flush=True)
    if device.type == "cuda":
        print(torch.cuda.get_device_name(device), flush=True)
    saved = torch.load(args.resume, map_location="cpu", weights_only=False) if args.resume else None
    layout = bucket_layout(args.buckets)
    config = {"hl": args.hl, "layout": layout, "output_buckets": args.output_buckets}
    if saved:
        config = saved["config"]
        # Resume owns architecture and schedule. --superbatches can extend the run.
        for key in ("batch_size", "batches_per_superbatch", "lr", "final_lr_frac",
                    "warmup_batches", "wdl", "wdl_end", "loss", "weight_decay", "seed"):
            setattr(args, key, saved["args"][key])
    print(f"architecture: HL={config['hl']} inputs={(max(config['layout']) + 1) * 768} "
          f"outputs={config['output_buckets']}", flush=True)
    started = time.perf_counter()
    data = load_records(args.data)
    print(f"Loaded {len(data):,} records ({data.nbytes / 1e9:.3f} GB) in "
          f"{time.perf_counter() - started:.2f}s; permutation adds {len(data) * 4 / 1e9:.3f} GB", flush=True)
    if saved and saved["data_count"] != len(data):
        raise ValueError("resume dataset record count differs from checkpoint")
    model = Kestrel(**config).to(device)
    optimizer = make_optimizer(model, args.lr, args.weight_decay, device)
    first_sb, global_step = 0, 0
    if saved:
        model.load_state_dict(saved["model"])
        optimizer.load_state_dict(saved["optimizer"])
        first_sb, global_step = saved["superbatch"], saved["step"]
    total_steps = args.superbatches * args.batches_per_superbatch
    if first_sb >= args.superbatches:
        raise ValueError("--superbatches is the total desired number and must exceed completed superbatches")
    if not 0 <= args.warmup_batches < total_steps:
        raise ValueError("warmup must be smaller than total batch count")
    stream = BatchStream(data, args.batch_size, device, args.seed,
                         saved.get("sampler") if saved else None)
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    elapsed_before = saved.get("elapsed", 0.0) if saved else 0.0
    started = time.perf_counter()
    try:
        for sb in range(first_sb + 1, args.superbatches + 1):
            if device.type == "cuda":
                torch.cuda.synchronize(device)
            sb_start = time.perf_counter()
            losses = torch.zeros((), device=device)
            bad_records = torch.zeros((), device=device)
            for _ in range(args.batches_per_superbatch):
                raw = next(stream)
                lr = rate_at(global_step, total_steps, args.lr, args.final_lr_frac,
                             args.warmup_batches)
                for group in optimizer.param_groups:
                    group["lr"] = lr
                fraction = global_step / max(1, total_steps - 1)
                wdl = args.wdl + ((args.wdl_end if args.wdl_end is not None else args.wdl)
                                  - args.wdl) * fraction
                optimizer.zero_grad(set_to_none=True)
                prediction, score, result = model(raw)
                w = torch.where(result < 0, torch.zeros_like(result), torch.full_like(result, wdl))
                target = (1 - w) * torch.sigmoid(score / 400) + w * result.clamp(min=0)
                difference = torch.sigmoid(prediction) - target
                ok = (result > -1.5).float()
                bad_records += (ok.numel() - ok.sum()).detach()
                per = difference.square() if args.loss == "mse" else difference.abs().pow(2.5)
                loss = (per * ok).sum() / ok.sum().clamp(min=1.0)
                loss.backward()
                optimizer.step()
                model.clamp_weights()
                losses.add_(loss.detach())
                global_step += 1
            mean_loss = losses.item() / args.batches_per_superbatch
            seconds = time.perf_counter() - sb_start
            elapsed = elapsed_before + time.perf_counter() - started
            print(f"bad_records_masked={int(bad_records.item())}", flush=True)
            print(f"sb={sb}/{args.superbatches} loss={mean_loss:.7f} "
                  f"pos/s={args.batch_size * args.batches_per_superbatch / seconds:,.0f} "
                  f"elapsed={elapsed:.1f}s lr={lr:.7g} wdl={wdl:.4f}", flush=True)
            if sb % args.save_every == 0 or sb == args.superbatches:
                checkpoint = {"version": 1, "config": config, "model": model.state_dict(),
                              "optimizer": optimizer.state_dict(), "superbatch": sb,
                              "step": global_step, "sampler": stream.state_dict(),
                              "data_count": len(data), "args": vars(args), "elapsed": elapsed}
                path = out / f"{args.name}-sb{sb}"
                pt_path = Path(str(path) + ".pt")
                knn_path = Path(str(path) + ".knn")
                temporary = Path(str(path) + ".pt.tmp")
                torch.save(checkpoint, temporary)
                temporary.replace(pt_path)
                export_network(checkpoint, knn_path)
                print(f"Saved {path}.pt and .knn", flush=True)
    finally:
        stream.close()


def parser():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--data", nargs="+", required=True)
    p.add_argument("--hl", type=int, default=256)
    p.add_argument("--buckets", default="1")
    p.add_argument("--output-buckets", type=int, choices=[1, 8], default=1)
    p.add_argument("--batch-size", type=int, default=16384)
    p.add_argument("--batches-per-superbatch", type=int, default=6104)
    p.add_argument("--superbatches", type=int, required=True)
    p.add_argument("--lr", type=float, default=0.001)
    p.add_argument("--final-lr-frac", type=float, default=0.001)
    p.add_argument("--warmup-batches", type=int, default=0)
    p.add_argument("--weight-decay", type=float, default=0.00001)
    p.add_argument("--wdl", type=float, default=0.3)
    p.add_argument("--wdl-end", type=float)
    p.add_argument("--loss", choices=["power", "mse"], default="power")
    p.add_argument("--resume")
    p.add_argument("--save-every", type=int, default=1)
    p.add_argument("--out", default="checkpoints")
    p.add_argument("--name", default="kestrel")
    p.add_argument("--device", default="cuda")
    p.add_argument("--seed", type=int, default=42)
    p.add_argument("--cpu-threads", type=int, default=4)
    return p


if __name__ == "__main__":
    p = parser()
    args = p.parse_args()
    if min(args.hl, args.batch_size, args.batches_per_superbatch, args.superbatches, args.save_every) < 1:
        p.error("sizes, superbatches and save-every must be positive")
    if not 0 <= args.wdl <= 1 or (args.wdl_end is not None and not 0 <= args.wdl_end <= 1):
        p.error("WDL lambdas must be in [0,1]")
    if args.lr <= 0 or not 0 <= args.final_lr_frac <= 1 or args.weight_decay < 0:
        p.error("invalid learning rate, decay fraction or weight decay")
    train(args)
