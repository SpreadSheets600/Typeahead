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
        session.push(c, OPTIONS);
        session.commit();
    }
}

fn times(label: &str, mut times: Vec<Duration>) {
    times.sort();
    let at = |share: usize| times[(times.len() - 1) * share / 100].as_secs_f32() * 1000.0;
    println!(
        "{label}: half within {:.1} ms, 95% within {:.1} ms, slowest {:.1} ms",
        at(50),
        at(95),
        at(100)
    );
}

fn speed() {
    let mut session = Session::new(Learned::default());
    let (mut words, mut checks) = (Vec::new(), Vec::new());
    for line in include_str!("../eval/mine.txt").lines() {
        session.reset();
        for c in line.split('\t').next().unwrap_or_default().chars() {
            let start = Instant::now();
            session.push(c, OPTIONS);
            if c == ' ' {
                words.push(start.elapsed());
            }
            session.commit();
        }
        let start = Instant::now();
        session.check(OPTIONS);
        checks.push(start.elapsed());
    }
    times("spelling, each word", words);
    times("grammar, each pause", checks);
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
        Some("speed") => return speed(),
        _ => {
            let mut session = Session::new(Learned::default());
            type_out(&mut session, "Apprently I ate a apple and teh dog ran. ");
            session.check(OPTIONS);
            black_box(session.suggestions(3));
        }
    }
    thread::sleep(Duration::from_secs(4));
}
