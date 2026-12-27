#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg_attr(not(windows), allow(dead_code))]
mod hotkey;
#[cfg_attr(not(windows), allow(dead_code))]
mod settings;

#[cfg(windows)]
mod settings_app;
#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() {
    if std::env::args().any(|a| a == "--settings") {
        settings_app::run();
    } else {
        win::run();
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Typeahead runs on Windows");
}
