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

A big language model could fix your text, but it needs gigabytes of memory or someone else's server, and it likes to
reword things. Typeahead splits the job into three small parts that check each other:

1. **The reader** looks at the sentence exactly as you typed it and says which words look wrong.
2. **The dictionary** lists what you could have meant, using which keys sit next to each other and which slips you
   often make.
3. **The guesser** hides the word and says which of those fits the rest of the sentence.

```mermaid
flowchart LR
    T(["<b>lik eit</b>"]) --> R["<b>Reader</b><br>does it look wrong?"]
    R --> D["<b>Dictionary</b><br>like it, lick it, like bit"]
    D --> G["<b>Guesser</b><br>which one fits?"]
    G --> F(["<b>like it</b>"])
```

A fix needs both a reason to doubt what you typed and one clear winner to replace it. If either is missing, your text
stays as it is. You may be typing without looking, so a wrong fix is worse than a missed one.

### Architecture

```mermaid
flowchart LR
    U(["the app<br>you type in"])

    subgraph app["app · the Windows side"]
        H["<b>Keyboard hook</b><br>sees each key"]
        W["<b>Worker</b><br>skips passwords,<br>terminals, games"]
        S["<b>Strip</b><br>shows next words"]
        T["<b>Typing</b><br>puts the fix in"]
        P["<b>Settings</b><br>own window"]
    end

    subgraph engine["engine · the typing pipeline"]
        E["<b>Session</b><br>holds the line,<br>decides the fix"]
        D["<b>Dictionary</b><br>what you could mean"]
        R["<b>Reader</b><br>ELECTRA-small"]
        G["<b>Guesser</b><br>BERT-mini"]
        X["<b>Grammar</b><br>rules, word forms"]
        L[("<b>Your habits</b><br>learned.txt")]
    end

    U -- keys --> H --> W
    P --> W
    W --> S & T
    W <--> E
    E <--> D & R & G & X & L
```

The `app` half only listens, types and draws. Everything about language is in `engine`, which has no Windows code, so it
can be tested on its own. The models and word lists are built into the exe.

### Why two models

They are good at opposite things. Take `i got it form the shop`. Every word is spelled right, so a spell checker sees
nothing.

The **guesser** (BERT-mini, 20 MB) never sees your word, only the gap: `i got it ___ the shop`. It knows that `from`
fits and `form` doesn't. But it can't tell a mistake from a name it has never met, because both look unlikely to it.

The **reader** (ELECTRA-small, 14 MB) does see your word. It was trained to spot words that don't belong, so it notices
`form`, and it can leave an unusual name alone.

### Grammar without rewriting

Most grammar models write the whole sentence again, which is how they end up changing what you meant. The reader only
puts a mark on each word, from a list of about 200: fine, typo, remove, "needs an s", "needs -ing", "should be `from`",
"`a` is missing before this". A table of word forms does the rest.

```mermaid
flowchart LR
    S["she <b>have</b> two <b>cat</b> and<br>is <b>look</b> for a new house"] --> M["have → <b>has</b><br>cat → <b>needs an s</b><br>look → <b>needs -ing</b>"]
    M --> O["she has two cats and is<br>looking for a new house"]
```

So it can only make small edits, and only when it is very sure. Then it reads the result again, because one fix can
uncover another: `should of went` becomes `should have went`, then `should have gone`.

### When it checks

- **When you finish a word**, it fixes that word.
- **When you stop for 0.7 seconds**, it checks the whole sentence again, now that it knows what came after. The word you
  are still typing is never touched.
- **When you press <kbd>Enter</kbd>**, it holds the key for 0.2 seconds at most, fixes the last sentence, then sends it.
  Lines of one or two words, like a search, are left alone.

### How it learns you

Take a fix back twice and the word is yours. Correct the same typo by hand twice and it is fixed for you from then on.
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

The check on <kbd>Enter</kbd> took 39 ms at the slowest.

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
