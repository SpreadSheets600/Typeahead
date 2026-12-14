# Autocomplete

Local, lightweight autocomplete and autocorrect that learns your writing style. Rust workspace:

- `engine/` – n-gram model (generic English base + your own text), spell correction, undo, SQLite storage
- `cli/` – `ac` command line tool
- `desktop/` – GPUI editor window

## Setup

```sh
cargo build --release
# one-time: generic English (word and bigram counts from https://norvig.com/ngrams/)
curl -O https://norvig.com/ngrams/count_1w.txt -O https://norvig.com/ngrams/count_2w.txt
target/release/ac base count_1w.txt count_2w.txt
# teach it your writing (markdown files are reduced to prose)
target/release/ac learn ~/notes/*.md
```

Data lives in `$AC_DB`, else the per-user data folder (`~/.local/share/ac/ac.db` on Linux).

## Run

```sh
target/release/ac-desktop     # editor window
target/release/ac repl        # terminal version
```

Desktop keys: type normally; `Tab` accepts the top suggestion, `Ctrl+1–5` picks one, `Ctrl+Z` undoes,
`Backspace` right after a correction or suggestion reverts it, `Enter` ends and learns the line.

## Tests

`cargo test -p engine`; held-out accuracy: `cargo run --release -p engine --example eval -- <md files>`
