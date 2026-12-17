"""Builds engine/assets/romanized_1w.txt and romanized_2w.txt (Hinglish and Banglish words and word pairs).

Inputs (untrusted downloads, each in its own folder):
  hinglish_conversations.csv  Abhishekcr448/Hinglish-Everyday-Conversations-1M (MIT)
  Bengali-to-Banglish-Dataset.csv  ShayonSarker/Bengali-to-Banglish-Dataset (MIT)
Usage: python -I train/romanized.py HINGLISH.csv BENGALI.csv
"""

import csv
import re
import sys
from collections import Counter
from pathlib import Path

ASSETS = Path(__file__).resolve().parent.parent / "engine" / "assets"
TOKEN = re.compile(r"[a-z]+(?:'[a-z]+)?")
# Hinglish words must appear this often; its top word ("toh") is scaled to HINGLISH_TOP.
MIN_HINGLISH = 200
HINGLISH_TOP = 50_000_000
# The Bengali list has no frequencies and its spellings are bookish, so only forms listed under 3+ words, at a low rank.
MIN_BENGALI_ROWS = 3
BENGALI_WEIGHT = 3_000_000
MIN_PAIR = 2_000


def english() -> set[str]:
    lines = (ASSETS / "base_1w.txt").read_text(encoding="utf-8").splitlines()
    return {line.split("\t")[0] for line in lines}


def main(hinglish_csv: str, bengali_csv: str) -> None:
    known = english()
    words, pairs, seen = Counter(), Counter(), set()
    with open(hinglish_csv, encoding="utf-8", newline="") as f:
        for row in csv.DictReader(f):
            for text in (row["input"], row["output"]):
                if text in seen:
                    continue
                seen.add(text)
                tokens = TOKEN.findall(text.lower())
                words.update(tokens)
                pairs.update(zip(tokens, tokens[1:]))
    hinglish = {w: n for w, n in words.items() if w not in known and n >= MIN_HINGLISH and len(w) > 1}
    top = max(hinglish.values())

    bengali = Counter()
    with open(bengali_csv, encoding="utf-8", newline="") as f:
        for row in csv.DictReader(f):
            bengali[row["Banglish"].strip().lower()] += 1

    out: dict[str, int] = {}
    for w, n in hinglish.items():
        out[w] = max(1, HINGLISH_TOP * n // top)
    for w, n in bengali.items():
        if n >= MIN_BENGALI_ROWS and re.fullmatch(r"[a-z]{3,}", w) and w not in known and w not in out:
            out[w] = BENGALI_WEIGHT
    ranked = sorted(out.items(), key=lambda kv: -kv[1])
    (ASSETS / "romanized_1w.txt").write_text("".join(f"{w}\t{n}\n" for w, n in ranked), encoding="utf-8")

    vocab = set(out) | known
    pair_lines = [
        (a, b, n)
        for (a, b), n in pairs.most_common()
        if n >= MIN_PAIR and a in vocab and b in vocab and (a in out or b in out)
    ]
    (ASSETS / "romanized_2w.txt").write_text("".join(f"{a} {b}\t{n}\n" for a, b, n in pair_lines), encoding="utf-8")
    print(len(ranked), "words,", len(pair_lines), "pairs")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
