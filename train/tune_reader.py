"""Trains the reader: a small transformer marking every word of a sentence with what is wrong with it.

    python tune_reader.py prepare WORK_DIR C4_200M.tsv oasst2.jsonl.gz smoltalk.parquet...
    python tune_reader.py train WORK_DIR NAME MODEL [STEPS] [LAYERS]
    python tune_reader.py measure WORK_DIR NAME

Half of the text is C4_200M, sentences with learner-like mistakes next to the correct ones. The
other half is chat text with mistakes made here: slips of the fingers, wrong forms, missing small
words. Slang, names and Hinglish are mixed in with the tag "keep", so the reader learns that an
unknown word is not a mistake. Words in engine/eval/unknown.txt are left out. Any model with BERT's
uncased vocabulary works. LAYERS keeps only its first layers. The model is saved in WORK_DIR/NAME.
Creating WORK_DIR/stop saves and stops; running train again resumes. Measure reads sentences that
were kept out of the training data.
"""

import copy
import difflib
import gzip
import itertools
import json
import math
import multiprocessing
import os
import random
import re
import sys
from collections import Counter
from collections.abc import Iterable, Iterator
from pathlib import Path

import numpy as np

from tune_context import CLS, SEP, pieces, typo

ENGINE = Path(__file__).parent.parent / "engine"
WORD = re.compile(r"[^\W_]+(?:'[^\W_]+)*|[^\w\s]|_")
PARTS, LINES, HELD = 100, 3_000_000, 4_000
FORMS = ("base", "s", "ing", "past", "part", "ly")

SWAPS = """
a an the|is are was were am be been being|has have had having|do does did done doing
to too two|in on at into|of from off for|by with about|this that these those
there their they're|your you're|its it's|than then|who whose which that|who's whose
don't doesn't didn't|isn't aren't wasn't weren't|hasn't haven't hadn't
will would|can could|should must|he she it they|i me my|him he his|them they their|us we our|her she
much many more most|few little some any|no not|so such very|good well|and but or
by buy bye|here hear|know no now|new knew|past passed|lose loose|peace piece|accept except
affect effect|advice advise|quite quiet|breath breathe|diner dinner|form from|think thing
weak week|whole hole|weather whether|write right|wait weight|were where we're|while when
what that|also as|since for|if whether|which witch|one won|our are|were was|as like|real really
""".replace("\n", "|")
SETS = [s.split() for s in SWAPS.split("|") if s.strip()]
WORDS = sorted({w for s in SETS for w in s})
MISSING = """a an the to of in on at for with by from about is are was were am be been has have had do
does did will would not it that i you we they he she and as so my your""".split()
TAGS = ["keep", "typo", "drop", "swap", *FORMS, *(f"={w}" for w in WORDS), *(f"+{w}" for w in MISSING)]
TAG = {t: i for i, t in enumerate(TAGS)}
KEEP, TYPO, DROP, SWAP, SKIP = 0, 1, 2, 3, 255
OTHERS = {w: sorted({x for s in SETS if w in s for x in s} - {w}) for w in WORDS}

PREPOSITIONS = "to in on at for of with from by about into".split()
LOOSE = ["the", "a", "to", "of", "in", "for", "is", "are", "more", "about", "on", "at"]
ASKING = {"what", "when", "where", "why", "how", "who", "which"}
HELPERS = set("is are was were do does did can could will would should have has am".split())
SUBJECTS = {"i", "you", "he", "she", "it", "we", "they"}
AGREE = [set(s.split()) for s in ("is are", "was were", "has have", "does do", "doesn't don't", "wasn't weren't", "isn't aren't", "hasn't haven't")]
AGREES = {w: next(iter(s - {w})) for s in AGREE for w in s}
CLAUSES = {",", "and", "but", "because", "so", "while", "although", "that", ":"}
OPENING_DROPS = [("i",), ("it", "'s"), ("it's",), ("i'm",), ("i've",), ("it", "is"), ("i", "am"), ("do", "you"), ("are", "you")]

ROWS = [line.split("\t") for line in (ENGINE / "assets/forms.txt").read_text(encoding="utf-8").splitlines()]
ROWS_OF: dict[str, list[list[str]]] = {}
for row in ROWS:
    for form in set(row) - {"-"}:
        ROWS_OF.setdefault(form, []).append(row)

COUNTS = {}
for file in ("base_1w.txt", "english_82k.txt"):
    for line in (ENGINE / "assets" / file).read_text(encoding="utf-8").splitlines():
        COUNTS.setdefault(line.split("\t")[0].lower(), float(line.split("\t")[1]))
COMMON = {word for word, count in COUNTS.items() if count > 5_000_000 and len(word) > 1}

SLANG = {
    ("going", "to"): ["gonna"],
    ("want", "to"): ["wanna"],
    ("got", "to"): ["gotta"],
    ("have", "to"): ["hafta", "gotta"],
    ("kind", "of"): ["kinda"],
    ("because",): ["cuz", "cos", "coz"],
    ("though",): ["tho"],
    ("please",): ["pls", "plz"],
    ("thanks",): ["thx", "thanks"],
    ("you",): ["u", "ya"],
    ("okay",): ["ok", "k", "kk"],
    ("yes",): ["yeah", "yep", "ya", "yup"],
    ("no",): ["nah", "nope"],
    ("them",): ["em"],
    ("really",): ["rly"],
    ("people",): ["ppl"],
    ("message",): ["msg"],
    ("about",): ["bout", "abt"],
}
OPENERS = """lol lmao bro bruh dude man yo hey ok okay so well idk tbh ngl imo btw omg wtf yeah nah hmm
wait also and but oh haha damn""".split()
CLOSERS = "lol lmao tho bro man dude haha rn btw tbh yaar na too though right".split()


def form(word: str, to: str) -> str | None:
    at = FORMS.index(to)
    return next((r[at] for r in ROWS_OF.get(word, ()) if r[at] not in ("-", word)), None)


def change(wrong: str, right: str) -> int:
    close = difflib.SequenceMatcher(None, wrong, right, autojunk=False).ratio() > 0.6
    if f"={right}" in TAG:
        return TAG[f"={right}"] if close or wrong in OTHERS else SKIP
    for to in FORMS:
        if form(wrong, to) == right:
            return TAG[to]
    return TYPO if close and wrong.isalpha() and wrong not in ROWS_OF else SKIP


def tags(wrong: list[str], right: list[str]) -> list[int] | None:
    out, bad, moved = [KEEP] * len(wrong), 0, -1
    for op, a, b, c, d in difflib.SequenceMatcher(None, wrong, right, autojunk=False).get_opcodes():
        if op == "equal":
            continue
        letters = [w for w in wrong[a:b] + right[c:d] if w[0].isalnum()]
        if not letters:
            continue
        if op == "replace" and b - a == d - c:
            for i, j in zip(range(a, b), range(c, d)):
                out[i] = change(wrong[i], right[j])
        elif op == "insert" and d - c == 1 and a + 1 < len(wrong) and wrong[a + 1] == right[c] and out[a] == KEEP:
            out[a], moved = SWAP, a + 1
        elif op == "delete" and b - a == 1 and a == moved:
            continue
        elif op == "delete" and b - a == 1:
            out[a] = DROP
        elif op == "insert" and d - c == 1 and f"+{right[c]}" in TAG and a < len(wrong):
            out[a] = TAG[f"+{right[c]}"]
        elif op == "replace" and "".join(wrong[a:b]) == "".join(right[c:d]):
            out[a:b] = [TYPO] * (b - a)
        else:
            out[a:b] = [SKIP] * (b - a)
            if a < len(wrong):
                out[a] = SKIP
            bad += 1
    return None if bad > 2 or sum(t != KEEP for t in out) > len(out) / 2 else out


def spoil(words: list[str], rng: random.Random, odd: list[str]) -> tuple[list[str], list[int]]:
    words, labels = casual(words, rng, odd)
    for _ in range(rng.choices((0, 1, 2, 3), (35, 35, 20, 10))[0]):
        kind = rng.choices(
            ("typo", "slip", "form", "swap", "place", "miss", "extra", "space", "order", "twice", "agree"),
            (22, 14, 28, 12, 7, 14, 6, 9, 12, 1, 14),
        )[0]
        spots = [i for i, t in enumerate(labels) if t == KEEP and words[i][0].isalnum()]
        if kind == "form":
            spots = [i for i in spots if words[i] in ROWS_OF]
            spots += 2 * [i for i in spots if ROWS_OF[words[i]][0][0] != words[i]]
        elif kind == "swap":
            spots = [i for i in spots if words[i] in OTHERS]
        elif kind == "agree":
            spots = [i for i in spots if words[i] in AGREES]
        elif kind == "place":
            spots = [i for i in spots if words[i] in PREPOSITIONS]
        elif kind == "order":
            spots = [
                i for i in spots if words[i] in HELPERS and i + 1 < len(words) and words[i + 1] in SUBJECTS
                and labels[i + 1] == KEEP and i and words[i - 1] in ASKING
            ]
        elif kind == "miss":
            spots = [i for i in spots if words[i] in MISSING and i + 1 < len(words) and labels[i + 1] == KEEP]
        elif kind in ("typo", "slip"):
            spots = [i for i in spots if len(words[i]) > 2 and words[i].isascii() and words[i].isalpha()]
        elif kind == "space":
            spots = [
                i for i in spots if i + 1 < len(words) and labels[i + 1] == KEEP and words[i + 1].isalpha()
                and words[i].isalpha() and len(words[i] + words[i + 1]) > 4
            ]
        if not spots:
            continue
        i = rng.choice(spots)
        word = words[i]
        if kind == "typo":
            wrong = typo(word, rng)
            if len(word) > 5 and rng.random() < 0.25:
                wrong = typo(wrong, rng)
            if wrong != word:
                words[i], labels[i] = wrong, change(wrong, word) if f"={word}" in TAG else TYPO
        elif kind == "slip":
            wrong = next((w for w in (typo(word, rng) for _ in range(40)) if w != word and w in COMMON), None)
            if wrong:
                words[i] = wrong
                labels[i] = change(wrong, word) if f"={word}" in TAG or change(wrong, word) != SKIP else TYPO
        elif kind == "place":
            words[i] = rng.choice([p for p in PREPOSITIONS if p != word])
            labels[i] = TAG[f"={word}"]
        elif kind == "order":
            words[i], words[i + 1] = words[i + 1], word
            labels[i] = SWAP
        elif kind == "form":
            wrong = rng.choice([f for r in ROWS_OF[word] for f in r if f not in ("-", word)] or [word])
            label = change(wrong, word)
            if wrong != word and label != SKIP:
                words[i], labels[i] = wrong, label
        elif kind == "agree":
            words[i], labels[i] = AGREES[word], TAG[f"={word}"]
        elif kind == "swap":
            words[i], labels[i] = rng.choice(OTHERS[word]), TAG[f"={word}"]
        elif kind == "miss":
            if words[i + 1][0].isalnum():
                labels[i + 1] = TAG[f"+{word}"]
                del words[i], labels[i]
        elif kind == "extra":
            words.insert(i, rng.choice(LOOSE))
            labels.insert(i, DROP)
            if words[i + 1] == words[i]:
                del words[i], labels[i]
        elif kind == "twice":
            words.insert(i, word)
            labels.insert(i, SKIP)
            labels[i + 1] = SKIP
        else:
            both, at = word + words[i + 1], len(word)
            how = rng.randrange(3)
            cut = at + rng.choice((-1, 1))
            if how == 0 or not 0 < cut < len(both):
                words[i : i + 2], labels[i : i + 2] = [both], [TYPO]
            elif how == 1:
                words[i : i + 2], labels[i : i + 2] = [both[:cut], both[cut:]], [TYPO, TYPO]
            elif len(word) > 4:
                cut = rng.randrange(2, len(word) - 1)
                words[i : i + 1], labels[i : i + 1] = [word[:cut], word[cut:]], [TYPO, TYPO]
    return words, labels


def casual(words: list[str], rng: random.Random, odd: list[str]) -> tuple[list[str], list[int]]:
    words = list(words)
    if len(words) > 12 and rng.random() < 0.4:
        cuts = [0, *(i for i, w in enumerate(words) if w in CLAUSES), len(words)]
        parts = [words[a:b] for a, b in zip(cuts, cuts[1:]) if b - a > 5]
        words = rng.choice(parts) if parts else words
        words = words[1:] if words[0] in CLAUSES else words
    if rng.random() < 0.35:
        words = [w for w in words if w != ","]
    if rng.random() < 0.5 and words and words[-1] in ".!?":
        words.pop()
    if rng.random() < 0.3:
        i = 0
        while i < len(words):
            for size in (2, 1):
                instead = SLANG.get(tuple(words[i : i + size]))
                if instead and rng.random() < 0.6:
                    words[i : i + size] = [rng.choice(instead)]
            i += 1
        for drop in OPENING_DROPS:
            if tuple(words[: len(drop)]) == drop and len(words) > len(drop) + 3 and rng.random() < 0.4:
                del words[: len(drop)]
                break
        if rng.random() < 0.4:
            words.insert(0, rng.choice(OPENERS))
        if rng.random() < 0.3:
            words.append(rng.choice(CLOSERS))
    if rng.random() < 0.3:
        nouns = [i for i, w in enumerate(words) if len(w) > 3 and w in ROWS_OF and ROWS_OF[w][0][2] == "-"]
        for i in rng.sample(nouns, min(len(nouns), rng.choice((1, 1, 2)))):
            words[i] = rng.choice(odd)
    return words, [KEEP] * len(words)


def pack(sentences: list[tuple[list[str], list[int]]]) -> tuple[np.ndarray, ...]:
    ids, labels, lengths, cache = [], [], [], {}
    for words, marks in sentences:
        if not 3 <= len(words) <= 60:
            continue
        start = len(ids)
        for word, mark in zip(words, marks):
            found = cache.get(word) or pieces(word) if "'" not in word else [p for w in re.split("(')", word) for p in pieces(w)]
            cache[word] = found
            ids += found
            labels += [mark] + [SKIP] * (len(found) - 1)
        lengths.append(len(ids) - start)
    return np.array(ids, np.uint16), np.array(labels, np.uint8), np.array(lengths, np.uint16)


def split(text: str) -> list[str]:
    return WORD.findall(text.replace("\u2019", "'").lower())


def fine(line: str) -> bool:
    return sum(c.isalpha() or c in " ,.'!?-" for c in line) >= 0.93 * len(line)


def part_of(path: Path, part: int) -> Iterator[str]:
    with path.open(encoding="utf-8", errors="ignore") as f:
        yield from itertools.islice(f, part, LINES, PARTS)


def from_pairs(job: tuple[int, Path]) -> tuple[np.ndarray, ...]:
    part, path = job
    out = []
    for line in part_of(path, part):
        wrong, _, right = line.rstrip("\n").partition("\t")
        if not 15 < len(right) < 260 or not fine(right) or not fine(wrong):
            continue
        right = re.sub(r"^\d+\.\s+", "", right)
        a, b = split(wrong), split(right)
        marks = tags(a, b)
        if marks:
            out.append((a, marks))
        if hash(right) % 5 == 0:
            out.append((b, [KEEP] * len(b)))
    return pack(out)


def from_chat(job: tuple[int, Path, Path]) -> tuple[np.ndarray, ...]:
    part, path, odd_path = job
    rng, odd = random.Random(part), odd_path.read_text(encoding="utf-8").splitlines()
    return pack([spoil(split(s), rng, odd) for s in part_of(path, part) for _ in range(3)])


def replies(smoltalk: list[str], oasst: str) -> Iterator[str]:
    import pyarrow.parquet as pq

    for file in smoltalk:
        for group in pq.ParquetFile(file).iter_batches(2000, columns=["messages", "source"]):
            for row in group.to_pylist():
                if row["source"] != "everyday-conversations":
                    yield from (m["content"] for m in row["messages"])
    with gzip.open(oasst, "rt", encoding="utf-8") as f:
        for line in f:
            tree = json.loads(line)
            stack = [tree.get("prompt", tree)]
            while stack:
                node = stack.pop()
                stack += node.get("replies", [])
                if node.get("lang") == "en" and node.get("text") and node.get("role") == "assistant":
                    yield node["text"]


def chat(smoltalk: list[str], oasst: str) -> list[str]:
    held = {line.lower() for line in (ENGINE / "eval/chat.txt").read_text(encoding="utf-8").splitlines()}
    found = {
        s.strip()
        for text in replies(smoltalk, oasst)
        for line in text.split("\n")
        for s in re.split(r"(?<=[.!?])\s+", line)
        if 15 < len(s) < 260 and fine(s) and s[0].isupper() and s.strip()[-1] in ".!?"
    }
    return sorted(s for s in found if s.lower() not in held)


def odd_words(sentences: list[str], pairs: Iterable[str]) -> list[str]:
    english = {
        line.split("\t")[0].lower()
        for file in ("base_1w.txt", "english_82k.txt", "english_extra.txt")
        for line in (ENGINE / "assets" / file).read_text(encoding="utf-8").splitlines()
    }
    held = {line.split("\t")[1] for line in (ENGINE / "eval/unknown.txt").read_text(encoding="utf-8").splitlines()}
    seen = Counter(
        w.lower()
        for text in itertools.chain(sentences, (p.rpartition("\t")[2] for p in pairs))
        for w in re.findall(r"(?<=[a-z,] )[A-Z][a-z]{2,11}\b", text)
    )
    names = [w for w, n in seen.items() if n >= 3 and w not in english]
    romanized = [
        line.split("\t")[0].lower()
        for file in ("bengali_1w.txt", "hindi_1w.txt")
        for line in (ENGINE / "assets" / file).read_text(encoding="utf-8").splitlines()[:6_000]
    ]
    found = names + [w for w in romanized if len(w) > 2 and w not in english]
    return sorted(set(found) - held)


def prepare(work: str, c4: str, oasst: str, *smoltalk: str) -> None:
    sentences = chat(list(smoltalk), oasst)
    random.Random(0).shuffle(sentences)
    with open(c4, encoding="utf-8", errors="ignore") as f:
        odd = odd_words(sentences, itertools.islice(f, LINES))
    out = Path(work)
    chat_path, odd_path = out / "chat.txt", out / "odd.txt"
    held, sentences = sentences[:HELD], sentences[HELD:]
    chat_path.write_text("\n".join(sentences), encoding="utf-8")
    odd_path.write_text("\n".join(odd), encoding="utf-8")
    print(len(sentences), "chat sentences,", len(odd), "odd words", flush=True)
    rng = random.Random(1)
    save(out / "held-clean.npz", [pack([casual(split(s), rng, odd) for s in held])])
    save(out / "held-wrong.npz", [pack([spoil(split(s), rng, odd) for s in held])])
    del sentences, odd
    with multiprocessing.get_context("spawn").Pool(os.cpu_count()) as pool:
        save(out / "pairs.npz", pool.map(from_pairs, [(i, Path(c4)) for i in range(PARTS)], chunksize=1))
        save(out / "chat.npz", pool.map(from_chat, [(i, chat_path, odd_path) for i in range(PARTS)], chunksize=1))


def save(path: Path, parts: list[tuple[np.ndarray, ...]]) -> None:
    ids, labels, lengths = (np.concatenate(x) for x in zip(*parts))
    np.savez(path, ids=ids, labels=labels, lengths=lengths)
    named = Counter(labels[labels != SKIP][:20_000_000].tolist())
    total = sum(named.values())
    print(path.name, len(lengths), "sentences", {TAGS[t]: f"{n / total:.3%}" for t, n in named.most_common(25)}, flush=True)


class Batches:
    def __init__(self, work: str, batch: int) -> None:
        self.batch, self.sets = batch, []
        for name in ("pairs", "chat"):
            data = np.load(Path(work) / f"{name}.npz")
            starts = np.concatenate([[0], np.cumsum(data["lengths"], dtype=np.int64)])
            self.sets.append((data["ids"], data["labels"], starts))

    def sample(self, rng: np.random.Generator) -> tuple[np.ndarray, np.ndarray]:
        ids, labels, starts = self.sets[int(rng.random() < 0.6)]
        i = int(rng.integers(len(starts) - 1 - 4000))
        ids, labels = ids[starts[i] : starts[i + 1]], labels[starts[i] : starts[i + 1]].astype(np.int64)
        labels[labels == SKIP] = -100
        if rng.random() < 0.3 and len(ids) > 6:
            firsts = np.flatnonzero(np.isin(labels, (-100,), invert=True))
            if len(firsts) > 4:
                cut = int(firsts[int(rng.integers(3, len(firsts)))])
                late = firsts[firsts < cut][-2:]
                ids, labels = ids[:cut], labels[:cut].copy()
                labels[late] = np.where(labels[late] > TYPO, -100, labels[late])
        return ids[:94], labels[:94]

    def __iter__(self):
        rng = np.random.default_rng()
        while True:
            rows = sorted((self.sample(rng) for _ in range(self.batch * 16)), key=lambda r: len(r[0]))
            for k in rng.permutation(16):
                part = rows[k * self.batch : (k + 1) * self.batch]
                yield collate(part)


def collate(part: list[tuple[np.ndarray, np.ndarray]]):
    import torch

    width = max(len(r[0]) for r in part) + 2
    ids, seen, wanted = np.zeros((len(part), width), np.int64), np.zeros((len(part), width), np.int64), np.full((len(part), width), -100)
    for k, (words, labels) in enumerate(part):
        ids[k, : len(words) + 2] = [CLS, *words, SEP]
        seen[k, : len(words) + 2] = 1
        wanted[k, 1 : len(words) + 1] = labels
    return tuple(map(torch.from_numpy, (ids, seen, wanted)))


def train(work: str, name: str, start: str, steps: int = 60_000, layers: int = 0, batch: int = 160) -> None:
    import torch
    from transformers import AutoModelForTokenClassification

    class Stream(Batches, torch.utils.data.IterableDataset):
        pass

    out, stop = Path(work) / name, Path(work) / "stop"
    out.mkdir(exist_ok=True)
    saved = out / "checkpoint.pt"
    fewer = {"num_hidden_layers": layers} if layers else {}
    model = AutoModelForTokenClassification.from_pretrained(start, num_labels=len(TAGS), **fewer).float().cuda().train()
    rate = 2e-4 if model.config.hidden_size < 700 else 1e-4
    half = torch.bfloat16 if torch.cuda.is_bf16_supported(including_emulation=False) else torch.float16
    scaler = torch.amp.GradScaler(enabled=half == torch.float16)
    average = copy.deepcopy(model).eval()
    optimizer = torch.optim.AdamW(model.parameters(), lr=rate, weight_decay=0.01, fused=True)
    done = 0
    if saved.exists():
        state = torch.load(saved, map_location="cuda")
        model.load_state_dict(state["model"])
        average.load_state_dict(state["average"])
        optimizer.load_state_dict(state["optimizer"])
        done = state["step"] + 1
    stream = Stream(work, batch)
    batches = iter(torch.utils.data.DataLoader(stream, batch_size=None, num_workers=os.cpu_count(), pin_memory=True))
    running = 0.0
    for step in range(done, steps):
        decay = 0.5 * (1 + math.cos(math.pi * step / steps)) * 0.97 + 0.03
        for group in optimizer.param_groups:
            group["lr"] = rate * min(1, (step + 1) / 1500) * decay
        ids, seen, wanted = (x.cuda(non_blocking=True) for x in next(batches))
        optimizer.zero_grad(set_to_none=True)
        with torch.autocast("cuda", half):
            logits = model(ids, attention_mask=seen).logits
        loss = torch.nn.functional.cross_entropy(logits.float().flatten(0, 1), wanted.flatten())
        scaler.scale(loss).backward()
        scaler.unscale_(optimizer)
        torch.nn.utils.clip_grad_norm_(model.parameters(), 1)
        scaler.step(optimizer)
        scaler.update()
        with torch.no_grad():
            keep = min(0.9995, (step + 1) / (step + 10))
            torch._foreach_lerp_(list(average.parameters()), list(model.parameters()), 1 - keep)
            running = 0.99 * running + 0.01 * loss.detach()
        if step % 500 == 0:
            print(step, f"loss {running.item() / (1 - 0.99 ** (step - done + 1)):.4f}", flush=True)
        if step == steps - 1 or step and step % 2000 == 0 or step % 50 == 0 and stop.exists():
            average.save_pretrained(out / "model")
            state = {"model": model.state_dict(), "average": average.state_dict()}
            state |= {"optimizer": optimizer.state_dict(), "step": step}
            torch.save(state, saved.with_suffix(".tmp"))
            saved.with_suffix(".tmp").replace(saved)
            if stop.exists():
                return


def measure(work: str, name: str) -> None:
    import torch
    from transformers import AutoModelForTokenClassification

    model = AutoModelForTokenClassification.from_pretrained(Path(work) / name / "model").cuda().eval()

    @torch.inference_mode()
    def read(file: str) -> list[tuple[np.ndarray, np.ndarray, np.ndarray]]:
        data, out = np.load(Path(work) / file), []
        ends = np.cumsum(data["lengths"], dtype=np.int64)
        for end, length in zip(ends, data["lengths"]):
            ids, wanted = data["ids"][end - length : end][:94], data["labels"][end - length : end][:94]
            row = torch.tensor([[CLS, *ids.tolist(), SEP]], device="cuda")
            sure, best = model(row).logits[0, 1:-1].softmax(-1).max(-1)
            out.append((sure.cpu().numpy(), best.cpu().numpy(), wanted))
        return out

    clean, wrong = read("held-clean.npz"), read("held-wrong.npz")
    for bar in (0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.85, 0.9, 0.95):
        lines = sum(bool(((s >= bar) & (b > TYPO) & (w != SKIP)).any()) for s, b, w in clean)
        asked = right = other = 0
        for s, b, w in wrong:
            marked = (s >= bar) & (b > TYPO) & (w != SKIP)
            asked += int(((w > TYPO) & (w != SKIP)).sum())
            right += int((marked & (b == w)).sum())
            other += int((marked & (b != w)).sum())
        print(f"{name} bar {bar}: {lines / len(clean):.2%} of clean lines changed, {right / asked:.1%} of mistakes right, {other / asked:.1%} changed but not right", flush=True)


if __name__ == "__main__":
    command, *args = sys.argv[1:]
    if command == "prepare":
        prepare(*args)
    elif command == "measure":
        measure(*args)
    else:
        train(*args[:3], *map(int, args[3:]))
