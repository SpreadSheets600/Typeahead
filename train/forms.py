"""Writes engine/assets/forms.txt: base, -s, -ing, past, participle and -ly form of common words.

    python forms.py

A dash marks a form the word doesn't have. The forms come from lemminflect (MIT licence).
"""

from pathlib import Path

from lemminflect import getAllInflections, getAllLemmas

ASSETS = Path(__file__).parent.parent / "engine/assets"
COMMON = 60_000
NOT_BASES = {"good", "be", "am", "is", "are", "was", "were", "been", "being", "i", "a", "an", "us", "as", "his", "this", "the"}

UNCOUNTED = """information advice furniture homework equipment luggage baggage knowledge research software hardware
feedback evidence traffic progress weather music luck stuff vocabulary scenery jewelry machinery""".split()


def counts() -> dict[str, int]:
    found = {}
    for file in ("base_1w.txt", "english_82k.txt", "english_extra.txt"):
        for line in (ASSETS / file).read_text(encoding="utf-8").splitlines():
            word, count = line.split("\t")
            found.setdefault(word.lower(), int(float(count)))
    return found


def adverb(word: str) -> str:
    if word.endswith("ic"):
        return word + "ally"
    if word.endswith("le") and len(word) > 4:
        return word[:-1] + "y"
    if word.endswith("y") and len(word) > 3:
        return word[:-1] + "ily"
    return word + "ly"


def main() -> None:
    count = counts()

    def best(forms: tuple[str, ...]) -> str:
        known = [f for f in forms if f in count]
        return max(known, key=count.get) if known else forms[0] if forms else "-"

    rows = []
    for base in sorted(count, key=count.get, reverse=True)[:COMMON]:
        if base in NOT_BASES or not (base.isascii() and base.isalpha()) or len(base) < 2:
            continue
        lemmas, forms = getAllLemmas(base), getAllInflections(base)
        verb = base in lemmas.get("VERB", ()) and "VBG" in forms
        noun = base in lemmas.get("NOUN", ()) and "NNS" in forms
        adjective = base in lemmas.get("ADJ", ())
        ly = adverb(base) if adjective and count.get(adverb(base), 0) > 50_000 else "-"
        plural = best(forms.get("NNS", ())) if noun else "-"
        present = best(forms.get("VBZ", ())) if verb else "-"
        if plural == base:
            plural = "-"
        row = [
            base,
            plural if plural != "-" else present,
            best(forms["VBG"]) if verb else "-",
            best(forms.get("VBD", ())) if verb else "-",
            best(forms.get("VBN", forms.get("VBD", ()))) if verb else "-",
            ly,
        ]
        if any(f != "-" for f in row[1:]):
            rows.append("\t".join(row))
    have = {row.split("\t")[0] for row in rows}
    rows += [f"{word}\t{word}s\t-\t-\t-\t-" for word in UNCOUNTED if word not in have]
    (ASSETS / "forms.txt").write_text("\n".join(rows) + "\n", encoding="utf-8")
    print(len(rows), "rows")


if __name__ == "__main__":
    main()
