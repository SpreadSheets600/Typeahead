//! Which words are Hinglish or Banglish (Hindi or Bengali in English letters), so they can be switched off and are not
//! scored by the English character model.

use std::{collections::HashSet, sync::OnceLock};

/// romanized.py gives every Bengali-sourced spelling in romanized_1w.txt exactly this weight.
const BENGALI_WEIGHT: &str = "3000000";

fn lines(text: &'static str) -> impl Iterator<Item = (&'static str, &'static str)> {
    text.lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(w, _)| !w.is_empty())
}

/// A word on these lists that is also an ordinary English word stays English.
type Words = HashSet<&'static str>;

fn sets() -> &'static (Words, Words, Words) {
    static SETS: OnceLock<(Words, Words, Words)> = OnceLock::new();
    SETS.get_or_init(|| {
        let english: HashSet<&str> = lines(include_str!("../assets/base_1w.txt"))
            .map(|(w, _)| w)
            .collect();
        let main = || lines(include_str!("../assets/romanized_1w.txt"));
        let hinglish = main()
            .filter(|(_, weight)| *weight != BENGALI_WEIGHT)
            .chain(lines(include_str!("../assets/rare_hinglish.txt")))
            .map(|(w, _)| w);
        let banglish = main()
            .filter(|(_, weight)| *weight == BENGALI_WEIGHT)
            .chain(lines(include_str!("../assets/banglish.txt")))
            .chain(lines(include_str!("../assets/rare_banglish.txt")))
            .map(|(w, _)| w);
        let banglish: HashSet<&str> = banglish.filter(|w| !english.contains(w)).collect();
        // A spelling both languages use counts as Banglish, so turning Hinglish off never hides it.
        let hinglish = hinglish
            .filter(|w| !english.contains(w) && !banglish.contains(w))
            .collect();
        let rare = lines(include_str!("../assets/rare_hinglish.txt"))
            .chain(lines(include_str!("../assets/rare_banglish.txt")))
            .map(|(w, _)| w)
            .collect();
        (hinglish, banglish, rare)
    })
}

pub fn is_hinglish(word: &str) -> bool {
    sets().0.contains(word.to_lowercase().as_str())
}

pub fn is_banglish(word: &str) -> bool {
    sets().1.contains(word.to_lowercase().as_str())
}

/// One of the other spellings from the datasets: known (never changed) but never a correction's target, since a typo of
/// your own would be "fixed" to some odd variant.
pub fn is_rare(word: &str) -> bool {
    sets().2.contains(word.to_lowercase().as_str())
}

pub fn is_romanized(word: &str) -> bool {
    is_hinglish(word) || is_banglish(word)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_told_apart_and_english_stays_english() {
        assert!(is_hinglish("kya") && !is_banglish("kya"));
        assert!(is_banglish("tumi") && !is_hinglish("tumi"));
        assert!(!is_romanized("the") && !is_romanized("table"));
    }
}
