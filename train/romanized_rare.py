"""Builds engine/assets/rare_hinglish.txt and rare_banglish.txt: every other Hinglish and Banglish spelling the datasets hold,
so they count as known words (never "corrected") and can be suggested, at a weight far below any English word.

Inputs (untrusted downloads, each in its own folder), the same as romanized.py plus the English-Hinglish pairs:
  hinglish_conversations.csv  Abhishekcr448/Hinglish-Everyday-Conversations-1M (MIT)
  nitai.json                  English to Hinglish pairs, one JSON object per line ("translation"."hi_ng")
  Bengali-to-Banglish-Dataset.csv  ShayonSarker/Bengali-to-Banglish-Dataset (MIT)
Usage: python -I train/romanized_rare.py HINGLISH.csv PAIRS.json BENGALI.csv
"""

import csv
import json
import re
import sys
from collections import Counter
from pathlib import Path

ASSETS = Path(__file__).resolve().parent.parent / "engine" / "assets"
TOKEN = re.compile(r"[a-z]+(?:'[a-z]+)?")
MIN_HINGLISH = 3
# Word counts become weights: a rare word stays far below the English tail (1.9 million) and the main Hinglish list (11 thousand up).
WEIGHT_PER_USE = 100
MAX_WEIGHT = 10_000
# A word this common in Hinglish is a real spelling even when it looks like an English typo.
TYPO_LOOKALIKE_OK = 20
LETTERS = "abcdefghijklmnopqrstuvwxyz"


def words(path: Path) -> set[str]:
    return {line.split("\t")[0] for line in path.read_text(encoding="utf-8").splitlines()}


def slips() -> set[str]:
    """The misspellings the speller already fixes ("teh"): they must stay unknown."""
    text = (ASSETS.parent / "src" / "spell.rs").read_text(encoding="utf-8")
    block = text[text.index("const TYPOS") : text.index("];", text.index("const TYPOS"))]
    return set(re.findall(r'\("([a-z\']+)",', block))


def edits(word: str):
    splits = [(word[:i], word[i:]) for i in range(len(word) + 1)]
    for a, b in splits:
        if b:
            yield a + b[1:]
        if len(b) > 1:
            yield a + b[1] + b[0] + b[2:]
        for c in LETTERS:
            if b:
                yield a + c + b[1:]
            yield a + c + b


def main(hinglish_csv: str, pairs_json: str, bengali_csv: str) -> None:
    english = words(ASSETS / "base_1w.txt")
    taken = words(ASSETS / "romanized_1w.txt") | words(ASSETS / "banglish.txt") | english | slips()

    counts, seen = Counter(), set()
    with open(hinglish_csv, encoding="utf-8", newline="") as f:
        for row in csv.DictReader(f):
            for text in (row["input"], row["output"]):
                if text not in seen:
                    seen.add(text)
                    counts.update(TOKEN.findall(text.lower()))
    with open(pairs_json, encoding="utf-8") as f:
        for line in f:
            try:
                counts.update(TOKEN.findall(json.loads(line)["translation"]["hi_ng"].lower()))
            except (ValueError, KeyError):
                continue

    def lookalike(word: str) -> bool:
        return any(e in english or e in taken for e in edits(word))

    hinglish = {
        w: n
        for w, n in counts.items()
        if n >= MIN_HINGLISH and re.fullmatch(r"[a-z]{3,}", w) and w not in taken and (n >= TYPO_LOOKALIKE_OK or not lookalike(w))
    }

    bengali = Counter()
    with open(bengali_csv, encoding="utf-8", newline="") as f:
        for row in csv.DictReader(f):
            bengali[row["Banglish"].strip().lower()] += 1
    banglish = {
        w: n
        for w, n in bengali.items()
        if re.fullmatch(r"[a-z]{3,}", w) and w not in taken and w not in hinglish and not lookalike(w)
    }

    for name, found in (("rare_hinglish.txt", hinglish), ("rare_banglish.txt", banglish)):
        ranked = sorted(found.items(), key=lambda kv: (-kv[1], kv[0]))
        lines = "".join(f"{w}\t{min(MAX_WEIGHT, WEIGHT_PER_USE * n)}\n" for w, n in ranked)
        (ASSETS / name).write_text(lines, encoding="utf-8")
        print(name, len(ranked), "words")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2], sys.argv[3])
