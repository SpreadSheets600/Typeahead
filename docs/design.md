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
  word end      spelling: known slip, held letters, or the clear fix up to  (<5 ms)
                two edits away (SymSpell; word frequency minus QWERTY slip cost); romanized
                words compete but never win
                next-word suggestions: n-gram backoff + your n-grams
  next word     a real word typed by mistake or a confused word, checked
                once the word after it is typed (sentence model)            (~10 ms)
  sentence end  second pass: every word checked again with the words on    (~10 ms a word
                both sides (typos left alone, real-word and confused-word    with candidates)
                slips)
                grammar rules: a/an, repeated words, could of, capitals     (<1 ms)
  ;name + space a text shortcut from the settings
  pause         small neural grammar model (t5-tiny, int8, about 33 MB),
                loaded lazily, unloaded when idle, only for sentences that
                are mostly English and look wrong, offered and never applied
learning        a text file of counts: your words, pairs and three-word runs (recent use
                counts more), new words, taken-back fixes and hand fixes
```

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
| 6 | Neural grammar suggestions with t5-tiny through ONNX Runtime | not started |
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

Last CI eval: 0 of 864 correct words changed, 89% of typos repaired, 1% made worse; hard typos (two slips in a
long word) 84% repaired, 7% made worse; 14 of 21 of the owner's own typo lines right; 87 MB after startup.

Tried and dropped:

- BERT-small as the sentence model: 142 MB after startup and no better on the eval (88% repaired, hard typos 78%).
  BERT-medium took 169 MB.
- Fixing word forms (tense, plurals, agreement) with the sentence model: it changed 6 of 864 correct words
  (`hobbies` to `hobby`, `keeps` to `kept`), because a right and a wrong form score within a few nats of each other.
  Agreement is done with rules instead (step 16).

## Next

- The owner's typos still missed: `thesere`, `metn`, `ti's`, `aals`, `three are` and `neurtal` when the line has no full stop, and `a dmake` when the words before it leave the sentence model unsure.
- More agreement rules: a noun subject (`the dogs runs`), `there is` with a plural, and `a` or `this` with a plural.
- Custom hotkeys in the settings.
- Prune rare pairs and runs from `learned.txt` once it grows past a few MB.
- Open review issues: fail closed when a password field can't be detected, and a partial insert when `SendInput` is
  cut short.
- Neural grammar suggestions (step 6).
- Benchmark against v1 on the same text.

Not planned: the v1 writing editor, emoji, the character model.

## Notes from research

- Gboard runs a chain of small parts: a spatial model, an fst decoder with an n-gram LM, a 1.4 MB LSTM for the next
  word and a 20 MB quantized grammar model. A desktop keyboard has no touch coordinates, so the spatial model becomes
  a QWERTY slip cost.
- [rabden/t5-tiny-gec-hone](https://huggingface.co/rabden/t5-tiny-gec-hone) (MIT): int8 encoder and decoder of about
  33 MB, about 30 to 115 ms per sentence on a CPU. It sometimes changes meaning ("have went" became "have been"), so
  it may only suggest.
- [arXiv 2511.22769](https://arxiv.org/html/2511.22769v1) is a 60M-parameter transliteration model for romanized Hindi
  and Bengali. It does not fit the budget, but its IndoTranslit data could grow the romanized word lists.
- The v1 research notes are in [spelling-grammar-research.md](spelling-grammar-research.md).
