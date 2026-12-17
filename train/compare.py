"""Validation loss of checkpoints on English-only and Hinglish-only text: python compare.py OLD.pt NEW.pt (same CKPT shape env as train.py)."""
import sys

import torch

from train import Model, encode, evaluate, load

dev = "cuda"
for name in ("val_en", "val_hi"):
    data = encode(load(f"data/{name}.txt"))
    for path in sys.argv[1:]:
        model = Model().to(dev)
        model.load_state_dict(torch.load(path))
        torch.manual_seed(0)
        loss, acc = evaluate(model, data, dev, batches=200)
        print(f"{name} {path}: loss {loss:.4f} acc {acc:.4f}")
