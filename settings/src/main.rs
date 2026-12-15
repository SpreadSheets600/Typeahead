//! Settings window for typeahead.exe. It only edits settings.json; the tray app picks changes up within a second.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod app;

#[cfg(windows)]
fn main() -> eframe::Result {
    app::run()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("typeahead-settings only runs on Windows");
}
