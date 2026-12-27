"""Write engine/assets/bengali_1w.txt and hindi_1w.txt: words in English letters with how often they are used.

Usage: python3 languages.py <data folder>, holding:
  freq/{bn,hi}.txt                 hermitdave/FrequencyWords 2018 (CC BY-SA 4.0)
  dakshina/dakshina_dataset_v1.0/  Dakshina (CC BY-SA 4.0)
  hinglish.txt                     engine/assets/romanized_1w.txt of v2.2.0
  aksharantar/{ben,hin}/*.json     Aksharantar (CC0 and CC BY)
"""

import json
import re
import sys
import unicodedata
from collections import Counter, defaultdict
from pathlib import Path

ASSETS = Path(__file__).resolve().parent.parent / "engine" / "assets"
TOTAL = 1_000_000_000
WORDS = 20_000
MIN_SHARE = 0.04
HAND_MADE = {"Dakshina", "Existing", "AK-Freq"}

RULE_WEIGHT = 6
LOOSE_WEIGHT = 1

BENGALI_LETTERS = dict(
    zip(
        "কখগঘঙচছজঝঞটঠডঢণতথদধনপফবভমযরলশষসহৎ",
        "k kh g gh ng ch ch j jh n t th d dh n t th d dh n p f b bh m j r l sh sh s h t".split(),
        strict=True,
    )
)
BENGALI_VOWELS = dict(zip("অআইঈউঊএঐওঔ", "o a i i u u e oi o ou".split(), strict=True))
BENGALI_SIGNS = dict(zip("ািীুূেৈোৌৃ", "a i i u u e oi o ou ri".split(), strict=True))
NUKTA, HASANTA = "\u09bc", "\u09cd"
OPEN_WORDS = {
    unicodedata.normalize("NFC", w) for w in "বড় ছোট কত যত এত তত অত মত শত কেন যেন ভাল ছিল হল গেল এল দিল নিল খেল".split()
}
VERB_ENDING = re.compile(r"(?:ব|ছ|ল|ত)$")

TIDY = [
    ("chch", "cch"),
    ("dhdh", "dh"),
    ("ii", "i"),
    ("oo", "o"),
    ("^eko(?=[jdt])", "ek"),
    ("khno$", "khono"),
    ("^hyan?$", "hya"),
]
LOOSE = [("bh", "v"), ("sh", "s"), ("s", "sh"), ("ch", "chh"), ("j", "z"), ("f", "ph"), ("oy", "oi"), ("ole", "le")]

CHAT_SHARE = 0.00005
CHAT = {
    "bengali": """ami tumi tui amar tomar tor amra tomra tomake amake tomader amader tader ke kemon acho achi achis ache nei nai neyi
        bhalo valo bhalobashi valobashi bhalobasi valobasi kharap korbo korbi korchi korchis korcho korche korsi koro kori kora
        kore korte korle hobe hoyeche hoye hoy hocche jabo jabi jacchi jachchi jacche jai jao ja jaw ashbo asbo asho aso esho eso
        asbe asbi ashchi aschi elam gelam geche gese kothay kothai keno kano kobe kokhon ekhon ekhono akhon tokhon pore age abar
        aaj aj kal ajke kalke ekhane okhane ekta ekti duto onek khub aro ekdom tahole tahle tobe kintu jodi tai sobai shobai shob
        sob kichu kono ei eta eita ota oita eto oto koto na ha haan hae hmm bolo bol bolbo bolchi bolte dekho dekhbo dekhchi
        dekhte shuno shon shunchi jani janina jaani janis bujhi bujhlam bujhte khabo khabi kheyechi khaisi khaoya khawa ghum
        ghumabo bondhu bhai vai apu didi dada ma baba bou thik thikache accha achha acha dhonnobad sundor mone moner kotha kaj
        bari basa taka chai chaini lagbe lage lagche pari parbo parbi parlam parina dao dibo debo debi debe dibe nibo nebo niye
        diye theke hoyto bhul vul shundor tomay amay porchi porbo likhchi likhbo pathao pathabo berote ektu jonno jonne chilo
        chilam jinis jabe galo gelo holo hole hoile bolis dekhis eshe ese ghore baire bikele sokale rate raate""",
    "hindi": """main mai mein mei me hum tum tu aap ap mera meri mere tera teri tere apna apni apne hamara humara tumhara uska uski
        uske iska iski iske kya kyu kyun kyo kyon kab kaha kahan kaise kaisa kaisi kaun kon koi kuch kuchh kitna kitne kitni hai h
        hain hu hoon hun ho tha thi the thaa hoga hogi honge hota hoti hote nahi nahin nhi nai na mat ha haa haan han ji acha accha
        achha achchha theek thik tik sahi galat bhai bhaiya yaar yar dost ab abhi aaj aj kal parso phir fir bhi to toh hi aur or
        lekin magar par pe se ko ka ki ke ye yeh yahi wo woh vo voh wahi yaha yahan waha wahan jab tab agar warna matlab kar kr
        karo kro karna krna karta krta karti krti karte krte karke krke karunga krunga karenge kiya kia raha rha rahi rhi rahe rhe
        gaya gya gayi gyi gaye gye jana jaa ja jao jaunga jaenge aana aa aao aaunga aya aaya bol bolo bola bolna bata batao btao
        dekh dekho dekha dekhna sun suno suna chal chalo chalega chahiye chaiye bahut bohot bhot boht thoda thora zyada jyada sab
        sabko kaam kam ghar khana paani pani paisa paise shukriya dhanyavaad namaste arre are arey waise bas bilkul zaroor jaldi
        der din raat subah shaam milte milenge mil lo le lena lunga de dena dedo dunga pata samajh samjha lag lagta laga soch""",
}


def bengali(word: str) -> str:
    """The usual chat spelling of a Bengali word."""
    sounds: list[tuple[str, str]] = []
    letters = list(word)
    at = 0
    while at < len(letters):
        c = letters[at]
        following = letters[at + 1] if at + 1 < len(letters) else ""
        if c in BENGALI_VOWELS:
            sounds.append(("v", BENGALI_VOWELS[c]))
        elif c in BENGALI_LETTERS:
            sound = BENGALI_LETTERS[c]
            if following == NUKTA:
                sound = "y" if c == "য" else "r"
                at += 1
                following = letters[at + 1] if at + 1 < len(letters) else ""
            joined = bool(sounds) and sounds[-1][0] == "join"
            if joined:
                sounds.pop()
                if c == "য" and sounds and sounds[-1][1] == "r":
                    sound = "j"
                elif c == "য":
                    sound = sounds[-1][1] if len(sounds) > 1 else "y"
                elif c == "ব" and sounds and sounds[-1][1] != "m":
                    sound = "" if len(sounds) == 1 else sounds[-1][1]
            sounds.append(("c", sound))
            if following in BENGALI_SIGNS:
                sounds.append(("v", BENGALI_SIGNS[following]))
                at += 1
            elif following == HASANTA:
                sounds.append(("join", ""))
                at += 1
            else:
                sounds.append(("silent", "o"))
        elif c == "ং":
            sounds.append(("c", "ng"))
        at += 1

    sounds = [s for s in sounds if s[0] != "join"]
    if sounds and sounds[-1][0] == "silent":
        cluster = len(sounds) > 2 and sounds[-3][0] == "c"
        verb = VERB_ENDING.search(word) and len([s for s in sounds if s[0] == "c"]) > 2
        sounds[-1] = ("v", "o") if cluster or verb or word in OPEN_WORDS else ("v", "")
    out = []
    for i, (kind, sound) in enumerate(sounds):
        if kind == "silent":
            before = i >= 2 and sounds[i - 2][0] in "v" and sounds[i - 2][1] != ""
            after = (
                i + 2 < len(sounds) and sounds[i + 1][0] == "c" and sounds[i + 2][0] == "v" and sounds[i + 2][1] != ""
            )
            sound = "" if before and after else "o"
            sounds[i] = ("v", sound)
        out.append(sound)
    text = "".join(out)
    for old, new in TIDY:
        text = re.sub(old, new, text)
    return text


def read_frequencies(path: Path) -> Counter[str]:
    counts: Counter[str] = Counter()
    for line in path.read_text(encoding="utf-8", errors="ignore").splitlines():
        word, _, count = line.rpartition(" ")
        word = unicodedata.normalize("NFC", word).strip("।")
        if word and count.isdigit():
            counts[word] += int(count)
    return counts


def spellings(data: Path, short: str, long: str) -> dict[str, Counter[str]]:
    found: dict[str, Counter[str]] = defaultdict(Counter)

    def add(native: str, roman: str, count: int) -> None:
        roman = roman.lower()
        if re.fullmatch(r"[a-z]+", roman):
            found[unicodedata.normalize("NFC", native)][roman] += count

    root = data / "dakshina" / "dakshina_dataset_v1.0" / short
    for file in (root / "lexicons").glob("*.tsv"):
        for line in file.read_text(encoding="utf-8").splitlines():
            native, roman, count = line.split("\t")
            add(native, roman, int(count))
    aligned = root / "romanized" / f"{short}.romanized.rejoined.aligned.tsv"
    for line in aligned.read_text(encoding="utf-8").splitlines():
        native, _, roman = line.partition("\t")
        add(native, roman, 1)
    for file in (data / "aksharantar" / long).glob("*.json"):
        with file.open(encoding="utf-8") as lines:
            for line in lines:
                row = json.loads(line)
                if row["source"] in HAND_MADE:
                    add(row["native word"], row["english word"], 1)
    return found


def romanized(freq: Counter[str], known: dict[str, Counter[str]], language: str) -> Counter[str]:
    out: Counter[str] = Counter()
    for native, count in freq.items():
        ways = Counter(known.get(native, {}))
        if language == "bengali" and (usual := bengali(native)):
            ways[usual] += RULE_WEIGHT
            for old, new in LOOSE:
                if old in usual and not (old == "s" and "sh" in usual):
                    ways[usual.replace(old, new)] += LOOSE_WEIGHT
        total = sum(ways.values())
        for roman, n in ways.items():
            if n / total >= MIN_SHARE:
                out[roman] += count * n / total
    return out


def english_words() -> set[str]:
    words = set()
    for name in ("base_1w.txt", "english_82k.txt", "english_extra.txt", "slang.txt"):
        for line in (ASSETS / name).read_text(encoding="utf-8").splitlines():
            words.add(line.split("\t")[0].lower())
    return words


def share(counts: Counter[str]) -> dict[str, float]:
    total = sum(counts.values())
    return {word: n / total for word, n in counts.items()}


def save(language: str, shares: dict[str, float]) -> None:
    for word in CHAT[language].split():
        shares[word] = max(shares.get(word, 0), CHAT_SHARE)
    ranked = sorted(shares.items(), key=lambda kv: (-kv[1], kv[0]))
    kept = [(w, s) for w, s in ranked if len(w) > 1 or w in "oe"][:WORDS]
    total = sum(s for _, s in kept)
    lines = [f"{w}\t{max(1, round(TOTAL * s / total))}\n" for w, s in kept]
    (ASSETS / f"{language}_1w.txt").write_text("".join(lines), encoding="utf-8")
    print(language, len(kept))


def main(data: Path) -> None:
    bengali_words = romanized(read_frequencies(data / "freq" / "bn.txt"), spellings(data, "bn", "ben"), "bengali")
    save("bengali", share(bengali_words))

    known = spellings(data, "hi", "hin")
    attested = {roman for ways in known.values() for roman in ways}
    english = english_words()
    chat: Counter[str] = Counter()
    for line in (data / "hinglish.txt").read_text(encoding="utf-8").splitlines():
        word, count = line.split("\t")
        if word in attested or word not in english and int(count) > 100_000:
            chat[word] = int(count)
    subtitles = share(romanized(read_frequencies(data / "freq" / "hi.txt"), known, "hindi"))
    talk = share(chat)
    save("hindi", {w: subtitles.get(w, 0) / 2 + talk.get(w, 0) / 2 for w in subtitles.keys() | talk.keys()})


if __name__ == "__main__":
    main(Path(sys.argv[1]))
