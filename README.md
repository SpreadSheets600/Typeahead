<div align="center">

<img src="app/assets/icon.png" width="88" alt="Typeahead icon">

# Typeahead

**Type without looking. It fixes the rest.**

Spelling fixed as you type, better grammar one <kbd>Tab</kbd> away, in every Windows app.<br>
Two small models on your own PC, in about 120 MB of memory. Nothing you type leaves it.

[Download](https://github.com/SpreadSheets600/Typeahead/releases/latest) · [How it works](#how-it-works) · [How well it works](#how-well-it-works) · [Design notes](docs/design.md)

</div>

```text
you type      i wsa thinkin gwe shuold of went yesterday
it becomes    I was thinking we should of went yesterday
it offers     I was thinking we should have gone yesterday     Tab
```

## What it does

| | |
| :-- | :-- |
| **Spelling** | Swapped, missing, extra and neighbouring letters, up to two slips in a word. |
| **Spacing** | Words run together (`ofthe`), split (`impor tant`), or with the space a letter early or late (`lik eit` → `like it`). |
| **Grammar** | A small window near the caret shows the sentence with better grammar: verb forms, plurals, missing small words, `could of`, and real words that don't fit, such as `form` for `from`. <kbd>Tab</kbd> puts it in. |
| **Autocomplete** | Off until you turn it on. It completes the word or offers the next, your own phrases first. |
| **Shortcuts** | Type `;email` and a space, and it becomes the text you saved. |
| **Hindi and Bengali** | Written in English letters. It works out the language from what you have typed so far, so each word is fixed in the language you are writing. |
| **Your habits** | It learns your words and the slips you make most. Only counts are kept, never your text. |

Spelling is fixed the moment you finish a word, usually in under a millisecond. Grammar is only ever offered: your text
stays as it is until you press <kbd>Tab</kbd>, and typing on ignores the offer. <kbd>Enter</kbd> sends what you see.

It works only in text boxes, and leaves terminals (also the ones inside code editors), password boxes and full-screen games
alone. If a program hides its text boxes, add it to the list in the settings, or turn **Only work in text boxes** off.

## Get it

1. Download `typeahead.exe` from the [latest release](https://github.com/SpreadSheets600/Typeahead/releases/latest) and run it. There is no installer.
2. It sits in the tray. Right-click it for **Pause**, **Turn autocomplete on**, **Settings...** and **Quit**.

| Key | What happens |
| :-- | :-- |
| <kbd>Ctrl</kbd> + <kbd>Z</kbd> right after a fix | puts back what you typed, and remembers not to change it |
| <kbd>Backspace</kbd> after a fix | deletes, like always |
| <kbd>Tab</kbd> | puts the corrected sentence in, while it is shown. With autocomplete on, takes the first word |
| <kbd>Ctrl</kbd> + <kbd>1</kbd> to <kbd>5</kbd> | takes another word |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Space</kbd> | turns autocomplete on or off |

<kbd>Tab</kbd>, <kbd>Ctrl</kbd> + <kbd>Z</kbd> and <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Space</kbd> can be changed on the
Shortcuts page of the settings. A key to pause and resume Typeahead can be set there too.

In the settings you choose how careful it is (careful, balanced or eager), your words, your shortcuts and which apps to
leave alone.

## How it works

### Spelling: no model, no waiting

When you press <kbd>Space</kbd>, the last word is looked up in an 82,000 word dictionary. If it isn't there:

1. An index built into the exe lists every word up to two slips away, plus the ways a space could have slipped.
2. Each one gets a score: how common it is, how well it follows the word before it, and how easy the slip is to make.
   Hitting the key next door costs less than hitting one across the keyboard, and slips you often make cost less still.
3. It is fixed only when one word clearly beats the others and what you typed. Otherwise your text stays as it is.

You may be typing without looking, so a wrong fix is worse than a missed one.

### Grammar: shown, not forced

When you stop for a moment, two small models read the sentence and the result is shown in the small window. Three parts
check each other:

1. **The reader** looks at the sentence exactly as you typed it and says which words look wrong.
2. **The dictionary** lists what you could have meant.
3. **The guesser** hides the word and says which of those fits the rest of the sentence.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/diagrams/how-it-works-dark.svg">
  <img src="docs/diagrams/how-it-works.svg" alt="lik eit goes through the reader, the dictionary and the guesser and becomes like it. If the reader finds nothing wrong, or the guesser has no clear winner, the text stays as typed.">
</picture>

### Architecture

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/diagrams/architecture-dark.svg">
  <img src="docs/diagrams/architecture.svg" alt="Keys go from any app to the keyboard hook, then the worker, then the engine's session, which asks the dictionary, reader, guesser, grammar and your habits. Fixes and next words come back through the worker to the typing part and the strip.">
</picture>

The `app` half only listens, types and draws. Everything about language is in `engine`, which has no Windows code, so it
can be tested on its own. The models and word lists are built into the exe.

### Why two models

They are good at opposite things. Take `i got it form the shop`. Every word is spelled right, so a spell checker sees
nothing.

The **guesser** (BERT-mini, 20 MB) never sees your word, only the gap: `i got it ___ the shop`. It knows that `from`
fits and `form` doesn't. But it can't tell a mistake from a name it has never met, because both look unlikely to it.

The **reader** (ELECTRA-small, 14 MB) does see your word. It was trained to spot words that don't belong, so it notices
`form`, and it can leave an unusual name alone.

### Why it doesn't rewrite you

Most grammar models write the whole sentence again, which is how they end up changing what you meant. The reader only
puts a mark on each word, from a list of about 200: fine, typo, remove, "needs an s", "needs -ing", "should be `from`",
"`a` is missing before this". A table of word forms does the rest.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/diagrams/grammar-dark.svg">
  <img src="docs/diagrams/grammar.svg" alt="she have two cat and is look for a new house. The reader marks have, cat and look, and the result is she has two cats and is looking for a new house.">
</picture>

So it can only make small edits, and only when it is very sure. Then it reads the result again, because one fix can
uncover another: `should of went` becomes `should have went`, then `should have gone`.

### How it learns you

Take a correction with <kbd>Tab</kbd> once, or make the same one by hand twice, and it is made for you from then on.
The slips you make most count as more likely, and phrases you reuse are suggested first. All of it is counts in one text
file, `%LOCALAPPDATA%\Typeahead\learned.txt`, which you can open, edit or delete.

### How the reader was trained

It learned from two kinds of text. One is pairs of sentences, with learner-like mistakes and without. The other is clean
chat text that we broke on purpose: a neighbouring key, a dropped letter, a space in the wrong place, a wrong tense, a
missing `the`. Because the mistakes are made by a script, the right answer is always known. Names, slang and Hindi and
Bengali words were mixed in and marked as fine, so it learns that an unknown word is not always a mistake.

No one's private typing was used. The scripts are in [`train/`](train).

## How well it works

The tests run on every change, on Windows. Their sentences are kept out of the training data. The test files are in
[`engine/eval`](engine/eval).

A word takes under a millisecond to check, and 5.7 ms at the slowest. A sentence takes 15.8 ms at the slowest, after
you stop typing.

It still gets things wrong: 4% of lines with two slips in them end up with a wrong word, and for 3 of 102 casual lines that
were fine it offers a change. The most common misses are listed in the [design notes](docs/design.md#next).

## Build it

```sh
cargo build --release -p typeahead                 # typeahead.exe
cargo test -p engine -p typeahead -- --nocapture   # tests, with the full reports
```

| Folder | What's inside |
| :-- | :-- |
| `engine/` | the whole typing pipeline, with no Windows code. Models and word lists are built into the exe |
| `app/` | the keyboard hook, the small window, the tray and the settings window |
| `train/` | how the models and word lists were made |

Models, data and their licences are listed in [`engine/assets/NOTICE.txt`](engine/assets/NOTICE.txt).
