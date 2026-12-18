use std::collections::HashMap;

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
];

const CLEAR_WINNER: f64 = 5.0;

pub struct Speller {
    vocab: HashMap<String, f64>,
}

pub fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

impl Speller {
    pub fn new(vocab: HashMap<String, f64>) -> Self {
        Self { vocab }
    }

    pub fn correct(&self, word: &str) -> Option<String> {
        let lower = word.to_lowercase();
        if self.vocab.contains_key(&lower) {
            return None;
        }
        let len = lower.chars().count();
        let best = self
            .vocab
            .keys()
            .filter(|c| c.chars().count().abs_diff(len) <= MAX_DIST)
            .map(|c| (distance(&lower, c), c))
            .filter(|(d, _)| *d <= MAX_DIST)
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
        self.vocab.contains_key(&word.to_lowercase())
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
        let len = lower.chars().count();
        let mut near: Vec<(&String, f64)> = self
            .vocab
            .iter()
            .filter(|(c, _)| !same_first || c.starts_with(first))
            .filter(|(c, _)| c.chars().count().abs_diff(len) <= max_dist)
            .filter(|(c, _)| (1..=max_dist).contains(&distance(&lower, c)))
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
        if lower.chars().count() < 3 || self.vocab.contains_key(&lower) {
            return None;
        }
        let first = lower.chars().next()?;
        let plain = word.chars().all(|c| c.is_lowercase() || c == '\'');
        if lower.chars().count() < 4 || !plain {
            return None;
        }
        let mut near: Vec<(&String, f64)> = self
            .vocab
            .iter()
            .filter(|(c, _)| {
                c.starts_with(first) && c.chars().count().abs_diff(lower.chars().count()) <= 1
            })
            .filter(|(c, _)| distance(&lower, c) == 1)
            .map(|(c, w)| (c, *w))
            .collect();
        near.sort_by(|a, b| b.1.total_cmp(&a.1));
        let (best, weight) = *near.first()?;
        let clear = near
            .get(1)
            .is_none_or(|(_, next)| weight >= CLEAR_WINNER * next);
        clear.then(|| best.clone())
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
}
