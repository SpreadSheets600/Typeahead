use std::{
    env, fs,
    io::{self, BufRead, Read, Write},
    path::PathBuf,
    process::ExitCode,
};

use engine::{Model, Speller, Store, edit};

const USAGE: &str = "usage: ac <command>
  learn [file...]          learn from files, or stdin if none
  suggest <text> [-k N]    next-word / word-completion suggestions
  correct <text>           spell-correct text
  stats                    show what has been learned
  forget --yes             delete everything learned
  repl                     interactive session with accept, fix and undo
db: $AC_DB, else ~/.local/share/ac/ac.db";

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn db_path() -> Result<PathBuf> {
    if let Some(p) = env::var_os("AC_DB") {
        return Ok(p.into());
    }
    let home = env::var_os("HOME").ok_or("HOME is not set; set AC_DB")?;
    let dir = PathBuf::from(home).join(".local/share/ac");
    fs::create_dir_all(&dir)?;
    Ok(dir.join("ac.db"))
}

fn open() -> Result<(Store, Model)> {
    let store = Store::open(&db_path()?)?;
    let model = store.load()?;
    Ok((store, model))
}

fn print_suggestions(model: &Model, before: &str, k: usize) {
    for (i, s) in model.suggest(before, k).iter().enumerate() {
        println!("  {}. {}  ({:.3})", i + 1, s.text, s.score);
    }
}

fn learn(files: &[String]) -> Result<()> {
    let (mut store, mut model) = open()?;
    let mut text = String::new();
    if files.is_empty() {
        io::stdin().read_to_string(&mut text)?;
    }
    for f in files {
        let content = fs::read_to_string(f)?;
        if f.ends_with(".md") {
            text.push_str(&engine::markdown::to_prose(&content));
        } else {
            text.push_str(&content);
        }
        text.push('\n');
    }
    model.learn(&text);
    store.save(&model)?;
    println!("learned {} words", model.vocab().len());
    Ok(())
}

fn suggest(args: &[String]) -> Result<()> {
    let (text, k) = match args {
        [t] => (t, 5),
        [t, flag, n] if flag == "-k" => (t, n.parse()?),
        _ => return Err(USAGE.into()),
    };
    print_suggestions(&open()?.1, text, k);
    Ok(())
}

fn correct(text: &str) -> Result<()> {
    let speller = Speller::new(open()?.1.vocab());
    println!("{}", edit::correct_text(&speller, text));
    Ok(())
}

fn stats() -> Result<()> {
    let model = open()?.1;
    println!(
        "words: {}\nngram entries: {}",
        model.vocab().len(),
        model.entries().count()
    );
    Ok(())
}

fn forget() -> Result<()> {
    let (mut store, mut model) = open()?;
    model.clear();
    store.save(&model)?;
    println!("forgot everything");
    Ok(())
}

const REPL_HELP: &str = "type text (appended as-is, keep your spaces)
  :1..:5  accept a suggestion    :fix  correct last word
  :undo   revert last edit       :commit  learn the line and start a new one
  :quit   exit";

fn repl() -> Result<()> {
    let (mut store, mut model) = open()?;
    let (mut buffer, mut history): (String, Vec<String>) = (String::new(), Vec::new());
    println!("{REPL_HELP}");
    loop {
        print_suggestions(&model, &buffer, 5);
        print!("> {buffer}");
        io::stdout().flush()?;
        let mut line = String::new();
        if io::stdin().lock().read_line(&mut line)? == 0 {
            break;
        }
        let line = line.trim_end_matches(['\n', '\r']);
        let Some(cmd) = line.strip_prefix(':') else {
            history.push(buffer.clone());
            buffer.push_str(line);
            continue;
        };
        match cmd {
            "quit" | "q" => break,
            "undo" => match history.pop() {
                Some(prev) => buffer = prev,
                None => println!("nothing to undo"),
            },
            "fix" => {
                let speller = Speller::new(model.vocab());
                match edit::fix_last_word(&speller, &buffer) {
                    Some(fixed) => {
                        history.push(std::mem::replace(&mut buffer, fixed));
                    }
                    None => println!("nothing to fix"),
                }
            }
            "commit" => {
                model.learn(&buffer);
                store.save(&model)?;
                buffer.clear();
                history.clear();
            }
            n => match n
                .parse::<usize>()
                .ok()
                .and_then(|n| model.suggest(&buffer, 5).into_iter().nth(n.wrapping_sub(1)))
            {
                Some(s) => {
                    let accepted = edit::accept(&buffer, &s.text);
                    history.push(std::mem::replace(&mut buffer, accepted));
                }
                None => println!("unknown command"),
            },
        }
    }
    Ok(())
}

fn run(args: &[String]) -> Result<()> {
    match args {
        [c, rest @ ..] if c == "learn" => learn(rest),
        [c, rest @ ..] if c == "suggest" => suggest(rest),
        [c, text] if c == "correct" => correct(text),
        [c] if c == "stats" => stats(),
        [c, y] if c == "forget" && y == "--yes" => forget(),
        [c] if c == "repl" => repl(),
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
