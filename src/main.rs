use std::io::{self, BufRead, Write};
mod install;
fn main() -> io::Result<()> {
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.first().and_then(|s| s.to_str()) {
        Some(
            cmd @ ("install" | "uninstall" | "default" | "rollback" | "enable" | "run" | "qt"
            | "xim" | "kwin" | "editor" | "code" | "status" | "use" | "zed"),
        ) => return install::dispatch(cmd, &args[1..]),
        Some("--help" | "-h") => {
            println!("NBoard Telex {}\n  nboard [convert] [TEXT]\n  nboard install | default | status | rollback | enable | uninstall\n  nboard use nboard | ibus | fcitx5 | ...\n  nboard run|qt|xim PROGRAM [ARGS]\n  nboard editor | code [FILES]\n  nboard zed [remove]\n  nboard kwin (launched by KWin)",env!("CARGO_PKG_VERSION"));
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
