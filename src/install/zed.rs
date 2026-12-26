//! `nboard zed` binds the key chord with which nboard-xim asks Zed for the
//! word before the caret (see xim/src/probe.rs). The user's own bindings and
//! comments stay byte for byte as they are.
use super::{invalid, write_config};
use std::{env, fs, io, os::unix::fs::PermissionsExt, path::PathBuf};

const START: &str = "\n  // >>> NBoard Telex (managed) >>>\n";
const END: &str = "  // <<< NBoard Telex (managed) <<<\n";
// A terminal would pass an unbound chord on to the shell, so it is bound to
// sending nothing. Vim's normal mode has no use for the chord.
const BINDINGS: &str = r#"  {
    "context": "Editor && !VimControl",
    "bindings": { "ctrl-alt-shift-f12": "editor::SelectToPreviousWordStart" }
  },
  {
    "context": "Terminal",
    "bindings": { "ctrl-alt-shift-f12": ["terminal::SendText", ""] }
  },
"#;

fn without(text: &str) -> Option<String> {
    let start = text.find(START)?;
    let end = start + text[start..].find(END)? + END.len();
    Some([&text[..start], &text[end..]].concat())
}

/// Insert the block right after the opening bracket of the list.
fn with(text: &str) -> Option<String> {
    let text = without(text).unwrap_or_else(|| text.to_owned());
    if text.trim().is_empty() {
        return Some(format!("[{START}{BINDINGS}{END}]\n"));
    }
    let mut at = 0;
    loop {
        let rest = &text[at..];
        at += rest.len() - rest.trim_start().len();
        let rest = &text[at..];
        if rest.starts_with('[') {
            at += 1;
            return Some(format!(
                "{}{START}{BINDINGS}{END}{}",
                &text[..at],
                &text[at..]
            ));
        }
        at += if rest.starts_with("//") {
            rest.find('\n')?
        } else if rest.starts_with("/*") {
            rest.find("*/")? + 2
        } else {
            return None;
        };
    }
}

fn keymap() -> io::Result<PathBuf> {
    let config = env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .ok_or_else(|| invalid("Missing HOME"))?;
    let path = config.join("zed/keymap.json");
    // Keep a link into a dotfiles directory.
    Ok(fs::canonicalize(&path).unwrap_or(path))
}

fn update(change: impl Fn(&str) -> Option<String>) -> io::Result<bool> {
    let path = keymap()?;
    let (old, mode) = match fs::read_to_string(&path) {
        Ok(text) => (
            text,
            Some(fs::metadata(&path)?.permissions().mode() & 0o777),
        ),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (String::new(), None),
        Err(e) => return Err(e),
    };
    match change(&old) {
        Some(new) if new.trim() == "[]" && !old.is_empty() => fs::remove_file(path)?,
        Some(new) if new != old => write_config(&path, new.as_bytes(), mode)?,
        Some(_) => {}
        None => return Ok(false),
    }
    Ok(true)
}

/// Zed has been used on this account.
pub(super) fn present() -> bool {
    keymap().is_ok_and(|path| path.parent().is_some_and(|dir| dir.is_dir()))
}

pub(super) fn bind() -> io::Result<()> {
    if !update(with)? {
        return Err(invalid("Zed's keymap.json is not a list; nothing changed"));
    }
    println!("Zed can now correct words typed earlier. Undo with: nboard zed remove");
    Ok(())
}

pub(super) fn unbind() -> io::Result<()> {
    update(without).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_block_is_added_once_and_removed_exactly() {
        for old in [
            "[]",
            "[\n]\n",
            "// my [keys]\n/* [ */ [\n  { \"bindings\": { \"ctrl-s\": null } }\n]\n",
        ] {
            let new = with(old).unwrap();
            assert_eq!(new.matches("SelectToPreviousWordStart").count(), 1);
            assert_eq!(with(&new).unwrap(), new);
            assert_eq!(without(&new).unwrap(), old);
        }
        assert!(with("").unwrap().starts_with("[\n  // >>> NBoard"));
        assert_eq!(with("{ \"a\": 1 }"), None);
        assert_eq!(without("[]"), None);
    }
}
