use crate::Lexicon;

const START: [f32; 3] = [0.9, 0.05, 0.05];

const RECENT: usize = 12;

const FADE: f32 = 0.9;

const RARE: f32 = -15.0;

const STRONGEST: f32 = 5.0;

const LEAST: f32 = 0.02;

const SURE: f32 = 0.7;

const CARRIED: f32 = 0.5;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tongue {
    English,
    Bengali,
    Hindi,
}

const ALL: [Tongue; 3] = [Tongue::English, Tongue::Bengali, Tongue::Hindi];

#[derive(Clone, Copy)]
pub struct Tongues([f32; 3]);

impl Default for Tongues {
    fn default() -> Self {
        Self(START)
    }
}

impl Tongues {
    pub fn after(self, words: &[String], lexicon: &Lexicon) -> Self {
        let mut logs = self.0.map(f32::ln);
        for (back, word) in words.iter().rev().take(RECENT).enumerate() {
            let seen = ALL.map(|t| {
                lexicon
                    .share(t, word)
                    .map_or(RARE, |share| share.ln().max(RARE))
            });
            let best = seen.into_iter().fold(RARE, f32::max);
            for (log, seen) in logs.iter_mut().zip(seen) {
                *log += FADE.powi(back as i32) * (seen - best).max(-STRONGEST);
            }
        }
        let top = logs.into_iter().fold(f32::MIN, f32::max);
        let raw = logs.map(|log| (log - top).exp());
        let sum: f32 = raw.iter().sum();
        Self(raw.map(|chance| (chance / sum).max(LEAST)))
    }

    pub fn carried(self) -> Self {
        let mut next = START;
        for (start, now) in next.iter_mut().zip(self.0) {
            *start = CARRIED * now + (1.0 - CARRIED) * *start;
        }
        Self(next)
    }

    pub fn english(self) -> bool {
        self.0[0] >= 0.5
    }

    pub fn romanized(self) -> Option<Tongue> {
        [(self.0[1], Tongue::Bengali), (self.0[2], Tongue::Hindi)]
            .into_iter()
            .find(|(chance, _)| *chance >= SURE)
            .map(|(_, tongue)| tongue)
    }

    pub fn log_chance(self, lexicon: &Lexicon, word: &str) -> Option<f32> {
        [(self.0[1], Tongue::Bengali), (self.0[2], Tongue::Hindi)]
            .into_iter()
            .filter_map(|(chance, t)| Some(chance.ln() + lexicon.share(t, word)?.ln()))
            .max_by(f32::total_cmp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(line: &str) -> Tongues {
        let words: Vec<String> = line.split(' ').map(String::from).collect();
        Tongues::default().after(&words, &Lexicon::bundled())
    }

    #[test]
    fn tells_the_language_from_the_words() {
        assert!(told("i will be there in a minute").english());
        assert!(told("i ate biryani with my dada").english());
        assert_eq!(told("ami tomake kal").romanized(), Some(Tongue::Bengali));
        assert_eq!(told("mujhe lagta hai").romanized(), Some(Tongue::Hindi));
        assert!(told("ami bari jacchi so i will call you later tonight").english());
    }
}
