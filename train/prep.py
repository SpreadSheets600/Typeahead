import gzip, json, os, random, re, urllib.request, zlib
from pathlib import Path

VOCAB = "abcdefghijklmnopqrstuvwxyz0123456789 .,!?'-:;()\"\nABCDEFGHIJKLMNOPQRSTUVWXYZ"
OASST = "https://huggingface.co/datasets/OpenAssistant/oasst2/resolve/main/2023-11-05_oasst2_ready.messages.jsonl.gz"

BOOKS = [
    1342, 1661, 11, 84, 345, 1400, 98, 174, 2701, 1260,
    76, 74, 1232, 205, 2554, 16, 55, 120, 215, 35, 36, 219, 5200, 2814, 244, 2852,
    5827, 2680, 41, 158, 161, 1080, 1952, 408, 1250, 25344, 768, 1399, 2600, 1184,
]
WIKI = "https://huggingface.co/datasets/Salesforce/wikitext/resolve/main/wikitext-103-raw-v1/train-00000-of-00002.parquet"
DOLLY = "https://huggingface.co/datasets/databricks/databricks-dolly-15k/resolve/main/databricks-dolly-15k.jsonl"
HINGLISH = "https://huggingface.co/datasets/Abhishekcr448/Hinglish-Everyday-Conversations-1M/resolve/main/hinglish_conversations.csv"
# Romanised Hindi is a small slice so English stays the model's main language; it only has to stop finding Hinglish alien.
# English is the model's language; the default mixes none in. HINGLISH_CHARS=6000000 brings the small slice back.
HINGLISH_CHARS = int(os.environ.get("HINGLISH_CHARS", 0))
# Encyclopedic text is plentiful and formal; capped so the chatty, everyday writing people actually type still dominates.
WIKI_CHARS = 28_000_000
# Everyday chat and rewriting tasks: closer to what people type than encyclopedia text.
SMOLTALK = "https://huggingface.co/api/datasets/HuggingFaceTB/smol-smoltalk/parquet/default/train/0.parquet"
SMOLTALK_SOURCES = {"everyday-conversations", "smollm-rewrite-30k", "smol-summarize-20k", "smol-summarize-5k", "explore-instruct-rewrite", "smol-magpie-ultra-short", "smol-contraints"}
SMOLTALK_CHARS = 40_000_000
MAX_UNKNOWN = 0.03

data = Path("data")
data.mkdir(exist_ok=True)


def fetch(url: str, dest: Path):
    if not dest.exists():
        urllib.request.urlretrieve(url, dest)

    return dest


def normalize(text: str):
    text = (
        text.replace("’", "'")
        .replace("‘", "'")
        .replace("“", '"')
        .replace("”", '"')
    )
    text = re.sub(r"https?://\S+", " ", text)

    unknown = sum(c not in VOCAB for c in text if not c.isspace())

    if not text.strip() or unknown / max(len(text), 1) > MAX_UNKNOWN:
        return None

    text = "".join(c if c in VOCAB else " " for c in text)
    text = re.sub(r"[ \t]+", " ", text)

    return re.sub(r"\n{2,}", "\n", text).strip()


def detokenize_wiki(text: str):
    """WikiText comes pre-tokenized (' , ', ' @-@ '); undo that so the model doesn't learn spaced-out punctuation."""
    text = text.replace(" @-@ ", "-").replace(" @,@ ", ",").replace(" @.@ ", ".")
    text = re.sub(r" ([.,;:!?)])", r"\1", text)
    text = re.sub(r"\( ", "(", text)
    text = re.sub(r" ('s|'re|'ve|'ll|'d|'m|n't)\b", r"\1", text)
    return re.sub(r'" (.*?) "', r'"\1"', text)


docs: list[str] = []
oasst = fetch(OASST, data / "oasst2.jsonl.gz")

with gzip.open(oasst, "rt", encoding="utf-8") as f:
    for line in f:
        m = json.loads(line)

        if m.get("lang") == "en" and (t := normalize(m["text"])):
            docs.append(t)

print("oasst2 messages:", len(docs))

dolly = fetch(DOLLY, data / "dolly15k.jsonl")

with open(dolly, encoding="utf-8") as f:
    for line in f:
        m = json.loads(line)

        for field in ("instruction", "response"):
            if t := normalize(m[field]):
                docs.append(t)

print("with dolly:", len(docs))

for book in BOOKS:
    try:
        raw = fetch(
            f"https://www.gutenberg.org/cache/epub/{book}/pg{book}.txt",
            data / f"pg{book}.txt",
        )
    except OSError as e:
        print(f"skipping book {book}: {e}")
        continue

    text = raw.read_text(encoding="utf-8", errors="ignore")
    start, end = text.find("*** START"), text.find("*** END")

    text = (
        text[text.find("\n", start) + 1 : end] if start >= 0 and end > start else text
    )

    for para in re.split(r"\n\s*\n", text):
        if t := normalize(re.sub(r"\s*\n\s*", " ", para)):
            docs.append(t)

print("with books:", len(docs))

import pyarrow.parquet as pq

wiki = fetch(WIKI, data / "wikitext103-0.parquet")
paras = [
    t.strip()
    for t in pq.read_table(wiki, columns=["text"]).column("text").to_pylist()
    if len(t) > 200 and not t.lstrip().startswith("=")
]
random.seed(0)
random.shuffle(paras)
used = 0

for para in paras:
    if used >= WIKI_CHARS:
        break

    if t := normalize(detokenize_wiki(para)):
        docs.append(t)
        used += len(t)

print("with wikitext:", len(docs))

smol = pq.read_table(fetch(SMOLTALK, data / "smoltalk0.parquet")).to_pylist()
random.shuffle(smol)
used = 0

for row in smol:
    if used >= SMOLTALK_CHARS:
        break

    if row["source"] not in SMOLTALK_SOURCES:
        continue

    for message in row["messages"]:
        if t := normalize(message["content"]):
            docs.append(t)
            used += len(t)

print("with smoltalk:", len(docs))

import csv

hinglish = fetch(HINGLISH, data / "hinglish_conversations.csv") if HINGLISH_CHARS else None
pairs: set[tuple[str, str]] = set()

with open(hinglish or os.devnull, encoding="utf-8", newline="") as f:
    for row in csv.DictReader(f):
        pairs.add((row["input"], row["output"]))

pairs = sorted(pairs)
random.shuffle(pairs)
hi_docs: list[str] = []
used = 0

for a, b in pairs:
    if used >= HINGLISH_CHARS:
        break

    if t := normalize(f"{a}\n{b}"):
        hi_docs.append(t)
        used += len(t)

print("hinglish docs:", len(hi_docs))


def split(items: list[str]):
    # By content, so a document stays on the same side whatever else is added to the data.
    held = [t for t in items if zlib.crc32(t.encode()) % 50 == 0]
    rest = [t for t in items if zlib.crc32(t.encode()) % 50 != 0]
    random.shuffle(rest)
    return held, rest


# Validation is kept per language so a change can be checked for harming English.
en_val, en_train = split(docs)
hi_val, hi_train = split(hi_docs)
train = en_train + hi_train
random.shuffle(train)

(data / "val_en.txt").write_text("\n".join(en_val), encoding="utf-8")
(data / "val_hi.txt").write_text("\n".join(hi_val), encoding="utf-8")
(data / "val.txt").write_text("\n".join(en_val + hi_val), encoding="utf-8")
(data / "train.txt").write_text("\n".join(train), encoding="utf-8")

print("train chars:", sum(map(len, train)), "val chars:", sum(map(len, en_val + hi_val)))
