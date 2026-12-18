"""Builds engine/assets/emoji_names.txt ("name<TAB>emoji", lower case) from the Unicode names Python ships, for `;crying face`.

Usage: python -I train/emoji_names.py
"""

import unicodedata
from pathlib import Path

ASSET = Path(__file__).resolve().parent.parent / "engine" / "assets" / "emoji_names.txt"
RANGES = [(0x1F300, 0x1F64F), (0x1F680, 0x1F6FF), (0x1F900, 0x1F9FF), (0x1FA70, 0x1FAFF)]
# A few emoji older than the ranges above; shown as emoji with the variation selector.
BMP = [0x2705, 0x274C, 0x2728, 0x2B50, 0x26A1, 0x2764, 0x2600, 0x2601, 0x2614, 0x2615, 0x26BD, 0x2693,
       0x2708, 0x231A, 0x23F0, 0x2B06, 0x2B07, 0x27A1, 0x2753, 0x2757, 0x2795, 0x2796, 0x2744, 0x2B1B]
SKIN_TONES = range(0x1F3FB, 0x1F400)


def main() -> None:
    lines = []
    for start, end in RANGES:
        for code in range(start, end + 1):
            if code in SKIN_TONES:
                continue
            try:
                name = unicodedata.name(chr(code)).lower()
            except ValueError:
                continue
            lines.append(f"{name}\t{chr(code)}")
    for code in BMP:
        lines.append(f"{unicodedata.name(chr(code)).lower()}\t{chr(code)}️")
    ASSET.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(len(lines), "emoji")


if __name__ == "__main__":
    main()
