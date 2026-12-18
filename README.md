<div align="center">

<img src="ghost/assets/icon.png" width="88" alt="Typeahead icon">

# Typeahead

**Suggestions and autocorrect in every Windows app, learned from how you write.**

One small exe. Everything stays on your computer.

[Download](https://github.com/SpreadSheets600/Typeahead/releases/latest) · [How it works](#how-it-works) · [Build it](#build-it)

</div>

<br>

Typeahead sits in the tray and watches what you type in any program. A quiet strip above the caret offers the next
word, or the rest of the one you are typing. Faint ghost text can do the same right after the caret. `Tab` takes it.

<br>

<p align="center">
  <video src=".github/assests/demo.mp4" alt="Demo GIF" width="800" />
</p>

<br>

## What you get

|                                              |                                                                                                                                                                 |
| -------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Suggestions**                              | A strip above the caret, ghost text after it, or both. Your choice, in Settings.                                                                                |
| **Autocorrect**                              | Fixes clear slips when you finish a word. `Backspace` right after takes it back, and the word is yours from then on.                                            |
| **Capitals and grammar**                     | New sentences get a capital. `a apple`, `your welcome`, `its not`, `the the` and `could of` are fixed.                                                          |
| **Learns you**                               | Every finished line teaches it your words and phrasing. Passwords are never read.                                                                               |
| **English first, Hinglish and Banglish too** | English always ranks first. Hindi and Bengali written in English letters are known words, suggested after English, never "corrected". Each can be switched off. |
| **Shortcuts**                                | Type `;email` and a space to insert your address.                                                                                                               |
| **Emoji**                                    | Type `lol` and 😂 is offered. Type `;crying face` to search every emoji by name.                                                                                |
| **A writing app**                            | The same exe opens a calm editor with the settings in a sidebar.                                                                                                |

## Get it

Download `typeahead.exe` from the [latest release](https://github.com/SpreadSheets600/Typeahead/releases/latest) and
run it. It starts in the tray: right-click the icon for **Settings**, **Open editor**, **Pause** and **Quit**.
Nothing to set up; the language data is inside the exe. Windows may ask you to confirm the first run because the exe
is not code-signed.

| Key                     |                                                |
| ----------------------- | ---------------------------------------------- |
| `Tab`                   | take the first suggestion                      |
| `Ctrl+1` … `Ctrl+5`     | take another                                   |
| `Ctrl+Alt+Space`        | show or hide the strip (`Tab` still completes) |
| `Backspace` after a fix | undo it and keep your word                     |
| `;name` then space      | insert a shortcut                              |

## Make it yours

Settings has a sidebar of pages:

- **Suggestions**: strip, ghost or both; how many words; text size; ghost text size and strength; strip position.
- **Prediction**: _Behaviour_ (Careful fixes only slips it knows, Balanced is the default, Eager also fixes any word
  one clear edit away), Hinglish and Banglish on or off, letters before completing, next-word suggestions.
- **Autocorrect**: typos, capitals, grammar.
- **Learning**: learn on or off, programs to leave alone, import notes, your words, clear everything.
- **Shortcuts**, **Appearance** (light, dark or system; writing font and size), **General** (start with Windows).

Your data, settings and dictionary live in `%LOCALAPPDATA%\ac\`.

## How it works

```mermaid
flowchart LR
    K([Keystrokes]) --> H[Keyboard hook] --> W[Worker]
    W -->|text so far| E
    subgraph E [engine]
        direction TB
        N[N-grams: English base + your text] -->|candidates| R[Character model re-ranks in context]
        S[Speller + dictionary]
    end
    E -->|words, fixes| W
    W --> O[Strip and ghost text]
    W -->|types your choice| A([Your app])
    W <--> DB[(SQLite)]
```

- **Two-stage prediction.** An n-gram model proposes candidates and learns from you instantly. A 4M-parameter
  character model, trained on English only, re-ranks them by how well they fit the sentence. Scoring a dozen
  candidates instead of generating text keeps it fast enough to run on every key.
- **Hinglish and Banglish are word lists, not model weights.** About 8 thousand common and 54 thousand rarer spellings
  are seeded far below English. They are ranked by use, not by the English model, and a rare spelling is never what an
  autocorrect turns your own typo into.
- **Conservative autocorrect.** It acts on a finished word it has never seen: a known slip, a fix the sentence clearly
  prefers, or the one clear single-edit fix. Anything unclear is offered on the strip instead.
- **Your writing outweighs the base.** The English layer never decays; what you write counts a little more each time.
- **One exe, two processes.** The tray app is plain Win32 and stays light. The editor and settings are the same exe
  started with `--editor` or `--settings`, so their memory is released when you close the window.

|                  |                                                                |
| ---------------- | -------------------------------------------------------------- |
| Character model  | 4.0M parameters, 5 layers, int8, 4.1 MB                        |
| Held-out English | 1.04 nats per character (the Hinglish-mixed model scored 1.09) |
| One suggestion   | about 24 ms, off the typing thread                             |
| Editor window    | about 95 MB while open                                         |

## Build it

```sh
cargo test -p engine -p typeahead -p ac-desktop
cargo build --release -p typeahead      # Windows exe; CI builds it on every push
```

| Path       |                                                                                    |
| ---------- | ---------------------------------------------------------------------------------- |
| `engine/`  | n-grams, character model (int8, AVX2), speller, dictionary, settings, SQLite store |
| `ghost/`   | `typeahead.exe`: keyboard hook, strip, ghost text, caret finding, tray             |
| `desktop/` | the editor and settings window ([GPUI](https://gpui.rs)), run by `typeahead.exe`   |
| `train/`   | PyTorch training and int8 export of the character model, word-list builders        |
| `cli/`     | `ac`, a command line tool for development                                          |

Training the character model needs a CUDA GPU. `prep.py` downloads and mixes chat, instructions, public-domain books,
a capped slice of WikiText-103 and everyday chat text (smol-smoltalk); the shipped model took about 90 minutes on an
RTX 2050:

```sh
cd train
uv run python prep.py
DIM=256 LAYERS=5 HEADS=8 STEPS=50000 WARMUP=1000 uv run python train.py
DIM=256 LAYERS=5 HEADS=8 uv run python export.py     # writes engine/assets/charlm.bin
```

Held-out accuracy on your own markdown notes: `cargo run --release -p engine --example eval -- notes/*.md`.
