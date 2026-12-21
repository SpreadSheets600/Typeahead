//! Measures the speller on text instead of by feel: how often it changes correct words (must
//! stay at zero) and how often it repairs injected typos. `--nocapture` prints the report; set
//! `TYPEAHEAD_EVAL_TEXT` to a file of clean prose (one sentence per line) to measure on more.
use engine::{Grammar, Lexicon, Speller};

const CLEAN: &str = include_str!("../eval/clean.txt");
const KEYS: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];

/// Each token of `text` with its word fixed the way the app would, plus every (typed, fixed).
fn fix_line(speller: &Speller, text: &str) -> (Vec<String>, Vec<(String, String)>) {
    let mut fixes = Vec::new();
    let mut prev: Option<String> = None;
    let tokens = text
        .split_whitespace()
        .map(|token| {
            let start = token.find(char::is_alphanumeric).unwrap_or(token.len());
            let end = token
                .rfind(char::is_alphanumeric)
                .map_or(start, |i| i + 1)
                .max(start);
            let word = &token[start..end];
            let fixed = speller.fix(word, prev.as_deref());
            // Context only runs within a sentence, as in the app.
            let ends = token.ends_with(['.', '!', '?']);
            prev = (!ends && word.chars().all(char::is_alphabetic))
                .then(|| fixed.as_deref().unwrap_or(word).to_lowercase());
            match fixed {
                Some(fixed) => {
                    fixes.push((word.to_string(), fixed.clone()));
                    format!("{}{fixed}{}", &token[..start], &token[end..])
                }
                None => token.to_string(),
            }
        })
        .collect();
    (tokens, fixes)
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
    let Some((r, col)) = KEYS
        .iter()
        .enumerate()
        .find_map(|(r, row)| Some((r, row.find(c)?)))
    else {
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
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

#[test]
fn eval_report() {
    let speller = Speller::new(Lexicon::bundled());
    let lines = lines();

    let (mut words, mut false_fixes) = (0, Vec::new());
    for line in &lines {
        words += line.split_whitespace().count();
        false_fixes.extend(fix_line(&speller, line).1);
    }

    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let (mut typos, mut repaired, mut wrong, mut missed) = (0, 0, Vec::new(), Vec::new());
    for line in &lines {
        let clean: Vec<&str> = line.split_whitespace().collect();
        let mut broken: Vec<String> = clean.iter().map(|w| w.to_string()).collect();
        let mut spots = Vec::new();
        for (i, w) in clean.iter().enumerate() {
            if w.len() >= 4 && w.chars().all(|c| c.is_ascii_lowercase()) && rng.next(4) == 0 {
                broken[i] = typo(w, &mut rng);
                spots.push(i);
            }
        }
        let (out, _) = fix_line(&speller, &broken.join(" "));
        for i in spots {
            typos += 1;
            if out[i] == clean[i] {
                repaired += 1;
            } else if out[i] == broken[i] {
                missed.push((broken[i].clone(), clean[i]));
            } else {
                wrong.push((broken[i].clone(), out[i].clone(), clean[i]));
            }
        }
    }

    println!("clean words: {words}, changed: {}", false_fixes.len());
    for (from, to) in &false_fixes {
        println!("  changed {from:?} -> {to:?}");
    }
    let pct = |n: usize| n as f64 * 100.0 / typos as f64;
    println!(
        "typos: {typos}, repaired: {repaired} ({:.0}%), made worse: {} ({:.0}%)",
        pct(repaired),
        wrong.len(),
        pct(wrong.len())
    );
    for (typed, want) in &missed {
        println!("  left {typed:?}, wanted {want:?}");
    }
    for (typed, got, want) in &wrong {
        println!("  {typed:?} became {got:?}, wanted {want:?}");
    }

    assert!(false_fixes.is_empty(), "correct words were changed");
    assert!(pct(wrong.len()) <= 3.0, "too many typos made worse");
    assert!(pct(repaired) >= 70.0, "too few typos repaired");
}

#[test]
fn grammar_leaves_clean_text_alone() {
    let mut grammar = Grammar::default();
    let mut flagged = 0;
    for line in lines() {
        for fix in grammar.check(&line) {
            flagged += 1;
            println!(
                "  flagged {:?} -> {:?} in {line:?}: {}",
                &line[fix.start..fix.end],
                fix.replacement,
                fix.message
            );
        }
    }
    println!("grammar: {flagged} flags on clean text");
    assert_eq!(flagged, 0, "correct sentences were flagged");
}
