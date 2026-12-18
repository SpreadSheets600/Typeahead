pub mod base;
pub mod charlm;
pub mod dictionary;
pub mod edit;
pub mod emoji;
pub mod grammar;
pub mod lang;
pub mod markdown;
pub mod model;
pub mod predict;
pub mod session;
pub mod settings;
pub mod spell;
pub mod store;
pub mod tokenize;

pub use model::{Model, Suggestion};
pub use session::Session;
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
    fn completion_follows_your_usual_form() {
        let lm = charlm::CharLm::bundled();
        let mut m = Model::default();
        for line in [
            "old projects",
            "new projects",
            "my projects",
            "two projects",
            "ship projects",
        ] {
            m.learn(line);
        }
        m.learn("the project");
        m.learn("the projects");
        // Context alone is a tie; your overall habit decides.
        assert_eq!(predict::suggest(&m, &lm, "the proj", 1)[0].text, "projects");
    }

    #[test]
    fn three_words_of_context_beat_two() {
        let mut m = Model::default();
        m.learn("alpha beta gamma delta");
        m.learn("one beta gamma epsilon");
        m.learn("two beta gamma epsilon");
        assert_eq!(m.suggest("alpha beta gamma ", 1)[0].text, "delta");
        assert_eq!(m.suggest("zzz beta gamma ", 1)[0].text, "epsilon");
    }

    #[test]
    fn recently_used_words_complete_first() {
        let mut m = Model::default();
        for line in ["kayak trips", "my kayak", "old kayak", "kayak club"] {
            m.learn(line);
        }
        m.learn("we spent the whole quarter on planning budgets hiring reviews and many other things nobody enjoyed");
        m.learn("deploy kubernetes");
        assert_eq!(m.suggest("we need k", 1)[0].text, "kubernetes");
    }

    #[test]
    fn words_from_the_unfinished_line_complete_too() {
        let mut m = Model::default();
        for line in ["kayak trips", "my kayak", "old kayak", "kayak club"] {
            m.learn(line);
        }
        assert_eq!(m.suggest("fix zorblax and zo", 1)[0].text, "zorblax");
        assert_eq!(
            m.suggest("deploy kubernetes and k", 1)[0].text,
            "kubernetes"
        );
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
    fn taken_and_skipped_suggestions_move_the_ranking_and_are_saved() {
        let lm = charlm::CharLm::bundled();
        let offered = ["projects".to_string(), "project".to_string()];
        let path = std::env::temp_dir().join(format!("ac-fb-{}.db", std::process::id()));
        let mut store = Store::open(&path).unwrap();
        for want in ["project", "projects"] {
            let mut m = Model::default();
            m.learn("the projects");
            m.learn("the project");
            for _ in 0..40 {
                m.record_choice(&offered, want);
            }
            assert_eq!(predict::suggest(&m, &lm, "the proj", 1)[0].text, want);
            store.save(&m).unwrap();
            let loaded = store.load().unwrap();
            assert_eq!(predict::suggest(&loaded, &lm, "the proj", 1)[0].text, want);
        }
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

    fn session() -> Session {
        let path = std::env::temp_dir().join(format!(
            "ac-session-{}-{:?}.db",
            std::process::id(),
            std::thread::current().id()
        ));
        let store = Store::open(&path).unwrap();
        std::fs::remove_file(path).ok();
        Session::new(trained(), store)
    }

    fn type_str(s: &mut Session, text: &str) {
        text.chars().for_each(|c| s.insert(&c.to_string()));
    }

    #[test]
    fn session_autocorrects_on_space_and_backspace_reverts() {
        let mut s = session();
        type_str(&mut s, "send it tomorow ");
        assert_eq!(s.text(), "send it tomorrow ");
        s.backspace();
        assert_eq!(s.text(), "send it tomorow");
    }

    #[test]
    fn session_leaves_names_and_known_words_alone() {
        let mut s = session();
        type_str(&mut s, "ask Soham about the update ");
        assert_eq!(s.text(), "ask Soham about the update ");
    }

    #[test]
    fn session_accepts_suggestion_and_undoes_by_word() {
        let mut s = session();
        type_str(&mut s, "send it tom");
        assert!(s.accept(0));
        assert_eq!(s.text(), "send it tomorrow ");
        s.undo();
        assert_eq!(s.text(), "send it tom");
        s.undo();
        assert_eq!(s.text(), "send it ");
    }

    #[test]
    fn session_learns_finished_lines() {
        let mut s = session();
        type_str(&mut s, "zebra crossing ahead");
        s.newline();
        type_str(&mut s, "zeb");
        assert_eq!(s.suggestions(1)[0].text, "zebra");
    }

    #[test]
    fn keeps_inner_apostrophes() {
        assert_eq!(
            tokenize::tokenize("I'll go, don't."),
            ["I'll", "go", ",", "don't", "."]
        );
    }

    #[test]
    fn confident_correction_only_fixes_clear_slips() {
        let vocab = [
            ("because", 100.0),
            ("cart", 10.0),
            ("care", 9.0),
            ("kind", 50.0),
        ]
        .into_iter()
        .map(|(w, n)| (w.to_string(), n))
        .collect();
        let speller = Speller::new(vocab);
        assert_eq!(
            speller.correct_confident("becaus").as_deref(),
            Some("because")
        );
        assert_eq!(
            speller.correct_confident("Becaus"),
            None,
            "names are left alone"
        );
        assert_eq!(
            speller.correct_confident("carq"),
            None,
            "two equally likely fixes"
        );
        assert_eq!(speller.correct_confident("kind"), None, "known words stay");
        assert_eq!(speller.correct_confident("korbo"), None, "no near word");
        assert_eq!(speller.correct_confident("dont").as_deref(), Some("don't"));
        assert_eq!(speller.correct_confident("Cna").as_deref(), Some("Can"));
        assert_eq!(speller.correct_confident("i").as_deref(), Some("I"));
        assert_eq!(speller.correct_confident("im").as_deref(), Some("I'm"));
        assert_eq!(speller.correct_confident("I"), None, "already right");
    }
}
