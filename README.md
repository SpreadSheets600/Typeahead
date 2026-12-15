# Autocomplete

Local, lightweight autocomplete and autocorrect that learns your writing style. Rust workspace:

- `engine/` – n-gram model (generic English base + your own text), spell correction, undo, SQLite storage
- `cli/` – `ac` command line tool
- `desktop/` – GPUI editor window
- `ghost/` – `typeahead.exe`, system-wide suggestion strip for Windows (tray app)
- `settings/` – `typeahead-settings.exe`, the settings window (egui)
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

## System-wide suggestions (Windows)

`typeahead.exe` runs in the tray and shows a strip of suggestions above the taskbar while you type in any app,
like a phone keyboard. Click a suggestion, press `Tab` for the first, or `Ctrl+1` to `Ctrl+5` for the others.
The strip never takes focus from the app you are typing in. It uses the same database as `ac`.
It never reads password fields, and it learns from what you type only when Windows UI Automation confirms
the field is not a password.

Tray icon, then Settings opens `typeahead-settings.exe` (put it next to `typeahead.exe`): number of suggestions,
letters before completing, next-word suggestions, text size, dark or light strip, learning on or off,
programs to leave alone, and start with Windows. Settings live in `settings.json` beside the database and apply
within a second. The settings window is its own crate (`settings/`, built with
`cargo build --release --manifest-path settings/Cargo.toml`) because its UI library needs different dependency
versions than the GPUI editor.

## Tests

`cargo test -p engine`; held-out accuracy: `cargo run --release -p engine --example eval -- <md files>`
