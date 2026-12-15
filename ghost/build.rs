// Embeds the app icon as resource 1: Explorer and the taskbar show it, GPUI uses it for windows, the tray loads it.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/icon.ico")
            .compile()
            .expect("embed the app icon");
    }
}
