//! Which window Sway gives the keyboard to. Konsole does not say that it is a
//! terminal, and keys would reach it after the text that follows them.
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

const GET_TREE: u32 = 4;
const TERMINALS: [&str; 2] = ["org.kde.konsole", "org.kde.yakuake"];

pub fn in_terminal() -> bool {
    tree().is_some_and(|tree| focused(&tree).is_some_and(|app| TERMINALS.contains(&app)))
}

fn tree() -> Option<String> {
    let mut socket = UnixStream::connect(std::env::var_os("SWAYSOCK")?).ok()?;
    let limit = Some(Duration::from_millis(60));
    socket.set_read_timeout(limit).ok()?;
    socket.set_write_timeout(limit).ok()?;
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
            break;
        }
    }
    let (_, after) = rest.split_once("\"app_id\"")?;
    let at = after.len() - value(after)?;
    after[at..].strip_prefix('"')?.split('"').next()
}

#[cfg(test)]
mod tests {
    use super::focused;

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
}
