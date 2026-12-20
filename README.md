<div align="center">

<img src="ghost/assets/icon.png" width="88" alt="Typeahead icon">

# Typeahead

**Spelling and grammar fixes in every Windows app, quick enough that you never notice it.**

One small exe. Everything stays on your computer.

[Download](https://github.com/SpreadSheets600/Typeahead/releases/latest) · [How it works](#how-it-works) · [Build it](#build-it)

</div>

<br>

Typeahead sits in the tray and fixes what you type in any program: typos, capitals and common grammar slips, as you
finish each word. It stays out of the way: terminals are left alone, a fix is dropped if you kept typing, and
<kbd>Backspace</kbd> takes one back. An optional strip can also offer words; <kbd>Tab</kbd> takes the first.

<br>

<p align="center">
  <img src=".github/assests/demo.gif" alt="Demo GIF" width="800" />
</p>

<br>

---

## What you get

| Feature | What it does |
| :-- | :-- |
| **Spelling** | Fixes clear slips when you finish a word: swapped letters, a neighbouring key, a dropped or doubled letter, and words run together (common ones always, any in Eager mode). Contractions (`don't`, `mother's`) and valid word forms are never touched. |
| **Grammar and capitals** | New sentences get a capital, and `I` always does. `a apple`, `your welcome`, `its not`, `the the`, `could of`, `their going`, `to much`, `they was`, `weather` for `whether` and more are fixed, and `then`/`than` and `were`/`where` when the sentence rules out the typed one. |
| **Never in your way** | Terminals are left alone, and command words like `cd` and `git` are never capitalised. If you keep typing while a fix is prepared, the fix is dropped instead of garbling your words. <kbd>Backspace</kbd> right after a fix takes it back; do that twice and the word is yours. |
| **English first, Hinglish and Banglish too** | English always ranks first. Hindi and Bengali written in English letters are known words, never "corrected", and a typo is never turned into one. One switch turns them off. |
| **Learns you, carefully** | Finished lines teach it your words and phrasing, but a new word is only learned after repeated use (three times over two days, or six in a day), so a typo never becomes a word. Passwords are never read. |
| **Suggestions (optional)** | A strip above or below where you type, or pinned to the bottom of the screen. Off by default; it can offer spelling fixes, word completion and emoji. |
| **Shortcuts** | Type `;email` and a space to insert your address. |
| **Emoji** | With suggestions on, type `lol` and the laughing emoji is offered. Type `;crying face` to search every emoji by name. |
| **A writing app** | The same exe opens a calm editor with the settings in a sidebar. |

<br>

## Get it

Download `typeahead.exe` from the [latest release](https://github.com/SpreadSheets600/Typeahead/releases/latest) and
run it. It starts in the tray: right-click the icon for **Pause**, **Show suggestions**, **Settings**, **Open editor**, **Check for updates** and **Quit**.
Nothing to set up; the language data is inside the exe.

> [!NOTE]
> Windows may ask you to confirm the first run because the exe is not code-signed.

### Keys

| Key | Action |
| :-- | :-- |
| <kbd>Tab</kbd> | take the first suggestion (when the strip is on) |
| <kbd>Ctrl</kbd> + <kbd>1</kbd> to <kbd>Ctrl</kbd> + <kbd>5</kbd> | take another |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Space</kbd> | show or hide the strip |
| <kbd>Backspace</kbd> after a fix | undo it and keep your word |
| `;name` then <kbd>Space</kbd> | insert a shortcut |

<br>

## Make it yours

Settings has a sidebar of pages:

| Page | What you can change |
| :-- | :-- |
| **Writing** | Fix spelling (with _How careful_: **Careful** fixes only slips it knows, **Balanced** is the default, **Eager** also fixes any word one clear edit away), fix grammar, capital letters, Hindi and Bengali words, highlight fixes. |
| **Suggestions** | The strip on or off (off by default); word completion; how many; text size; position; emoji. |
| **Learning** | Learn on or off, import notes, your words, clear everything. |
| **Shortcuts** | Your text shortcuts. |
| **Appearance** | Light, dark or system; writing font and size. |
| **General** | The master switch, full-screen apps, programs to leave alone, start with Windows. |

The master switch in **General** (also Pause in the tray) turns everything off at once: while it is off, every other option is ignored and greyed out. Terminals are always left alone, and command words like `cd` and `git` are never capitalised.

> [!TIP]
> Your data, settings and dictionary live in `%LOCALAPPDATA%\ac\`.

<br>

## How it works

```mermaid
flowchart LR
    key[Keystroke] --> hook[Keyboard hook]
    hook -->|key goes on| app[Your app]
    hook -->|counted event| worker[Worker thread]
    worker --> gate{Master switch on?<br/>Not a terminal,<br/>not a password?}
    gate -->|no| idle[Nothing happens]
    gate -->|yes| skip[Skip commands, numbers,<br/>your words, Hindi and Bengali words]
    skip --> cand[Candidates: one edit away,<br/>swaps, words run together]
    cand --> rank[Rank by how likely the slip is<br/>and the words before it]
    rank --> clear{Clear winner?}
    clear -->|no| keep[Leave the word alone]
    clear -->|yes| late{Typed more<br/>meanwhile?}
    late -->|yes| drop[Drop the fix]
    late -->|no| apply[Erase and retype in your app]
    worker -.->|finished lines| ledger[Ledger: learn a word<br/>after repeated use]
```

- **Candidates, then context.** For a finished word it has never seen, candidates come from one edit away (swaps,
  neighbouring keys, dropped or doubled letters, words run together). They are ranked by how likely that slip is
  (a neighbouring key is likelier than a random edit; a wrong first letter is rare) plus how well the word fits the
  sentence so far, using an n-gram model and a 4M-parameter character model trained on English only. Scoring a dozen
  candidates instead of generating text keeps it fast enough to run on every word.
- **Conservative by design.** A fix needs a clear winner, otherwise the word is left alone. Known words, regular
  inflections (`taller`, `carried`), contractions, command words and your own words are never changed.
- **Hinglish and Banglish are word lists, not model weights.** About 8 thousand common and 54 thousand rarer spellings
  are known words, ranked below English. A typo is never turned into one of them.
- **Fast typing is safe.** The hook counts every key it sees. If keys arrived while a fix was being prepared, the fix is
  dropped, because applying it late would erase the wrong letters.
- **Learning is slow on purpose.** The English layer never decays and your writing counts a little more each time, but
  a new word waits in a ledger until you have used it repeatedly.
- **One master switch.** While it is off the engine ignores every other option.
- **One exe, two processes.** The tray app is plain Win32 and stays light. The editor and settings are the same exe
  started with `--editor` or `--settings`, so their memory is released when you close the window.

### By the numbers

| Metric | Value |
| :-- | :-- |
| Character model | 4.0M parameters, 5 layers, int8, 4.1 MB |
| Held-out English | 1.04 nats per character (the Hinglish-mixed model scored 1.09) |
| One suggestion | about 24 ms, off the typing thread |
| Checker test | 864 clean words and 89 injected typos: 0 correct words changed, 89% of typos repaired, 1% made worse |
| Editor window | about 95 MB while open |

<br>

## Build it

```sh
cargo test -p engine -p typeahead -p ac-desktop
cargo build --release -p typeahead      # Windows exe; CI builds it on every push
```

How the checker does on text, instead of by feel: it types a clean corpus through the real engine, reports how many
correct words it changed, then injects typos and reports how many were repaired.

```sh
cargo test --release -p typeahead eval -- --ignored --nocapture
TYPEAHEAD_EVAL_TEXT=my-prose.txt cargo test --release -p typeahead eval -- --ignored --nocapture
```

### Layout

| Path | What lives there |
| :-- | :-- |
| `engine/` | n-grams, character model (int8, AVX2), speller and typo-cost model, grammar rules, dictionary, learning ledger, settings, SQLite store |
| `ghost/` | `typeahead.exe`: keyboard hook, strip, caret finding, tray, and the `eval` report (`ghost/eval/`) |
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
