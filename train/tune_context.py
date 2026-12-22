"""Tunes BERT-mini on chat text in the exact shape the engine feeds it.

    python tune_context.py prepare smoltalk.parquet oasst2.jsonl.gz WORK_DIR
    python tune_context.py train WORK_DIR [STEPS]

Lowercase, often without commas or a full stop, with typos in the words around the masked one, and
often with only the words before it. The everyday-conversations part of smoltalk is left out,
because engine/eval/chat.txt comes from it. Creating WORK_DIR/stop saves and stops; running train
again resumes.
"""

import copy
import gzip
import json
import math
import multiprocessing
import random
import re
import sys
from pathlib import Path

import numpy as np
import torch
from transformers import BertForMaskedLM

MODEL = "google/bert_uncased_L-4_H-256_A-4"
REVISION = "refs/pr/2"
VOCAB = (Path(__file__).parent.parent / "engine/assets/vocab.txt").read_text(encoding="utf-8").splitlines()
IDS = {token: i for i, token in enumerate(VOCAB)}
UNK, CLS, SEP, MASK = (IDS[t] for t in ("[UNK]", "[CLS]", "[SEP]", "[MASK]"))
MAX_BEFORE, MAX_AFTER, MAX_PIECES = 48, 16, 4
WIDTH = MAX_BEFORE + MAX_AFTER + MAX_PIECES + 4

KEYS = {c: (r, i) for r, row in enumerate(["qwertyuiop", "asdfghjkl", "zxcvbnm"]) for i, c in enumerate(row)}
NEAR = {
    a: [b for b in KEYS if a != b and abs(KEYS[a][0] - KEYS[b][0]) <= 1 and abs(KEYS[a][1] - KEYS[b][1]) <= 1]
    for a in KEYS
}
TOKEN = re.compile(r"[^\W_]+|[^\w\s]|_")

BATCH, BUCKETS = 512, 16
LEARNING_RATE = 2e-4
SAVE_EVERY = 1000


def pieces(word: str) -> list[int]:
    found, start = [], 0
    while start < len(word):
        for end in range(len(word), start, -1):
            piece = word[start:end] if start == 0 else "##" + word[start:end]
            if piece in IDS:
                found.append(IDS[piece])
                start = end
                break
        else:
            return [UNK]
    return found


def typo(word: str, rng: random.Random) -> str:
    i, kind = rng.randrange(len(word)), rng.randrange(5)
    near = rng.choice(NEAR.get(word[i], [word[i]]))
    if kind == 0 and i + 1 < len(word):
        return word[:i] + word[i + 1] + word[i] + word[i + 2 :]
    if kind == 1:
        return word[:i] + near + word[i + 1 :]
    if kind == 2 and len(word) > 2:
        return word[:i] + word[i + 1 :]
    return word[:i] + (word[i] if kind == 3 else near) + word[i:]


def tokenize(job: tuple[int, list[str]]) -> tuple[np.ndarray, ...]:
    seed, texts = job
    rng, cache = random.Random(seed), {}
    clean, clean_len, typed, typed_len, lines = [], [], [], [], []
    for text in texts:
        for line in text.replace("\u2019", "'").lower().split("\n"):
            plain = sum(c.isalpha() or c in " ,.'!?-" for c in line)
            if not 20 < len(line) < 1200 or plain < 0.93 * len(line):
                continue
            words = TOKEN.findall(line)
            if rng.random() < 0.3:
                words = [w for w in words if w != ","]
            if rng.random() < 0.12:
                words = [w for w in words if w != "'"]
            if len(words) < 5:
                continue
            lines.append(len(words))
            for word in words:
                ids = cache.get(word) or pieces(word)
                cache[word] = ids
                clean += ids
                clean_len.append(len(ids))
                if len(word) > 2 and word.isascii() and word.isalpha() and rng.random() < 0.04:
                    ids = pieces(typo(word, rng))
                typed += ids
                typed_len.append(len(ids))
    return tuple(np.array(x, dtype=np.uint16) for x in (clean, clean_len, typed, typed_len, lines))


def prepare(smoltalk: str, oasst: str, work: str) -> None:
    import pyarrow.parquet as pq

    texts = [
        m["content"]
        for row in pq.read_table(smoltalk).to_pylist()
        if row["source"] != "everyday-conversations"
        for m in row["messages"]
    ]
    with gzip.open(oasst, "rt", encoding="utf-8") as f:
        for line in f:
            tree = json.loads(line)
            stack = [tree.get("prompt", tree)]
            while stack:
                node = stack.pop()
                stack += node.get("replies", [])
                if node.get("lang") == "en" and node.get("text"):
                    texts += [node["text"]] * (3 if node.get("role") == "prompter" else 1)
    chat = Path(__file__).parent.parent / "engine/eval/chat.txt"
    held = {line.lower() for line in chat.read_text(encoding="utf-8").splitlines()}
    texts = [t for t in texts if held.isdisjoint(s.strip().lower() for s in re.split(r"(?<=[.!?])\s+", t))]
    random.Random(0).shuffle(texts)
    with multiprocessing.Pool(8) as pool:
        parts = pool.map(tokenize, [(i, texts[i::200]) for i in range(200)], chunksize=1)
    Path(work).mkdir(parents=True, exist_ok=True)
    np.savez(
        Path(work) / "corpus.npz",
        **{k: np.concatenate(x) for k, x in zip(("clean", "clean_len", "typed", "typed_len", "lines"), zip(*parts))},
    )


class Batches(torch.utils.data.IterableDataset):
    def __init__(self, work: str) -> None:
        corpus = np.load(Path(work) / "corpus.npz")
        self.clean, self.clean_len, self.typed = corpus["clean"], corpus["clean_len"], corpus["typed"]
        starts = lambda lengths: np.concatenate([[0], np.cumsum(lengths, dtype=np.int64)])
        self.clean_at, self.typed_at = starts(self.clean_len), starts(corpus["typed_len"])
        self.line_at = starts(corpus["lines"])
        self.line_of = np.repeat(np.arange(len(corpus["lines"]), dtype=np.int32), corpus["lines"])
        self.letters = np.array([t[:1].isalpha() for t in VOCAB])

    def sample(self, rng: np.random.Generator) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
        while True:
            i = int(rng.integers(len(self.clean_len)))
            if self.clean_len[i] <= MAX_PIECES and self.letters[self.clean[self.clean_at[i]]]:
                break
        start, end = (int(self.line_at[self.line_of[i] + k]) for k in (0, 1))
        shape = rng.random()
        if shape < 0.4:
            until = i + 1
        elif shape < 0.6:
            until = min(end, i + 1 + int(rng.integers(1, 4)))
        else:
            ends_in_mark = end - 1 > i and not self.letters[self.clean[self.clean_at[end - 1]]]
            until = end - (rng.random() < 0.4 and ends_in_mark)
        if rng.random() < 0.35:
            start = max(start, i - int(rng.integers(0, 12)))
        before = self.typed[self.typed_at[start] : self.typed_at[i]][-MAX_BEFORE:]
        after = self.typed[self.typed_at[i + 1] : self.typed_at[until]][:MAX_AFTER]
        return before, self.clean[self.clean_at[i] : self.clean_at[i + 1]], after

    def __iter__(self):
        rng = np.random.default_rng()
        while True:
            count = BATCH * BUCKETS
            ids, seen = np.zeros((count, WIDTH), np.int64), np.zeros((count, WIDTH), np.int64)
            wanted, lengths = np.full((count, WIDTH), -100), np.zeros(count, np.int64)
            for k in range(count):
                before, word, after = self.sample(rng)
                first = 1 + len(before)
                last = first + len(word) + len(after)
                ids[k, : last + 1] = [CLS, *before, *[MASK] * len(word), *after, SEP]
                seen[k, : last + 1] = 1
                wanted[k, first : first + len(word)] = word
                lengths[k] = last + 1
            order = np.argsort(lengths, kind="stable").reshape(BUCKETS, BATCH)
            for rows in order[rng.permutation(BUCKETS)]:
                width = lengths[rows].max()
                yield tuple(torch.from_numpy(x[rows, :width]) for x in (ids, seen, wanted))


def train(work: str, steps: int = 30_000) -> None:
    out, stop = Path(work), Path(work) / "stop"
    saved = out / "checkpoint.pt"
    model = BertForMaskedLM.from_pretrained(MODEL, revision=REVISION, use_safetensors=True).cuda().train()
    average = copy.deepcopy(model).eval()
    optimizer = torch.optim.AdamW(model.parameters(), lr=LEARNING_RATE, weight_decay=0.01, fused=True)
    done = 0
    if saved.exists():
        state = torch.load(saved, map_location="cuda")
        model.load_state_dict(state["model"])
        average.load_state_dict(state["average"])
        optimizer.load_state_dict(state["optimizer"])
        done = state["step"] + 1
    batches = iter(torch.utils.data.DataLoader(Batches(work), batch_size=None, num_workers=8, pin_memory=True))
    for step in range(done, steps):
        decay = 0.5 * (1 + math.cos(math.pi * step / steps)) * 0.95 + 0.05
        for group in optimizer.param_groups:
            group["lr"] = LEARNING_RATE * min(1, (step + 1) / 1000) * decay
        batch = [x.cuda(non_blocking=True) for x in next(batches)]
        optimizer.zero_grad(set_to_none=True)
        total, loss = (batch[2] >= 0).sum(), 0.0
        for ids, seen, wanted in zip(*(x.chunk(3 if batch[0].shape[1] > 34 else 1) for x in batch)):
            with torch.autocast("cuda", torch.bfloat16):
                hidden = model.bert(ids, attention_mask=seen)[0]
                guesses = model.cls(hidden[wanted >= 0]).float()
                part = torch.nn.functional.cross_entropy(guesses, wanted[wanted >= 0], reduction="sum") / total
            part.backward()
            loss += part.item()
        torch.nn.utils.clip_grad_norm_(model.parameters(), 1)
        optimizer.step()
        with torch.no_grad():
            keep = min(0.999, (step + 1) / (step + 10))
            torch._foreach_lerp_(list(average.parameters()), list(model.parameters()), 1 - keep)
        if step % 200 == 0:
            print(step, f"loss {loss:.3f}", flush=True)
        if step == steps - 1 or step and step % SAVE_EVERY == 0 or stop.exists():
            average.save_pretrained(out / "model")
            state = {"model": model.state_dict(), "average": average.state_dict()}
            state |= {"optimizer": optimizer.state_dict(), "step": step}
            torch.save(state, saved.with_suffix(".tmp"))
            saved.with_suffix(".tmp").replace(saved)
            if stop.exists():
                return


if __name__ == "__main__":
    command, *args = sys.argv[1:]
    if command == "prepare":
        prepare(*args)
    else:
        train(args[0], *map(int, args[1:]))
