# Spelling and grammar: research and plan

> **Status (v0.4.0).** Built: an evaluation report, a typo-cost model and ranking with the words before, valid inflections
> and a bundled word list, glued-word splitting in Eager mode, a learning ledger (a new word is learned after repeated
> use), terminals and command words left alone, a master switch that gates every option, and a stale-fix guard for fast
> typing. Not built yet: counting undos across days, a delete-index (SymSpell) search, grammar rules as a data file,
> confusion pairs beyond then/than and were/where (their/there needs the words after, which are not typed yet), and part-of-speech rules.
> The sections below are the original plan and research.

Goal: the best small English spelling and grammar checker for Typeahead, as a Rust engine. Autocomplete moves to a
back seat. Romanized Hindi and Bengali are word lists only. Target size: 100 MB total, 150 MB at most.

How to read this: facts from the code are marked **[code]**, facts from the web carry a link, sizes and speeds marked
**[estimate]** are my numbers and must be measured before we rely on them.

---

## 1. Where we are today **[code]**

| Area | What exists | Weakness |
| :-- | :-- | :-- |
| Candidate search | `Speller::correct`, `near` and `correct_confident` loop over the **whole vocabulary** and compute a full edit distance for each word (`engine/src/spell.rs`). `distance` allocates a fresh matrix per call. | Cost grows with dictionary size. It is why we cannot afford a bigger dictionary or distance 2 on every word. |
| Auto-fix rule | Distance 1 only, word of 4+ letters, all lowercase, **first letter must match**, winner must have 5x the frequency of the runner-up. | `rhe` or `tbe` (first-letter slips) are never fixed. Short words (`teh`, `adn`) work only if they are in the hand-written list. Context plays no part. This is issue #86. |
| Known slips | A hard-coded list of about 80 pairs (`TYPOS`). | Does not scale. Belongs in a data file. |
| Swaps, glued words | `distance` counts a swap as 1, but only for words that pass the filters above. Nothing splits `alot`, `infact` or `thankyou` unless they are in the list. | Issue #82. |
| Grammar | About 12 hand rules on the previous word plus the current word (`engine/src/grammar.rs`): a/an, your/you're, its/it's, their/there, then/than, doubled words, simple agreement. | No sentence context, no part-of-speech, every rule is code. |
| Learning | `Corrections` stores `typed -> meant` with a count and applies it from the second time. | Counts only "applied", not "reverted". A single undo is final, so one slip can disable a good fix forever. |
| Release profile | The workspace `Cargo.toml` has **no `[profile.release]`**. | Easy size and speed win left on the table (see section 6). |

Assets today: 5.9 MB in `engine/assets` (4.2 MB of it is the character model).

---

## 2. What good checkers do

### 2.1 Spelling

1. **Generate candidates cheaply.** [SymSpell](https://github.com/wolfgarbe/symspell) (symmetric delete) precomputes only
   *deletions* of each dictionary word. At lookup time you delete letters from the typed word and look the results up in
   a hash table. Its author reports it is orders of magnitude faster than the classic approach, and several Rust ports
   exist ([symspell](https://docs.rs/crate/symspell/latest/source/CLAUDE.md), [symspell_rs](https://docs.rs/crate/symspell_rs/6.7.8)).
   The price is memory for the delete index. No one has published a Rust memory comparison, so we must measure on our own list.
2. **Rank them with a noisy-channel model.** The standard framing is: pick the word that maximises
   `P(intended) x P(typed | intended)`, with a language model for the first factor and an error model for the second
   ([Edinburgh lecture notes](https://www.inf.ed.ac.uk/teaching/courses/fnlp/lectures/06_slides.pdf),
   [Stanford spelling handout](https://web.stanford.edu/class/cs276/handouts/spelling.pdf)). Errors are not equally likely:
   a neighbouring key, a swap of two letters or a dropped double letter is far more likely than a random edit.
3. **Use context to separate real words from slips.** Real-word errors (`form` for `from`, `there` for `their`) need
   the sentence ([Jurafsky and Martin, ch. B](https://web.stanford.edu/~jurafsky/slp3/old_dec21/B.pdf)). The literature
   is clear that *detection* is the hard part ([Pedler/Hirst](https://arxiv.org/pdf/1408.3153)): we should not try to
   rewrite valid words unless the context is strongly against them.
4. **Know the data.** Public error sets exist for tuning and testing: the
   [Birkbeck corpus](https://titan.dcs.bbk.ac.uk/~roger/corpora.html) (36,133 misspellings of 6,136 words, mostly
   spelling errors rather than keyboard slips, so it complements rather than replaces typo data) and the
   [GitHub Typo Corpus](https://aclanthology.org/W19-4407/) (real edits harvested from commits, includes grammar). Check each
   licence before shipping any derived data.

### 2.2 Grammar

- **Harper** (Rust, English only, [harper-core on docs.rs](https://docs.rs/crate/harper-core/2.7.0)) is the closest thing to what we
  want: a rule and dictionary engine, no neural model, runs locally in milliseconds
  ([overview](https://botmonster.com/coding/harper-offline-grammar-checker-privacy/)). Its author claims a fraction of
  LanguageTool's memory; I found no independent benchmark. The licence is Apache 2.0 according to a
  [mirror's metadata](https://gitee.com/mirrors_Automattic/harper), which would need confirming at the source. It is worth a
  size and speed trial as a library or as a source of ideas, but it is built for whole documents, not for a live keystroke stream.
- **LanguageTool confusion sets.** The cheapest large grammar win: a file of word pairs (`their/there`, `then/than`,
  `affect/effect`). For each pair, compare how likely the sentence is with word A against word B using n-gram counts,
  and flag only when the ratio passes a tuned factor, calibrated for over 99% precision
  ([how it works](https://dev.languagetool.org/finding-errors-using-n-gram-data),
  [forum on calibration](https://forum.languagetool.org/t/confusion-rule-question/4409)). Their n-gram data is about 8 GB
  ([Wikipedia](https://en.wikipedia.org/wiki/LanguageTool)), far too big for us. **We already own the two ingredients**: our
  own n-gram tables and the character model, which can score a sentence with either word.
  A 2018 research prototype replaced the 1.6 GB German n-grams with an 83 MB neural model plus 12 KB per pair
  ([Brenneis](https://publications.cs.hhu.de/library/Brenneis2018a.pdf)), which shows the direction: a small model plus pairs.
- **Neural correction (GECToR style).** "Tag, not rewrite" models predict an edit per word
  ([paper](https://arxiv.org/pdf/2005.12592)). The common setups are BERT-base class (about 110M parameters, my reading of the
  community code, not verified), which does not fit our size or latency goals. A tiny tagger trained with our own `train/`
  pipeline is possible but is a research project, not a first step.

---

## 3. Proposed design

### 3.1 Spelling pipeline (live typing, runs when a word is finished)

```
typed word
  |-- skip: digits, ALLCAPS, CamelCase, URLs, emails, paths, code, <3 letters, user words, Hindi/Bengali list
  |-- known word? -> done (real-word check only if context strongly disagrees, see 3.3)
  |-- candidates:
  |     a. learned pairs for this exact typo (user history, always first)
  |     b. curated slip list (data file, thousands of pairs)
  |     c. delete-index lookup, edit distance 1..2, any first letter
  |     d. word-split (alot -> a lot) and repeated-letter squeeze
  |-- rank by  log P(word) + log P(word | previous words) + log P(typed | word)
  |-- decide: auto-fix only if the margin over the runner-up is large, else show on the strip
```

Choices and why:

- **Delete index (SymSpell style) for max distance 2, prefix length about 7.** Removes the whole-vocabulary scan.
  Store the index as hash to word-id (u32), not strings, to keep memory down. If memory is tight, use distance 1 for
  the live path and distance 2 only for words of 6+ letters.
- **Error model as a small table**, learned once offline from typo data: substitution cost by key adjacency, swap,
  insert, delete, doubled letter, first-letter penalty. A few kilobytes. This replaces the blunt "same first letter"
  and "5x frequency" rules with a score.
- **Margin, not a fixed ratio.** The three behaviours already in settings map cleanly onto margin thresholds:
  Careful = high, Balanced = medium, Eager = low.
- **Case and shape guards** stay: never touch ALLCAPS, CamelCase, tokens with digits, URLs, code.
- **Split and glue.** `alot`, `infact`, `thankyou`, `cantwait`: a small word-break search over the dictionary
  (SymSpell has one; ours can be a short dynamic-programming routine over the same word list).

### 3.2 Romanized Hindi and Bengali: lists only

- Keep them as **membership sets**, stored compactly (a finite-state set or sorted string table). Estimated 150 to 300 KB
  for what ships now **[estimate]**.
- A word in the set is *known*: never "corrected", and counts as a valid neighbour only below English.
- Romanized spelling varies wildly (`nahi`, `nahin`, `nai`). Do not try to rank or correct inside these languages;
  the only way to be right is to learn the user's own spelling.
- They are a candidate source **after** English, and only when the typed word is itself in the set.

### 3.3 Learning from the user, including the undo idea

Today one Backspace right after a fix makes the word permanently the user's. That is too sharp in both directions.
Proposed per-word ledger (a small table in the existing store):

| Field | Meaning |
| :-- | :-- |
| `typed` | what the user wrote |
| `meant` | what we changed it to |
| `applied` | times we applied the fix and it stayed |
| `reverted` | times the user undid it (Backspace right after) |
| `typed_ok` | times the user typed it and finished it without it being fixed |
| `days` | distinct days seen, and last seen |

Rules (all numbers are starting points to tune with the eval harness):

1. **First undo:** stop auto-fixing this word **for the rest of this session**. Do not make it permanent yet.
2. **Second undo on a different day (or third overall):** the typed word is promoted to the user's allowed words, and the
   fix for it is switched off.
3. **Quarantine against typos in the dictionary.** A word learned from typing (not from an undo) enters a
   *quarantine* and does not suppress corrections until it has been seen at least 3 times on at least 2 days.
   Words within edit distance 2 of a word at least about 50x more frequent stay in quarantine longer.
   This is the guard for "a typo got into my dictionary". Quarantined entries expire after about 30 days of no use.
4. **Decay.** Halve counts now and then, so old habits fade and a one-off mistake does not stick.
5. **Cross-language undo.** If the typed word is in the Hindi or Bengali list, an undo counts double (the user clearly
   meant it) and the word is promoted at once.
6. **Allowed words get a periodic review** in Settings: "words I taught Typeahead", sorted by most suspicious first
   (low count, near a common word), with a remove button.
7. Store only words and counts, never sentences. Passwords stay excluded as they are now.

### 3.4 Grammar, in three tiers

| Tier | What | Cost | Precision plan |
| :-- | :-- | :-- | :-- |
| **A. Rules as data** | Move the hand rules out of code into a small rule file (pattern, replacement, exceptions). Add: repeated words, `a/an` using a short exceptions list (`hour`, `university`, `MBA`), missing apostrophes, `lose/loose`, spacing before punctuation, capitalising days, months, `English`. | Tiny | Each rule ships with positive and negative test lines. |
| **B. Confusion sets scored with our own models** | A file of word pairs (their/there/they're, your/you're, its/it's, to/too/two, then/than, affect/effect, accept/except, whose/who's, of/have after modals, loose/lose). Score the sentence with each option using the n-gram tables and the character model, flag when the ratio passes a per-pair factor. | A few KB for pairs, no new model | Tune each factor so false alarms on clean text are about zero. |
| **C. Light part-of-speech rules** | A tiny tagged lexicon (closed-class words plus suffix guesses) enabling subject-verb agreement beyond the current literal lists. | Some hundred KB | Only after A and B are measured. |

A learned tagger (the GECToR idea) is a stretch goal, not part of this plan unless A to C leave a gap that the eval shows.

---

## 4. Evaluation first

Everything above is tuned against numbers, so the harness comes first. It extends the existing
`cargo run -p engine --example eval`.

- **Spelling data:** Birkbeck, a public common-misspellings list, Norvig's test sets, plus *synthetic* typos injected into
  clean text with a keyboard model (swaps, neighbours, doubled or dropped letters, first-letter slips).
- **Grammar data:** synthetic errors (swap confusables, break agreement in clean text) plus a held-out slice of real writing.
- **Metrics that decide ship or not:**
  1. **False-fix rate on clean text** (fixes per 1,000 correct words). Must stay near zero.
  2. **Auto-fix precision** (target at least 99%).
  3. Top-1 and top-3 accuracy of the suggestion list.
  4. Latency p95 per finished word, and peak memory.
- Add a golden-file unit test (typed, expected) so regressions show up in CI. Today the engine and ghost crates carry only
  a handful of `#[test]` functions.
- Licences: check each corpus before embedding anything derived from it in the exe. Some are research-only.

---

## 5. Budget

The spelling and grammar data is small. These are my sizing guesses **[estimate]**:

| Item | Size |
| :-- | :-- |
| English word list with frequencies (100 to 200k words) | 1 to 3 MB |
| Bigram table (exists today) | under 1 MB |
| Curated typo pairs (thousands) | under 1 MB |
| Error model + confusion pairs + grammar rules | under 0.1 MB |
| Hindi and Bengali sets | 0.2 to 0.5 MB |
| Delete index (built at start, in RAM) | 5 to 20 MB RAM, measure |
| Character model (exists, 4.1 MB int8) | 4 MB |

So the language data fits in roughly **10 MB on disk**. The 100 to 150 MB target will be decided by the program itself
(the GPUI editor, bundled SQLite), not by the checker. **Open point:** is the 100 MB limit disk size of the exe, or
memory in use? The README says the editor window uses about 95 MB while open, so if the limit is memory the editor is the
thing to shrink, not the dictionary.

---

## 6. Easy size and speed wins in the build **[code, not yet measured]**

The root `Cargo.toml` has no release profile. Adding the usual settings costs nothing in code:

```toml
[profile.release]
lto = "fat"
codegen-units = 1
strip = true
panic = "abort"
```

Then run `cargo bloat --release --crates` once (on CI) to see what the exe is made of. Likely suspects are the UI
framework, the bundled SQLite (could be replaced by a flat file for a few counters), and `regex`
(used in the engine; check whether it is still needed).

---

## 7. Suggested order of work

One PR per step, stacked, each checked through CI:

1. Evaluation harness, golden tests, and the release profile.
2. Delete-index candidate search, replacing the full scan (same behaviour, much faster).
3. Noisy-channel ranking and margin-based auto-fix (fixes first-letter slips, short words, swaps: #86, #82).
4. Slip list moved to a data file and grown; word split and glue (#82).
5. The learning ledger with undo counts and quarantine.
6. Grammar tier A (rules as data), then tier B (confusion sets).
7. Optional: size and speed trial of Harper; light POS rules; a tiny learned tagger.

## 8. Not verified

- No size or speed number above has been measured on this repository.
- The Rust symspell crates have no published memory comparison, and I did not read their code.
- Harper's size, memory and licence come from third-party pages; check them at the source.
- GECToR's smallest model size was not confirmed from the official repository.

## Sources

- [SymSpell](https://github.com/wolfgarbe/symspell), [symspell crate](https://docs.rs/crate/symspell/latest/source/CLAUDE.md), [symspell_rs](https://docs.rs/crate/symspell_rs/6.7.8)
- [Edinburgh FNLP spelling slides](https://www.inf.ed.ac.uk/teaching/courses/fnlp/lectures/06_slides.pdf), [Stanford spelling handout](https://web.stanford.edu/class/cs276/handouts/spelling.pdf), [Jurafsky and Martin appendix](https://web.stanford.edu/~jurafsky/slp3/old_dec21/B.pdf), [real-word detection paper](https://arxiv.org/pdf/1408.3153)
- [Birkbeck corpus](https://titan.dcs.bbk.ac.uk/~roger/corpora.html), [GitHub Typo Corpus](https://aclanthology.org/W19-4407/)
- [Harper on docs.rs](https://docs.rs/crate/harper-core/2.7.0), [Harper overview](https://botmonster.com/coding/harper-offline-grammar-checker-privacy/), [Harper mirror](https://gitee.com/mirrors_Automattic/harper)
- [LanguageTool n-gram rules](https://dev.languagetool.org/finding-errors-using-n-gram-data), [confusion rule forum thread](https://forum.languagetool.org/t/confusion-rule-question/4409), [LanguageTool on Wikipedia](https://en.wikipedia.org/wiki/LanguageTool), [Brenneis 2018](https://publications.cs.hhu.de/library/Brenneis2018a.pdf)
- [GECToR](https://arxiv.org/pdf/2005.12592)
