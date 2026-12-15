"""Exports charlm.pt to engine/assets/charlm.bin (int8 weights, per-row scales) and a small parity fixture.

Layout (little endian): magic "TACL1", u32 ctx, dim, layers, heads, vocab; then
  tok        i8 [vocab][dim] + f32 scale[vocab]      (also the tied output head)
  pos        f32 [ctx][dim]
  per layer  ln1 w,b | qkv W,b | proj W,b | ln2 w,b | up W,b | down W,b
  final ln   w,b
Linear weights are i8 [out][in] + f32 scale[out], followed by f32 bias[out]. LayerNorm params are f32.
"""
import json, os, struct
from pathlib import Path

import numpy as np
import torch

from train import CTX, DIM, HEADS, LAYERS, VOCAB, Model, stoi

sd = {k: v.float().cpu().numpy() for k, v in torch.load(os.environ.get("CKPT", "charlm.pt")).items()}
out = bytearray(b"TACL1" + struct.pack("<5I", CTX, DIM, LAYERS, HEADS, len(VOCAB)))


def f32(a):
    out.extend(np.ascontiguousarray(a, dtype="<f4").tobytes())


def quant(w):
    """Per-row symmetric int8; returns the dequantized matrix so the fixture matches Rust exactly."""
    scale = np.maximum(np.abs(w).max(axis=1), 1e-8) / 127
    q = np.clip(np.round(w / scale[:, None]), -127, 127).astype(np.int8)
    out.extend(q.tobytes())
    f32(scale)
    return q.astype(np.float32) * scale[:, None]


deq = dict(sd)
deq["tok.weight"] = quant(sd["tok.weight"])
f32(sd["pos.weight"])
for i in range(LAYERS):
    p = f"blocks.{i}."
    for name in ["ln1", "qkv", "proj", "ln2", "up", "down"]:
        if name.startswith("ln"):
            f32(sd[p + name + ".weight"]); f32(sd[p + name + ".bias"])
        else:
            deq[p + name + ".weight"] = quant(sd[p + name + ".weight"])
            f32(sd[p + name + ".bias"])
f32(sd["ln.weight"]); f32(sd["ln.bias"])

dest = Path(os.environ.get("OUT", "../engine/assets/charlm.bin"))
dest.parent.mkdir(exist_ok=True)
dest.write_bytes(out)
print(f"wrote {dest} ({len(out)/1024:.0f} KB)")

# Parity fixture: next-char argmax of the *dequantized* model on held-out windows.
model = Model().cuda().eval()
model.load_state_dict({k: torch.tensor(v) for k, v in deq.items()})
text = Path("data/val.txt").read_text(encoding="utf-8")
rng = np.random.default_rng(0)
cases = []
for start in rng.integers(0, len(text) - 80, 60):
    ctx = text[start : start + int(rng.integers(8, 64))]
    ids = torch.tensor([[stoi[c] for c in ctx]]).cuda()
    with torch.no_grad():
        logits = model(ids)[0, -1]
    cases.append({"ctx": ctx, "next": int(logits.argmax()), "top2": [int(i) for i in logits.topk(2).indices]})
Path("../engine/tests").mkdir(exist_ok=True)
Path(os.environ.get("FIXTURE", "../engine/tests/charlm_fixture.json")).write_text(json.dumps(cases), encoding="utf-8")
print("fixture cases:", len(cases))
