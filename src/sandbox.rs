//! Flatpak applications whose own GTK never tells what a field is for. They
//! can ask for IBus instead, which NBoard answers, from their next start on.
//! Only the settings of this user change, and `nboard rollback` undoes it.
use crate::atomic::write_atomic;
use std::path::{Path, PathBuf};
use std::{fs, io};

const LINE: &str = "GTK_IM_MODULE=ibus";
const GROUP: &str = "[Environment]";

/// The application that `/.flatpak-info` in its sandbox belongs to.
fn application(info: &str) -> Option<&str> {
    let (_, group) = info.split_once("[Application]\n")?;
    let mut lines = group.lines().take_while(|l| !l.starts_with('['));
    let name = lines.find_map(|l| l.strip_prefix("name="))?;
    named(name).then_some(name)
}
/// It is also the name of a file.
fn named(name: &str) -> bool {
    let known = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
    !name.is_empty() && !name.starts_with('.') && name.chars().all(known)
}

/// Nothing to do if somebody has chosen for this application before.
fn added(old: &str) -> Option<String> {
    if old.contains("GTK_IM_MODULE") {
        return None;
    }
    if old.lines().any(|l| l == GROUP) {
        return Some(old.replacen(GROUP, &format!("{GROUP}\n{LINE}"), 1));
    }
    let gap = if old.is_empty() { "" } else { "\n" };
    Some(format!("{old}{gap}{GROUP}\n{LINE}\n"))
}
fn removed(text: &str) -> String {
    let text = text.replacen(&format!("{LINE}\n"), "", 1);
    match text.strip_suffix(&format!("{GROUP}\n")) {
        Some(rest) => rest.strip_suffix('\n').unwrap_or(rest).to_owned(),
        None => text,
    }
}

fn overrides(base: &Path) -> Option<PathBuf> {
    Some(base.parent()?.join("flatpak/overrides"))
}
fn list(base: &Path) -> PathBuf {
    base.join("flatpak-apps")
}

/// `base` is where NBoard is installed, `info` the file in the sandbox.
pub fn redirect(base: &Path, info: &str) -> io::Result<bool> {
    let (Some(name), Some(dir)) = (application(info), overrides(base)) else {
        return Ok(false);
    };
    let file = dir.join(name);
    let old = match fs::read_to_string(&file) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        old => old?,
    };
    let Some(new) = added(&old) else {
        return Ok(false);
    };
    // First, or a crash in between would leave a change nobody undoes.
    let mut names = fs::read_to_string(list(base)).unwrap_or_default();
    if !names.lines().any(|n| n == name) {
        names += name;
        names.push('\n');
        write_atomic(&list(base), names.as_bytes(), 0o600, false)?;
    }
    fs::create_dir_all(&dir)?;
    write_atomic(&file, new.as_bytes(), 0o644, false)?;
    Ok(true)
}

pub fn restore(base: &Path) -> io::Result<()> {
    let names = fs::read_to_string(list(base)).unwrap_or_default();
    let dir = overrides(base);
    for name in names.lines().filter(|n| named(n)) {
        let Some(file) = dir.as_ref().map(|d| d.join(name)) else {
            break;
        };
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        let rest = removed(&text);
        if rest.is_empty() {
            fs::remove_file(file)?;
        } else if rest != text {
            write_atomic(&file, rest.as_bytes(), 0o644, false)?;
        }
    }
    if !names.is_empty() {
        fs::remove_file(list(base))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_name_becomes_a_file() {
        let info = |name| format!("[Application]\nname={name}\nruntime=x\n\n[Instance]\n");
        assert_eq!(application(&info("org.a.B-c_1")), Some("org.a.B-c_1"));
        for bad in ["../x", "/etc/x", "", ".x", "a b"] {
            assert_eq!(application(&info(bad)), None);
        }
        assert_eq!(application("[Application]\n[Other]\nname=a\n"), None);
    }

    #[test]
    fn a_change_is_undone_without_a_trace() {
        for old in [
            "",
            "[Context]\nshared=network;\n",
            "[Environment]\nA=1\n",
            "[Environment]\nA=1\n\n[Context]\nsockets=x11;\n",
        ] {
            let new = added(old).unwrap();
            assert!(new.contains("[Environment]\nGTK_IM_MODULE=ibus\n"));
            assert_eq!(added(&new), None);
            assert_eq!(removed(&new), old);
        }
        assert_eq!(added("[Environment]\nGTK_IM_MODULE=xim\n"), None);
    }

    #[test]
    fn files_of_the_user_are_kept() {
        let root = std::env::temp_dir().join(format!("nboard-sandbox-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let base = root.join("nboard-rust");
        let dir = root.join("flatpak/overrides");
        fs::create_dir_all(&base).unwrap();
        fs::create_dir_all(&dir).unwrap();
        let info = |name| format!("[Application]\nname={name}\n");
        fs::write(dir.join("b"), "[Context]\nshared=network;\n").unwrap();
        fs::write(dir.join("c"), "[Environment]\nGTK_IM_MODULE=xim\n").unwrap();
        assert!(redirect(&base, &info("a")).unwrap());
        assert!(!redirect(&base, &info("a")).unwrap());
        assert!(redirect(&base, &info("b")).unwrap());
        assert!(!redirect(&base, &info("c")).unwrap());
        restore(&base).unwrap();
        restore(&base).unwrap();
        assert!(!dir.join("a").exists() && !list(&base).exists());
        let read = |name| fs::read_to_string(dir.join(name)).unwrap();
        assert_eq!(read("b"), "[Context]\nshared=network;\n");
        assert_eq!(read("c"), "[Environment]\nGTK_IM_MODULE=xim\n");
        fs::remove_dir_all(&root).unwrap();
    }
}
