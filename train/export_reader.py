"""Exports the reader as int8 ONNX for the engine, with its list of tags.

    python export_reader.py MODEL_DIR OUT_DIR

The graph takes the token ids and where each word starts, and gives each word's chance of every tag.
"""

import sys
from pathlib import Path

import torch
from onnxruntime.quantization import QuantType, quantize_dynamic
from transformers import ElectraForTokenClassification

from tune_reader import TAGS


class Marks(torch.nn.Module):
    def __init__(self, model: ElectraForTokenClassification) -> None:
        super().__init__()
        self.model = model

    def forward(self, input_ids: torch.Tensor, positions: torch.Tensor) -> torch.Tensor:
        return self.model.classifier(self.model.electra(input_ids)[0][0][positions]).softmax(-1)


def main(model_dir: str, out_dir: str) -> None:
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    model = ElectraForTokenClassification.from_pretrained(model_dir).eval()
    fp32 = out / "fp32.onnx"
    torch.onnx.export(
        Marks(model),
        (torch.full((1, 12), 2000), torch.tensor([3, 4])),
        fp32,
        input_names=["input_ids", "positions"],
        output_names=["marks"],
        dynamic_axes={"input_ids": {1: "length"}, "positions": {0: "words"}, "marks": {0: "words"}},
        opset_version=17,
        dynamo=False,
    )
    # Without reduce_range the weights overflow on CPUs that lack VNNI, and every word reads as fine.
    quantize_dynamic(fp32, out / "reader.onnx", weight_type=QuantType.QInt8, per_channel=True, reduce_range=True)
    (out / "tags.txt").write_text("\n".join(TAGS) + "\n", encoding="utf-8")
    fp32.unlink()
    print(f"reader.onnx: {(out / 'reader.onnx').stat().st_size / 1e6:.1f} MB")


if __name__ == "__main__":
    main(*sys.argv[1:3])
