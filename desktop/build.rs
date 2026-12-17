fn main() {
    // The same icon as the tray app, for the exe and the taskbar.
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        winresource::WindowsResource::new()
            .set_icon("../ghost/assets/icon.ico")
            .compile()
            .expect("embed the icon");
    }
}
