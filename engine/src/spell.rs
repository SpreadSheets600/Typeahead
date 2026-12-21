//! Fixes a finished word only when one fix is clearly the most likely: a known slip, a run of
//! repeated letters, or the one-edit neighbour that best explains the typo (noisy channel: how
//! common the word is, minus how unlikely the slip is on a QWERTY keyboard).
use crate::lexicon::Lexicon;

/// Known misspellings, `typed<TAB>meant`: also the only way short words like "teh" are fixed.
const SLIPS: &str = include_str!("../assets/slips.txt");

/// Two-letter words that a swap of letters ("ot", "ti") turns back into: short enough that only
/// these very common words are safe to restore.
const SMALL_WORDS: &[&str] = &[
    "to", "it", "in", "of", "is", "an", "at", "my", "on", "or", "so", "we", "he", "be", "by", "do",
    "go", "if", "me", "no", "up", "us", "as", "am",
];

/// Command words typed outside a terminal, which must never be "fixed".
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

/// How many times likelier the best fix must be than the runner-up.
const CLEAR_WINNER: f32 = 5.0;

/// How many nats of likelihood one whole edit is worth when weighing candidates.
const COST_WEIGHT: f32 = 1.5;

/// Shortest word that may be fixed two edits away.
const MIN_TWO_EDITS: usize = 5;

/// Longest word considered; longer ones are never a typo fix.
const MAX_CHARS: usize = 32;

const KEY_ROWS: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];

pub struct Speller {
    lexicon: Lexicon,
}

/// Scores candidate words in their sentence, higher fitting better, or `None` when it cannot.
pub type Rescore<'a> = &'a mut dyn FnMut(&[&str]) -> Option<Vec<f32>>;

/// Candidates, best by frequency first, that the sentence model re-ranks.
const RESCORED: usize = 6;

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

    /// The fix for a finished word, or `None` to leave it as typed. `prev` is the lowercase
    /// word before it in the same sentence, when there is one, to rank fixes by context.
    pub fn fix(&self, word: &str, prev: Option<&str>) -> Option<String> {
        self.fix_in(word, prev, None)
    }

    /// `fix`, with the closest candidates re-ranked by how well they fit the sentence.
    pub fn fix_in(
        &self,
        word: &str,
        prev: Option<&str>,
        rescore: Option<Rescore>,
    ) -> Option<String> {
        if let Some(meant) = slip(word) {
            return Some(meant);
        }
        // Capitals, digits and apostrophes mean it was typed on purpose: "NASA", "mp3", "doesn't".
        if !word.bytes().all(|b| b.is_ascii_lowercase()) || COMMANDS.contains(&word) {
            return None;
        }
        if word.len() == 2 {
            return self.small_swap(word);
        }
        if word.len() < 3 || word.len() > MAX_CHARS || self.knows(word) {
            return None;
        }
        self.squeeze(word, 3)
            .or_else(|| self.nearest(word, prev, rescore))
            // Last, a doubled letter in a short word: "oon" for "on".
            .or_else(|| (word.len() <= 4).then(|| self.squeeze(word, 2)).flatten())
    }

    /// A known English or romanized word, or a regular inflection of an English one.
    pub fn knows(&self, word: &str) -> bool {
        self.count(word).is_some() || self.has_known_stem(word)
    }

    fn count(&self, word: &str) -> Option<u64> {
        self.lexicon
            .english(word)
            .or_else(|| self.lexicon.romanized(word))
    }

    /// Junk like "ot" and "ti" sits in the word list, so a two-letter word only counts as typed
    /// on purpose unless the swapped word is far more common.
    fn small_swap(&self, word: &str) -> Option<String> {
        let own = self.count(word).unwrap_or(0);
        let swapped: String = word.chars().rev().collect();
        let common = self
            .lexicon
            .english(&swapped)
            .is_some_and(|n| n >= own.saturating_mul(100));
        (SMALL_WORDS.contains(&swapped.as_str()) && common).then_some(swapped)
    }

    /// True for a regular inflection of a known word: "taller", "snows", "running", "carried".
    fn has_known_stem(&self, word: &str) -> bool {
        // (ending, text put back on the stem, what the stem must end with)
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
        // Short stems collide with typos: "woked" is not "wok" + "ed".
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
            known(&format!("{stem}{restore}")) || doubled.is_some_and(known)
        })
    }

    /// Letters held down too long: "sooo" becomes "so", "goood" becomes "good". Only when a
    /// letter repeats `run` times or more.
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

    /// The English word within two edits that best explains `word`, if it clearly beats every
    /// other. Romanized words one edit away compete too, so an ambiguous slip is left alone, but
    /// never win: a typo is never turned into a Hindi or Bengali word.
    fn nearest(&self, word: &str, prev: Option<&str>, rescore: Option<Rescore>) -> Option<String> {
        let typed: Vec<char> = word.chars().collect();
        let candidate = |c: String, count: u64, english: bool| Candidate {
            score: self.lexicon.probability(&c, count, prev).ln() as f32
                - COST_WEIGHT * typo_cost(&typed, &c),
            swap: is_swap(&typed, &c),
            english,
            word: c,
        };
        // One edit is far likelier than two, so two-edit words are only tried when nothing is
        // one edit away, and only in longer words: in short ones they reach too many words.
        let near_words = self.lexicon.near(word);
        let within = |reach: usize| {
            near_words
                .iter()
                .filter(move |c| distance(word.as_bytes(), c.as_bytes()) == reach)
                .filter_map(|c| Some(candidate(c.to_string(), self.lexicon.english(c)?, true)))
                .collect::<Vec<_>>()
        };
        let mut english = within(1);
        if english.is_empty() && typed.len() >= MIN_TWO_EDITS {
            english = within(2);
        }
        let romanized = edits1(word)
            .into_iter()
            .filter_map(|c| Some((self.lexicon.romanized(&c)?, c)))
            .map(|(count, c)| candidate(c, count, false));
        let mut near: Vec<Candidate> = english.into_iter().chain(romanized).collect();
        near.sort_by(|a, b| b.score.total_cmp(&a.score));
        // The sentence model only knows English, so with a Hindi or Bengali word in the running
        // the frequency ranking stands.
        if let Some(rescore) = rescore
            && near.len() > 1
            && near.iter().take(RESCORED).all(|c| c.english)
        {
            near.truncate(RESCORED);
            let words: Vec<&str> = near.iter().map(|c| c.word.as_str()).collect();
            if let Some(fit) = rescore(&words) {
                for (c, fit) in near.iter_mut().zip(fit) {
                    c.score = fit - COST_WEIGHT * typo_cost(&typed, &c.word);
                }
                near.sort_by(|a, b| b.score.total_cmp(&a.score));
            }
        }
        let best = near.first()?;
        // A short word is only fixed when two letters were swapped ("hte") or the word before
        // backs the fix ("to hbe"), and only if nothing more likely is one edit away ("ort" is
        // more likely "or" than "rot").
        let backed = prev.is_some_and(|p| self.lexicon.follows(p, &best.word));
        let allowed = typed.len() > 3 || best.swap || backed;
        let clear = near
            .get(1)
            .is_none_or(|next| best.score - next.score >= CLEAR_WINNER.ln());
        (best.english && allowed && clear && first_letter_plausible(&typed, best))
            .then(|| best.word.clone())
    }
}

impl Speller {
    /// English words one cheap slip from a known `word`: two letters swapped, or one letter
    /// after the first for a neighbouring key. The candidates for a real word typed by mistake
    /// ("three", "form"). British and American spellings ("practise", "realize") are both right,
    /// so neither is offered for the other.
    pub fn slips_of(&self, word: &str) -> Vec<String> {
        let typed: Vec<char> = word.chars().collect();
        edits1(word)
            .into_iter()
            .filter(|c| self.lexicon.english(c).is_some())
            .filter(|c| is_swap(&typed, c) || is_neighbour_swap(&typed, c))
            .filter(|c| !is_spelling_variant(&typed, c))
            .collect()
    }
}

/// True when `candidate` is `typed` with one letter replaced by a neighbouring key.
fn is_neighbour_swap(typed: &[char], candidate: &str) -> bool {
    let candidate: Vec<char> = candidate.chars().collect();
    let differ: Vec<(char, char)> = typed
        .iter()
        .zip(&candidate)
        .filter(|(a, b)| a != b)
        .map(|(a, b)| (*a, *b))
        .collect();
    typed.len() == candidate.len()
        && typed.first() == candidate.first()
        && differ.len() == 1
        && neighbouring_keys(differ[0].0, differ[0].1)
}

/// True when the words differ only by s for c or z, as British and American spellings do.
fn is_spelling_variant(typed: &[char], candidate: &str) -> bool {
    let candidate: Vec<char> = candidate.chars().collect();
    typed.len() == candidate.len()
        && typed.iter().zip(&candidate).all(|(a, b)| {
            a == b || matches!((a, b), ('s', 'c') | ('c', 's') | ('s', 'z') | ('z', 's'))
        })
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

/// A wrong first letter is rare, so it only counts as a slip when it is a neighbouring key or
/// the first two letters were swapped.
fn first_letter_plausible(typed: &[char], best: &Candidate) -> bool {
    let first = best.word.chars().next();
    best.swap
        || first == typed.first().copied()
        || first.is_some_and(|f| neighbouring_keys(f, typed[0]))
}

/// Every lowercase ASCII string one delete, swap, replacement or insertion away from `word`,
/// for the romanized words, which are not in the SymSpell index.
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

/// Edit distance counting a swap of two neighbouring letters as one edit.
fn distance(a: &[u8], b: &[u8]) -> usize {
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

/// How unlikely a slip is, in whole edits: a neighbouring key, a swap or a doubled letter is
/// cheaper than a random edit, and a wrong first letter costs extra because it is rare.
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

/// True when `candidate` is `typed` with two neighbouring letters exchanged.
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

/// `fixed` with the first letter capitalised when `original`'s was.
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
