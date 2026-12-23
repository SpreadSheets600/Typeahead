# Typeahead v2: design

Typeahead fixes spelling and grammar as you type in any Windows app, and suggests the next word, the way a phone keyboard
does. It must never get in the way of typing, and it must stay **under 200 MB of RAM** while running.

v1 (on `main`) works, but it has two copies of the typing pipeline (the tray app and the editor), and it keeps every
word list on the heap. v2 starts again, keeping only the data and the parts of v1 that worked.

## Goals

1. Fix spelling slips when you finish a word, only when one fix is clearly right.
2. Fix common grammar slips at the end of a sentence.
3. Suggest the next word, ranked by your own writing first.
4. Learn you: a word you keep putting back becomes yours, a typo you fix by hand twice is fixed for you, and
   phrases you use rise in the suggestions.
5. Romanized Hindi and Bengali are known words: never flagged, and a typo is never turned into one.
6. Under 200 MB while running, everything on your computer.

## Pipeline

```
keystroke ─► keyboard hook ─► engine (one pipeline, no I/O)
  each key      prefix completion: fst lookup + your counts               (<1 ms)
  word end      spelling: a known slip or held letters, else, if the        (~5 to 20 ms
                reader doubts the word, up to 12 readings of it and the      for a typo)
                one before (fix, split, join, move the space), scored by
                the sentence model minus the cost of the slip; fixed only
                on a clear win
                next-word suggestions: n-gram backoff + your n-grams
  next word     a real word typed by mistake or a confused word, checked
                once the word after it is typed (sentence model)            (~10 ms)
  0.7 s pause   the same check for every word of the sentence, with the
  or sentence   words on both sides, from what was typed, not from the fix;
  end           then grammar: rules, then the reader's edits, up to four
                readings (no capitals on a pause)
  Enter         the same check on the last sentence, holding Enter for at
                most 200 ms; lines of one or two words are left alone
  ;name + space a text shortcut from the settings
learning        a text file of counts: your words, pairs and three-word runs (recent use
                counts more), new words, taken-back fixes, hand fixes and which slips you make
```

Two models share the work. The **sentence model** (`context.onnx`, BERT-mini) hides a word and says what fits there. The
**reader** (`reader.onnx`, ELECTRA-small) sees the words as typed and gives each one of about 200 tags: `keep`, `typo`,
`drop`, `swap`, a word form (`s`, `ing`, `past`, ...), `=word` to replace it, or `+word` to put a small word before it.
Its doubt does three jobs: an unknown word it doesn't doubt is left alone, a real word it strongly doubts goes through
the same decision as a typo, and its other tags become grammar edits when it is sure enough (`grammar_bar` in
`session.rs`).

The settings window is `typeahead.exe --settings`, a GPUI window in v1's look, in a process of its own. It writes
`settings.txt`, which the running app reads again every second, and sends word changes (add, forget, clear) through
`requests.txt`, because the running app owns `learned.txt`.

The word lists are compiled into fst maps at build time (`engine/build.rs`) and read straight from the exe's read-only
data, so the OS pages in only the parts a lookup touches and they cost no heap.

## Plan

Each step is one pull request into the `v2` branch, stacked on the one before.

| Step | What | Status |
| :-- | :-- | :-- |
| 1 | Engine on fst word lists: speller, romanized gate, eval harness in CI | done |
| 1b | SymSpell: candidates up to two edits away from an index built into the exe | done |
| 2 | Windows app: hook, caret, strip and tray, ported from v1, with a CI memory report | done |
| 3 | Next-word suggestions and completions from word pairs and your own counts | done |
| 4 | Learning: your word, pair and three-word counts with recency, taken-back fixes, typos fixed by hand and repeated new words, in `learned.txt` | done |
| 5 | Grammar rules (harper-core, then our own rules: harper's dictionary alone took 134 MB) | done |
| 6 | Neural grammar suggestions with t5-tiny through ONNX Runtime | dropped for step 28 |
| 7 | Sentence model: BERT-mini (int8 ONNX) ranks fixes and suggestions, and catches real-word and confused-word slips | done |
| 8 | Bigger English dictionary: 82,000 words and 242,000 word pairs (SymSpell, MIT) | done |
| 9 | Second pass at sentence end, with the words on both sides | done |
| 10 | Text shortcuts (`;name`), how careful (careful, balanced, eager) | done |
| 11 | Settings window in v1's look: your words, shortcuts, start with Windows | done |
| 12 | Missing letters in short words, a missing first letter, the sentence model confirming short fixes | done |
| 13 | An eval of the owner's own typos (`engine/eval/mine.txt`) | done |
| 14 | Glued-word splits and stray capitals | done |
| 15 | Rethink a fix at sentence end with the words after it; real words checked again two words later | done |
| 16 | Pronoun agreement for be, have and do as rules | done |
| 17 | Quirks from testing: `nt`, `ll`, `ve` out of the dictionary, missing middle letters in tiny words, a first-letter change when the sentence is sure | done |
| 18 | A space typed one letter early, Shift slips, two-letter slips in four-letter words, no `typeing` as a word form | done |
| 19 | A bigger test: 400 chat lines with one slip, two slips and misplaced spaces, plus 120 lines with words the dictionary doesn't know | done |
| 20 | Tense and verb forms, `there are`, `these are`, `more better`, as rules | done |
| 21 | 1,398 more English words | done |
| 22 | The whole-sentence check on a 0.7 second pause | done |
| 23 | One decision over fixing, splitting, joining and moving a space (`engine/src/phrases.rs`) | done |
| 24 | Personal slip habits | done |
| 25 | Sentence model tuned on chat text with typos (`train/tune_context.py`), and an export that takes half the time | done |
| 26 | Tests for grammar, casual chat and slips that make another real word | done |
| 27 | The last sentence checked on Enter, before the message is sent | done |
| 28 | The reader: ELECTRA-small marking every word as typed (`train/tune_reader.py`) | done |
| 29 | Both models exported with `reduce_range`, so they score the same on CPUs without VNNI | done |

Last CI eval, against v2.1.0 on the same tests:

| Test | v2.1.0 | Now |
| :-- | :-- | :-- |
| Correct words changed (864 formal, 3,497 chat) | 0 | 0 |
| 102 casual lines to leave alone | 3 changed | 3 changed |
| 115 grammar mistakes | 16 right, 3 changed but not right | 67 right, 3 changed but not right |
| 353 slips that make another real word | 15 repaired, 32 made worse | 274 repaired, 21 made worse |
| 393 chat lines, one slip | 334 repaired, 5 made worse | 358 repaired, 4 made worse |
| 375 chat lines, two slips | 310 repaired, 22 made worse | 308 repaired, 27 made worse |
| 395 chat lines, a misplaced space | 331 repaired, 15 changed but not right | 357 repaired, 15 changed but not right |
| 120 lines with an unknown name, tool or Hinglish word | 15 changed | 9 changed |
| 96 formal typos | 83 repaired, 2 made worse | 86 repaired, 1 made worse |
| The owner's own typo lines | 17 of 21 | 17 of 21 |
| Memory after startup | 87 MB | 119 MB |
| Check on Enter | none | half within 8 ms, slowest 39 ms |

With 75 examples of a person's slips learned, 270 of 304 such typos are repaired, up from 258.

The bar for the reader's edits (0.85 on Balanced) comes from held-out text, not from these tests. At 0.85 it changes 5 of
3,000 clean chat lines, at 0.7 it changes 14.

Tried and dropped:

- BERT-small as the sentence model: 142 MB after startup and no better on the eval (88% repaired, hard typos 78%).
  BERT-medium took 169 MB.
- Fixing word forms (tense, plurals, agreement) with the sentence model: it changed 6 of 864 correct words
  (`hobbies` to `hobby`, `keeps` to `kept`), because a right and a wrong form score within a few nats of each other.
  Agreement is done with rules instead (step 16).

## Next

- The owner's typos still missed: `metn`, `ti's`, `aals`, and `canundertsstand`, which v2.0.0 did fix.
- Names and tools the dictionary doesn't know can still be changed (`aniket` to `anime`) until the fix is taken back
  twice. A list of names would help.
- Grammar still missed: `do she know`, a noun far from its verb (`the people in my class is`), question order
  (`where you are going`), and `its` for `it's`.
- Dialect such as `it do be like that` is corrected, and slang typed by slip (`yo` for `you`) is left alone.
- Custom hotkeys in the settings.
- Prune rare pairs and runs from `learned.txt` once it grows past a few MB.
- Open review issue: fail closed when a password field can't be detected.
- Benchmark against v1 on the same text.

Not planned: the v1 writing editor, emoji, the character model.

## Notes from research

- Gboard runs a chain of small parts: a spatial model, an fst decoder with an n-gram LM, a 1.4 MB LSTM for the next
  word and a 20 MB quantized grammar model. A desktop keyboard has no touch coordinates, so the spatial model becomes
  a QWERTY slip cost.
- [rabden/t5-tiny-gec-hone](https://huggingface.co/rabden/t5-tiny-gec-hone) (MIT): int8 encoder and decoder of about
  33 MB, about 30 to 115 ms per sentence on a CPU. It sometimes changes meaning ("have went" became "have been"), so
  it may only suggest.
- [visheratin/t5-efficient-tiny-grammar-correction](https://huggingface.co/visheratin/t5-efficient-tiny-grammar-correction)
  (MIT, about 33 MB as int8): alone it corrects 102 of the 115 grammar lines, but changes 203 of 400 clean chat lines
  (`I'm` to `I am`, "a book fair" to "a fair book"). As a second opinion it is useful. Outside the app, with no rules,
  counting grammar lines corrected and 800 held-out clean lines changed: the reader at its 0.85 bar gets 58 and 0, the
  reader at 0.6 gets 84 and 5, and the reader at 0.4 with this model agreeing gets 87 and 1. A run takes about 40 ms
  (95% within 100 ms) unquantized on four threads.
- [arXiv 2511.22769](https://arxiv.org/html/2511.22769v1) is a 60M-parameter transliteration model for romanized Hindi
  and Bengali. It does not fit the budget, but its IndoTranslit data could grow the romanized word lists.
- The v1 research notes are in [spelling-grammar-research.md](spelling-grammar-research.md).
