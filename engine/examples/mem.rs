//! Resident memory cost of each component, loaded one after another (Linux: reads /proc/self/status).
//! usage: AC_DB=<db> cargo run --release -p engine --example mem
use engine::{Speller, Store, charlm::CharLm};

fn rss_mb() -> f64 {
    let status = std::fs::read_to_string("/proc/self/status").expect("Linux only");
    let kb: f64 = status
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|v| v.trim().trim_end_matches(" kB").parse().ok())
        .expect("VmRSS");
    kb / 1024.0
}

fn main() {
    let start = rss_mb();
    println!("process start      {start:6.1} MB");
    let lm = CharLm::bundled();
    let after_lm = rss_mb();
    println!("+ char model       {:6.1} MB", after_lm - start);
    let store = Store::open(&Store::default_path().unwrap()).unwrap();
    let model = store.load().unwrap();
    let after_model = rss_mb();
    println!("+ n-gram model     {:6.1} MB", after_model - after_lm);
    let speller = Speller::new(model.vocab());
    println!("+ speller          {:6.1} MB", rss_mb() - after_model);
    println!("total              {:6.1} MB", rss_mb());
    std::hint::black_box((&lm, &model, &speller));
}
