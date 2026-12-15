//! The settings window (`typeahead.exe --settings`). It only edits settings.json; the tray app picks changes up within a second.

use std::{cell::Cell, cell::RefCell, os::windows::process::CommandExt, process::Command, rc::Rc};

use engine::{dictionary::Dictionary, settings::Settings as Prefs};
use gpui_kit::{
    component::setting::{
        NumberFieldOptions, SettingField, SettingGroup, SettingItem, SettingPage, Settings,
    },
    *,
};

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

type Shared = Rc<RefCell<Prefs>>;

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
    let Ok(exe) = std::env::current_exe() else {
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

fn save(prefs: &Shared) {
    if let Err(e) = prefs.borrow().save() {
        eprintln!("could not save settings: {e}");
    }
}

fn switch(
    prefs: &Shared,
    get: fn(&Prefs) -> bool,
    set: fn(&mut Prefs, bool),
) -> SettingField<bool> {
    let (read, write) = (prefs.clone(), prefs.clone());
    SettingField::switch(
        move |_| get(&read.borrow()),
        move |on, _| {
            set(&mut write.borrow_mut(), on);
            save(&write);
        },
    )
}

fn number(
    prefs: &Shared,
    range: (f64, f64),
    get: fn(&Prefs) -> f64,
    set: fn(&mut Prefs, f64),
) -> SettingField<f64> {
    let (read, write) = (prefs.clone(), prefs.clone());
    let options = NumberFieldOptions {
        min: range.0,
        max: range.1,
        step: 1.0,
    };
    SettingField::number_input(
        options,
        move |_| get(&read.borrow()),
        move |value, _| {
            set(&mut write.borrow_mut(), value);
            save(&write);
        },
    )
}

struct SettingsView {
    prefs: Shared,
    dictionary: Rc<RefCell<Dictionary>>,
    startup: Rc<Cell<bool>>,
}

impl SettingsView {
    fn general(&self) -> SettingPage {
        let startup = self.startup.clone();
        let startup_set = self.startup.clone();
        SettingPage::new("General")
            .group(
                SettingGroup::new()
                    .title("Typeahead")
                    .item(
                        SettingItem::new(
                            "Suggest while I type",
                            switch(&self.prefs, |p| p.enabled, |p, v| p.enabled = v),
                        )
                        .description("Turn all suggestions on or off."),
                    )
                    .item(SettingItem::new(
                        "Start with Windows",
                        SettingField::switch(
                            move |_| startup.get(),
                            move |on, _| {
                                if set_start_with_windows(on) {
                                    startup_set.set(on);
                                }
                            },
                        ),
                    )),
            )
            .group(
                SettingGroup::new()
                    .title("Look")
                    .item(SettingItem::new(
                        "Text size",
                        number(
                            &self.prefs,
                            (12.0, 32.0),
                            |p| f64::from(p.text_size),
                            |p, v| p.text_size = v as u32,
                        ),
                    ))
                    .item(SettingItem::new(
                        "Dark suggestion strip",
                        switch(&self.prefs, |p| p.dark, |p, v| p.dark = v),
                    )),
            )
    }

    fn suggestions(&self) -> SettingPage {
        SettingPage::new("Suggestions").group(
            SettingGroup::new()
                .title("What to suggest")
                .item(
                    SettingItem::new(
                        "Suggestions shown",
                        number(
                            &self.prefs,
                            (1.0, 5.0),
                            |p| p.suggestions as f64,
                            |p, v| p.suggestions = v as usize,
                        ),
                    )
                    .description("Tab takes the first, Ctrl+1 to Ctrl+5 the others, or click one."),
                )
                .item(SettingItem::new(
                    "Letters before completing a word",
                    number(
                        &self.prefs,
                        (1.0, 4.0),
                        |p| p.min_letters as f64,
                        |p, v| p.min_letters = v as usize,
                    ),
                ))
                .item(SettingItem::new(
                    "Suggest the next word after a space",
                    switch(&self.prefs, |p| p.next_word, |p, v| p.next_word = v),
                )),
        )
    }

    fn autocorrect(&self) -> SettingPage {
        let (read, write) = (self.dictionary.clone(), self.dictionary.clone());
        SettingPage::new("Autocorrect")
            .group(
                SettingGroup::new()
                    .title("Corrections")
                    .item(
                        SettingItem::new(
                            "Fix typos when I finish a word",
                            switch(&self.prefs, |p| p.autocorrect, |p, v| p.autocorrect = v),
                        )
                        .description(
                            "Only clear slips like cna and dont. Backspace right after a fix undoes it and the word is never fixed again.",
                        ),
                    ),
            )
            .group(
                SettingGroup::new().title("My words").item(
                    SettingItem::new(
                        "Never change these words",
                        SettingField::input(
                            move |_| read.borrow().words().join(", ").into(),
                            move |text: SharedString, _| {
                                let words = text.split(',').map(str::to_string);
                                if let Err(e) = write.borrow_mut().replace(words) {
                                    eprintln!("could not save the dictionary: {e}");
                                }
                            },
                        ),
                    )
                    .description("Slang, names or Bengali written in English, separated by commas. Words you undo are added here."),
                ),
            )
    }

    fn privacy(&self) -> SettingPage {
        let (read, write) = (self.prefs.clone(), self.prefs.clone());
        SettingPage::new("Privacy").group(
            SettingGroup::new()
                .title("Learning")
                .item(
                    SettingItem::new(
                        "Learn from what I type",
                        switch(&self.prefs, |p| p.learn, |p, v| p.learn = v),
                    )
                    .description("Password fields are never read or learned."),
                )
                .item(
                    SettingItem::new(
                        "Leave these programs alone",
                        SettingField::input(
                            move |_| read.borrow().excluded_apps.join(", ").into(),
                            move |text: SharedString, _| {
                                write.borrow_mut().excluded_apps =
                                    text.split(',').map(str::to_string).collect();
                                save(&write);
                            },
                        ),
                    )
                    .description(
                        "Program names separated by commas, for example keepass.exe, bank.exe",
                    ),
                ),
        )
    }
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Settings::new("typeahead-settings")
            .searchable(false)
            .page(self.general())
            .page(self.suggestions())
            .page(self.autocorrect())
            .page(self.privacy())
    }
}

pub fn run() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(820.0), px(560.0)),
                    cx,
                ))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Typeahead settings".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let view = SettingsView {
                prefs: Rc::new(RefCell::new(Prefs::load())),
                dictionary: Rc::new(RefCell::new(
                    Dictionary::load().expect("the data folder exists"),
                )),
                startup: Rc::new(Cell::new(starts_with_windows())),
            };
            gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| view)).detach_and_log_err(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
        });
}
