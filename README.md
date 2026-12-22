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
| **Spelling** | When you finish a word, every way to read that spot is compared with the sentence around it: fix the word (swapped, missing, extra or neighbouring letters, up to two slips), split words run together (`ofthe`), join a split one (`impor tant`), or move a space that landed a letter early or late (`lik eit` → `like it`). It is fixed only when one reading clearly wins. Stop typing for a moment, or end the sentence, and the whole sentence is checked again, except the word you are still typing. The dictionary has 83,000 English words. Known words, command words and your own words are never touched, and no fix ever offers a rude word. |
| **Grammar** | When you pause or finish a sentence, these are fixed: `a apple`, repeated words, `could of`, `more better`, verbs that don't agree (`he have`, `they wants`, `these is`, `there is many`) and tenses (`didn't went`, `did you saw`, `have went`, `yesterday I go`). A finished sentence also gets its capital. As you type, commonly confused words (`their`/`there`/`they're`, `your`/`you're`, `its`/`it's`, `then`/`than`, `is`/`are`) are fixed when the sentence clearly calls for the other one. |
| **Context** | A small sentence model (BERT-mini, 19 MB, tuned on chat text with typos) picks the reading that fits the words around it, catches real words typed by mistake (`three are`), and ranks suggestions. |
| **Suggestions** | A strip near the caret offers completions of the word you are typing, or the next word. <kbd>Tab</kbd> takes the first, <kbd>Ctrl</kbd> + <kbd>1</kbd> to <kbd>5</kbd> another. Your own words and phrases come first. |
| **Shortcuts** | Type `;name` and a space and it becomes the text you saved under that name, in any app. |
| **Hindi and Bengali** | Hindi and Bengali written in English letters are known words, never flagged, and a sentence that is mostly not English is left alone. |
| **Learns you** | <kbd>Backspace</kbd> right after a fix takes it back; do that twice for the same word and it is yours. Erase a typo and retype it the same way twice and it is fixed for you from then on. The slips you make often (`b` for `f`, a dropped `e`) count as more likely. A fix you take back is left alone for the rest of the line. A new word you use five times becomes yours. Your own two- and three-word phrases rank first in suggestions, recent ones above old, and words you use often win close spelling calls. Only counts are kept, never your text. Password boxes are never read. |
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
