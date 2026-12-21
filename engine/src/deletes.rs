pub const PREFIX: usize = 7;
pub const MAX_EDITS: usize = 2;

pub fn deletes(word: &str) -> Vec<String> {
    let prefix: Vec<u8> = word.bytes().take(PREFIX).collect();
    let mut out = vec![prefix.clone()];
    let mut level = vec![prefix];
    for _ in 0..MAX_EDITS {
        let mut next = Vec::new();
        for w in &level {
            for i in 0..w.len() {
                let mut d = w.clone();
                d.remove(i);
                next.push(d);
            }
        }
        next.sort_unstable();
        next.dedup();
        out.extend(next.iter().cloned());
        level = next;
    }
    out.sort_unstable();
    out.dedup();
    out.into_iter()
        .map(|d| String::from_utf8(d).expect("ASCII in, ASCII out"))
        .collect()
}
