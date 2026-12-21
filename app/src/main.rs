#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg_attr(not(windows), allow(dead_code))]
mod settings;

#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() {
    win::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Typeahead runs on Windows");
}
