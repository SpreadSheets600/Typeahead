use std::{os::windows::process::CommandExt, process::Command};

use eframe::egui;
use engine::settings::Settings;

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn run() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([440.0, 560.0])
            .with_min_inner_size([380.0, 460.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Typeahead settings",
        options,
        Box::new(|_| Ok(Box::new(App::new()))),
    )
}

/// `reg.exe` is enough for one value and keeps the registry API out of this program.
fn reg(args: &[&str]) -> bool {
    Command::new("reg")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .is_ok_and(|o| o.status.success())
}

fn starts_with_windows() -> bool {
    reg(&["query", RUN_KEY, "/v", "Typeahead"])
}

fn set_start_with_windows(on: bool) -> bool {
    if !on {
        return reg(&["delete", RUN_KEY, "/v", "Typeahead", "/f"]);
    }
    let Ok(exe) = std::env::current_exe().map(|p| p.with_file_name("typeahead.exe")) else {
        return false;
    };
    let value = format!("\"{}\"", exe.display());
    reg(&[
        "add",
        RUN_KEY,
        "/v",
        "Typeahead",
        "/t",
        "REG_SZ",
        "/d",
        &value,
        "/f",
    ])
}

struct App {
    settings: Settings,
    new_app: String,
    startup: bool,
    status: String,
}

impl App {
    fn new() -> Self {
        Self {
            settings: Settings::load(),
            new_app: String::new(),
            startup: starts_with_windows(),
            status: String::new(),
        }
    }

    fn save(&mut self) {
        self.status = match self.settings.save() {
            Ok(()) => "Saved".into(),
            Err(e) => format!("Could not save: {e}"),
        };
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            let before = self.settings.clone();
            let s = &mut self.settings;

            ui.heading("Typeahead");
            ui.add_space(6.0);
            ui.checkbox(&mut s.enabled, "Suggest while I type");

            ui.add_space(10.0);
            ui.strong("Suggestions");
            ui.add(egui::Slider::new(&mut s.suggestions, 1..=5).text("shown at once"));
            ui.add(
                egui::Slider::new(&mut s.min_letters, 1..=4)
                    .text("letters before completing a word"),
            );
            ui.checkbox(&mut s.next_word, "Suggest the next word after a space");
            ui.label(
                "Tab takes the first suggestion, Ctrl+1 to Ctrl+5 take the others, or click one.",
            );

            ui.add_space(10.0);
            ui.strong("Look");
            ui.add(egui::Slider::new(&mut s.text_size, 12..=32).text("text size"));
            ui.checkbox(&mut s.dark, "Dark strip");

            ui.add_space(10.0);
            ui.strong("Privacy");
            ui.checkbox(&mut s.learn, "Learn from what I type");
            ui.label("Password fields are never read or learned.");

            ui.add_space(6.0);
            ui.label("Turn off in these programs (for example keepass.exe):");
            let mut remove = None;
            for (i, app) in s.excluded_apps.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(app);
                    if ui.small_button("Remove").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                s.excluded_apps.remove(i);
            }
            ui.horizontal(|ui| {
                let entry = ui.text_edit_singleline(&mut self.new_app);
                let enter = entry.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.button("Add").clicked() || enter) && !self.new_app.trim().is_empty() {
                    s.excluded_apps.push(std::mem::take(&mut self.new_app));
                }
            });

            ui.add_space(10.0);
            ui.strong("System");
            if ui
                .checkbox(&mut self.startup, "Start with Windows")
                .changed()
                && !set_start_with_windows(self.startup)
            {
                self.startup = !self.startup;
                self.status = "Could not change the startup setting".into();
            }

            ui.add_space(10.0);
            ui.label(&self.status);

            if *s != before {
                self.save();
            }
        });
    }
}
