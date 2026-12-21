//! The symmetric-delete keys behind SymSpell, shared by build.rs (which indexes every word) and
//! the lexicon (which looks a typed word up). Two words within `MAX_EDITS` edits share a key.

/// Only the first letters are indexed, which keeps the index small; candidates are checked
/// against the whole word afterwards.
pub const PREFIX: usize = 7;
pub const MAX_EDITS: usize = 2;

/// The first `PREFIX` bytes of an ASCII `word`, with up to `MAX_EDITS` of them deleted, itself
/// included, sorted and unique.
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
