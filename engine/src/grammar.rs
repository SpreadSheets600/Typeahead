use crate::{Lexicon, spell::match_case};

const MAX_ROMANIZED: f32 = 0.25;

const REPEATS_OK: &[&str] = &["that", "had", "very", "so", "no", "ha", "bye"];

const MODALS: &[&str] = &["could", "should", "would", "must", "might"];

const CONSONANT_SOUND: &[&str] = &[
    "uni", "use", "usu", "usa", "ura", "ure", "uti", "eu", "one", "once", "ewe", "ubiq",
];

const AGREEMENT: &[(&[&str], &str, &str)] = &[
    (&["he", "she", "it"], "have", "has"),
    (&["he", "she", "it"], "are", "is"),
    (&["he", "she", "it"], "do", "does"),
    (&["he", "she", "it"], "don't", "doesn't"),
    (&["i"], "is", "am"),
    (&["i"], "are", "am"),
    (&["i"], "has", "have"),
    (&["i"], "does", "do"),
    (&["i"], "doesn't", "don't"),
    (&["these", "those"], "is", "are"),
    (&["these", "those"], "was", "were"),
    (&["these", "those"], "has", "have"),
    (&["these", "those"], "doesn't", "don't"),
    (&["this"], "are", "is"),
    (&["you", "we", "they"], "is", "are"),
    (&["you", "we", "they"], "was", "were"),
    (&["you", "we", "they"], "has", "have"),
    (&["you", "we", "they"], "does", "do"),
    (&["you", "we", "they"], "doesn't", "don't"),
];

struct Verb {
    base: &'static str,
    present: &'static str,
    past: &'static str,
    done: &'static str,
}

const fn verb(
    base: &'static str,
    present: &'static str,
    past: &'static str,
    done: &'static str,
) -> Verb {
    Verb {
        base,
        present,
        past,
        done,
    }
}

const VERBS: &[Verb] = &[
    verb("go", "goes", "went", "gone"),
    verb("come", "comes", "came", "come"),
    verb("see", "sees", "saw", "seen"),
    verb("eat", "eats", "ate", "eaten"),
    verb("take", "takes", "took", "taken"),
    verb("give", "gives", "gave", "given"),
    verb("write", "writes", "wrote", "written"),
    verb("speak", "speaks", "spoke", "spoken"),
    verb("know", "knows", "knew", "known"),
    verb("begin", "begins", "began", "begun"),
    verb("drive", "drives", "drove", "driven"),
    verb("break", "breaks", "broke", "broken"),
    verb("choose", "chooses", "chose", "chosen"),
    verb("run", "runs", "ran", "run"),
    verb("do", "does", "did", "done"),
    verb("have", "has", "had", "had"),
    verb("get", "gets", "got", "got"),
    verb("buy", "buys", "bought", "bought"),
    verb("bring", "brings", "brought", "brought"),
    verb("think", "thinks", "thought", "thought"),
    verb("tell", "tells", "told", "told"),
    verb("say", "says", "said", "said"),
    verb("make", "makes", "made", "made"),
    verb("understand", "understands", "understood", "understood"),
    verb("lose", "loses", "lost", "lost"),
    verb("meet", "meets", "met", "met"),
    verb("want", "wants", "wanted", "wanted"),
    verb("need", "needs", "needed", "needed"),
    verb("look", "looks", "looked", "looked"),
    verb("work", "works", "worked", "worked"),
    verb("seem", "seems", "seemed", "seemed"),
    verb("play", "plays", "played", "played"),
    verb("ask", "asks", "asked", "asked"),
    verb("live", "lives", "lived", "lived"),
    verb("love", "loves", "loved", "loved"),
    verb("try", "tries", "tried", "tried"),
    verb("call", "calls", "called", "called"),
    verb("start", "starts", "started", "started"),
    verb("talk", "talks", "talked", "talked"),
];

const PLURAL_COUNTS: &[&str] = &[
    "many", "several", "few", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    "ten",
];

const PLAIN_COMPARATIVES: &[&str] = &["better", "worse", "easier", "faster", "cheaper", "quicker"];

const BEFORE_MORE: &[&str] = &[
    "is", "are", "was", "were", "be", "it's", "much", "even", "way", "get", "gets", "got", "feels",
    "works", "looks",
];

const CLAUSE_OPENERS: &[&str] = &[
    "and", "but", "so", "because", "that", "when", "if", "then", "while", "since", "though",
];

const PRONOUNS: &[&str] = &["i", "you", "we", "they", "he", "she", "it"];

const QUESTION_WORDS: &[&str] = &["what", "when", "where", "why", "how", "who"];

const SILENT_H: &[&str] = &["hour", "honest", "honor", "honour", "heir"];

#[derive(Debug, PartialEq)]
pub struct Fix {
    pub start: usize,
    pub end: usize,
    pub replacement: String,
    pub message: String,
}

pub struct Grammar {
    lexicon: Lexicon,
}

impl Default for Grammar {
    fn default() -> Self {
        Self {
            lexicon: Lexicon::bundled(),
        }
    }
}

impl Grammar {
    pub fn check(&mut self, sentence: &str) -> Vec<Fix> {
        if !self.mostly_english(sentence) {
            return Vec::new();
        }
        let words = spans(sentence);
        let mut fixes = Vec::new();
        for (i, &(start, end)) in words.iter().enumerate() {
            let word = &sentence[start..end];
            let lower = word.to_lowercase();
            let prev = i
                .checked_sub(1)
                .map(|p| (words[p], &sentence[words[p].0..words[p].1]));
            let next = words.get(i + 1).map(|&(s, e)| &sentence[s..e]);

            if let Some(((_, prev_end), prev)) = prev
                && prev.eq_ignore_ascii_case(word)
                && sentence[prev_end..start].trim().is_empty()
                && !REPEATS_OK.contains(&lower.as_str())
            {
                fixes.push(Fix {
                    start: prev_end,
                    end,
                    replacement: String::new(),
                    message: format!("\"{word}\" is repeated"),
                });
                continue;
            }
            let after_modal =
                prev.is_some_and(|(_, p)| MODALS.contains(&p.to_lowercase().as_str()));
            if lower == "of" && after_modal {
                fixes.push(Fix {
                    start,
                    end,
                    replacement: match_case(word, "have"),
                    message: "\"could of\" is \"could have\"".into(),
                });
                continue;
            }

            if let Some(((prev_start, _), subject)) = prev
                && let Some(verb) = agreeing(&subject.to_lowercase(), &lower)
                && !next.is_some_and(|next| next.eq_ignore_ascii_case("be"))
                && opens_clause(sentence, &words, i - 1, prev_start)
            {
                fixes.push(Fix {
                    start,
                    end,
                    replacement: match_case(word, verb),
                    message: format!("\"{subject} {word}\" is \"{subject} {verb}\""),
                });
                continue;
            }

            if let Some(right) = verb_form(sentence, &words, i) {
                fixes.push(Fix {
                    start,
                    end,
                    replacement: match_case(word, right),
                    message: format!("\"{word}\" is \"{right}\" here"),
                });
                continue;
            }
            if lower == "more"
                && let Some(next) = next
                && PLAIN_COMPARATIVES.contains(&next.to_lowercase().as_str())
                && prev.is_some_and(|(_, p)| BEFORE_MORE.contains(&p.to_lowercase().as_str()))
            {
                fixes.push(Fix {
                    start,
                    end: words[i + 1].0,
                    replacement: String::new(),
                    message: format!("\"more {next}\" is \"{next}\""),
                });
                continue;
            }

            let mut fixed = word.to_string();
            if matches!(lower.as_str(), "a" | "an")
                && let Some(next) = next
                && next.starts_with(|c: char| c.is_ascii_lowercase())
                && !matches!(next, "a" | "an")
            {
                fixed = match_case(word, article_for(next));
            }
            let lowercase_start = i == 0
                && word.bytes().all(|b| b.is_ascii_lowercase())
                && sentence[..start].trim().is_empty()
                && self.lexicon.english(word).is_some();
            if lowercase_start {
                fixed = match_case("A", &fixed);
            }
            if fixed != word {
                fixes.push(Fix {
                    start,
                    end,
                    replacement: fixed,
                    message: "article or capital".into(),
                });
            }
        }
        fixes
    }

    pub(crate) fn mostly_english(&self, sentence: &str) -> bool {
        let words: Vec<String> = spans(sentence)
            .into_iter()
            .map(|(s, e)| sentence[s..e].to_lowercase())
            .collect();
        let romanized = words
            .iter()
            .filter(|w| self.lexicon.english(w).is_none() && self.lexicon.romanized(w).is_some())
            .count();
        !words.is_empty() && (romanized as f32) < MAX_ROMANIZED * words.len() as f32
    }
}

fn agreeing(subject: &str, verb: &str) -> Option<&'static str> {
    AGREEMENT
        .iter()
        .find(|(subjects, wrong, _)| *wrong == verb && subjects.contains(&subject))
        .map(|(_, _, right)| *right)
}

fn opens_clause(sentence: &str, words: &[(usize, usize)], at: usize, start: usize) -> bool {
    let Some(&(before_start, before_end)) = at.checked_sub(1).and_then(|b| words.get(b)) else {
        return true;
    };
    if sentence[before_end..start].contains([',', ';', ':', '.', '!', '?']) {
        return true;
    }
    let opener = sentence[before_start..before_end].to_lowercase();
    let joins_two_people = opener == "and"
        && at.checked_sub(2).is_some_and(|b| {
            let word = &sentence[words[b].0..words[b].1];
            word.starts_with(char::is_uppercase) || PRONOUNS.contains(&word.to_lowercase().as_str())
        });
    CLAUSE_OPENERS.contains(&opener.as_str()) && !joins_two_people
}

fn verb_form(sentence: &str, words: &[(usize, usize)], i: usize) -> Option<&'static str> {
    let word = |at: usize| {
        words
            .get(at)
            .map_or_else(String::new, |&(s, e)| sentence[s..e].to_lowercase())
    };
    let back = |n: usize| i.checked_sub(n).map_or_else(String::new, word);
    let (lower, prev, before) = (word(i), back(1), back(2));
    if prev == "there" && PLURAL_COUNTS.contains(&word(i + 1).as_str()) {
        return match lower.as_str() {
            "is" => Some("are"),
            "was" => Some("were"),
            _ => None,
        };
    }
    let verb = VERBS
        .iter()
        .find(|v| [v.base, v.present, v.past].contains(&lower.as_str()))?;
    let subject = PRONOUNS.contains(&prev.as_str());
    let asked =
        subject && before == "did" && (i == 2 || QUESTION_WORDS.contains(&back(3).as_str()));
    let not = ["didn't", "don't", "doesn't"].contains(&prev.as_str())
        || prev == "not" && ["did", "do", "does"].contains(&before.as_str());
    if (asked || not) && lower != verb.base {
        return Some(verb.base);
    }
    if ["have", "has", "had", "i've", "we've", "they've", "you've"].contains(&prev.as_str())
        && lower == verb.past
        && verb.past != verb.done
    {
        return Some(verb.done);
    }
    let subject_at = i.checked_sub(1).filter(|_| subject)?;
    let time_first = match before.as_str() {
        "yesterday" => i == 2,
        "night" | "week" | "month" | "year" => i == 3 && back(3) == "last",
        _ => false,
    };
    if time_first && lower != verb.past {
        return Some(verb.past);
    }
    if before == "that" || !opens_clause(sentence, words, subject_at, words[subject_at].0) {
        return None;
    }
    let one = ["he", "she", "it"].contains(&prev.as_str());
    if one && lower == verb.base {
        Some(verb.present)
    } else if !one && lower == verb.present {
        Some(verb.base)
    } else {
        None
    }
}

pub(crate) fn article_for(next: &str) -> &'static str {
    let lower = next.to_lowercase();
    let starts = |list: &[&str]| list.iter().any(|p| lower.starts_with(p));
    if starts(SILENT_H) {
        "an"
    } else if starts(CONSONANT_SOUND) {
        "a"
    } else if lower.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    }
}

fn spans(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        if c.is_alphabetic() || (c == '\'' && start.is_some()) {
            start.get_or_insert(i);
        } else if let Some(s) = start.take() {
            out.push((s, i));
        }
    }
    if let Some(s) = start {
        out.push((s, text.len()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed(sentence: &str) -> String {
        let mut out = sentence.to_string();
        for fix in Grammar::default().check(sentence).iter().rev() {
            out.replace_range(fix.start..fix.end, &fix.replacement);
        }
        out
    }

    #[test]
    fn fixes_plain_grammar_slips() {
        assert_eq!(fixed("I ate a apple today."), "I ate an apple today.");
        assert_eq!(fixed("This is is a test."), "This is a test.");
        assert_eq!(fixed("You could of asked."), "You could have asked.");
        assert_eq!(
            fixed("it was an university, not a hour."),
            "It was a university, not an hour."
        );
        assert_eq!(
            fixed("Apprently it was but but fine."),
            "Apprently it was but fine."
        );
    }

    #[test]
    fn makes_a_verb_agree_with_its_pronoun() {
        assert_eq!(fixed("He have a new car."), "He has a new car.");
        assert_eq!(
            fixed("They was late, and it don't matter."),
            "They were late, and it doesn't matter."
        );
        assert_eq!(
            fixed("I is ready but she are not."),
            "I am ready but she is not."
        );
    }

    #[test]
    fn fixes_tense_and_verb_forms() {
        for (typed, wanted) in [
            ("He go to school every day.", "He goes to school every day."),
            ("They wants a new one.", "They want a new one."),
            ("I didn't went there.", "I didn't go there."),
            ("She doesn't knows him.", "She doesn't know him."),
            ("What did you said?", "What did you say?"),
            ("Did you saw it?", "Did you see it?"),
            ("I have went there twice.", "I have gone there twice."),
            (
                "Yesterday I go to the market.",
                "Yesterday I went to the market.",
            ),
            ("Last night we eat pizza.", "Last night we ate pizza."),
            ("There is many slips.", "There are many slips."),
            ("These is mine.", "These are mine."),
            ("It is more better now.", "It is better now."),
        ] {
            assert_eq!(fixed(typed), wanted);
        }
    }

    #[test]
    fn leaves_questions_and_objects_alone() {
        for ok in [
            "Can you and he go now?",
            "You and he have a plan.",
            "What he did made me happy.",
            "One of these is mine.",
            "I insist that he go now.",
            "Did he go home?",
            "I have more better options than you.",
            "She had thought about it.",
            "There is a few minutes left.",
            "Does she know what they want?",
            "Does he have a car?",
            "Let it have a rest.",
            "What do they do?",
            "I made them do it.",
        ] {
            assert_eq!(Grammar::default().check(ok), Vec::new(), "{ok}");
        }
    }

    #[test]
    fn leaves_correct_english_alone() {
        let ok = "I went to the market yesterday and bought some vegetables.";
        assert_eq!(Grammar::default().check(ok), Vec::new());
        assert_eq!(Grammar::default().check("That that is fine."), Vec::new());
    }

    #[test]
    fn leaves_hinglish_and_banglish_alone() {
        for line in [
            "kal main office jaunga yaar, bahut kaam hai.",
            "ami kal bari jabo, tumi ki korcho?",
        ] {
            assert_eq!(Grammar::default().check(line), Vec::new(), "{line}");
        }
    }
}
