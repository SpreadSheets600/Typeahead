<div align="center">

<img src="app/assets/icon.png" width="88" alt="Typeahead icon">

# Typeahead

**Type without looking. It fixes the rest.**

Spelling, spacing, grammar and next words in every Windows app.<br>
Two small models on your own PC, in about 120 MB of memory. Nothing you type leaves it.

[Download](https://github.com/SpreadSheets600/Typeahead/releases/latest) · [How it works](#how-it-works) · [How well it works](#how-well-it-works) · [Design notes](docs/design.md)

</div>

```text
you type      i wsa thinkin gwe shuold of went their yesterday
you get       I was thinking we should have gone there yesterday
```

## What it does

| | |
| :-- | :-- |
| **Spelling** | Swapped, missing, extra and neighbouring letters, up to two slips in a word. |
| **Spacing** | Words run together (`ofthe`), split (`impor tant`), or with the space a letter early or late (`lik eit` → `like it`). |
| **Wrong but real words** | `form` for `from`, `their` for `there`, when the sentence shows you meant the other one. |
| **Grammar** | Verb forms and tenses, plurals, missing or extra small words, prepositions, `could of`. |
| **Next words** | A strip near the caret completes the word or offers the next. Your own phrases come first. |
| **Shortcuts** | Type `;email` and a space, and it becomes the text you saved. |
| **Hindi and Bengali** | Words written in English letters are known words. They are never flagged. |
| **Your habits** | It learns your words and the slips you make most. Only counts are kept, never your text. |

It leaves terminals, password boxes and full-screen games alone. If you keep typing while a fix is being worked out, the
fix is dropped rather than garbling your text.

## Get it

1. Download `typeahead.exe` from the [latest release](https://github.com/SpreadSheets600/Typeahead/releases/latest) and run it. There is no installer.
2. It sits in the tray. Right-click it for **Pause**, **Show suggestions**, **Settings...** and **Quit**.

| Key | What happens |
| :-- | :-- |
| <kbd>Backspace</kbd> right after a fix | takes it back. Do that twice for a word and it is yours for good |
| <kbd>Tab</kbd> | takes the first suggestion |
| <kbd>Ctrl</kbd> + <kbd>1</kbd> to <kbd>5</kbd> | takes another |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Space</kbd> | shows or hides the strip |

In the settings you choose how careful it is (careful, balanced or eager), whether <kbd>Enter</kbd> checks the sentence
first, your words, your shortcuts and which apps to leave alone.

## How it works

Three things decide every fix: a **dictionary** that knows what could have been meant, a **reader** that spots what looks
wrong, and a **guesser** that knows what fits.

```mermaid
flowchart LR
    T(["you type<br><b>lik eit</b>"]) --> R{"<b>Reader</b><br>does it look wrong?"}
    R -- no --> L(["left alone"])
    R -- yes --> D["<b>Dictionary</b><br>what could it be?<br><i>like it · lick it · like bit</i>"]
    D --> G["<b>Guesser</b><br>what fits this sentence?"]
    G --> W{"one clear<br>winner?"}
    W -- no --> L
    W -- yes --> F(["<b>like it</b>"])
```

It needs both a reason to doubt what you typed and a clear winner to replace it. If either is missing, your text stays.

### The two models

Both are small transformers, the family of models behind modern language tools, cut down to a few million numbers each.
They look at a sentence in opposite ways.

```mermaid
flowchart TB
    subgraph guesser["Guesser · 20 MB"]
        direction TB
        A["i got it <b>?</b> the shop"] --> B["hides the word and<br>ranks what could go there"]
        B --> C["from ✓<br>at ✓<br>form ✗"]
    end
    subgraph reader["Reader · 14 MB"]
        direction TB
        X["i got it form the shop"] --> Y["sees every word as typed<br>and marks each one"]
        Y --> Z["i: fine · got: fine · it: fine<br><b>form: should be from</b><br>the: fine · shop: fine"]
    end
```

- **The guesser** (BERT-mini) never sees your typo. It answers "what belongs here?", which is how it picks between
  readings and offers next words.
- **The reader** (ELECTRA-small) sees exactly what you typed. That is how it can tell an unknown name from a typo, and
  notice a word that is spelled right but wrong.

### How the reader fixes grammar

It doesn't rewrite sentences. It gives each word one of about 200 marks, and a word-form table does the rest. It can
only make small, predictable edits, so it can't invent something you never said.

```mermaid
flowchart LR
    S["she have two cat and<br>is look for a new house"] --> M["<b>have</b> → has<br><b>cat</b> → s form<br><b>look</b> → ing form"]
    M --> O["she has two cats and is<br>looking for a new house"]
```

A mark is only used when the reader is very sure of it. Then it reads the result again, up to four times in all, because
one fix can uncover another: once `should of went` is `should have went`, it can become `should have gone`.

### When it checks

```mermaid
sequenceDiagram
    actor You
    participant App as Typeahead
    You->>App: finish a word
    App-->>You: fixes that word
    You->>App: stop for 0.7 seconds
    App-->>You: checks the whole sentence, now that it knows what came after
    You->>App: press Enter
    Note over App: holds Enter for 0.2 s at most
    App-->>You: fixes the last sentence, then sends it
```

A pause never touches the word you are still typing. Lines of one or two words, like a search, are left alone on Enter.

### How it learns you

```mermaid
flowchart LR
    A["you take a fix back<br>twice"] --> B["that word is yours"]
    C["you retype a typo<br>the same way twice"] --> D["it is fixed for you<br>from then on"]
    E["you often hit <b>b</b><br>for <b>f</b>"] --> F["that slip counts<br>as more likely"]
    G["you reuse a phrase"] --> H["it is suggested first"]
```

All of it is counts in one text file, `%LOCALAPPDATA%\Typeahead\learned.txt`. Open it, edit it, or delete it.

### How the reader was trained

```mermaid
flowchart LR
    C["clean sentences<br>from open chat data"] --> M["mistakes made<br>on purpose"]
    N["names, slang,<br>Hindi and Bengali words"] -- "marked as fine" --> M
    P["sentence pairs with<br>learner mistakes"] --> T
    M --> T["<b>ELECTRA-small</b><br>learns to mark<br>each word"]
    T --> E["shrunk to 14 MB"]
```

Because the mistakes are made on purpose, the right answer is always known. They copy real ones: neighbouring keys,
dropped letters, a space in the wrong place, a wrong tense, a missing `the`. No one's private typing was used. The
scripts are in [`train/`](train).

## How well it works

| Test | Before the reader (2.1) | Now (2.2) |
| :-- | --: | --: |
| Correct words changed, of 4,361 | 0 | **0** |
| Chat lines with one slip, repaired | 85% | **91%** |
| Chat lines with two slips, repaired | 83% | **82%** |
| Misplaced spaces, repaired | 84% | **90%** |
| Real words typed by mistake (`form` for `from`), repaired | 4% | **78%** |
| Grammar mistakes, corrected | 14% | **58%** |
| Unknown names and tools wrongly changed, of 120 | 15 | **9** |
| Memory after startup | 87 MB | **119 MB** |

The check on <kbd>Enter</kbd> took 39 ms at the slowest.

Each test runs on every change, on Windows. The sentences are kept out of the training data. The test files are in
[`engine/eval`](engine/eval).

It still gets things wrong: about 7% of lines with two slips in them end up with a wrong word, and 3 of 102 casual lines
that were fine get changed. The most common misses are listed in the [design notes](docs/design.md#next).

## Build it

```sh
cargo build --release -p typeahead                 # typeahead.exe
cargo test -p engine -p typeahead -- --nocapture   # tests, with the full reports
```

| Folder | What's inside |
| :-- | :-- |
| `engine/` | the whole typing pipeline, with no Windows code. Models and word lists are built into the exe |
| `app/` | the keyboard hook, the strip, the tray and the settings window |
| `train/` | how the models and word lists were made |

Models, data and their licences are listed in [`engine/assets/NOTICE.txt`](engine/assets/NOTICE.txt).
