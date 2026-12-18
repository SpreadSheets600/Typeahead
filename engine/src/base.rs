use std::collections::{HashMap, HashSet};

use crate::model::Model;

/// Words kept from the frequency list. The list's typos start around rank 19k ("teh"), so stay below that.
const VOCAB: usize = 18_000;
const NEXT_PER_WORD: usize = 3;
/// Each context starts with this much evidence: roughly 30 recent sightings of your own overrule it (tuned on held-out notes).
const EVIDENCE: f64 = 30.0;

fn parse(text: &str, cols: usize) -> impl Iterator<Item = (Vec<&str>, f64)> {
    text.lines().filter_map(move |line| {
        let (words, count) = line.rsplit_once('\t')?;
        let words: Vec<&str> = words.split(' ').collect();
        let all_alpha = words
            .iter()
            .all(|w| !w.is_empty() && w.chars().all(char::is_alphabetic));
        (words.len() == cols && all_alpha).then(|| Some((words, count.trim().parse().ok()?)))?
    })
}

/// Seeds a model with the generic English bundled into the binary (the 18k most common words and their likeliest followers),
/// plus chat slang and the Hinglish and Banglish people type in English letters.
pub fn seed_bundled(model: &mut Model) {
    // These go first and sit on top of the English cut, so they never push English words out.
    let extra = format!(
        "{}{}{}{}{}",
        include_str!("../assets/slang.txt"),
        include_str!("../assets/banglish.txt"),
        include_str!("../assets/romanized_1w.txt"),
        // Every other spelling the datasets hold, at a weight far below English, so they are known and can be suggested.
        include_str!("../assets/rare_hinglish.txt"),
        include_str!("../assets/rare_banglish.txt")
    );
    let pairs = format!(
        "{}{}",
        include_str!("../assets/base_2w.txt"),
        include_str!("../assets/romanized_2w.txt")
    );
    seed_with(model, &extra, include_str!("../assets/base_1w.txt"), &pairs);
}

/// Seeds a model with generic English from word-count lists ("word\tcount" and "w1 w2\tcount", most frequent first).
/// Your own typing outweighs it quickly, but it fills in everything you haven't typed yet. Re-seeding replaces it.
pub fn seed(model: &mut Model, unigrams: &str, bigrams: &str) {
    seed_with(model, "", unigrams, bigrams);
}

/// `extra` words are all kept; `unigrams` is cut to the VOCAB most frequent. A word in both counts once, the first time.
fn seed_with(model: &mut Model, extra: &str, unigrams: &str, bigrams: &str) {
    model.clear_base();
    let mut listed = HashSet::new();
    let words: Vec<(String, f64)> = parse(extra, 1)
        .chain(parse(unigrams, 1).take(VOCAB))
        .map(|(w, c)| (w[0].to_lowercase(), c))
        .filter(|(w, _)| listed.insert(w.clone()))
        .collect();
    let total: f64 = words.iter().map(|(_, c)| c).sum();
    for (w, c) in &words {
        model.add_base("", w, EVIDENCE * c / total);
    }

    let vocab: HashSet<&str> = words.iter().map(|(w, _)| w.as_str()).collect();
    let mut nexts: HashMap<String, Vec<(String, f64)>> = HashMap::new();
    for (pair, c) in parse(bigrams, 2) {
        let (a, b) = (pair[0].to_lowercase(), pair[1].to_lowercase());
        if vocab.contains(a.as_str()) && vocab.contains(b.as_str()) {
            nexts.entry(a).or_default().push((b, c));
        }
    }
    for (a, mut list) in nexts {
        list.sort_by(|x, y| y.1.total_cmp(&x.1));
        list.truncate(NEXT_PER_WORD);
        let sum: f64 = list.iter().map(|(_, c)| c).sum();
        for (b, c) in list {
            model.add_base(&a, &b, EVIDENCE * c / sum);
        }
    }
}
