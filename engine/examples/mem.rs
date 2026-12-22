use std::{
    hint::black_box,
    thread,
    time::{Duration, Instant},
};

use engine::{Grammar, Learned, Lexicon, Options, Session, Speller};

const OPTIONS: Options = Options {
    spelling: true,
    grammar: true,
    learn: false,
    care: engine::Care::Balanced,
};

fn type_out(session: &mut Session, text: &str) {
    for c in text.chars() {
        if session.push(c, OPTIONS).is_some() {
            session.commit();
        }
    }
}

fn enter_times() {
    let mut session = Session::new(Learned::default());
    let mut times: Vec<Duration> = include_str!("../eval/grammar.txt")
        .lines()
        .filter_map(|line| line.split('\t').next())
        .map(|line| {
            session.reset();
            type_out(&mut session, line);
            let start = Instant::now();
            black_box(session.finish(OPTIONS));
            start.elapsed()
        })
        .collect();
    times.sort();
    let at = |share: usize| times[(times.len() - 1) * share / 100].as_millis();
    println!(
        "enter check: half within {} ms, 95% within {} ms, slowest {} ms",
        at(50),
        at(95),
        at(100)
    );
}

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
        Some("enter") => return enter_times(),
        _ => {
            let mut session = Session::new(Learned::default());
            type_out(&mut session, "Apprently I ate a apple and teh dog ran. ");
            black_box(session.suggestions(3));
        }
    }
    thread::sleep(Duration::from_secs(4));
}
