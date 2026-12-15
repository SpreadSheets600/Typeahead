# Autocomplete

Local, lightweight autocomplete and autocorrect that learns your writing style. Rust workspace:

- `engine/` – n-gram model (generic English base + your own text), spell correction, undo, SQLite storage
- `cli/` – `ac` command line tool
- `desktop/` – GPUI editor window
- `ghost/` – `typeahead.exe`, system-wide ghost text for Windows (tray app)
- `train/` – Python/PyTorch training for the bundled character model (`engine/assets/charlm.bin`)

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

## System-wide ghost text (Windows)

`typeahead.exe` runs in the tray and shows a grey completion after the caret in any app; `Tab` accepts it.
It uses the same database as `ac`. It never reads password fields, and it learns from what you type only
when Windows UI Automation confirms the field is not a password. Where an app does not report its caret,
the suggestion appears in a small box near the mouse pointer instead.

## Tests

`cargo test -p engine`; held-out accuracy: `cargo run --release -p engine --example eval -- <md files>`
