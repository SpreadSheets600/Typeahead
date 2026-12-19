"""Build engine/assets/english.tsv: the words the corrector may correct to, with how often each is used.

Counts come from Peter Norvig's Google web word counts; a word is kept only when the SCOWL-derived
Hunspell en_US or en_GB dictionary accepts it. The web counts drop case and apostrophes, so both come
from the character model's English training text (train.en-only.txt, made by prep.py): a word written
capitalised nearly every time there ("I", "London") keeps its capital, and contractions ("don't",
"I'm") are counted there and scaled to the web counts.

    uv run --no-project --with spylls python lexicon.py
"""

import re
import urllib.request
from collections import Counter
from pathlib import Path

from spylls.hunspell import Dictionary

COUNTS = "https://norvig.com/ngrams/count_1w.txt"
DICTS = "https://raw.githubusercontent.com/wooorm/dictionaries/main/dictionaries/{}/index{}"
TOP = 200_000
MIN_CORPUS_COUNT = 30
CAPITAL_SHARE = 0.9
OUT = Path(__file__).parent.parent / "engine" / "assets" / "english.tsv"
DATA = Path(__file__).parent / "data"


def fetch(url: str, name: str) -> Path:
    path = DATA / name
    if not path.exists():
        with urllib.request.urlopen(url, timeout=60) as response:
            path.write_bytes(response.read())
    return path


def accepted_form(dicts: list[Dictionary], word: str) -> str | None:
    for form in [word, word.capitalize()]:
        if any(d.lookup(form) for d in dicts):
            return form
    return None


def main() -> None:
    DATA.mkdir(exist_ok=True)
    dicts = []
    for lang in ["en", "en-GB"]:
        fetch(DICTS.format(lang, ".dic"), f"{lang}.dic")
        fetch(DICTS.format(lang, ".aff"), f"{lang}.aff")
        dicts.append(Dictionary.from_files(str(DATA / lang)))
    counts = fetch(COUNTS, "count_1w.txt").read_text(encoding="utf-8").splitlines()[:TOP]

    text = (DATA / "train.en-only.txt").read_text(encoding="utf-8")
    corpus = Counter(re.findall(r"[A-Za-z]+(?:'[A-Za-z]+)?", text))
    scale = int(counts[0].split("\t")[1]) / sum(corpus[w] for w in ["the", "The", "THE"])

    def written(form: str) -> str:
        lower, capital = corpus[form.lower()], corpus[form.lower().capitalize()]
        usual = lower + capital >= MIN_CORPUS_COUNT and capital >= CAPITAL_SHARE * (lower + capital)
        return form.lower().capitalize() if usual else form

    words: dict[str, int] = {}
    for line in counts:
        word, count = line.split("\t")
        form = word.isalpha() and accepted_form(dicts, word)
        if form:
            words.setdefault(written(form), int(count))

    contractions = Counter()
    for word, count in corpus.items():
        if "'" in word:
            contractions[word.lower()] += count
    for word, count in contractions.items():
        form = count >= MIN_CORPUS_COUNT and accepted_form(dicts, word)
        if form:
            words.setdefault(written(form), int(count * scale))

    ranked = sorted(words.items(), key=lambda kv: -kv[1])
    OUT.write_text("".join(f"{w}\t{n}\n" for w, n in ranked), encoding="utf-8")
    print(f"{len(ranked)} words -> {OUT}")


if __name__ == "__main__":
    main()
