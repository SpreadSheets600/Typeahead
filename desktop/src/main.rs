#![cfg_attr(windows, windows_subsystem = "windows")]

// Development entry point; the shipped program is typeahead.exe, which runs the editor with `--editor`.
fn main() -> std::process::ExitCode {
    ac_desktop::run()
}
