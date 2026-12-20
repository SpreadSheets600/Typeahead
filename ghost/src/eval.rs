//! Measures the checker on text instead of by feel: how often it changes correct text (the number
//! that must stay near zero) and how often it repairs injected typos.
//!
//! `cargo test --release -p typeahead eval -- --ignored --nocapture` prints the report. Set `TYPEAHEAD_EVAL_TEXT` to
//! a file of clean prose (one sentence per line) to measure on more text.
use engine::{Model, corrections::Corrections, dictionary::Dictionary, settings::Settings};

use crate::typing::Typing;

const CLEAN: &str = include_str!("../eval/clean.txt");
const KEYS: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];

fn typing(tag: &str) -> Typing {
    let dir = std::env::temp_dir().join(format!("typeahead-eval-{tag}"));
    std::fs::create_dir_all(&dir).unwrap();
    let _ = std::fs::remove_file(dir.join("dictionary.txt"));
    let _ = std::fs::remove_file(dir.join("corrections.txt"));
    let mut model = Model::default();
    engine::base::seed_bundled(&mut model);
    Typing::new(
        model,
        Dictionary::at(dir.join("dictionary.txt")),
        Corrections::at(dir.join("corrections.txt")),
    )
}

/// Types `text` the way the keyboard hook would and returns what is on screen at the end plus
/// every fix as (replaced text, replacement).
fn type_line(
    typing: &mut Typing,
    settings: &Settings,
    text: &str,
) -> (String, Vec<(String, String)>) {
    let (mut screen, mut fixes) = (Vec::<char>::new(), Vec::new());
    for c in text.chars() {
        screen.push(c);
        typing.push(c);
        let Some(fix) = typing
            .expand(settings)
            .or_else(|| typing.autocorrect(settings))
        else {
            continue;
        };
        let at = screen.len() - fix.erase;
        fixes.push((screen[at..].iter().collect(), fix.text.clone()));
        screen.truncate(at);
        screen.extend(fix.text.chars());
    }
    typing.enter(false);
    (screen.into_iter().collect(), fixes)
}

struct Rng(u64);

impl Rng {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below as u64) as usize
    }
}

fn neighbour(c: char, rng: &mut Rng) -> char {
    let found = KEYS
        .iter()
        .enumerate()
        .find_map(|(r, row)| Some((r, row.find(c)?)));
    let Some((r, col)) = found else {
        return c;
    };
    let mut near = Vec::new();
    for (rr, row) in KEYS
        .iter()
        .enumerate()
        .filter(|(rr, _)| rr.abs_diff(r) <= 1)
    {
        near.extend(
            row.chars()
                .enumerate()
                .filter(|(cc, k)| cc.abs_diff(col) <= 1 && *k != c && (rr, *cc) != (r, col))
                .map(|(_, k)| k),
        );
    }
    near[rng.next(near.len())]
}

/// One realistic slip: a swap, a neighbouring key, a dropped, doubled or extra letter.
fn typo(word: &str, rng: &mut Rng) -> String {
    let mut chars: Vec<char> = word.chars().collect();
    let at = if rng.next(8) == 0 {
        0
    } else {
        1 + rng.next(chars.len() - 1)
    };
    match rng.next(5) {
        0 if at + 1 < chars.len() => chars.swap(at, at + 1),
        1 => chars[at] = neighbour(chars[at], rng),
        2 => {
            chars.remove(at);
        }
        3 => chars.insert(at, chars[at]),
        _ => {
            let extra = neighbour(chars[at], rng);
            chars.insert(at, extra);
        }
    }
    chars.into_iter().collect()
}

fn lines() -> Vec<String> {
    let text = std::env::var("TYPEAHEAD_EVAL_TEXT")
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_else(|| CLEAN.to_string());
    text.lines()
        .map(str::to_string)
        .filter(|l| !l.is_empty())
        .collect()
}

struct Report {
    words: usize,
    false_fixes: Vec<(String, String)>,
    typos: usize,
    repaired: usize,
    wrong: Vec<(String, String, String)>,
    missed: Vec<(String, String)>,
}

fn measure() -> Report {
    let settings = Settings::default();
    let lines = lines();
    let mut typing = typing("measure");
    let mut report = Report {
        words: 0,
        false_fixes: Vec::new(),
        typos: 0,
        repaired: 0,
        wrong: Vec::new(),
        missed: Vec::new(),
    };
    for line in &lines {
        report.words += line.split_whitespace().count();
        let (_, fixes) = type_line(&mut typing, &settings, line);
        report.false_fixes.extend(fixes);
    }
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for line in &lines {
        let words: Vec<&str> = line.split_whitespace().collect();
        let mut broken = words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        let mut spots = Vec::new();
        for (i, w) in words.iter().enumerate().take(words.len().saturating_sub(2)) {
            if w.len() >= 4 && w.chars().all(|c| c.is_ascii_lowercase()) && rng.next(4) == 0 {
                broken[i] = typo(w, &mut rng);
                spots.push(i);
            }
        }
        let (screen, _) = type_line(&mut typing, &settings, &broken.join(" "));
        let out: Vec<&str> = screen.split_whitespace().collect();
        for i in spots {
            report.typos += 1;
            match out.get(i) {
                Some(w) if out.len() == words.len() && *w == words[i] => report.repaired += 1,
                Some(w) if out.len() == words.len() && *w != broken[i] => {
                    report
                        .wrong
                        .push((broken[i].clone(), (*w).to_string(), words[i].to_string()));
                }
                Some(w) if *w == broken[i] => report
                    .missed
                    .push((broken[i].clone(), words[i].to_string())),
                _ => {}
            }
        }
    }
    report
}

#[test]
#[ignore = "slow: run with --release -- --ignored --nocapture"]
fn eval_report() {
    let r = measure();
    let per_thousand = r.false_fixes.len() as f64 * 1000.0 / r.words as f64;
    println!(
        "clean words: {}, changed: {} ({per_thousand:.1} per 1000)",
        r.words,
        r.false_fixes.len()
    );
    for (from, to) in &r.false_fixes {
        println!("  changed {from:?} -> {to:?}");
    }
    println!(
        "typos: {}, repaired exactly: {} ({:.0}%), wrongly changed: {} ({:.0}%)",
        r.typos,
        r.repaired,
        r.repaired as f64 * 100.0 / r.typos as f64,
        r.wrong.len(),
        r.wrong.len() as f64 * 100.0 / r.typos as f64
    );
    for (typed, want) in &r.missed {
        println!("  left {typed:?}, wanted {want:?}");
    }
    for (typed, got, want) in &r.wrong {
        println!("  {typed:?} became {got:?}, wanted {want:?}");
    }
}
