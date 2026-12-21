//! Builds one part of the engine and stays alive, so CI can measure what that part costs in
//! memory: `cargo run --release --example mem -- lexicon|context|grammar|session`.
use std::{hint::black_box, thread, time::Duration};

use engine::{Grammar, Learned, Lexicon, Options, Session, Speller};

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("lexicon") => {
            let speller = Speller::new(Lexicon::bundled());
            black_box(speller.fix("teh", None));
        }
        Some("context") => {
            let mut context = engine::Context::bundled().expect("the bundled model loads");
            black_box(context.score("do you have any", &["idea", "die"], "").ok());
        }
        Some("grammar") => {
            let mut grammar = Grammar::default();
            black_box(grammar.check("I ate a apple and the the dog."));
        }
        _ => {
            let mut session = Session::new(Learned::default());
            let options = Options {
                spelling: true,
                grammar: true,
                learn: false,
                care: engine::Care::Balanced,
            };
            for c in "Apprently I ate a apple and teh dog ran. ".chars() {
                if session.push(c, options).is_some() {
                    session.commit();
                }
            }
            black_box(session.suggestions(3));
        }
    }
    // Stay alive long enough to be measured.
    thread::sleep(Duration::from_secs(4));
}
