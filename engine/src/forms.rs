use std::{collections::HashMap, sync::LazyLock};

pub static FORMS: LazyLock<Forms> = LazyLock::new(Forms::bundled);

pub const NAMES: [&str; 6] = ["base", "s", "ing", "past", "part", "ly"];

type Row = [&'static str; NAMES.len()];

pub struct Forms {
    rows: Vec<Row>,
    rows_of: HashMap<&'static str, Vec<u16>>,
}

impl Forms {
    fn bundled() -> Self {
        let rows: Vec<Row> = include_str!("../assets/forms.txt")
            .lines()
            .map(|line| {
                let mut cells = line.split('\t');
                std::array::from_fn(|_| cells.next().expect("forms.txt has six columns"))
            })
            .collect();
        let mut rows_of: HashMap<&str, Vec<u16>> = HashMap::new();
        for (i, row) in rows.iter().enumerate() {
            for form in row.iter().filter(|form| **form != "-") {
                let at = rows_of.entry(form).or_default();
                if at.last() != Some(&(i as u16)) {
                    at.push(i as u16);
                }
            }
        }
        Self { rows, rows_of }
    }

    pub fn turn(&self, word: &str, into: usize) -> Option<&'static str> {
        self.rows_of
            .get(word)?
            .iter()
            .map(|&row| self.rows[usize::from(row)][into])
            .find(|form| *form != "-" && *form != word)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_a_word_into_another_form() {
        let turn = |word, name| {
            let into = NAMES.iter().position(|n| *n == name).unwrap();
            FORMS.turn(word, into)
        };
        assert_eq!(turn("runs", "base"), Some("run"));
        assert_eq!(turn("saw", "part"), Some("seen"));
        assert_eq!(turn("city", "s"), Some("cities"));
        assert_eq!(turn("informations", "base"), Some("information"));
        assert_eq!(turn("beautiful", "ly"), Some("beautifully"));
        assert_eq!(turn("run", "base"), None);
        assert_eq!(turn("zzz", "s"), None);
    }
}
