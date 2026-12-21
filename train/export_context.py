"""Exports a small BERT masked language model as int8 ONNX for the engine's context scorer.

    python export_context.py OUT_DIR [MODEL REVISION]

Writes OUT_DIR/context.onnx and OUT_DIR/vocab.txt, then prints the model's guesses for a few
masked sentences so a bad export is obvious. MODEL defaults to Google's BERT-medium (8 layers,
512 wide, 41M parameters, Apache 2.0), read from its safetensors revision: weights only, no
pickled code.
"""

import shutil
import sys
from pathlib import Path

import numpy as np
import onnxruntime
import torch
from onnxruntime.quantization import QuantType, quantize_dynamic
from transformers import BertForMaskedLM, BertTokenizer

out = Path(sys.argv[1])
name, revision = sys.argv[2:4] if len(sys.argv) > 3 else ("google/bert_uncased_L-8_H-512_A-8", "refs/pr/1")
out.mkdir(parents=True, exist_ok=True)

model, info = BertForMaskedLM.from_pretrained(
    name, revision=revision, use_safetensors=True, output_loading_info=True
)
missing = [k for k in info["missing_keys"] if k.startswith("cls.")]
if missing:
    sys.exit(f"{name} has no masked-LM head ({missing[:3]}); its guesses would be random")
model.eval()
tokenizer = BertTokenizer.from_pretrained(name)

ids = torch.ones(1, 8, dtype=torch.long)
fp32 = out / "fp32.onnx"
torch.onnx.export(
    model,
    (ids, torch.ones_like(ids), torch.zeros_like(ids)),
    fp32,
    input_names=["input_ids", "attention_mask", "token_type_ids"],
    output_names=["logits"],
    dynamic_axes={n: {1: "length"} for n in ["input_ids", "attention_mask", "token_type_ids"]}
    | {"logits": {1: "length"}},
    opset_version=17,
    dynamo=False,
)
quantize_dynamic(fp32, out / "context.onnx", weight_type=QuantType.QInt8)
fp32.unlink()
shutil.copy(tokenizer.vocab_file, out / "vocab.txt")
print(f"context.onnx: {(out / 'context.onnx').stat().st_size / 1e6:.1f} MB")

session = onnxruntime.InferenceSession(str(out / "context.onnx"))
for text in [
    "i want it to [MASK] better.",
    "do you have any [MASK] what happened?",
    "there [MASK] three of them.",
    "we train small neural [MASK] on text.",
]:
    enc = tokenizer(text, return_tensors="np")
    feed = {k: v.astype(np.int64) for k, v in enc.items()}
    logits = session.run(["logits"], feed)[0][0]
    at = list(enc["input_ids"][0]).index(tokenizer.mask_token_id)
    best = np.argsort(-logits[at])[:5]
    print(text, "->", tokenizer.convert_ids_to_tokens(best))
