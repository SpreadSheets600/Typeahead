"""Builds data/train.txt and data/val.txt: lowercase text over a 49-char vocabulary.

Sources (all openly licensed): OpenAssistant oasst2 English messages (Apache-2.0)
and a few public-domain Project Gutenberg books.
"""
import gzip, json, random, re, urllib.request
from pathlib import Path

VOCAB = "abcdefghijklmnopqrstuvwxyz0123456789 .,!?'-:;()\"\n"
OASST = "https://huggingface.co/datasets/OpenAssistant/oasst2/resolve/main/2023-11-05_oasst2_ready.messages.jsonl.gz"
BOOKS = [1342, 1661, 11, 84, 345, 1400, 98, 174, 2701, 1260]
MAX_UNKNOWN = 0.03

data = Path("data")
data.mkdir(exist_ok=True)


def fetch(url: str, dest: Path) -> Path:
    if not dest.exists():
        urllib.request.urlretrieve(url, dest)
    return dest


def normalize(text: str) -> str | None:
    text = text.lower().replace("’", "'").replace("‘", "'").replace("“", '"').replace("”", '"')
    text = re.sub(r"https?://\S+", " ", text)
    unknown = sum(c not in VOCAB for c in text if not c.isspace())
    if not text.strip() or unknown / max(len(text), 1) > MAX_UNKNOWN:
        return None
    text = "".join(c if c in VOCAB else " " for c in text)
    text = re.sub(r"[ \t]+", " ", text)
    return re.sub(r"\n{2,}", "\n", text).strip()


docs: list[str] = []
oasst = fetch(OASST, data / "oasst2.jsonl.gz")
with gzip.open(oasst, "rt", encoding="utf-8") as f:
    for line in f:
        m = json.loads(line)
        if m.get("lang") == "en" and (t := normalize(m["text"])):
            docs.append(t)
print("oasst2 messages:", len(docs))

for book in BOOKS:
    raw = fetch(f"https://www.gutenberg.org/cache/epub/{book}/pg{book}.txt", data / f"pg{book}.txt")
    text = raw.read_text(encoding="utf-8", errors="ignore")
    start, end = text.find("*** START"), text.find("*** END")
    text = text[text.find("\n", start) + 1 : end] if start >= 0 and end > start else text
    for para in re.split(r"\n\s*\n", text):
        if t := normalize(re.sub(r"\s*\n\s*", " ", para)):
            docs.append(t)
print("with books:", len(docs))

random.seed(0)
random.shuffle(docs)
cut = len(docs) // 50
(data / "val.txt").write_text("\n".join(docs[:cut]), encoding="utf-8")
(data / "train.txt").write_text("\n".join(docs[cut:]), encoding="utf-8")
print("train chars:", sum(map(len, docs[cut:])), "val chars:", sum(map(len, docs[:cut])))
