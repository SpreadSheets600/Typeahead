use std::{collections::HashMap, sync::OnceLock};

const MAX_DIST: usize = 2;

const TYPOS: &[(&str, &str)] = &[
    ("i", "I"),
    ("im", "I'm"),
    ("ive", "I've"),
    ("i'm", "I'm"),
    ("i'll", "I'll"),
    ("i'd", "I'd"),
    ("i've", "I've"),
    ("cna", "can"),
    ("teh", "the"),
    ("hte", "the"),
    ("adn", "and"),
    ("nad", "and"),
    ("taht", "that"),
    ("thier", "their"),
    ("wich", "which"),
    ("waht", "what"),
    ("yuo", "you"),
    ("jsut", "just"),
    ("becuase", "because"),
    ("beacuse", "because"),
    ("recieve", "receive"),
    ("definately", "definitely"),
    ("seperate", "separate"),
    ("occured", "occurred"),
    ("untill", "until"),
    ("wierd", "weird"),
    ("alot", "a lot"),
    ("dont", "don't"),
    ("doesnt", "doesn't"),
    ("didnt", "didn't"),
    ("cant", "can't"),
    ("isnt", "isn't"),
    ("wasnt", "wasn't"),
    ("arent", "aren't"),
    ("couldnt", "couldn't"),
    ("wouldnt", "wouldn't"),
    ("shouldnt", "shouldn't"),
    ("havent", "haven't"),
    ("hasnt", "hasn't"),
    ("youre", "you're"),
    ("theyre", "they're"),
    ("thats", "that's"),
    ("weve", "we've"),
    ("youve", "you've"),
    ("theyve", "they've"),
    ("wouldve", "would've"),
    ("couldve", "could've"),
    ("shouldve", "should've"),
    ("whats", "what's"),
    ("theres", "there's"),
    ("heres", "here's"),
    ("ofcourse", "of course"),
    ("infact", "in fact"),
    ("atleast", "at least"),
    ("tehy", "they"),
    ("tommorow", "tomorrow"),
    ("tomorow", "tomorrow"),
    ("tommorrow", "tomorrow"),
    ("goverment", "government"),
    ("enviroment", "environment"),
    ("accomodate", "accommodate"),
    ("neccessary", "necessary"),
    ("necesary", "necessary"),
    ("freind", "friend"),
    ("truely", "truly"),
    ("adress", "address"),
    ("begining", "beginning"),
    ("beleive", "believe"),
    ("buisness", "business"),
    ("comming", "coming"),
    ("diffrent", "different"),
    ("intresting", "interesting"),
    ("libary", "library"),
    ("occassion", "occasion"),
    ("realy", "really"),
    ("sucess", "success"),
    ("suprise", "surprise"),
    ("writting", "writing"),
    ("thankyou", "thank you"),
    ("aswell", "as well"),
    ("incase", "in case"),
    ("eachother", "each other"),
    ("everytime", "every time"),
    ("noone", "no one"),
    ("alittle", "a little"),
    ("inspite", "in spite"),
    ("wont", "won't"),
    ("hadnt", "hadn't"),
    ("mustnt", "mustn't"),
    ("lets", "let's"),
    ("whos", "who's"),
    ("hows", "how's"),
    ("recomend", "recommend"),
    ("reccomend", "recommend"),
    ("embarass", "embarrass"),
    ("existance", "existence"),
    ("independant", "independent"),
    ("knowlege", "knowledge"),
    ("occurence", "occurrence"),
    ("persistant", "persistent"),
    ("priviledge", "privilege"),
    ("refered", "referred"),
    ("relevent", "relevant"),
    ("restaraunt", "restaurant"),
    ("tomatos", "tomatoes"),
    ("wether", "whether"),
    ("acheive", "achieve"),
    ("calender", "calendar"),
    ("collegue", "colleague"),
    ("concious", "conscious"),
    ("dissapear", "disappear"),
    ("foriegn", "foreign"),
    ("gaurd", "guard"),
    ("harrass", "harass"),
    ("immediatly", "immediately"),
    ("noticable", "noticeable"),
    ("paralel", "parallel"),
    ("posession", "possession"),
    ("publically", "publicly"),
    ("sieze", "seize"),
    ("threshhold", "threshold"),
];

/// Two-letter words that a swap of letters ("ot", "ti") turns back into: short enough that only
/// these very common words are safe to restore.
const SMALL_WORDS: &[&str] = &[
    "to", "it", "in", "of", "is", "an", "at", "my", "on", "or", "so", "we", "he", "be", "by", "do",
    "go", "if", "me", "no", "up", "us", "as", "am",
];

const CLEAR_WINNER: f64 = 5.0;

/// How many nats of likelihood one whole edit is worth when weighing candidates.
pub const COST_WEIGHT: f32 = 1.5;

pub struct Speller {
    vocab: HashMap<String, f64>,
}

/// Longest word compared in a vocabulary scan; longer ones are never a typo fix.
const MAX_CHARS: usize = 32;

pub fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut rows = vec![0; 3 * (b.len() + 1)];
    osa(&a, &b, &mut rows)
}

/// `Some(distance)` when `candidate` is within `max` edits of `typed`, using no heap memory.
fn within(typed: &[char], candidate: &str, max: usize) -> Option<usize> {
    let mut buf = ['\0'; MAX_CHARS];
    let mut n = 0;
    for c in candidate.chars() {
        *buf.get_mut(n)? = c;
        n += 1;
    }
    if typed.len().abs_diff(n) > max || typed.len() > MAX_CHARS {
        return None;
    }
    let mut rows = [0; 3 * (MAX_CHARS + 1)];
    let d = osa(typed, &buf[..n], &mut rows);
    (d <= max).then_some(d)
}

/// Edit distance counting a swap of two neighbouring letters as one edit. `rows` is scratch
/// space of at least `3 * (b.len() + 1)` cells.
fn osa(a: &[char], b: &[char], rows: &mut [usize]) -> usize {
    let w = b.len() + 1;
    let (mut before_prev, rest) = rows[..3 * w].split_at_mut(w);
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
pub fn typo_cost(typed: &[char], candidate: &str) -> f32 {
    const FIRST_LETTER: f32 = 0.8;
    let mut buf = ['\0'; MAX_CHARS];
    let mut n = 0;
    for c in candidate.chars() {
        let Some(slot) = buf.get_mut(n) else {
            return f32::INFINITY;
        };
        *slot = c;
        n += 1;
    }
    if typed.len() > MAX_CHARS {
        return f32::INFINITY;
    }
    let b = &buf[..n];
    let w = n + 1;
    let mut rows = [0.0f32; 3 * (MAX_CHARS + 1)];
    let (mut before_prev, rest) = rows[..3 * w].split_at_mut(w);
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
            let skipped = if i > 1 && typed[i - 1] == typed[i - 2] {
                0.7
            } else {
                1.0
            };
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

const KEY_ROWS: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];

fn key_position(c: char) -> Option<(i32, i32)> {
    KEY_ROWS
        .iter()
        .enumerate()
        .find_map(|(row, keys)| keys.find(c).map(|col| (row as i32, col as i32)))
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

impl Speller {
    pub fn new(vocab: HashMap<String, f64>) -> Self {
        Self { vocab }
    }

    /// `vocab` plus a bundled list of common English words the language model never saw, so
    /// valid words like "taller" are not mistaken for typos.
    pub fn bundled(mut vocab: HashMap<String, f64>) -> Self {
        static EXTRA: OnceLock<Vec<(&'static str, f64)>> = OnceLock::new();
        let extra = EXTRA.get_or_init(|| {
            include_str!("../assets/words_extra.txt")
                .lines()
                .filter_map(|l| {
                    let (word, count) = l.split_once('\t')?;
                    Some((word, count.parse().ok()?))
                })
                .collect()
        });
        for (word, count) in extra {
            vocab.entry((*word).to_string()).or_insert(*count);
        }
        Self::new(vocab)
    }

    pub fn correct(&self, word: &str) -> Option<String> {
        let lower = word.to_lowercase();
        if self.knows(&lower) {
            return None;
        }
        let typed: Vec<char> = lower.chars().collect();
        let best = self
            .vocab
            .keys()
            .filter_map(|c| Some((within(&typed, c, MAX_DIST)?, c)))
            .min_by(|(da, a), (db, b)| {
                da.cmp(db)
                    .then_with(|| self.vocab[*b].total_cmp(&self.vocab[*a]))
                    .then_with(|| a.cmp(b))
            })?;
        Some(match_case(word, best.1))
    }
}

impl Speller {
    pub fn knows(&self, word: &str) -> bool {
        let lower = word.to_lowercase();
        self.vocab.contains_key(&lower) || self.has_known_stem(&lower)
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
        let known = |stem: &str| stem.chars().count() >= 4 && self.vocab.contains_key(stem);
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

    pub fn candidates(&self, word: &str, max_dist: usize, limit: usize) -> Vec<String> {
        self.near(word, max_dist, limit, true)
    }

    pub fn candidates_any_start(&self, word: &str, max_dist: usize, limit: usize) -> Vec<String> {
        self.near(word, max_dist, limit, false)
    }

    fn near(&self, word: &str, max_dist: usize, limit: usize, same_first: bool) -> Vec<String> {
        let lower = word.to_lowercase();
        let Some(first) = lower.chars().next() else {
            return Vec::new();
        };
        let typed: Vec<char> = lower.chars().collect();
        let mut near: Vec<(&String, f64)> = self
            .vocab
            .iter()
            .filter(|(c, _)| !same_first || c.starts_with(first))
            .filter(|(c, _)| within(&typed, c, max_dist).is_some_and(|d| d >= 1))
            .map(|(c, w)| (c, *w))
            .collect();
        near.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        near.into_iter()
            .take(limit)
            .map(|(c, _)| c.clone())
            .collect()
    }

    pub fn slip(&self, word: &str) -> Option<String> {
        let lower = word.to_lowercase();
        let (_, fix) = TYPOS.iter().find(|(typo, _)| *typo == lower)?;
        let fixed = match_case(word, fix);
        (fixed != word).then_some(fixed)
    }

    pub fn squeeze(&self, word: &str) -> Option<String> {
        let lower = word.to_lowercase();
        if self.vocab.contains_key(&lower) || !lower.chars().all(char::is_alphabetic) {
            return None;
        }
        [2usize, 1].into_iter().find_map(|keep| {
            let mut out = String::new();
            let (mut prev, mut run) = (None, 0);
            for c in lower.chars() {
                run = if prev == Some(c) { run + 1 } else { 1 };
                prev = Some(c);
                if run <= keep || run == 2 {
                    out.push(c);
                }
            }
            (out != lower && self.vocab.contains_key(&out)).then(|| match_case(word, &out))
        })
    }

    pub fn correct_confident(&self, word: &str) -> Option<String> {
        let lower = word.to_lowercase();

        if TYPOS.iter().any(|(typo, _)| *typo == lower) {
            return self.slip(word);
        }
        // Contractions and possessives are valid as typed: "doesn't" is one edit from "doesnt".
        let plain = word.chars().all(char::is_lowercase);
        let typed: Vec<char> = lower.chars().collect();
        if !plain {
            return None;
        }
        if typed.len() == 2 {
            // Junk like "ot" and "ti" sits in the word list, so a known word only counts as
            // typed on purpose when the swapped word is far more common.
            let own = self.vocab.get(&lower).copied().unwrap_or(0.0);
            return SMALL_WORDS
                .iter()
                .find(|w| {
                    is_swap(&typed, w)
                        && self.vocab.get(**w).is_some_and(|best| *best >= 100.0 * own)
                })
                .map(|w| (*w).to_string());
        }
        if typed.len() < 3 || self.knows(&lower) {
            return None;
        }
        let mut near: Vec<(&String, f32, bool)> = self
            .vocab
            .iter()
            .filter(|(c, _)| within(&typed, c, 1) == Some(1))
            .map(|(c, w)| {
                let score = w.ln() as f32 - COST_WEIGHT * typo_cost(&typed, c);
                (c, score, is_swap(&typed, c))
            })
            .collect();
        near.sort_by(|a, b| b.1.total_cmp(&a.1));
        let &(best, score, swap) = near.first()?;
        // A short word is only fixed when two letters were swapped ("teh", "adn"), and only if
        // nothing more likely is one edit away ("ort" is more likely "or" than "rot").
        let allowed = typed.len() > 3 || swap;
        let clear = near
            .get(1)
            .is_none_or(|(_, next, _)| score - next >= CLEAR_WINNER.ln() as f32);
        (allowed && clear && self.first_letter_plausible(typed[0], best, swap))
            .then(|| best.clone())
    }

    /// A wrong first letter is rare, so it only counts as a slip when it is a neighbouring key
    /// or the first two letters were swapped.
    fn first_letter_plausible(&self, typed_first: char, candidate: &str, swap: bool) -> bool {
        let Some(first) = candidate.chars().next() else {
            return false;
        };
        swap || first == typed_first || neighbouring_keys(first, typed_first)
    }

    /// Two real words run together ("thankyou"), for words with no other explanation.
    pub fn split(&self, word: &str) -> Option<String> {
        let lower = word.to_lowercase();
        let chars: Vec<char> = lower.chars().collect();
        if chars.len() < 5
            || chars.len() > MAX_CHARS
            || !chars.iter().all(|c| c.is_alphabetic())
            || self.vocab.contains_key(&lower)
        {
            return None;
        }
        let best = (2..=chars.len() - 2)
            .filter_map(|at| {
                let (left, right): (String, String) =
                    (chars[..at].iter().collect(), chars[at..].iter().collect());
                let (wl, wr) = (self.vocab.get(&left)?, self.vocab.get(&right)?);
                (left.len().max(right.len()) >= 3).then_some((wl.ln() + wr.ln(), left, right))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))?;
        Some(match_case(word, &format!("{} {}", best.1, best.2)))
    }
}

pub fn match_case(original: &str, fixed: &str) -> String {
    let mut chars = original.chars();
    let first_upper = chars.next().is_some_and(char::is_uppercase);
    if !first_upper {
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

    #[test]
    fn capitalises_the_pronoun_and_its_contractions() {
        let speller = Speller::new(HashMap::new());
        for (typed, fixed) in [
            ("i", "I"),
            ("i'm", "I'm"),
            ("i'll", "I'll"),
            ("i've", "I've"),
        ] {
            assert_eq!(speller.slip(typed).as_deref(), Some(fixed));
        }
        assert_eq!(speller.slip("I"), None);
    }

    fn speller() -> Speller {
        Speller::new(
            [
                ("the", 1000.0),
                ("and", 900.0),
                ("can", 500.0),
                ("thank", 100.0),
                ("you", 800.0),
                ("lot", 50.0),
                ("that", 700.0),
            ]
            .into_iter()
            .map(|(w, n)| (w.to_string(), n))
            .collect(),
        )
    }

    #[test]
    fn measures_edits_with_a_swap_as_one() {
        assert_eq!(distance("kitten", "sitting"), 3);
        assert_eq!(distance("teh", "the"), 1);
        assert_eq!(distance("", "abc"), 3);
        assert_eq!(distance("same", "same"), 0);
    }

    #[test]
    fn fixes_swaps_in_short_words_and_neighbouring_first_keys() {
        let speller = speller();
        for (typed, fixed) in [
            ("teh", "the"),
            ("adn", "and"),
            ("hte", "the"),
            ("rhat", "that"),
        ] {
            assert_eq!(
                speller.correct_confident(typed).as_deref(),
                Some(fixed),
                "{typed}"
            );
        }
        assert_eq!(speller.correct_confident("xhat"), None);
        assert_eq!(speller.correct_confident("tha"), None);
    }

    #[test]
    fn splits_two_words_run_together() {
        let speller = speller();
        assert_eq!(speller.split("thankyou").as_deref(), Some("thank you"));
        assert_eq!(speller.split("Thankyou").as_deref(), Some("Thank you"));
        assert_eq!(speller.split("thank"), None);
    }

    #[test]
    fn knows_regular_inflections_but_not_typos_that_look_like_one() {
        let vocab = [
            ("tall", 1.0),
            ("snow", 1.0),
            ("run", 1.0),
            ("carry", 1.0),
            ("want", 1.0),
            ("work", 1.0),
            ("need", 1.0),
        ];
        let speller = Speller::new(vocab.into_iter().map(|(w, n)| (w.to_string(), n)).collect());
        for known in ["taller", "snows", "carried", "wants"] {
            assert!(speller.knows(known), "{known}");
        }
        for typo in ["wantes", "needd", "woked"] {
            assert!(!speller.knows(typo), "{typo}");
        }
    }

    #[test]
    fn prices_a_neighbouring_key_below_a_far_one() {
        let typed: Vec<char> = "wanted".chars().collect();
        let near = typo_cost(&typed, "wantes");
        let far = typo_cost(&typed, "wantep");
        assert!(near < far, "{near} {far}");
        let swap = typo_cost(&"teh".chars().collect::<Vec<_>>(), "the");
        assert!(swap < 1.0);
    }

    #[test]
    fn leaves_apostrophe_words_alone() {
        let speller = Speller::new(
            [("doesnt", 5.0), ("does", 9.0)]
                .into_iter()
                .map(|(w, n)| (w.to_string(), n))
                .collect(),
        );
        assert_eq!(speller.correct_confident("doesn't"), None);
    }
}
