use std::collections::{HashMap, HashSet};

const MAX_DIST: usize = 2;

/// SymSpell-style index: every vocab word is stored under all its deletions up to MAX_DIST.
pub struct Speller {
    vocab: HashMap<String, f64>,
    deletes: HashMap<String, Vec<String>>,
}

fn deletions(word: &str, out: &mut HashSet<String>, depth: usize) {
    if depth == 0 {
        return;
    }
    let chars: Vec<char> = word.chars().collect();
    for i in 0..chars.len() {
        let d: String = chars
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .map(|(_, c)| *c)
            .collect();
        if out.insert(d.clone()) {
            deletions(&d, out, depth - 1);
        }
    }
}

/// Optimal string alignment distance (insert, delete, substitute, adjacent swap).
fn distance(a: &str, b: &str) -> usize {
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
        let mut deletes: HashMap<String, Vec<String>> = HashMap::new();
        for w in vocab.keys() {
            let mut keys = HashSet::from([w.clone()]);
            deletions(w, &mut keys, MAX_DIST);
            for k in keys {
                deletes.entry(k).or_default().push(w.clone());
            }
        }
        Self { vocab, deletes }
    }

    /// Best correction for `word`, or None if it's already known or nothing is close.
    /// Closer words win; ties go to the word you use more.
    pub fn correct(&self, word: &str) -> Option<String> {
        let lower = word.to_lowercase();
        if self.vocab.contains_key(&lower) {
            return None;
        }
        let mut keys = HashSet::from([lower.clone()]);
        deletions(&lower, &mut keys, MAX_DIST);
        let candidates: HashSet<&String> = keys
            .iter()
            .filter_map(|k| self.deletes.get(k))
            .flatten()
            .collect();
        let best = candidates
            .into_iter()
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

fn match_case(original: &str, fixed: &str) -> String {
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
