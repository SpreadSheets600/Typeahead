#![cfg_attr(windows, windows_subsystem = "windows")]

// Only the Windows front end uses it; the logic is OS-independent so it can be tested anywhere.
#[cfg_attr(not(windows), allow(dead_code))]
mod typing;

#[cfg(windows)]
mod win;

/// One program, two modes: the tray app, and the editor window (with the settings) the tray starts as a second process
/// so the window's memory is released when it closes.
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
