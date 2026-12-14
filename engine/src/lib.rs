pub mod base;
pub mod edit;
pub mod markdown;
pub mod model;
pub mod spell;
pub mod store;
pub mod tokenize;

pub use model::{Model, Suggestion};
pub use spell::Speller;
pub use store::Store;

#[cfg(test)]
mod tests {
    use super::*;

    fn trained() -> Model {
        let mut m = Model::default();
        m.learn(
            "Thanks so much for your help. Thanks so much for the update. I'll send it tomorrow.",
        );
        m
    }

    #[test]
    fn predicts_next_word_from_context() {
        let s = trained().suggest("Thanks so much for ", 3);
        assert!(["your", "the"].contains(&s[0].text.as_str()), "{s:?}");
    }

    #[test]
    fn completes_partial_word_keeping_your_casing() {
        let s = trained().suggest("I", 5);
        assert!(s.iter().all(|x| x.text.to_lowercase().starts_with('i')));
        assert!(trained().suggest("tom", 1)[0].text == "tomorrow");
    }

    #[test]
    fn recent_habits_outweigh_old_ones() {
        let mut m = Model::default();
        for _ in 0..3 {
            m.learn("see you soon");
        }
        for _ in 0..3 {
            m.learn("see you later");
        }
        assert_eq!(m.suggest("see you ", 1)[0].text, "later");
    }

    #[test]
    fn corrects_typos_and_leaves_known_words() {
        let sp = Speller::new(trained().vocab());
        assert_eq!(sp.correct("tomorow").as_deref(), Some("tomorrow"));
        assert_eq!(sp.correct("Thnaks").as_deref(), Some("Thanks"));
        assert_eq!(sp.correct("thanks"), None);
        assert_eq!(sp.correct("zzzzzz"), None);
    }

    #[test]
    fn store_roundtrip() {
        let path = std::env::temp_dir().join(format!("ac-test-{}.db", std::process::id()));
        let mut store = Store::open(&path).unwrap();
        store.save(&trained()).unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded.suggest("tom", 1)[0].text, "tomorrow");
        std::fs::remove_file(path).ok();
    }

    #[test]
    fn accept_replaces_partial_word_or_appends() {
        assert_eq!(edit::accept("see you tom", "tomorrow"), "see you tomorrow ");
        assert_eq!(edit::accept("see you ", "soon"), "see you soon ");
        assert_eq!(edit::accept("ok ", "."), "ok .");
    }

    #[test]
    fn fixes_last_word_and_whole_text() {
        let sp = Speller::new(trained().vocab());
        assert_eq!(
            edit::fix_last_word(&sp, "send it tomorow").as_deref(),
            Some("send it tomorrow")
        );
        assert_eq!(edit::fix_last_word(&sp, "send it tomorrow"), None);
        assert_eq!(
            edit::correct_text(&sp, "Thnaks, so mcuh!"),
            "Thanks, so much!"
        );
    }

    #[test]
    fn markdown_reduces_to_prose() {
        let md = "---\ntitle: x\n---\n# Heading\n- [ ] see [the docs](http://a.b) and **bold**\n```rs\nlet x = 1;\n```\n| a | b |\nSome `code` here $x^2$.\n";
        assert_eq!(
            markdown::to_prose(md),
            "Heading\nsee the docs and bold\nSome  here .\n"
        );
    }

    #[test]
    fn symbols_are_not_tokens() {
        assert_eq!(tokenize::tokenize("a * b } c_d"), ["a", "b", "c", "d"]);
    }

    #[test]
    fn base_fills_gaps_and_personal_overrides_it() {
        let mut m = Model::default();
        base::seed(
            &mut m,
            "see\t50\nyou\t40\nsoon\t30\nlater\t5\n",
            "see you\t40\nyou soon\t30\nyou later\t5\n",
        );
        assert_eq!(m.suggest("you ", 1)[0].text, "soon");
        for _ in 0..400 {
            m.learn("see you later");
        }
        assert_eq!(m.suggest("you ", 1)[0].text, "later");
        assert!(Speller::new(m.vocab()).correct("sooon").is_some());
    }

    #[test]
    fn keeps_inner_apostrophes() {
        assert_eq!(
            tokenize::tokenize("I'll go, don't."),
            ["I'll", "go", ",", "don't", "."]
        );
    }
}
