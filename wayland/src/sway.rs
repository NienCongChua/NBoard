//! Which window the compositor gives the keyboard to. Konsole does not say
//! that it is a terminal, and keys would reach it after the text that follows
//! them. Only GTK keeps to itself that a field is for a password.
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

const GET_TREE: u32 = 4;
const TERMINALS: [&str; 2] = ["org.kde.konsole", "org.kde.yakuake"];

pub fn in_terminal() -> bool {
    tree().is_some_and(|tree| focused(&tree).is_some_and(|app| TERMINALS.contains(&app)))
}

/// Whether the focused window may belong to GTK, which includes Firefox.
pub fn uses_gtk() -> bool {
    let maps = pid().and_then(|pid| std::fs::read(format!("/proc/{pid}/maps")).ok());
    maps.map_or(true, |maps| has_gtk(&maps))
}

fn has_gtk(maps: &[u8]) -> bool {
    let name = b"/libgtk-";
    maps.windows(name.len()).any(|w| w == name)
}

fn pid() -> Option<u32> {
    let var = std::env::var_os;
    if var("SWAYSOCK").is_some() {
        return number(after_focus(&tree()?)?);
    }
    let (path, question) = if let Some(session) = var("HYPRLAND_INSTANCE_SIGNATURE") {
        let hypr = Path::new(&var("XDG_RUNTIME_DIR")?).join("hypr");
        (hypr.join(session).join(".socket.sock"), "j/activewindow")
    } else {
        (var("NIRI_SOCKET")?.into(), "\"FocusedWindow\"\n")
    };
    let mut socket = connect(&path)?;
    socket.write_all(question.as_bytes()).ok()?;
    let mut line = String::new();
    // Hyprland closes the socket after an answer of many lines, niri does not
    // and answers with one.
    let mut from = BufReader::new(socket);
    while from.read_line(&mut line).ok()? != 0 && !question.ends_with('\n') {}
    number(&line)
}

/// The next process there is.
fn number(text: &str) -> Option<u32> {
    let (_, after) = text.split_once("\"pid\"")?;
    let digits = after.trim_start().strip_prefix(':')?.trim_start();
    let end = digits.find(|c: char| !c.is_ascii_digit());
    digits[..end.unwrap_or(digits.len())].parse().ok()
}

fn connect(path: &Path) -> Option<UnixStream> {
    let socket = UnixStream::connect(path).ok()?;
    let limit = Some(Duration::from_millis(60));
    socket.set_read_timeout(limit).ok()?;
    socket.set_write_timeout(limit).ok()?;
    Some(socket)
}

fn tree() -> Option<String> {
    let mut socket = connect(Path::new(&std::env::var_os("SWAYSOCK")?))?;
    let mut head = *b"i3-ipc\0\0\0\0\0\0\0\0";
    head[10..].copy_from_slice(&GET_TREE.to_ne_bytes());
    socket.write_all(&head).ok()?;
    socket.read_exact(&mut head).ok()?;
    let size = u32::from_ne_bytes(head[6..10].try_into().ok()?) as usize;
    if &head[..6] != b"i3-ipc" || size > 8 << 20 {
        return None;
    }
    let mut body = vec![0; size];
    socket.read_exact(&mut body).ok()?;
    String::from_utf8(body).ok()
}

/// The application of the focused window. A window has no windows inside, so
/// the next name belongs to it.
fn focused(tree: &str) -> Option<&str> {
    let (_, after) = after_focus(tree)?.split_once("\"app_id\"")?;
    let name = after.trim_start().strip_prefix(':')?.trim_start();
    name.strip_prefix('"')?.split('"').next()
}

fn after_focus(tree: &str) -> Option<&str> {
    let value = |text: &'_ str| {
        text.trim_start()
            .strip_prefix(':')
            .map(str::trim_start)
            .map(str::len)
    };
    let mut rest = tree;
    loop {
        let (_, after) = rest.split_once("\"focused\"")?;
        let at = after.len() - value(after)?;
        rest = &after[at..];
        if rest.starts_with("true") {
            return Some(rest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{after_focus, focused, has_gtk, number};

    #[test]
    fn the_focused_window_is_found() {
        let tree = r#"{"focused":false,"nodes":[
            {"focused": false,"nodes":[],"app_id":"foot"},
            {"focused": true, "nodes": [], "app_id": "org.kde.konsole"},
            {"focused":false,"app_id":"x"}]}"#;
        assert_eq!(focused(tree), Some("org.kde.konsole"));
        // An X11 window has no such name.
        assert_eq!(focused(r#"{"focused":true,"app_id":null}"#), None);
        assert_eq!(focused(r#"{"focused":false,"app_id":"foot"}"#), None);
    }

    #[test]
    fn programs_with_gtk_are_known() {
        let tree = r#"{"focused":false,"pid":1,"nodes":[{"focused":true, "pid": 42}]}"#;
        assert_eq!(after_focus(tree).and_then(number), Some(42));
        let niri = r#"{"Ok":{"FocusedWindow":{"id":3,"app_id":"foot","pid":4711}}}"#;
        assert_eq!(number(niri), Some(4711));
        assert_eq!(number(r#"{"Ok":{"FocusedWindow":null}}"#), None);
        assert_eq!(number("{\n    \"pid\": -1\n}"), None);
        let line = |file| format!("7f00-7f10 r-xp 0 08:01 1  /usr/lib/{file}\n");
        let of = |file| has_gtk((line("libc.so.6") + &line(file)).as_bytes());
        assert!(of("libgtk-3.so.0.2404.29") && of("libgtk-4.so.1.600.2"));
        assert!(!of("libwayland-client.so.0"));
    }
}
