//! Standalone Wayland input method. Select the compositor protocol explicitly.
mod browser;
mod editing;
mod gio;
mod keyboard;
mod service;
mod wire;
fn main() -> std::io::Result<()> {
    if std::env::args_os().nth(1).as_deref() == Some("--accessibility".as_ref()) {
        service::run();
        return Ok(());
    }
    nboard::settings::watch("");
    wire::run()
}
