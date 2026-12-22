use crate::lexicon::Lexicon;

const SLIPS: &str = include_str!("../assets/slips.txt");

const SMALL_WORDS: &[&str] = &[
    "to", "it", "in", "of", "is", "an", "at", "my", "on", "or", "so", "we", "he", "be", "by", "do",
    "go", "if", "me", "no", "up", "us", "as", "am",
];

const SMALL_THREES: &[&str] = &[
    "not", "the", "and", "but", "for", "you", "can", "are", "was", "how", "why", "who", "now",
    "get", "got", "did", "let", "yes", "all",
];

const COMMANDS: &[&str] = &[
    "cd",
    "ls",
    "pwd",
    "rm",
    "mv",
    "cp",
    "mkdir",
    "rmdir",
    "git",
    "gh",
    "npm",
    "npx",
    "pnpm",
    "yarn",
    "bun",
    "cargo",
    "rustc",
    "rustup",
    "pip",
    "pip3",
    "python",
    "python3",
    "node",
    "deno",
    "docker",
    "kubectl",
    "sudo",
    "apt",
    "brew",
    "curl",
    "wget",
    "ssh",
    "scp",
    "grep",
    "sed",
    "awk",
    "chmod",
    "chown",
    "cls",
    "ipconfig",
    "winget",
    "vim",
    "nvim",
    "nano",
    "uv",
    "ruff",
    "tmux",
    "ffmpeg",
    "adb",
    "wsl",
    "powershell",
    "cmd",
    "tar",
    "unzip",
];

const CLEAR_WINNER: f32 = 5.0;

const COST_WEIGHT: f32 = 1.5;

const MIN_TWO_EDITS: usize = 5;

const MAX_CHARS: usize = 32;

const KEY_ROWS: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];

pub struct Speller {
    lexicon: Lexicon,
}

pub type Rescore<'a> = &'a mut dyn FnMut(&[&str]) -> Option<Vec<f32>>;

const RESCORED: usize = 6;

const MIN_SPLIT_COUNT: u64 = 5_000_000;

const SPLIT_SHORT: &[&str] = &[
    "a", "i", "an", "to", "of", "in", "on", "is", "it", "be", "we", "me", "my", "go", "do", "no",
    "so", "up", "at", "as", "by", "or", "if", "he", "us", "am",
];

#[derive(Clone)]
struct Candidate {
    word: String,
    score: f32,
    swap: bool,
    english: bool,
}

impl Speller {
    pub fn new(lexicon: Lexicon) -> Self {
        Self { lexicon }
    }

    pub fn fix(&self, word: &str, prev: Option<&str>) -> Option<String> {
        self.fix_in(word, prev, None, false)
    }

    pub fn fix_in(
        &self,
        word: &str,
        prev: Option<&str>,
        rescore: Option<Rescore>,
        whole_sentence: bool,
    ) -> Option<String> {
        if let Some(meant) = slip(word) {
            return Some(meant);
        }
        if let Some(rest) = shift_slip(word) {
            return self
                .fix_in(&rest, prev, rescore, whole_sentence)
                .or_else(|| self.knows(&rest).then_some(rest));
        }
        if !word.bytes().all(|b| b.is_ascii_lowercase()) || COMMANDS.contains(&word) {
            return None;
        }
        if word.len() == 2 {
            return self.small_swap(word).or_else(|| self.missing_middle(word));
        }
        if word.len() < 3 || word.len() > MAX_CHARS || self.knows(word) {
            return None;
        }
        self.squeeze(word, 3)
            .or_else(|| self.nearest(word, prev, rescore, whole_sentence))
            .or_else(|| (word.len() <= 4).then(|| self.squeeze(word, 2)).flatten())
            .or_else(|| self.split(word))
    }

    pub fn knows(&self, word: &str) -> bool {
        self.count(word).is_some() || self.has_known_stem(word)
    }

    fn count(&self, word: &str) -> Option<u64> {
        self.lexicon
            .english(word)
            .or_else(|| self.lexicon.romanized(word))
    }

    fn small_swap(&self, word: &str) -> Option<String> {
        let own = self.count(word).unwrap_or(0);
        let swapped: String = word.chars().rev().collect();
        let common = self
            .lexicon
            .english(&swapped)
            .is_some_and(|n| n >= own.saturating_mul(100));
        (SMALL_WORDS.contains(&swapped.as_str()) && common).then_some(swapped)
    }

    fn missing_middle(&self, word: &str) -> Option<String> {
        if self.knows(word) || self.lexicon.romanized(word).is_some() {
            return None;
        }
        let (first, last) = word.split_at(1);
        let mut fits = SMALL_THREES
            .iter()
            .filter(|w| w.starts_with(first) && w.ends_with(last));
        let only = fits.next()?;
        fits.next().is_none().then(|| only.to_string())
    }

    fn has_known_stem(&self, word: &str) -> bool {
        const ENDINGS: [(&str, &str, &str); 17] = [
            ("s", "", ""),
            ("es", "", "sxzho"),
            ("ed", "", ""),
            ("d", "", "e"),
            ("ing", "", ""),
            ("ing", "e", ""),
            ("er", "", ""),
            ("r", "", "e"),
            ("est", "", ""),
            ("st", "", "e"),
            ("ly", "", ""),
            ("ness", "", ""),
            ("ies", "y", ""),
            ("ied", "y", ""),
            ("ier", "y", ""),
            ("iest", "y", ""),
            ("ily", "y", ""),
        ];
        let known = |stem: &str| stem.len() >= 4 && self.lexicon.english(stem).is_some();
        ENDINGS.iter().any(|(ending, restore, last)| {
            let Some(stem) = word.strip_suffix(ending) else {
                return false;
            };
            if !last.is_empty() && !stem.ends_with(|c| last.contains(c)) {
                return false;
            }
            let doubled = stem
                .strip_suffix(|c: char| stem.ends_with([c, c]) && !"aeiou".contains(c))
                .filter(|_| matches!(*ending, "ing" | "ed" | "er" | "est"));
            let dropped_e = restore.is_empty()
                && matches!(*ending, "ing" | "ed" | "er" | "est")
                && stem.ends_with('e')
                && !stem[..stem.len() - 1].ends_with(['a', 'e', 'i', 'o', 'u', 'y']);
            !dropped_e && (known(&format!("{stem}{restore}")) || doubled.is_some_and(known))
        })
    }

    fn squeeze(&self, word: &str, run: usize) -> Option<String> {
        let held = word
            .as_bytes()
            .windows(run)
            .any(|w| w.iter().all(|&b| b == w[0]));
        if !held {
            return None;
        }
        [2usize, 1].into_iter().find_map(|keep| {
            let mut out = String::new();
            let (mut prev, mut run) = (None, 0);
            for c in word.chars() {
                run = if prev == Some(c) { run + 1 } else { 1 };
                prev = Some(c);
                if run <= keep {
                    out.push(c);
                }
            }
            (out != word && self.lexicon.english(&out).is_some()).then_some(out)
        })
    }

    fn nearest(
        &self,
        word: &str,
        prev: Option<&str>,
        mut rescore: Option<Rescore>,
        whole_sentence: bool,
    ) -> Option<String> {
        self.nearest_within(word, prev, &mut rescore, false)
            .or_else(|| {
                (whole_sentence && word.len() >= 4)
                    .then(|| self.nearest_within(word, prev, &mut rescore, true))
                    .flatten()
            })
    }

    fn nearest_within(
        &self,
        word: &str,
        prev: Option<&str>,
        rescore: &mut Option<Rescore>,
        wide: bool,
    ) -> Option<String> {
        let typed: Vec<char> = word.chars().collect();
        let candidate = |c: String, count: u64, english: bool| Candidate {
            score: self.lexicon.probability(&c, count, prev).ln() as f32
                - COST_WEIGHT * typo_cost(&typed, &c),
            swap: is_swap(&typed, &c),
            english,
            word: c,
        };
        let near_words = self.lexicon.near(word);
        let within = |reach: usize| {
            near_words
                .iter()
                .filter(move |c| distance(word.as_bytes(), c.as_bytes()) == reach)
                .filter_map(|c| Some(candidate(c.to_string(), self.lexicon.english(c)?, true)))
                .collect::<Vec<_>>()
        };
        let mut english = within(1);
        let one_edit_found = !english.is_empty();
        if wide && rescore.is_some() || !one_edit_found && typed.len() >= MIN_TWO_EDITS {
            english.extend(within(2));
        }
        let romanized = edits1(word)
            .into_iter()
            .filter_map(|c| Some((self.lexicon.romanized(&c)?, c)))
            .map(|(count, c)| candidate(c, count, false));
        let mut near: Vec<Candidate> = english.into_iter().chain(romanized).collect();
        near.sort_by(|a, b| b.score.total_cmp(&a.score));
        let mut confirmed = false;
        if let Some(rescore) = rescore.as_mut()
            && near.len() > 1
            && near.iter().take(RESCORED).all(|c| c.english)
        {
            near.truncate(RESCORED);
            let words: Vec<&str> = near.iter().map(|c| c.word.as_str()).collect();
            if let Some(fit) = rescore(&words) {
                let mut ranked = near.clone();
                for (c, fit) in ranked.iter_mut().zip(fit) {
                    c.score = fit - COST_WEIGHT * typo_cost(&typed, &c.word);
                }
                ranked.sort_by(|a, b| b.score.total_cmp(&a.score));
                confirmed = ranked[0].word == near[0].word
                    && ranked
                        .get(1)
                        .is_none_or(|next| ranked[0].score - next.score >= CLEAR_WINNER.ln());
                if typed.len() > 3 {
                    near = ranked;
                }
            }
        }
        let best = near.first()?;
        let reachable = distance(word.as_bytes(), best.word.as_bytes()) < 2
            || confirmed
            || !one_edit_found && typed.len() >= MIN_TWO_EDITS;
        let backed = prev.is_some_and(|p| self.lexicon.follows(p, &best.word));
        let allowed = typed.len() > 3 || best.swap || backed || confirmed;
        let clear = confirmed
            || near
                .get(1)
                .is_none_or(|next| best.score - next.score >= CLEAR_WINNER.ln());
        (best.english
            && reachable
            && allowed
            && clear
            && (confirmed || first_letter_plausible(&typed, best)))
        .then(|| best.word.clone())
    }
}

impl Speller {
    pub fn respace(&self, prev: &str, word: &str, rescore: Rescore) -> Option<String> {
        let joined = format!("{prev}{word}");
        let mut phrases: Vec<(String, f32)> = Vec::new();
        for at in 1..joined.len() {
            let (head, tail) = joined.split_at(at);
            if self.common(tail).is_none() {
                continue;
            }
            let heads = std::iter::once((head.to_string(), 0.0))
                .chain(edits1(head).into_iter().map(|h| (h, 1.0)))
                .filter(|(h, _)| self.common(h).is_some());
            phrases.extend(heads.map(|(h, edits)| (format!("{h} {tail}"), edits)));
        }
        phrases.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        phrases.dedup_by(|a, b| a.0 == b.0);
        let words: Vec<&str> = phrases.iter().map(|(p, _)| p.as_str()).collect();
        let fit = rescore(&words)?;
        let mut ranked: Vec<(f32, &str)> = fit
            .iter()
            .zip(&phrases)
            .map(|(f, (p, edits))| (f - COST_WEIGHT * edits, p.as_str()))
            .collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
        let (best, phrase) = *ranked.first()?;
        ranked
            .get(1)
            .is_none_or(|next| best - next.0 >= CLEAR_WINNER.ln())
            .then(|| phrase.to_string())
    }

    fn common(&self, w: &str) -> Option<u64> {
        self.lexicon
            .english(w)
            .filter(|&n| n >= MIN_SPLIT_COUNT && (w.len() >= 3 || SPLIT_SHORT.contains(&w)))
    }

    fn split(&self, word: &str) -> Option<String> {
        let common = |w: &str| self.common(w);
        let mut splits: Vec<(f64, String)> = (1..word.len().saturating_sub(1))
            .filter_map(|at| {
                let (head, tail) = word.split_at(at);
                let head_count = common(head)?;
                let tail = match common(tail) {
                    Some(_) => tail.to_string(),
                    None if tail.len() >= 5 => self.nearest(tail, Some(head), None, false)?,
                    None => return None,
                };
                let tail_count = common(&tail)?;
                Some((
                    head_count as f64 * tail_count as f64,
                    format!("{head} {tail}"),
                ))
            })
            .collect();
        splits.sort_by(|a, b| b.0.total_cmp(&a.0));
        let best = splits.first()?;
        let clear = splits
            .get(1)
            .is_none_or(|next| best.0 >= next.0 * f64::from(CLEAR_WINNER));
        clear.then(|| best.1.clone())
    }

    pub fn slips_of(&self, word: &str) -> Vec<String> {
        let typed: Vec<char> = word.chars().collect();
        edits1(word)
            .into_iter()
            .filter(|c| self.lexicon.english(c).is_some())
            .filter(|c| is_swap(&typed, c) || is_dropped_letter(&typed, c))
            .collect()
    }
}

fn slip(word: &str) -> Option<String> {
    let lower = word.to_lowercase();
    let meant = SLIPS
        .lines()
        .find_map(|line| line.split_once('\t').filter(|(typo, _)| *typo == lower))?
        .1;
    let fixed = match_case(word, meant);
    (fixed != word).then_some(fixed)
}

fn shift_slip(word: &str) -> Option<String> {
    let mut chars = word.chars();
    let (first, second) = (chars.next()?, chars.next()?);
    (first.is_lowercase()
        && second.is_uppercase()
        && second.to_lowercase().eq(first.to_lowercase()))
    .then(|| word[first.len_utf8()..].to_lowercase())
}

fn first_letter_plausible(typed: &[char], best: &Candidate) -> bool {
    let first = best.word.chars().next();
    best.swap
        || first == typed.first().copied()
        || first.is_some_and(|f| neighbouring_keys(f, typed[0]))
        || typed.len() >= 4 && best.word.chars().skip(1).eq(typed.iter().copied())
}

fn edits1(word: &str) -> Vec<String> {
    let w = word.as_bytes();
    let mut out: Vec<Vec<u8>> = Vec::new();
    for i in 0..=w.len() {
        let (head, tail) = w.split_at(i);
        if let Some((_, rest)) = tail.split_first() {
            out.push([head, rest].concat());
        }
        if tail.len() >= 2 {
            out.push([head, &[tail[1], tail[0]][..], &tail[2..]].concat());
        }
        for c in b'a'..=b'z' {
            out.push([head, &[c][..], tail].concat());
            if let Some((&old, rest)) = tail.split_first()
                && c != old
            {
                out.push([head, &[c][..], rest].concat());
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out.into_iter()
        .map(|e| String::from_utf8(e).expect("ASCII in, ASCII out"))
        .collect()
}

pub(crate) fn distance(a: &[u8], b: &[u8]) -> usize {
    let w = b.len() + 1;
    let mut rows = vec![0; 3 * w];
    let (mut before_prev, rest) = rows.split_at_mut(w);
    let (mut prev, mut cur) = rest.split_at_mut(w);
    for (j, cell) in prev.iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut d = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d = d.min(before_prev[j - 2] + 1);
            }
            cur[j] = d;
        }
        (before_prev, prev, cur) = (prev, cur, before_prev);
    }
    prev[b.len()]
}

fn typo_cost(typed: &[char], candidate: &str) -> f32 {
    const FIRST_LETTER: f32 = 0.8;
    let b: Vec<char> = candidate.chars().collect();
    let n = b.len();
    let w = n + 1;
    let mut rows = vec![0.0f32; 3 * w];
    let (mut before_prev, rest) = rows.split_at_mut(w);
    let (mut prev, mut cur) = rest.split_at_mut(w);
    for j in 1..=n {
        let doubled = j > 1 && b[j - 1] == b[j - 2];
        prev[j] =
            prev[j - 1] + if doubled { 0.7 } else { 1.0 } + if j == 1 { FIRST_LETTER } else { 0.0 };
    }
    for i in 1..=typed.len() {
        let doubled = i > 1 && typed[i - 1] == typed[i - 2];
        cur[0] =
            prev[0] + if doubled { 0.7 } else { 1.0 } + if i == 1 { FIRST_LETTER } else { 0.0 };
        for j in 1..=n {
            let first = if i == 1 || j == 1 { FIRST_LETTER } else { 0.0 };
            let sub = if typed[i - 1] == b[j - 1] {
                0.0
            } else if neighbouring_keys(typed[i - 1], b[j - 1]) {
                0.7 + first
            } else {
                1.2 + first
            };
            let skipped = if doubled { 0.7 } else { 1.0 };
            let added = if j > 1 && b[j - 1] == b[j - 2] {
                0.7
            } else {
                1.0
            };
            let mut d = (prev[j] + skipped + if i == 1 { FIRST_LETTER } else { 0.0 })
                .min(cur[j - 1] + added + if j == 1 { FIRST_LETTER } else { 0.0 })
                .min(prev[j - 1] + sub);
            if i > 1 && j > 1 && typed[i - 1] == b[j - 2] && typed[i - 2] == b[j - 1] {
                d = d.min(before_prev[j - 2] + 0.6);
            }
            cur[j] = d;
        }
        (before_prev, prev, cur) = (prev, cur, before_prev);
    }
    prev[n]
}

fn key_position(c: char) -> Option<(usize, usize)> {
    KEY_ROWS
        .iter()
        .enumerate()
        .find_map(|(row, keys)| Some((row, keys.find(c)?)))
}

fn neighbouring_keys(a: char, b: char) -> bool {
    match (key_position(a), key_position(b)) {
        (Some((r1, c1)), Some((r2, c2))) => a != b && r1.abs_diff(r2) <= 1 && c1.abs_diff(c2) <= 1,
        _ => false,
    }
}

fn is_dropped_letter(typed: &[char], candidate: &str) -> bool {
    let candidate: Vec<char> = candidate.chars().collect();
    typed.len() >= 4
        && candidate.len() == typed.len() + 1
        && candidate.first() == typed.first()
        && candidate.last() == typed.last()
}

fn is_swap(typed: &[char], candidate: &str) -> bool {
    let candidate: Vec<char> = candidate.chars().collect();
    if typed.len() != candidate.len() {
        return false;
    }
    let Some(i) = typed.iter().zip(&candidate).position(|(a, b)| a != b) else {
        return false;
    };
    i + 1 < typed.len()
        && typed[i] == candidate[i + 1]
        && typed[i + 1] == candidate[i]
        && typed[i + 2..] == candidate[i + 2..]
}

pub fn match_case(original: &str, fixed: &str) -> String {
    if !original.starts_with(char::is_uppercase) {
        return fixed.to_string();
    }
    let mut f = fixed.chars();
    f.next()
        .map(|c| c.to_uppercase().chain(f).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speller() -> Speller {
        Speller::new(Lexicon::bundled())
    }

    #[test]
    fn handles_shift_slips_and_a_kept_e_before_an_ending() {
        let speller = speller();
        assert_eq!(speller.fix("fFeatures", None).as_deref(), Some("features"));
        assert_eq!(speller.fix("typeing", None).as_deref(), Some("typing"));
        for word in ["seeing", "agreed", "dyeing"] {
            assert_eq!(speller.fix(word, None), None, "{word}");
        }
    }

    #[test]
    fn fills_the_missing_middle_of_a_small_word() {
        let speller = speller();
        for (typed, fixed) in [("nt", "not")] {
            assert_eq!(speller.fix(typed, None).as_deref(), Some(fixed), "{typed}");
        }
        for typed in ["gt", "ad", "ok"] {
            assert_eq!(speller.fix(typed, None), None, "{typed}");
        }
    }

    #[test]
    fn fixes_known_slips_and_the_pronoun_with_case() {
        let speller = speller();
        for (typed, fixed) in [("i", "I"), ("i'm", "I'm"), ("teh", "the"), ("Teh", "The")] {
            assert_eq!(speller.fix(typed, None).as_deref(), Some(fixed), "{typed}");
        }
        assert_eq!(speller.fix("I", None), None);
    }

    #[test]
    fn fixes_one_clear_slip() {
        let speller = speller();
        for (typed, fixed) in [
            ("wrok", "work"),
            ("probelm", "problem"),
            ("ot", "to"),
            ("goood", "good"),
        ] {
            assert_eq!(speller.fix(typed, None).as_deref(), Some(fixed), "{typed}");
        }
    }

    #[test]
    fn fixes_a_doubled_letter_in_a_short_word() {
        assert_eq!(speller().fix("oon", None).as_deref(), Some("on"));
    }

    #[test]
    fn fixes_two_slips_in_a_long_word() {
        let speller = speller();
        for (typed, fixed) in [("acommodate", "accommodate"), ("neccesary", "necessary")] {
            assert_eq!(speller.fix(typed, None).as_deref(), Some(fixed), "{typed}");
        }
    }

    #[test]
    fn splits_glued_words() {
        let speller = speller();
        assert_eq!(
            speller.fix("canundertsstand", None).as_deref(),
            Some("can understand")
        );
        assert_eq!(speller.fix("ofthe", None).as_deref(), Some("of the"));
    }

    #[test]
    fn finds_words_two_edits_away_in_the_index() {
        let near = Lexicon::bundled().near("acommodate");
        assert!(near.contains(&"accommodate"), "{near:?}");
        assert!(!Lexicon::bundled().near("qqqqzzzz").contains(&"the"));
    }

    #[test]
    fn measures_edits_with_a_swap_as_one() {
        assert_eq!(distance(b"kitten", b"sitting"), 3);
        assert_eq!(distance(b"teh", b"the"), 1);
        assert_eq!(distance(b"", b"abc"), 3);
    }

    #[test]
    fn leaves_words_typed_on_purpose_alone() {
        let speller = speller();
        for word in [
            "taller", "carried", "doesn't", "NASA", "mp3", "npm", "kya", "nahi", "ami", "the",
        ] {
            assert_eq!(speller.fix(word, None), None, "{word}");
        }
    }

    #[test]
    fn knows_regular_inflections_but_not_typos_that_look_like_one() {
        let speller = speller();
        for known in ["taller", "snows", "carried", "wants"] {
            assert!(speller.knows(known), "{known}");
        }
        for typo in ["wantes", "needd"] {
            assert!(!speller.knows(typo), "{typo}");
        }
    }

    #[test]
    fn prices_a_neighbouring_key_below_a_far_one() {
        let typed: Vec<char> = "wanted".chars().collect();
        assert!(typo_cost(&typed, "wantes") < typo_cost(&typed, "wantep"));
        assert!(typo_cost(&"teh".chars().collect::<Vec<_>>(), "the") < 1.0);
    }

    #[test]
    fn generates_every_single_edit() {
        let edits = edits1("ab");
        for e in ["a", "b", "ba", "xab", "axb", "abx", "xb", "ax"] {
            assert!(edits.contains(&e.to_string()), "{e}");
        }
        assert!(!edits.contains(&"ab".to_string()));
    }
}
