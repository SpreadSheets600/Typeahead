use ort::{environment::Environment, session::Session, value::Tensor};

use crate::{
    context::{load, text},
    forms::{self, FORMS},
    grammar::article_for,
    spell::match_case,
    tokens::TOKENS,
};

static MODEL: &[u8] = include_bytes!("../assets/reader.onnx");
static TAGS: &str = include_str!("../assets/tags.txt");

const MAX_PIECES: usize = 94;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tag {
    Keep,
    Typo,
    Drop,
    Swap,
    Form(usize),
    Become(&'static str),
    Before(&'static str),
}

#[derive(Clone, Debug)]
pub struct Mark {
    pub start: usize,
    pub end: usize,
    pub keep: f32,
    pub wrong_word: f32,
    best: Tag,
    sure: f32,
}

#[derive(Debug, PartialEq)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub sure: f32,
}

pub struct Reader {
    session: Session,
    _env: Environment,
    tags: Vec<Tag>,
    last: (String, Vec<Mark>),
}

impl Reader {
    pub fn bundled() -> Result<Self, String> {
        let (session, _env) = load(MODEL)?;
        Ok(Self {
            session,
            _env,
            tags: TAGS.lines().map(tag).collect(),
            last: Default::default(),
        })
    }

    pub fn marks(&mut self, sentence: &str) -> Result<&[Mark], String> {
        if self.last.0 != sentence {
            self.last = (sentence.to_string(), self.read(sentence)?);
        }
        Ok(&self.last.1)
    }

    pub fn edits(&mut self, sentence: &str) -> Result<Vec<Edit>, String> {
        let marks = self.marks(sentence)?;
        Ok(marks
            .iter()
            .enumerate()
            .filter_map(|(i, mark)| edit(sentence, marks, i, mark))
            .collect())
    }

    fn read(&mut self, sentence: &str) -> Result<Vec<Mark>, String> {
        let units = units(sentence);
        let pieces: Vec<Vec<i64>> = units
            .iter()
            .map(|&(s, e)| TOKENS.pieces(&sentence[s..e].replace('\u{2019}', "'")))
            .collect();
        let mut room = MAX_PIECES;
        let skipped = pieces
            .iter()
            .rposition(|p| {
                let full = p.len() > room;
                room = room.saturating_sub(p.len());
                full
            })
            .map_or(0, |i| i + 1);
        if skipped == units.len() {
            return Ok(Vec::new());
        }
        let (mut ids, mut positions) = (vec![TOKENS.cls], Vec::new());
        for word in &pieces[skipped..] {
            positions.push(ids.len() as i64);
            ids.extend(word);
        }
        ids.push(TOKENS.sep);
        let tags = &self.tags;
        let keep = tags.iter().position(|tag| *tag == Tag::Keep);
        let keep = keep.ok_or("tags.txt has no keep")?;
        let outputs = self
            .session
            .run(ort::inputs![
                "input_ids" => Tensor::from_array(([1, ids.len()], ids)).map_err(text)?,
                "positions" => Tensor::from_array(([positions.len()], positions)).map_err(text)?,
            ])
            .map_err(text)?;
        let (_, chances) = outputs["marks"].try_extract_tensor::<f32>().map_err(text)?;
        let rows = chances.chunks_exact(tags.len());
        Ok(units[skipped..]
            .iter()
            .zip(rows)
            .map(|(&(start, end), row)| {
                let best = (0..row.len())
                    .max_by(|&a, &b| row[a].total_cmp(&row[b]))
                    .expect("tags.txt is not empty");
                Mark {
                    start,
                    end,
                    keep: row[keep],
                    wrong_word: tags
                        .iter()
                        .zip(row)
                        .filter(|(tag, _)| matches!(tag, Tag::Typo | Tag::Become(_)))
                        .map(|(_, chance)| chance)
                        .sum(),
                    best: tags[best],
                    sure: row[best],
                }
            })
            .collect())
    }
}

fn tag(name: &'static str) -> Tag {
    match name {
        "keep" => Tag::Keep,
        "typo" => Tag::Typo,
        "drop" => Tag::Drop,
        "swap" => Tag::Swap,
        _ => match (name.strip_prefix('='), name.strip_prefix('+')) {
            (Some(word), _) => Tag::Become(word),
            (_, Some(word)) => Tag::Before(word),
            _ => Tag::Form(
                forms::NAMES
                    .iter()
                    .position(|form| *form == name)
                    .expect("a word form"),
            ),
        },
    }
}

fn edit(sentence: &str, marks: &[Mark], i: usize, mark: &Mark) -> Option<Edit> {
    let word = &sentence[mark.start..mark.end];
    if !word.starts_with(char::is_alphanumeric) {
        return None;
    }
    let lower = word.to_lowercase();
    let (mut start, mut end) = (mark.start, mark.end);
    let text = match mark.best {
        Tag::Keep | Tag::Typo => return None,
        Tag::Drop => {
            if !small(&lower) {
                return None;
            }
            match (i.checked_sub(1), marks.get(i + 1)) {
                (Some(before), _) => start = marks[before].end,
                (None, Some(next)) => end = next.start,
                _ => return None,
            }
            String::new()
        }
        Tag::Swap => {
            let next = marks.get(i + 1).filter(|next| next.best == Tag::Keep)?;
            let after = &sentence[next.start..next.end];
            if !after.starts_with(char::is_alphabetic) {
                return None;
            }
            end = next.end;
            format!("{} {}", match_case(word, after), plain(word))
        }
        Tag::Form(into) => match_case(word, FORMS.turn(&lower, into)?),
        Tag::Become(right) => match_case(word, article(right, marks.get(i + 1), sentence)),
        Tag::Before(small) => {
            let small = article(small, Some(mark), sentence);
            if i == 0 && word.starts_with(char::is_uppercase) {
                format!("{} {}", match_case(word, small), plain(word))
            } else {
                format!("{small} {word}")
            }
        }
    };
    let text = if text == "i" { "I".to_string() } else { text };
    (text != sentence[start..end]).then_some(Edit {
        start,
        end,
        text,
        sure: mark.sure,
    })
}

fn plain(word: &str) -> String {
    if word == "I" || word.starts_with("I'") {
        word.to_string()
    } else {
        word.to_lowercase()
    }
}

fn small(word: &str) -> bool {
    TAGS.lines()
        .filter_map(|tag| tag.strip_prefix(['=', '+']))
        .any(|small| small == word)
}

fn article(word: &'static str, next: Option<&Mark>, sentence: &str) -> &'static str {
    match (word, next) {
        ("a" | "an", Some(next)) => article_for(&sentence[next.start..next.end].to_lowercase()),
        _ => word,
    }
}

fn units(text: &str) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut open = false;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let end = at + c.len_utf8();
        let inner = open
            && matches!(c, '\'' | '\u{2019}')
            && chars.peek().is_some_and(|(_, next)| next.is_alphanumeric());
        if c.is_alphanumeric() || inner {
            match out.last_mut().filter(|_| open) {
                Some(unit) => unit.1 = end,
                None => out.push((at, end)),
            }
            open = true;
            continue;
        }
        open = false;
        if !c.is_whitespace() {
            out.push((at, end));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed(sentence: &str) -> String {
        let mut reader = Reader::bundled().unwrap();
        let mut out = sentence.to_string();
        for edit in reader.edits(sentence).unwrap().iter().rev() {
            if edit.sure > 0.5 {
                out.replace_range(edit.start..edit.end, &edit.text);
            }
        }
        out
    }

    #[test]
    fn cuts_text_into_words_and_marks() {
        let cut = |text: &'static str| -> Vec<&str> {
            units(text).into_iter().map(|(s, e)| &text[s..e]).collect()
        };
        assert_eq!(cut("don't go, 'ok'"), ["don't", "go", ",", "'", "ok", "'"]);
    }

    #[test]
    fn marks_forms_and_missing_words() {
        assert_eq!(
            fixed("they are plan to move next year"),
            "they are planning to move next year"
        );
        assert_eq!(
            fixed("She wants to be doctor."),
            "She wants to be a doctor."
        );
    }

    #[test]
    fn doubts_a_typo_more_than_a_name() {
        let mut reader = Reader::bundled().unwrap();
        let marks = reader.marks("i will ask sneha abuot it tomorrow").unwrap();
        assert!(marks[4].keep < 0.3, "{marks:?}");
        assert!(marks[3].keep > marks[4].keep, "{marks:?}");
    }
}
