//! Average negative log-probability per character of the character model on a text file, for comparing model files.
//! usage: cargo run --release -p engine --example lmloss -- <charlm.bin> <text file>
use engine::charlm::CharLm;

const CONTEXT: usize = 100;
const SCORED: usize = 60;
const SAMPLES: usize = 400;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let lm = CharLm::load(&std::fs::read(&args[0]).unwrap()).unwrap();
    let text: Vec<char> = std::fs::read_to_string(&args[1]).unwrap().chars().collect();
    let stride = (text.len() - CONTEXT - SCORED) / SAMPLES;
    let mut nats = 0.0;
    for i in 0..SAMPLES {
        let at = i * stride;
        let context: String = text[at..at + CONTEXT].iter().collect();
        let next: String = text[at + CONTEXT..at + CONTEXT + SCORED].iter().collect();
        nats -= f64::from(lm.context(&context).score(&next));
    }
    println!("{:.4} nats per char", nats / (SAMPLES * SCORED) as f64);
}
