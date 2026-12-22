<div align="center">

<img src="app/assets/icon.png" width="88" alt="Typeahead icon">

# Typeahead v2

**Spelling, grammar and next-word help in every Windows app, in under 200 MB.**

</div>

> [!NOTE]
> This is the `v2` branch, a rewrite being tested. The released app is v1, on `main`.

Typeahead sits in the tray and works in whatever you type in:

| | What it does |
| :-- | :-- |
| **Spelling** | When you finish a word, a clear slip is fixed: swapped letters, a neighbouring key, a dropped, doubled or held letter, a missing first letter, up to two edits in longer words, and words run together (`ofthe`). A stray capital mid-sentence (`Going`) is lowered. When the sentence ends, every word in it is checked again with the words on both sides, including words already fixed, so the words after a fix can change it. A space typed one letter early (`a dmake` → `and make`), a Shift slip (`fFeatures`), a missing middle letter in a tiny word (`nt` → `not`) and a wrong first letter the sentence makes obvious (`brom` → `from`) are fixed too. The dictionary has 82,000 English words. Known words, word forms like `taller`, contractions, command words and your own words are never touched. |
| **Grammar** | When you finish a sentence, `a apple`, repeated words, `could of`, a lowercase first word and a verb that doesn't agree with its pronoun (`he have`, `they was`, `I is`) are fixed. As you type, commonly confused words (`their`/`there`/`they're`, `your`/`you're`, `its`/`it's`, `then`/`than`, `is`/`are`) are fixed when the sentence clearly calls for the other one. |
| **Context** | A small sentence model (BERT-mini, 19 MB) picks the spelling fix that fits the words around it, catches real words typed by mistake (`three are`), and ranks suggestions. |
| **Suggestions** | A strip near the caret offers completions of the word you are typing, or the next word. <kbd>Tab</kbd> takes the first, <kbd>Ctrl</kbd> + <kbd>1</kbd> to <kbd>5</kbd> another. Your own words and phrases come first. |
| **Shortcuts** | Type `;name` and a space and it becomes the text you saved under that name, in any app. |
| **Hindi and Bengali** | Hindi and Bengali written in English letters are known words, never flagged, and a sentence that is mostly not English is left alone. |
| **Learns you** | <kbd>Backspace</kbd> right after a fix takes it back; do that twice for the same word and it is yours. Erase a typo and retype it the same way twice and it is fixed for you from then on. A new word you use five times becomes yours. Your own two- and three-word phrases rank first in suggestions, recent ones above old, and words you use often win close spelling calls. Only counts are kept, never your text. Password boxes are never read. |
| **Out of the way** | Terminals are left alone. If you keep typing while a fix is prepared, the fix is dropped instead of garbling your text. |

## Get it

Download `typeahead.exe` from the latest Windows build on the `v2` branch (Actions, artifact `typeahead-windows`) and run
it. Right-click the tray icon for **Pause**, **Show suggestions**, **Settings...** and **Quit**.

**Settings...** opens the settings window (the same exe, run as `typeahead.exe --settings`): spelling and how careful it is (careful, balanced or eager), grammar, suggestions, your words, text shortcuts like `;name`, start with Windows and the apps to leave alone. Changes apply within a second. Your data lives in
`%LOCALAPPDATA%\Typeahead\`: `settings.txt` and `learned.txt`.

| Key | Action |
| :-- | :-- |
| <kbd>Tab</kbd> | take the first suggestion |
| <kbd>Ctrl</kbd> + <kbd>1</kbd> to <kbd>5</kbd> | take another |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Space</kbd> | show or hide the strip |
| <kbd>Backspace</kbd> after a fix | undo it and keep your word |

## How it works

See [docs/design.md](docs/design.md). In short: the word lists, the word-pair list and a SymSpell index are compiled into
fst files at build time and read straight from the exe, so they cost no heap. One `Session` in `engine/` holds the whole
typing pipeline; `app/` is the Windows layer (keyboard hook, caret position, strip and tray) and the settings window
(GPUI, in its own process so it never adds to the running app's memory).

## Build it

```sh
cargo test -p engine -p typeahead -- --nocapture   # prints the speller and grammar eval reports
cargo build --release -p typeahead                 # Windows exe
```

CI runs both on Windows for every push and pull request, uploads the exe, and reports its memory after startup.

The word lists in `engine/assets` come from public frequency lists (see `engine/assets/NOTICE.txt`); the Hindi and
Bengali lists are built by `train/romanized.py` and `train/romanized_rare.py`.
