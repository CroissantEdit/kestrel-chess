"""Vectorized GPU record decoding and sparse-sum feature transformer."""
import torch
from torch import nn
from torch.nn import functional as F


class Decoder(nn.Module):
    def __init__(self, layout, output_buckets):
        super().__init__()
        self.padding = (max(layout) + 1) * 768
        self.div = (32 + output_buckets - 1) // output_buckets
        self.outputs = output_buckets
        self.register_buffer("layout", torch.tensor(layout, dtype=torch.int64))
        self.register_buffer("squares", torch.arange(64, dtype=torch.int64))
        self.register_buffer("slots", torch.arange(32, dtype=torch.int64))
        self.register_buffer("flip", torch.tensor([0, 56], dtype=torch.int64))
        self.register_buffer("perspective", torch.arange(2, dtype=torch.int64)[None, :, None])

    def forward(self, raw):
        # uint64 shifts are not available on all PyTorch CUDA builds. Unpack bytes.
        sq = self.squares
        occupied = ((raw[:, :8].to(torch.int64)[:, sq // 8] >> (sq % 8)) & 1).bool()
        count = occupied.sum(1)
        ordinal = occupied.cumsum(1) - 1
        # Pack occupied square numbers into 32 slots, without CPU decoding/nonzero sync.
        # Guard: a corrupt record (>32 pieces) must not index out of bounds.
        indices = torch.where(occupied & (ordinal < 32), ordinal, 32)
        squares = torch.zeros((raw.shape[0], 33), dtype=torch.int64, device=raw.device)
        squares.scatter_add_(1, indices, torch.where(occupied, sq + 1, 0))
        squares = squares[:, :32] - 1
        valid = self.slots < count[:, None]
        nibbles = ((raw[:, 8:24].to(torch.int64)[:, self.slots // 2] >>
                    ((self.slots % 2) * 4)) & 15)
        kind, color = nibbles & 7, nibbles >> 3
        # Per-record validity (defends against any corrupted batch): 2..32 pieces,
        # legal piece codes, exactly one king per side, side to move 0/1.
        good = ((count >= 2) & (count <= 32) & ((valid & (kind > 5)).sum(1) == 0) &
                ((valid & (nibbles == 5)).sum(1) == 1) & ((valid & (nibbles == 13)).sum(1) == 1) &
                (raw[:, 27] <= 1))
        valid = valid & (kind <= 5) & good[:, None]
        kings = torch.stack([torch.where(valid & (nibbles == 5), squares, 0).sum(1),
                             torch.where(valid & (nibbles == 13), squares, 0).sum(1)], 1)
        kings = kings.clamp(0, 63)
        king = kings ^ self.flip
        mirror = torch.where((king & 7) >= 4, 7, 0)
        bucket = self.layout[king ^ mirror]
        transformed = squares[:, None, :] ^ self.flip[None, :, None] ^ mirror[:, :, None]
        features = (bucket[:, :, None] * 768 + (color[:, None, :] != self.perspective) * 384 +
                    kind[:, None, :] * 64 + transformed)
        features = torch.where(valid[:, None, :], features, self.padding)
        ob = ((count - 2) // self.div).clamp(0, self.outputs - 1)
        stm = raw[:, 27].long().clamp(0, 1)
        score = raw[:, 24].float() + 256 * raw[:, 25].float()
        score = torch.where(score >= 32768, score - 65536, score)
        score = torch.where(stm == 0, score, -score)
        result = raw[:, 26].float() * 0.5
        result = torch.where(stm == 0, result, 1 - result)
        # result byte 255 = unknown game result (imported eval-only data) -> flagged as -1
        result = torch.where(raw[:, 26] <= 2, result, torch.full_like(result, -1.0))
        # Corrupt records (impossible piece counts) are flagged -2 and masked from the loss.
        result = torch.where(good, result, torch.full_like(result, -2.0))
        return features, ob, stm, score, result


class Kestrel(nn.Module):
    def __init__(self, hl, layout, output_buckets=1):
        super().__init__()
        self.config = {"hl": hl, "layout": layout, "output_buckets": output_buckets}
        self.inputs = (max(layout) + 1) * 768
        self.decoder = Decoder(layout, output_buckets)
        self.ft = nn.EmbeddingBag(self.inputs + 1, hl, mode="sum", padding_idx=self.inputs)
        self.ft_bias = nn.Parameter(torch.zeros(hl))
        self.out_weight = nn.Parameter(torch.empty(output_buckets, 2 * hl))
        self.out_bias = nn.Parameter(torch.zeros(output_buckets))
        nn.init.normal_(self.ft.weight, std=0.025)
        nn.init.uniform_(self.out_weight, -0.05, 0.05)
        with torch.no_grad():
            self.ft.weight[self.inputs].zero_()

    def forward(self, raw):
        features, ob, stm, score, result = self.decoder(raw)
        batch = raw.shape[0]
        # Reorder 64 feature indices, rather than gathering two large hidden
        # tensors whose autograd backward requires index scatter kernels.
        order = torch.stack([stm, stm ^ 1], 1)[:, :, None].expand(-1, -1, 32)
        features = features.gather(1, order)
        acc = self.ft(features.reshape(batch * 2, 32)) + self.ft_bias
        h = acc.clamp(0, 1).square().reshape(batch, -1)
        # A tiny dense output projection avoids Bx2HL weight gathers and the
        # highly contended atomic gradient accumulation into 1/8 output rows.
        out = F.linear(h, self.out_weight, self.out_bias).gather(1, ob[:, None]).squeeze(1)
        return out, score, result

    @torch.no_grad()
    def clamp_weights(self):
        for p in self.parameters():
            p.clamp_(-1.98, 1.98)
        self.ft.weight[self.inputs].zero_()
