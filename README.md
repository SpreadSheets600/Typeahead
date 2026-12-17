<div align="center">

<img src="ghost/assets/icon.png" width="96" alt="Typeahead icon">

# Typeahead

**Phone-style suggestions and autocorrect in every Windows app, learned from how you write.**<br>
Local only. One small exe. No account, no cloud, no telemetry.

</div>

---

## What it does

- **Suggestions above your caret.** A small strip shows the likely next word or the rest of the word you are typing.
  Press `Tab` for the first, `Ctrl+1` to `Ctrl+5` for the others, or click one. It never takes focus from your app.
- **Autocorrect that stays out of your way.** It fixes clear slips (`cna`, `teh`, `dont`, `workds`) when you finish a
  word, and leaves names, slang and other languages alone. `Backspace` right after a fix undoes it, and that word is
  never corrected again.
- **Capitals and grammar.** The first word of a sentence gets a capital, and a few clear slips are fixed (`a apple`,
  `your welcome`, `its not`, `the the`, `could of`). Both can be switched off in Settings, and Backspace takes one back.
- **Your words.** Anything you un-correct goes into a personal dictionary and is suggested from then on. Slang
  (`lol`, `idk`, `tbh`) is built in.
- **Shortcuts.** Type `;email` and a space to insert your email address. The Shortcuts page of the settings lists
  every shortcut with its `;name`, lets you edit the text, and adds or removes your own.
- **Learns as you go.** Every line you finish teaches it your phrasing, so suggestions follow your writing style as
  it changes. Password fields are never read.
- **Knows your habits.** If you write `projects` far more often than `project`, `prog` completes to `projects`.
  Words and names from the document you are in complete first, and suggestions you take or skip move up or down
  from then on.

## Get it

Download `typeahead.exe` from the latest [release](https://github.com/SpreadSheets600/Typeahead/releases/latest) and
run it. (Every push is also built by the [Windows build](https://github.com/SpreadSheets600/Typeahead/actions/workflows/windows.yml)
workflow, as the `typeahead-windows` artifact.) The exe is not code-signed, so Windows SmartScreen may ask you to
confirm the first run. It starts in the tray. Right-click the tray icon for **Settings**, **Pause** and **Quit**.

Nothing to set up: the English base vocabulary and the language model are inside the exe. Your data (learned words,
dictionary, settings) lives in `%LOCALAPPDATA%\ac\`.

| Key | Does |
| --- | --- |
| `Ctrl+Alt+Space` | show or hide the suggestion strip (Tab still completes) |
| `Tab` | take the first suggestion |
| `Ctrl+1` … `Ctrl+5` | take another one |
| click | pick any suggestion on the strip |
| `Backspace` right after a fix | undo it and keep your word |
| `;name` then space | insert a shortcut |

## How it works

```mermaid
flowchart LR
    K([Your keystrokes]) --> H[Keyboard hook]
    H --> W[Worker thread]
    W -->|text typed so far| E

    subgraph E [engine]
        direction TB
        N[N-gram model<br/>English base + your text] -->|12 candidates| R[Character model<br/>re-ranks in context]
        S[Speller + dictionary]
    end

    E -->|suggestions, fixes| W
    W -->|types the choice| A([Your app])
    W --> O[Suggestion strip<br/>above the caret]
    O -->|click| W
    W <-->|learned words| DB[(SQLite)]
    UI[Settings window<br/>typeahead.exe --settings] <-->|settings.json| W
```

**Two-stage prediction.** An n-gram model (up to three words of context) proposes candidates, and a small
character-level transformer re-ranks them using the last 64 to 96 characters. The n-gram side is cheap and adapts
instantly to your writing; the neural side knows English well and judges whether a word fits the sentence. Asking
the transformer to score a dozen candidates, rather than generate text, keeps it fast enough to run on every key.

**Personal signals on top.** While you type a word, each candidate also gets credit for its share of your own usage
among words with that prefix (your habit), for having been typed in the last few dozen words (recent words, including
the line you have not finished), and for how often its suggestions were taken rather than skipped. All three are kept
on your machine, and the last one is only recorded when learning is on.

**Your writing outweighs the base.** The generic English layer never decays, while each thing you write counts a
little more than the last (half-life of about 100 lines), so recent habits win without forgetting the basics.

**Conservative autocorrect.** It only acts on a finished word it has never seen, in this order: a known slip, a fix
the character model clearly prefers in the sentence, then a word one edit away from exactly one much more common
word. Anything ambiguous is offered on the strip instead of changed.

**Finding the caret.** Windows has no single answer, so the strip asks, in order: the Win32 caret, the accessibility
caret object (Chrome, Electron), UI Automation's caret, the focused text box, and finally the bottom of the window you
are typing in.

**One exe, two processes.** The tray app is plain Win32 and stays light. The settings window is the same exe started
with `--settings`, built with [GPUI Kit](https://gpui-kit.com); running it as its own process means its GPU memory is
released when you close it.

### Numbers

Measured on the author's machine:

| | |
| --- | --- |
| Engine memory with a real learned database | about 25 MB (was about 200 MB before word interning) |
| Character model | 4.0M parameters, 5 layers, int8, 4.1 MB |
| Keystrokes saved on held-out personal notes | 26.2% (n-gram alone: 25.6%) |
| Time per next-word suggestion | about 25 ms with AVX2 |

## Project layout

| Path | What |
| --- | --- |
| `engine/` | n-gram model, character model inference (int8, AVX2), speller, dictionary, settings, SQLite store |
| `ghost/` | `typeahead.exe`: keyboard hook, strip, caret finding, tray, settings window |
| `train/` | PyTorch training and int8 export of the character model |
| `cli/`, `desktop/` | `ac` command line tool and a GPUI editor, for development |

## Development

```sh
cargo test -p engine -p typeahead      # unit tests
cargo build --release -p typeahead     # Windows exe (CI does this on every push)
```

Held-out accuracy on your own markdown files, optionally against another model file:

```sh
EVAL_LM=model.bin cargo run --release -p engine --example eval -- notes/*.md
```

Training a character model (needs a CUDA GPU, sizes come from the environment). `prep.py` downloads and mixes chat
(oasst2), instructions and business text (Dolly), public-domain books and a capped slice of WikiText-103; the shipped
model took about 45 minutes on an RTX 2050:

```sh
cd train
uv run python prep.py
COMPILE=1 LR=2e-3 DIM=256 LAYERS=5 HEADS=8 STEPS=30000 uv run python train.py
DIM=256 LAYERS=5 HEADS=8 uv run python export.py   # writes engine/assets/charlm.bin
```
