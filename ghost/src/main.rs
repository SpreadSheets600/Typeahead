#![cfg_attr(windows, windows_subsystem = "windows")]

// Only the Windows front end uses it; the logic is OS-independent so it can be tested anywhere.
#[cfg_attr(not(windows), allow(dead_code))]
mod typing;

#[cfg(windows)]
mod settings_ui;
#[cfg(windows)]
mod win;

/// One program, two modes: the tray app, and `--settings`, the settings window the tray opens as a second process
/// so the window's GPU memory is released when it closes.
#[cfg(windows)]
fn main() {
    if std::env::args().any(|a| a == "--settings") {
        settings_ui::run();
    } else {
        win::run();
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("typeahead's system-wide suggestions only run on Windows");
}
