import math, os, sys, time
from pathlib import Path

import torch
import numpy as np
import torch.nn as nn
import torch.nn.functional as F

VOCAB = "abcdefghijklmnopqrstuvwxyz0123456789 .,!?'-:;()\"\nABCDEFGHIJKLMNOPQRSTUVWXYZ"
def _env(name, default):
    return type(default)(os.environ.get(name, default))


# Size and schedule come from the environment so the same script runs locally or on Colab.
CTX, DIM, LAYERS, HEADS = _env("CTX", 128), _env("DIM", 128), _env("LAYERS", 4), _env("HEADS", 4)
BATCH, STEPS, LR = _env("BATCH", 128), _env("STEPS", 8000), _env("LR", 3e-3)
WARMUP, COMPILE = _env("WARMUP", 500), _env("COMPILE", 0)
CKPT = os.environ.get("CKPT", "charlm.pt")
stoi = {c: i for i, c in enumerate(VOCAB)}


class Block(nn.Module):
    def __init__(self):
        super().__init__()
        self.ln1, self.ln2 = nn.LayerNorm(DIM), nn.LayerNorm(DIM)
        self.qkv, self.proj = nn.Linear(DIM, 3 * DIM), nn.Linear(DIM, DIM)
        self.up, self.down = nn.Linear(DIM, 4 * DIM), nn.Linear(4 * DIM, DIM)

    def forward(self, x):
        b, t, _ = x.shape
        q, k, v = (
            self.qkv(self.ln1(x))
            .view(b, t, 3, HEADS, DIM // HEADS)
            .permute(2, 0, 3, 1, 4)
        )

        a = F.scaled_dot_product_attention(q, k, v, is_causal=True)
        x = x + self.proj(a.transpose(1, 2).reshape(b, t, DIM))
        return x + self.down(F.gelu(self.up(self.ln2(x)), approximate="tanh"))


class Model(nn.Module):
    def __init__(self):
        super().__init__()
        self.tok, self.pos = nn.Embedding(len(VOCAB), DIM), nn.Embedding(CTX, DIM)
        self.blocks = nn.ModuleList(Block() for _ in range(LAYERS))
        self.ln = nn.LayerNorm(DIM)

    def forward(self, idx):
        x = self.tok(idx) + self.pos(torch.arange(idx.shape[1], device=idx.device))

        for b in self.blocks:
            x = b(x)

        return self.ln(x) @ self.tok.weight.T  # output head tied to the embedding


def load(path: str):
    return torch.tensor(
        np.frombuffer(
            Path(path).read_text(encoding="utf-8").encode(), dtype=np.uint8
        ).copy()
    )


def encode(raw: torch.Tensor):
    lut = torch.zeros(256, dtype=torch.long)

    for c, i in stoi.items():
        lut[ord(c)] = i

    return lut[raw.long()]


def batch(data: torch.Tensor, dev):
    ix = torch.randint(len(data) - CTX - 1, (BATCH,))
    x = torch.stack([data[i : i + CTX] for i in ix])
    y = torch.stack([data[i + 1 : i + CTX + 1] for i in ix])

    return x.to(dev), y.to(dev)


@torch.no_grad()
def evaluate(model, data, dev, batches=20):
    model.eval()
    loss = acc = 0.0

    for _ in range(batches):
        x, y = batch(data, dev)
        logits = model(x)
        loss += (
            F.cross_entropy(logits.reshape(-1, logits.shape[-1]), y.reshape(-1)).item()
            / batches
        )
        acc += (logits.argmax(-1) == y).float().mean().item() / batches

    model.train()
    return loss, acc


if __name__ == "__main__":
    dev = "cuda"

    train, val = encode(load("data/train.txt")), encode(load("data/val.txt"))
    model = Model().to(dev)

    print("params:", sum(p.numel() for p in model.parameters()))

    # Decay only the weight matrices: decaying norms, biases and embeddings hurts small models.
    decay = [p for p in model.parameters() if p.dim() == 2 and p is not model.tok.weight and p is not model.pos.weight]
    rest = [p for p in model.parameters() if all(p is not d for d in decay)]
    opt = torch.optim.AdamW(
        [{"params": decay, "weight_decay": 0.1}, {"params": rest, "weight_decay": 0.0}],
        lr=LR,
        betas=(0.9, 0.95),
    )
    run = torch.compile(model) if COMPILE else model
    start = time.time()

    for step in range(STEPS + 1):
        lr = (
            LR
            * min(1, step / WARMUP)
            * (0.5 * (1 + math.cos(math.pi * step / STEPS)) * 0.95 + 0.05)
        )

        for g in opt.param_groups:
            g["lr"] = lr

        x, y = batch(train, dev)

        with torch.autocast("cuda", dtype=torch.bfloat16):
            logits = run(x)

        loss = F.cross_entropy(
            logits.float().reshape(-1, logits.shape[-1]), y.reshape(-1)
        )

        opt.zero_grad(set_to_none=True)
        loss.backward()

        nn.utils.clip_grad_norm_(model.parameters(), 1.0)
        opt.step()

        if step % 500 == 0:
            vl, va = evaluate(model, val, dev)

            print(
                f"step {step} train {loss.item():.3f} val {vl:.3f} acc {va:.3f} {time.time() - start:.0f}s",
                flush=True,
            )

    vl, va = evaluate(model, val, dev, batches=200)
    print(f"final val {vl:.4f} acc {va:.4f}", flush=True)
    torch.save(model.state_dict(), CKPT)
