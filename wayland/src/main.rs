//! Standalone Wayland input method. Select the compositor protocol explicitly.
mod browser;
mod editing;
mod keyboard;
mod wire;
fn main() -> std::io::Result<()> {
    nboard::settings::watch("");
    wire::run()
}
