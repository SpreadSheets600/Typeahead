<div align="center">

# Typeahead v2

**Gboard-style spelling, grammar and next-word help in every Windows app, in under 200 MB.**

</div>

> [!NOTE]
> This is the `v2` branch, a rewrite in progress. The released app is v1, on `main`.

v2 is built in steps; see [docs/design.md](docs/design.md) for the goals, the pipeline and the plan. So far there is
the engine: a speller that reads fst word lists from the exe, leaves Hindi and Bengali words written in English
letters alone, and fixes a word only when one fix is clearly right.

## Build it

```sh
cargo test -p engine -- --nocapture   # prints the speller's eval report
```

CI runs the same on Windows for every push and pull request. The eval types a clean corpus (`engine/eval/clean.txt`)
through the speller, then injects typos, and fails if a correct word is changed. Set `TYPEAHEAD_EVAL_TEXT` to a file
of your own prose to measure on it.

The word lists in `engine/assets` are built by `train/romanized.py` and `train/romanized_rare.py` (Hindi and Bengali)
and come from public frequency lists; see `engine/assets/NOTICE.txt`.
