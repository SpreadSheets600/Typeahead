#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(test)]
mod eval;
#[cfg_attr(not(windows), allow(dead_code))]
mod typing;

#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    if std::env::args().any(|a| a == "--editor" || a == "--settings") {
        return ac_desktop::run();
    }
    win::run();
    std::process::ExitCode::SUCCESS
}

#[cfg(not(windows))]
fn main() {
    eprintln!("typeahead's system-wide suggestions only run on Windows");
}
