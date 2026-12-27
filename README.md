<div align="center">

<img src="app/assets/icon.png" width="88" alt="Typeahead icon">

# Typeahead

**Type without looking. It fixes the rest.**

Spelling fixed as you type, better grammar one <kbd>Tab</kbd> away, in every Windows app.<br>
Everything runs on your own PC, in about 120 MB of memory. Nothing you type leaves it.

[Download](https://github.com/SpreadSheets600/Typeahead/releases/latest) · [Website](https://typeahead-landing.spreadsheets600.workers.dev) · [How it works](#how-it-works) · [Design notes](docs/design.md)

</div>

```text
you type      i wsa thinkin gwe shuold of went yesterday
it becomes    I was thinking we should of went yesterday
it offers     I was thinking we should have gone yesterday     Tab
```

## Get it

1. Download `typeahead.exe` from the [latest release](https://github.com/SpreadSheets600/Typeahead/releases/latest) and run it. There is no installer.
2. Type in any text box. Typeahead sits in the tray: right-click it for **Pause**, **Settings...** and **Quit**.

| Key | What it does |
| :-- | :-- |
| <kbd>Tab</kbd> | puts the better sentence in, while it is shown |
| <kbd>Ctrl</kbd> + <kbd>Z</kbd> | right after a fix, puts back what you typed |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Space</kbd> | turns autocomplete on or off |

You can change all three in the settings, and set a key that pauses Typeahead.

## What it does

- **Spelling.** Swapped, missing, extra and neighbouring letters, up to two slips in a word.
- **Spaces.** Words run together (`ofthe`), split (`impor tant`), or with the space a letter off (`lik eit`).
- **Grammar.** Verb forms, plurals, missing small words, `could of`, and real words that don't fit, like `form` for `from`.
- **Hindi and Bengali in English letters.** Each word is fixed in the language you are writing.
- **Your own shortcuts.** Type `;email` and a space, and it becomes the text you saved.
- **Autocomplete.** Off until you turn it on.

It works only in text boxes. Terminals, password boxes and full-screen games are left alone.

## How it works

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/diagrams/how-it-works-dark.svg">
  <img src="docs/diagrams/how-it-works.svg" alt="You type in any text box. Space checks the spelling against 82,000 words, and a clear fix is made at once. Ctrl+Z puts it back. When you pause, two small models and some rules check the grammar, and a better sentence is shown in a small window. Tab puts it in. Keep typing and it goes away.">
</picture>

Spelling changes your text. Grammar never does until you press <kbd>Tab</kbd>. <kbd>Enter</kbd> sends exactly what you see.

### Spelling

Each time you press <kbd>Space</kbd>, the last word is looked up. If it isn't a word, Typeahead lists the words you could
have meant and picks one only when it clearly wins. You may not be looking at the screen, so a wrong fix is worse than a
missed one.

<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/diagrams/spelling-dark.svg">
  <img src="docs/diagrams/spelling.svg" width="540" alt="wrok is not a word. It could be work, with two letters swapped, or wrote or wrong, two slips away. They are compared by how common they are, whether they follow the last word and how easy the slip is to make. A clear winner is put in. If it is too close, the word stays as typed.">
</picture>
</p>

### Grammar

A pause of 0.7 seconds starts the grammar check. Most grammar tools write your sentence again. This one only marks
words, so it makes small edits and leaves the rest as you wrote it.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/diagrams/grammar-dark.svg">
  <img src="docs/diagrams/grammar.svg" alt="she have two cat and is look for a new house. The reader marks have, cat and look, and the result is she has two cats and is looking for a new house.">
</picture>

Two small models check each other:

- **The reader** (14 MB) sees the sentence as you typed it, and marks the words that look wrong.
- **The guesser** (20 MB) sees the sentence with a word hidden, and says what fits there. In `i got it ___ the shop` it
  expects `from`, not `form`.

### Learning

<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/diagrams/learning-dark.svg">
  <img src="docs/diagrams/learning.svg" width="540" alt="A fix you take with Tab is done for you next time. A fix you undo with Ctrl+Z is not made again. A word you keep using is left alone. All of it is kept as counts in learned.txt.">
</picture>
</p>

The file is `%LOCALAPPDATA%\Typeahead\learned.txt`. It holds words, short runs of words and how often you used them.

### The parts

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/diagrams/architecture-dark.svg">
  <img src="docs/diagrams/architecture.svg" alt="Keys go from any app to the Windows side of typeahead.exe, which sends words to the engine. The engine asks the word lists, the reader, the guesser, the rules and learned.txt, and a fix goes back the same way. All of it is on your PC.">
</picture>

| Folder | What's inside |
| :-- | :-- |
| `engine/` | everything about language, with no Windows code, so it can be tested on its own |
| `app/` | the keyboard hook, the small window, the tray and the settings |
| `train/` | how the models and word lists were made |
| `docs/` | the [design notes](docs/design.md) and the [diagrams](docs/diagrams), which open in [Excalidraw](https://excalidraw.com) |

## How well it works

The same tests run on every change. Their sentences are kept out of the training data, but the spelling was tuned with
them, so expect a little less on your own text.

| Test | Result |
| :-- | :-- |
| Correct words changed | 0 of 4,361 |
| Chat lines with one slip | 308 of 393 repaired, 2 made worse |
| Chat lines with two slips | 269 of 375 repaired, 15 made worse |
| Grammar mistakes offered the right fix | 89 of 115 |
| Casual lines that were fine but got an offer | 5 of 102 |
| Time to check a word | 3.6 ms or less for 95% of them |
| Time to check a sentence | 21.1 ms at the slowest |

What it still misses is listed in the [design notes](docs/design.md#next).

## Build it

```sh
cargo build --release -p typeahead                 # typeahead.exe
cargo test -p engine -p typeahead -- --nocapture   # tests, with the full reports
```

The models learned from public text and from mistakes made by a script. No one's private typing was used. The sources and
their licences are in [`engine/assets/NOTICE.txt`](engine/assets/NOTICE.txt).
