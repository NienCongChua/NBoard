use std::io::{self, BufRead, Write};
mod commands;
mod install;
mod window;
fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("nboard: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
fn run() -> io::Result<()> {
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.first().and_then(|s| s.to_str()) {
        Some(
            cmd @ ("install" | "uninstall" | "default" | "rollback" | "enable" | "run" | "qt"
            | "xim" | "direct" | "kwin" | "editor" | "code" | "status" | "use" | "zed"
            | "doctor"),
        ) => return install::dispatch(cmd, &args[1..]),
        Some(cmd @ ("set" | "macro" | "charset" | "learn")) => {
            return commands::dispatch(cmd, &args[1..])
        }
        Some("settings") => return window::run(),
        Some("--help" | "-h") => {
            println!("NBoard Telex {}\n  nboard [convert] [TEXT]\n  nboard settings\n  nboard set [KEY VALUE|default [PROGRAM]]\n  nboard macro [list | add KEY TEXT | remove KEY | import FILE]\n  nboard charset unicode|tcvn3|vni unicode|tcvn3|vni [FILE]\n  nboard learn FILE... | --forget\n  nboard install | default | status | rollback | enable | uninstall\n  nboard doctor (why it does or does not type)\n  nboard use nboard | ibus | fcitx5 | ...\n  nboard run|qt|xim PROGRAM [ARGS]\n  nboard direct [--keep] PROGRAM [ARGS] (X11, for a program without input methods)\n  nboard editor | code [FILES]\n  nboard zed [remove]\n  nboard kwin (launched by KWin)",env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("convert" | "--") => {
            args.remove(0);
        }
        _ => {}
    }
    if !args.is_empty() {
        println!(
            "{}",
            nboard::convert(&args.join(std::ffi::OsStr::new(" ")).to_string_lossy())
        );
        return Ok(());
    }
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let mut buf = String::new();
    while input.read_line(&mut buf)? > 0 {
        io::stdout().write_all(nboard::convert(&buf).as_bytes())?;
        buf.clear();
    }
    Ok(())
}
