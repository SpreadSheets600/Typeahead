#![cfg_attr(windows, windows_subsystem = "windows")]

// Only the Windows front end uses it; the logic is OS-independent so it can be tested anywhere.
#[cfg_attr(not(windows), allow(dead_code))]
mod typing;

#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() {
    win::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("typeahead's system-wide ghost text only runs on Windows");
}
