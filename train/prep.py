import gzip, json, random, re, urllib.request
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
# Encyclopedic text is plentiful and formal; capped so the chatty, everyday writing people actually type still dominates.
WIKI_CHARS = 40_000_000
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

random.shuffle(docs)
cut = len(docs) // 50

(data / "val.txt").write_text("\n".join(docs[:cut]), encoding="utf-8")
(data / "train.txt").write_text("\n".join(docs[cut:]), encoding="utf-8")

print(
    "train chars:", sum(map(len, docs[cut:])), "val chars:", sum(map(len, docs[:cut]))
)
