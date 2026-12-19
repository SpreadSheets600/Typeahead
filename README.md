<div align="center">

<img src="ghost/assets/icon.png" width="88" alt="Typeahead icon">

# Typeahead

**Suggestions and autocorrect in every Windows app, learned from how you write.**

One small exe. Everything stays on your computer.

[Download](https://github.com/SpreadSheets600/Typeahead/releases/latest) · [How it works](#how-it-works) · [Build it](#build-it)

</div>

<br>

Typeahead sits in the tray and watches what you type in any program. A quiet strip offers the next
word, or the rest of the one you are typing. <kbd>Tab</kbd> takes it.

<br>

<p align="center">
  <img src=".github/assests/demo.gif" alt="Demo GIF" width="800" />
</p>

<br>

---

## What you get

| Feature | What it does |
| :-- | :-- |
| **Suggestions** | A strip above or below where you type, or pinned to the bottom of the screen, offering spelling fixes. Word completion is off by default; turn it on in Settings. |
| **Autocorrect** | Fixes clear slips when you finish a word. <kbd>Backspace</kbd> right after takes it back, and the word is yours from then on. |
| **Capitals and grammar** | New sentences get a capital. `a apple`, `your welcome`, `its not`, `the the`, `could of`, `their going`, `to much` and `they was` are fixed. |
| **Learns you** | Every finished line teaches it your words and phrasing. Passwords are never read. |
| **English first, Hinglish and Banglish too** | English always ranks first. Hindi and Bengali written in English letters are known words, suggested after English, never "corrected". Each can be switched off. |
| **Shortcuts** | Type `;email` and a space to insert your address. |
| **Emoji** | Type `lol` and the laughing emoji is offered. Type `;crying face` to search every emoji by name. |
| **A writing app** | The same exe opens a calm editor with the settings in a sidebar. |

<br>

## Get it

Download `typeahead.exe` from the [latest release](https://github.com/SpreadSheets600/Typeahead/releases/latest) and
run it. It starts in the tray: right-click the icon for **Settings**, **Open editor**, **Pause** and **Quit**.
Nothing to set up; the language data is inside the exe.

> [!NOTE]
> Windows may ask you to confirm the first run because the exe is not code-signed.

### Keys

| Key | Action |
| :-- | :-- |
| <kbd>Tab</kbd> | take the first suggestion |
| <kbd>Ctrl</kbd> + <kbd>1</kbd> to <kbd>Ctrl</kbd> + <kbd>5</kbd> | take another |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Space</kbd> | show or hide the strip (<kbd>Tab</kbd> still completes) |
| <kbd>Backspace</kbd> after a fix | undo it and keep your word |
| `;name` then <kbd>Space</kbd> | insert a shortcut |

<br>

## Make it yours

Settings has a sidebar of pages:

| Page | What you can change |
| :-- | :-- |
| **Suggestions** | The strip on or off; how many suggestions; text size; strip position (above, below or bottom). |
| **Prediction** | _Behaviour_ (**Careful** fixes only slips it knows, **Balanced** is the default, **Eager** also fixes any word one clear edit away), Hinglish and Banglish on or off, word completion (off by default), letters before completing, next-word suggestions. |
| **Autocorrect** | Typos, capitals, grammar. |
| **Learning** | Learn on or off, programs to leave alone, import notes, your words, clear everything. |
| **Shortcuts** | Your text shortcuts. |
| **Appearance** | Light, dark or system; writing font and size. |
| **General** | Start with Windows. |

> [!TIP]
> Your data, settings and dictionary live in `%LOCALAPPDATA%\ac\`.

<br>

## How it works

<p align="center">
  <img src=".github/assests/working.png" alt="working" width="800" />
</p>

- **Two-stage prediction.** An n-gram model proposes candidates and learns from you instantly. A 4M-parameter
  character model, trained on English only, re-ranks them by how well they fit the sentence. Scoring a dozen
  candidates instead of generating text keeps it fast enough to run on every key.
- **Hinglish and Banglish are word lists, not model weights.** About 8 thousand common and 54 thousand rarer spellings
  are seeded far below English. They are ranked by use, not by the English model, and a rare spelling is never what an
  autocorrect turns your own typo into.
- **Autocorrect weighs every reading.** When you finish a word it looks for what you meant among 63 thousand English
  words (US and UK spellings, from the SCOWL dictionaries with Google web counts). Each reading is scored twice: by the
  character model, for how well it fits the sentence, and by a keyboard model, for how easily it becomes what you
  typed (a neighbouring key, a swapped pair, a doubled or missing letter, a missing apostrophe). It fixes only when one
  reading clearly wins, and a real word or a name needs more evidence. Once the next word is in it looks at the two
  together, so `focusm ore` becomes `focus more` and `thanksfor` becomes `thanks for`.
- **Your writing outweighs the base.** The English layer never decays; what you write counts a little more each time.
- **One exe, two processes.** The tray app is plain Win32 and stays light. The editor and settings are the same exe
  started with `--editor` or `--settings`, so their memory is released when you close the window.

### By the numbers

| Metric | Value |
| :-- | :-- |
| Character model | 4.0M parameters, 5 layers, int8, 4.1 MB |
| Held-out English | 1.04 nats per character (the Hinglish-mixed model scored 1.09) |
| One suggestion | about 24 ms, off the typing thread |
| Editor window | about 95 MB while open |

<br>

## Build it

```sh
cargo test -p engine -p typeahead -p ac-desktop
cargo build --release -p typeahead      # Windows exe; CI builds it on every push
```

### Layout

| Path | What lives there |
| :-- | :-- |
| `engine/` | n-grams, character model (int8, AVX2), speller, dictionary, settings, SQLite store |
| `ghost/` | `typeahead.exe`: keyboard hook, strip, caret finding, tray |
| `desktop/` | the editor and settings window ([GPUI](https://gpui.rs)), run by `typeahead.exe` |
| `train/` | PyTorch training and int8 export of the character model, word-list builders |
| `cli/` | `ac`, a command line tool for development |

### Training the model

Training the character model needs a CUDA GPU. `prep.py` downloads and mixes chat, instructions, public-domain books,
a capped slice of WikiText-103 and everyday chat text (smol-smoltalk); the shipped model took about 90 minutes on an
RTX 2050:

```sh
cd train
uv run python prep.py
DIM=256 LAYERS=5 HEADS=8 STEPS=50000 WARMUP=1000 uv run python train.py
DIM=256 LAYERS=5 HEADS=8 uv run python export.py     # writes engine/assets/charlm.bin
```

Held-out accuracy on your own markdown notes:

```sh
cargo run --release -p engine --example eval -- notes/*.md
```
