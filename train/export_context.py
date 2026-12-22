"""Exports a tuned BERT masked language model as int8 ONNX for the engine.

    python export_context.py MODEL_DIR OUT_DIR

The graph takes the token ids and the masked positions, and only runs the output layer there.
"""

import sys
from pathlib import Path

import torch
from onnxruntime.quantization import QuantType, quantize_dynamic
from transformers import BertForMaskedLM


class Guesses(torch.nn.Module):
    def __init__(self, model: BertForMaskedLM) -> None:
        super().__init__()
        self.model = model

    def forward(self, input_ids: torch.Tensor, positions: torch.Tensor) -> torch.Tensor:
        return self.model.cls(self.model.bert(input_ids)[0][0][positions])


def main(model_dir: str, out_dir: str) -> None:
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    model = BertForMaskedLM.from_pretrained(model_dir).eval()
    fp32 = out / "fp32.onnx"
    torch.onnx.export(
        Guesses(model),
        (torch.full((1, 12), 2000), torch.tensor([3, 4])),
        fp32,
        input_names=["input_ids", "positions"],
        output_names=["logits"],
        dynamic_axes={"input_ids": {1: "length"}, "positions": {0: "masked"}, "logits": {0: "masked"}},
        opset_version=17,
        dynamo=False,
    )
    # Without reduce_range the weights overflow on CPUs that lack VNNI, so scores differ between PCs.
    quantize_dynamic(fp32, out / "context.onnx", weight_type=QuantType.QInt8, per_channel=True, reduce_range=True)
    fp32.unlink()
    print(f"context.onnx: {(out / 'context.onnx').stat().st_size / 1e6:.1f} MB")


if __name__ == "__main__":
    main(*sys.argv[1:3])
