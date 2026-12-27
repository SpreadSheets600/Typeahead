use engine::{Grammar, Learned, Lexicon, Options, Session};

const CLEAN: &str = include_str!("../eval/clean.txt");
const CHAT: &str = include_str!("../eval/chat.txt");
const UNKNOWN: &str = include_str!("../eval/unknown.txt");
const MINE: &str = include_str!("../eval/mine.txt");
const GRAMMAR: &str = include_str!("../eval/grammar.txt");
const CASUAL: &str = include_str!("../eval/casual.txt");
const ROMANIZED: &str = include_str!("../eval/romanized.txt");
const MIXED: &str = include_str!("../eval/mixed.txt");
const ROMANIZED_TYPOS: &str = include_str!("../eval/romanized_typos.txt");
const KEYS: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];
const SPELLING: Options = Options {
    spelling: true,
    grammar: false,
    learn: false,
    care: engine::Care::Balanced,
};

const ALL: Options = Options {
    grammar: true,
    ..SPELLING
};

fn type_line(session: &mut Session, text: &str) -> Vec<String> {
    type_with(session, text, SPELLING)
}

fn type_with(session: &mut Session, text: &str, options: Options) -> Vec<String> {
    session.reset();
    let mut screen: Vec<char> = Vec::new();
    let follow = |session: &mut Session, screen: &mut Vec<char>| {
        if let Some(fix) = session.pending() {
            screen.truncate(screen.len() - fix.erase);
            screen.extend(fix.text.chars());
            session.commit();
        }
    };
    for c in text.chars().chain([' ']) {
        screen.push(c);
        session.push(c, options);
        follow(session, &mut screen);
    }
    if options.grammar {
        session.check(options);
        session.take_offer(false);
        follow(session, &mut screen);
    }
    let screen: String = screen.into_iter().collect();
    screen.split_whitespace().map(str::to_string).collect()
}

struct Rng(u64);

impl Rng {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below as u64) as usize
    }
}

fn neighbour(c: char, rng: &mut Rng) -> char {
    let Some((r, col)) = KEYS
        .iter()
        .enumerate()
        .find_map(|(r, row)| Some((r, row.find(c)?)))
    else {
        return c;
    };
    let mut near = Vec::new();
    for (rr, row) in KEYS
        .iter()
        .enumerate()
        .filter(|(rr, _)| rr.abs_diff(r) <= 1)
    {
        near.extend(
            row.chars()
                .enumerate()
                .filter(|(cc, k)| cc.abs_diff(col) <= 1 && *k != c && (rr, *cc) != (r, col))
                .map(|(_, k)| k),
        );
    }
    near[rng.next(near.len())]
}

fn typo(word: &str, rng: &mut Rng) -> String {
    let mut chars: Vec<char> = word.chars().collect();
    let at = if rng.next(8) == 0 {
        0
    } else {
        1 + rng.next(chars.len() - 1)
    };
    match rng.next(5) {
        0 if at + 1 < chars.len() => chars.swap(at, at + 1),
        1 => chars[at] = neighbour(chars[at], rng),
        2 => {
            chars.remove(at);
        }
        3 => chars.insert(at, chars[at]),
        _ => {
            let extra = neighbour(chars[at], rng);
            chars.insert(at, extra);
        }
    }
    chars.into_iter().collect()
}

fn lines() -> Vec<String> {
    let text = std::env::var("TYPEAHEAD_EVAL_TEXT")
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_else(|| CLEAN.to_string());
    text.lines()
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

#[test]
fn eval_report() {
    let mut session = Session::new(Learned::default());
    let lines = lines();

    let (mut words, mut false_fixes) = (0, Vec::new());
    for line in &lines {
        let clean: Vec<&str> = line.split_whitespace().collect();
        words += clean.len();
        let out = type_line(&mut session, line);
        for (want, got) in clean.iter().zip(&out) {
            if want != got {
                false_fixes.push((want.to_string(), got.clone()));
            }
        }
    }

    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let (mut typos, mut repaired, mut wrong, mut missed) = (0, 0, Vec::new(), Vec::new());
    for line in &lines {
        let clean: Vec<&str> = line.split_whitespace().collect();
        let mut broken: Vec<String> = clean.iter().map(|w| w.to_string()).collect();
        let mut spots = Vec::new();
        for (i, w) in clean.iter().enumerate() {
            if w.len() >= 4 && w.chars().all(|c| c.is_ascii_lowercase()) && rng.next(4) == 0 {
                broken[i] = typo(w, &mut rng);
                spots.push(i);
            }
        }
        let out = type_line(&mut session, &broken.join(" "));
        for i in spots {
            typos += 1;
            let got = out.get(i).map_or("", String::as_str);
            if got == clean[i] {
                repaired += 1;
            } else if got == broken[i] {
                missed.push((broken[i].clone(), clean[i]));
            } else {
                wrong.push((broken[i].clone(), got.to_string(), clean[i]));
            }
        }
    }

    println!("clean words: {words}, changed: {}", false_fixes.len());
    for (from, to) in &false_fixes {
        println!("  changed {from:?} -> {to:?}");
    }
    let pct = |n: usize| n as f64 * 100.0 / typos as f64;
    println!(
        "typos: {typos}, repaired: {repaired} ({:.0}%), made worse: {} ({:.0}%)",
        pct(repaired),
        wrong.len(),
        pct(wrong.len())
    );
    for (typed, want) in &missed {
        println!("  left {typed:?}, wanted {want:?}");
    }
    for (typed, got, want) in &wrong {
        println!("  {typed:?} became {got:?}, wanted {want:?}");
    }

    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    let (mut hard, mut hard_repaired, mut hard_wrong) = (0, 0, 0);
    for line in &lines {
        let clean: Vec<&str> = line.split_whitespace().collect();
        let mut broken: Vec<String> = clean.iter().map(|w| w.to_string()).collect();
        let mut spots = Vec::new();
        for (i, w) in clean.iter().enumerate() {
            if w.len() >= 7 && w.chars().all(|c| c.is_ascii_lowercase()) && rng.next(2) == 0 {
                broken[i] = typo(&typo(w, &mut rng), &mut rng);
                spots.push(i);
            }
        }
        let out = type_line(&mut session, &broken.join(" "));
        for i in spots {
            hard += 1;
            let got = out.get(i).map_or("", String::as_str);
            if got == clean[i] {
                hard_repaired += 1;
            } else if got != broken[i] {
                hard_wrong += 1;
                println!(
                    "  hard {:?} became {got:?}, wanted {:?}",
                    broken[i], clean[i]
                );
            }
        }
    }
    let of_hard = |n: usize| n as f64 * 100.0 / hard.max(1) as f64;
    println!(
        "hard typos (two slips in a long word): {hard}, repaired: {hard_repaired} ({:.0}%), made worse: {hard_wrong} ({:.0}%)",
        of_hard(hard_repaired),
        of_hard(hard_wrong)
    );

    assert!(false_fixes.is_empty(), "correct words were changed");
    assert!(pct(wrong.len()) <= 3.0, "too many typos made worse");
    assert!(pct(repaired) >= 70.0, "too few typos repaired");
}

fn chat_lines() -> Vec<String> {
    CHAT.lines()
        .enumerate()
        .map(|(i, line)| match i % 2 {
            0 => line.to_string(),
            _ => line.trim_end_matches(['.', '?', '!']).to_lowercase(),
        })
        .collect()
}

fn slip_a_space(line: &str, rng: &mut Rng) -> Option<String> {
    let mut words: Vec<String> = line.split(' ').map(str::to_string).collect();
    let plain = |w: &str| w.len() >= 2 && w.bytes().all(|b| b.is_ascii_lowercase());
    let spots: Vec<usize> = (0..words.len() - 1)
        .filter(|&i| plain(&words[i]) && plain(&words[i + 1]))
        .collect();
    if spots.is_empty() {
        return None;
    }
    let at = spots[rng.next(spots.len())];
    match rng.next(3) {
        0 => {
            let next = words.remove(at + 1);
            words[at].push_str(&next);
        }
        1 => {
            let moved = words[at].pop()?;
            words[at + 1].insert(0, moved);
        }
        _ => {
            let moved = words[at + 1].remove(0);
            words[at].push(moved);
        }
    }
    Some(words.join(" "))
}

#[test]
fn chat_report() {
    let mut session = Session::new(Learned::default());
    let lines = chat_lines();
    let (mut words, mut changed) = (0, 0);
    for line in &lines {
        let out = type_line(&mut session, line);
        words += out.len();
        for (want, got) in line.split_whitespace().zip(&out) {
            if !want.eq_ignore_ascii_case(got) {
                changed += 1;
                println!("  chat changed {want:?} -> {got:?} in {line:?}");
            }
        }
    }
    println!("chat clean words: {words}, changed: {changed}");

    for (label, slips, least) in [("one slip", 1, 4), ("two slips", 2, 5)] {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let (mut total, mut repaired, mut wrong) = (0, 0, 0);
        for line in &lines {
            let mut broken: Vec<String> = line.split_whitespace().map(str::to_string).collect();
            let spots: Vec<usize> = (0..broken.len())
                .filter(|&i| {
                    broken[i].len() >= least && broken[i].bytes().all(|b| b.is_ascii_lowercase())
                })
                .collect();
            if spots.is_empty() {
                continue;
            }
            let at = spots[rng.next(spots.len())];
            let clean = broken[at].clone();
            for _ in 0..slips {
                broken[at] = typo(&broken[at], &mut rng);
            }
            if broken[at] == clean {
                continue;
            }
            total += 1;
            let out = type_line(&mut session, &broken.join(" "));
            let got = out.get(at).map_or("", String::as_str);
            if got == clean {
                repaired += 1;
            } else if got != broken[at] {
                wrong += 1;
                println!("  chat {:?} became {got:?}, wanted {clean:?}", broken[at]);
            }
        }
        println!("chat {label}: {total}, repaired {repaired}, made worse {wrong}");
    }

    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    let (mut total, mut repaired, mut wrong) = (0, 0, 0);
    for line in &lines {
        let Some(broken) = slip_a_space(line, &mut rng) else {
            continue;
        };
        total += 1;
        let got = type_line(&mut session, &broken).join(" ");
        if got.eq_ignore_ascii_case(line) {
            repaired += 1;
        } else if !got.eq_ignore_ascii_case(&broken) {
            wrong += 1;
            println!("  chat {broken:?} became {got:?}");
        }
    }
    println!("chat space slips: {total}, repaired {repaired}, changed but not right {wrong}");
}

const OWN_SLIPS: [(&str, &str); 5] = [("e", ""), ("f", "b"), ("n", "m"), ("o", "p"), ("t", "tt")];

#[test]
fn habits_report() {
    let mut learned = Learned::default();
    for (meant, typed) in OWN_SLIPS {
        for _ in 0..15 {
            learned.slipped(&format!("a{typed}a"), &format!("a{meant}a"));
        }
    }
    for (label, learned) in [("before", Learned::default()), ("after", learned)] {
        let mut session = Session::new(learned);
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let (mut total, mut repaired, mut wrong) = (0, 0, 0);
        for line in chat_lines() {
            let mut words: Vec<String> = line.split(' ').map(str::to_string).collect();
            let (meant, typed) = OWN_SLIPS[rng.next(OWN_SLIPS.len())];
            let spots: Vec<usize> = (0..words.len())
                .filter(|&i| words[i].len() >= 4 && words[i].contains(meant))
                .collect();
            if spots.is_empty() {
                continue;
            }
            let at = spots[rng.next(spots.len())];
            let clean = words[at].clone();
            words[at] = clean.replacen(meant, typed, 1);
            total += 1;
            let out = type_line(&mut session, &words.join(" "));
            let got = out.get(at).map_or("", String::as_str);
            if got.eq_ignore_ascii_case(&clean) {
                repaired += 1;
            } else if got != words[at] {
                wrong += 1;
            }
        }
        println!(
            "chat own slips {label} learning: {total}, repaired {repaired}, made worse {wrong}"
        );
    }
}

#[test]
fn unknown_words_report() {
    let mut session = Session::new(Learned::default());
    let (mut total, mut changed) = (0, 0);
    for (line, word) in UNKNOWN.lines().filter_map(|l| l.split_once('\t')) {
        total += 1;
        let out = type_line(&mut session, line).join(" ");
        if !out.split(' ').any(|w| w == word) {
            changed += 1;
            println!("  unknown {word:?}: {line:?} became {out:?}");
        }
    }
    println!("unknown names, tools and Hinglish: {total}, changed: {changed}");
}

#[test]
fn romanized_report() {
    let mut session = Session::new(Learned::default());
    for (name, text) in [("romanized", ROMANIZED), ("mixed", MIXED)] {
        let (mut total, mut changed) = (0, 0);
        for line in text.lines() {
            let out = type_with(&mut session, line, ALL).join(" ");
            total += 1;
            if !out.eq_ignore_ascii_case(line) {
                changed += 1;
                println!("  {name} {line:?} became {out:?}");
            }
        }
        println!("clean {name} lines: {total}, changed: {changed}");
        assert_eq!(changed, 0, "clean {name} lines changed");
    }

    let (mut total, mut right, mut worse) = (0, 0, 0);
    for (typed, wanted) in ROMANIZED_TYPOS.lines().filter_map(|l| l.split_once('\t')) {
        let out = type_line(&mut session, typed).join(" ");
        total += 1;
        right += usize::from(out == wanted);
        worse += usize::from(out != wanted && out != typed);
        if out != wanted {
            println!("  romanized typo {typed:?} became {out:?}");
        }
    }
    println!("romanized typos: {total}, right: {right}, wrong fix: {worse}");
}

#[test]
fn grammar_leaves_clean_text_alone() {
    let mut grammar = Grammar::default();
    let mut flagged = 0;
    for line in lines().into_iter().chain(CHAT.lines().map(str::to_string)) {
        for fix in grammar.check(&line) {
            flagged += 1;
            println!(
                "  flagged {:?} -> {:?} in {line:?}: {}",
                &line[fix.start..fix.end],
                fix.replacement,
                fix.message
            );
        }
    }
    println!("grammar: {flagged} flags on clean text");
    assert_eq!(flagged, 0, "correct sentences were flagged");
}

#[test]
fn grammar_report() {
    let mut session = Session::new(Learned::default());
    let (mut total, mut right, mut wrong) = (0, 0, 0);
    for (typed, wanted) in GRAMMAR.lines().filter_map(|l| l.split_once('\t')) {
        total += 1;
        let got = type_with(&mut session, typed, ALL).join(" ");
        if got.eq_ignore_ascii_case(wanted) {
            right += 1;
            continue;
        }
        let changed = !got.eq_ignore_ascii_case(typed);
        wrong += usize::from(changed);
        let label = if changed { "became" } else { "left" };
        println!("  grammar {label} {got:?}, wanted {wanted:?}");
    }
    println!("grammar mistakes: {total}, right {right}, changed but not right {wrong}");
}

#[test]
fn clean_text_report() {
    let mut session = Session::new(Learned::default());
    for (label, text) in [("formal", CLEAN), ("chat", CHAT), ("casual", CASUAL)] {
        let (mut total, mut changed) = (0, 0);
        for line in text.lines().filter(|l| !l.is_empty()) {
            total += 1;
            let got = type_with(&mut session, line, ALL).join(" ");
            if !got.eq_ignore_ascii_case(line) {
                changed += 1;
                println!("  {label} {line:?} became {got:?}");
            }
        }
        println!("clean {label} lines with grammar on: {total}, changed {changed}");
    }
}

#[test]
fn real_word_slips_report() {
    let lexicon = Lexicon::bundled();
    let mut session = Session::new(Learned::default());
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let (mut total, mut repaired, mut wrong) = (0, 0, 0);
    for line in chat_lines() {
        let mut words: Vec<String> = line.split_whitespace().map(str::to_string).collect();
        let slip = (0..60).find_map(|_| {
            let at = rng.next(words.len());
            let word = &words[at];
            let plain = word.len() >= 3 && word.bytes().all(|b| b.is_ascii_lowercase());
            let slip = plain.then(|| typo(word, &mut rng))?;
            let common = lexicon.english(&slip).unwrap_or(0) > 5_000_000;
            (slip != *word && common).then_some((at, slip))
        });
        let Some((at, slip)) = slip else { continue };
        let clean = std::mem::replace(&mut words[at], slip.clone());
        total += 1;
        let out = type_with(&mut session, &words.join(" "), ALL);
        let got = out.get(at).map_or("", String::as_str);
        if got == clean {
            repaired += 1;
        } else if got != slip {
            wrong += 1;
            println!("  real {slip:?} became {got:?}, wanted {clean:?} in {line:?}");
        }
    }
    println!("slips that make another word: {total}, repaired {repaired}, made worse {wrong}");
}

#[test]
fn my_typos_report() {
    let mut session = Session::new(Learned::default());
    let (mut right, mut total) = (0, 0);
    for line in MINE.lines().filter(|l| !l.is_empty()) {
        let Some((typed, wanted)) = line.split_once('\t') else {
            continue;
        };
        total += 1;
        let got = type_line(&mut session, typed).join(" ");
        if got == wanted {
            right += 1;
        } else {
            println!("  {typed:?} became {got:?}, wanted {wanted:?}");
        }
    }
    println!("my typos: {right} of {total} lines right");
}
