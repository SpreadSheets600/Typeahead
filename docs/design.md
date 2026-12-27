# Typeahead: design notes

Typeahead fixes spelling as you type in any Windows app and offers better grammar when you pause. It must never get in the
way of typing, and it must stay **under 200 MB of RAM** while running. These notes describe v2.3.0. The
[README](../README.md#how-it-works) has the short version, with diagrams.

## Goals

1. Fix spelling the moment a word is finished, with no model and no waiting, only when one fix is clearly right.
2. Offer better grammar in a small window. The text changes only when Tab is pressed.
3. Never get in the way: Enter sends at once, and nothing runs in terminals or outside text boxes.
4. Learn you: a fix taken with Tab is made by itself next time, a fix undone with Ctrl+Z is never made again.
5. Romanized Hindi and Bengali: each word is fixed in the language being written.
6. Under 200 MB while running, everything on your computer.

Next-word suggestions (autocomplete) stay in the app, off by default.

## Pipeline

```
keystroke ─► keyboard hook ─► engine (one pipeline, no I/O)
  word end      language: how common each of the last 12 words is in English,
                Bengali and Hindi, newer words counting more
                spelling: a known slip, else every reading of the word and the
                one before it (fix, split, join, move the space), scored by
                word and pair counts minus the cost of the slip; fixed only
                on a clear win. No model
  0.7 s pause   grammar: both models and the rules read the sentence, and the
                result is shown in the small window
  Tab           puts the shown sentence in; typing on hides it
  Ctrl+Z        right after a fix, puts back what was typed
  Enter         goes straight through
  ;name + space a text shortcut from the settings
learning        a text file of counts: your words, pairs and three-word runs (recent use
                counts more), new words, fixes taken, undone and made by hand, and which
                slips you make
```

Tab, Ctrl+Z, the autocomplete key (Ctrl+Alt+Space) and a key to pause are set on the Shortcuts page (`app/src/hotkey.rs`).

A text box is an editable field that Windows' accessibility interface reports, or a window with a system caret. Browsers
turn that interface on late, so a text box found halfway through a word is used from the next word on.

Two models share the work. The **sentence model** (`context.onnx`, BERT-mini) hides a word and says what fits there. The
**reader** (`reader.onnx`, ELECTRA-small) sees the words as typed and gives each one of about 200 tags: `keep`, `typo`,
`drop`, `swap`, a word form (`s`, `ing`, `past`, ...), `=word` to replace it, or `+word` to put a small word before it.
Its doubt does three jobs: an unknown word it doesn't doubt is left alone, a real word it strongly doubts goes through
the same decision as a typo, and its other tags become grammar edits when it is sure enough (`grammar_bar` in
`session.rs`).

The settings window is `typeahead.exe --settings`, a GPUI window in a process of its own. It writes
`settings.txt`, which the running app reads again every second, and sends word changes (add, forget, clear) through
`requests.txt`, because the running app owns `learned.txt`.

The word lists are compiled into fst maps at build time (`engine/build.rs`) and read straight from the exe's read-only
data, so the OS pages in only the parts a lookup touches and they cost no heap.

## Steps so far

Each step was one pull request, stacked on the one before. v1 had two copies of the typing pipeline and kept every word
list on the heap, so v2 started again with only its data and the parts that worked.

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
| 27 | The last sentence checked on Enter, before the message is sent | removed in step 30 |
| 28 | The reader: ELECTRA-small marking every word as typed (`train/tune_reader.py`) | done |
| 29 | Both models exported with `reduce_range`, so they score the same on CPUs without VNNI | done |
| 30 | Spelling at word end without a model, grammar only offered in a window, no check on Enter | done |
| 31 | Word counts for romanized Bengali and Hindi, and the language worked out from the text | done |
| 32 | Fixes taken with Tab are remembered, Ctrl+Z takes a fix back | done |
| 33 | Only in text boxes, with a switch and a list of programs | done |
| 34 | A lower bar for grammar fixes, two bigger readers tried | done |
| 35 | Keys to accept, take back, turn autocomplete on or off and pause can be chosen in the settings | done |

The eval in CI. v2.2.0 used the models for spelling, v2.3.0 uses only word lists:

| Test | v2.2.0 | v2.3.0 |
| :-- | :-- | :-- |
| Correct words changed (864 formal, 3,497 chat) | 0 | 0 |
| 86 lines in romanized Bengali, Hindi or a mix | not tested | 0 changed |
| 102 casual lines to leave alone | 3 changed | 5 offered a change |
| 115 grammar mistakes | 67 right, 3 changed but not right | 89 right, 4 changed but not right, offered |
| 353 slips that make another real word | 274 repaired, 21 made worse | 281 right, 19 not, offered |
| 393 chat lines, one slip | 358 repaired, 4 made worse | 308 repaired, 2 made worse |
| 375 chat lines, two slips | 308 repaired, 27 made worse | 269 repaired, 15 made worse |
| 395 chat lines, a misplaced space | 357 repaired, 15 changed but not right | 340 repaired, 20 changed but not right |
| 120 lines with an unknown name, tool or Hinglish word | 9 changed | 5 changed |
| 96 formal typos | 86 repaired, 1 made worse | 76 repaired, 2 made worse |
| The owner's own typo lines | 17 of 21 | 14 of 23 |
| Memory after startup | 119 MB | 119 MB |
| Spelling, per word | about 5 to 20 ms for a typo | 95% within 3.6 ms, slowest 7.4 ms |
| Grammar, on a pause | not measured | half within 13.2 ms, slowest 21.1 ms |

The weights of the instant spelling were chosen on these same tests, so expect a little less on other text.

With 75 examples of a person's slips learned, 245 of 304 such typos are repaired, up from 229.

The bar for the reader's edits is 0.6 on Balanced, down from 0.85, because they are only offered. It was picked with the
grammar and casual lines above in view. On 4,000 held-out chat sentences the reader alone changes 2.0% of the clean ones
at 0.6 and 0.57% at 0.85, and corrects 70% and 58% of the mistakes.

Tried and dropped:

- BERT-small as the sentence model: 142 MB after startup and no better on the eval (88% repaired, hard typos 78%).
  BERT-medium took 169 MB.
- Bigger readers. At the 0.6 bar, MiniLM with 12 layers corrects 88 of the 115 grammar lines with a peak of 157 MB on
  Linux, and the first 6 layers of ELECTRA-base correct 93 with 229 MB. The current one corrects 89 with 120 MB.
- Judging the reader's edits by its doubt in a word instead of its certainty in one fix: a few more mistakes corrected,
  about as many more clean lines changed.
- Fixing word forms (tense, plurals, agreement) with the sentence model: it changed 6 of 864 correct words
  (`hobbies` to `hobby`, `keeps` to `kept`), because a right and a wrong form score within a few nats of each other.
  Agreement is done with rules instead (step 16).

## Next

- The owner's typos still missed: `metn`, `ti's`, `aals`, and `canundertsstand`, which v2.0.0 did fix.
- Names and tools the dictionary doesn't know can still be changed (`aniket` to `anime`) until the fix is taken back.
  A list of names would help.
- Grammar still missed: `do she know`, a noun far from its verb (`the people in my class is`), question order
  (`where you are going`), and `its` for `it's`.
- Dialect such as `it do be like that` is corrected, and slang typed by slip (`yo` for `you`) is left alone.
- Prune rare pairs and runs from `learned.txt` once it grows past a few MB.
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
