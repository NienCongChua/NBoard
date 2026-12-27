//! Compositors that leave the choice of the input method to whoever starts
//! first: Sway, Hyprland, niri, labwc and river start NBoard from their own
//! configuration, COSMIC from the autostart folder. Only a marked block is
//! added, and only that block is taken out again.
use super::*;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::process::Stdio;
use std::thread::sleep;
use std::time::Duration;

const BEGIN: &str = ">>> NBoard Telex (managed) >>>";
const END: &str = "<<< NBoard Telex (managed) <<<";

pub(super) struct Compositor {
    pub(super) name: &'static str,
    programs: &'static [&'static str],
    /// Set in every session of this compositor, if anything is.
    session: &'static str,
    /// Below the configuration folder. The first one that exists counts.
    files: &'static [File],
}
struct File {
    path: &'static str,
    comment: &'static str,
    /// The command that starts a program, around its path.
    start: (&'static str, &'static str),
    /// Scripts can end early: the block goes first, after "#!".
    first: bool,
    /// Without a file of the user this one of the system counts, and is
    /// read by the following line of a new file. A script needs none.
    system: Option<(&'static str, &'static str)>,
}

const COMPOSITORS: [Compositor; 6] = [
    Compositor {
        name: "Sway",
        programs: &["sway"],
        session: "SWAYSOCK",
        files: &[File {
            path: "sway/config",
            comment: "#",
            start: ("exec ", ""),
            first: false,
            system: Some(("/etc/sway/config", "include /etc/sway/config")),
        }],
    },
    Compositor {
        name: "Hyprland",
        programs: &["Hyprland", "hyprland"],
        session: "HYPRLAND_INSTANCE_SIGNATURE",
        files: &[
            File {
                path: "hypr/hyprland.lua",
                comment: "--",
                start: (
                    "hl.on(\"hyprland.start\", function() hl.exec_cmd(\"",
                    "\") end)",
                ),
                first: true,
                system: None,
            },
            File {
                path: "hypr/hyprland.conf",
                comment: "#",
                start: ("exec-once = ", ""),
                first: false,
                system: None,
            },
        ],
    },
    Compositor {
        name: "niri",
        programs: &["niri"],
        session: "NIRI_SOCKET",
        files: &[File {
            path: "niri/config.kdl",
            comment: "//",
            start: ("spawn-at-startup \"", "\""),
            first: false,
            system: None,
        }],
    },
    Compositor {
        name: "labwc",
        programs: &["labwc"],
        session: "LABWC_PID",
        files: &[File {
            path: "labwc/autostart",
            comment: "#",
            start: ("", " >/dev/null 2>&1 &"),
            first: true,
            system: Some(("/etc/xdg/labwc/autostart", ". /etc/xdg/labwc/autostart")),
        }],
    },
    Compositor {
        name: "river",
        programs: &["river"],
        session: "",
        files: &[File {
            path: "river/init",
            comment: "#",
            start: ("", " >/dev/null 2>&1 &"),
            first: true,
            system: None,
        }],
    },
    Compositor {
        name: "COSMIC",
        programs: &["cosmic-comp"],
        session: "",
        files: &[],
    },
];

impl File {
    fn block(&self, program: &str, include: Option<&str>) -> String {
        let (before, after) = self.start;
        let mark = self.comment;
        let include = include.map(|line| format!("{line}\n")).unwrap_or_default();
        format!("{mark} {BEGIN}\n{include}{before}{program}{after}\n{mark} {END}\n")
    }
    /// Whether a line of the user already starts NBoard.
    fn by_hand(&self, text: &str) -> bool {
        text.lines()
            .map(str::trim_start)
            .any(|line| line.contains("nboard-wayland") && !line.starts_with(self.comment))
    }
    fn insert(&self, text: &str, block: &str) -> String {
        if !self.first {
            // `cut` finds out from the last line that none ended here.
            return if text.is_empty() || text.ends_with('\n') {
                format!("{text}{block}")
            } else {
                format!("{text}\n{}", block.trim_end())
            };
        }
        let shebang = text.starts_with("#!");
        let at = match text.find('\n') {
            Some(end) if shebang => end + 1,
            None if shebang => return format!("{text}\n{}", block.trim_end()),
            _ => 0,
        };
        format!("{}{block}{}", &text[..at], &text[at..])
    }
}
/// The text without the block of NBoard, or nothing if there is none.
fn cut(text: &str) -> io::Result<Option<String>> {
    let (at, end) = match (text.find(BEGIN), text.find(END)) {
        (None, None) => return Ok(None),
        (Some(at), Some(end))
            if at < end && text.rfind(BEGIN) == Some(at) && text.rfind(END) == Some(end) =>
        {
            (at, end)
        }
        _ => {
            return Err(invalid(
                "Invalid NBoard markers. Leaving the configuration untouched.",
            ))
        }
    };
    let last = text[end..].find('\n');
    let line = text[..at].rfind('\n');
    let from = line.map_or(0, |i| if last.is_some() { i + 1 } else { i });
    let to = last.map_or(text.len(), |i| end + i + 1);
    Ok(Some(format!("{}{}", &text[..from], &text[to..])))
}
/// Every one of these files quotes in its own way. Ordinary paths need none.
fn plain(path: &Path) -> Option<&str> {
    let ok = |c: char| c.is_alphanumeric() || "/._-+@".contains(c);
    path.to_str().filter(|path| path.chars().all(ok))
}
/// Files kept elsewhere, as by a manager of dotfiles, are not ours to change.
fn read(path: &Path) -> io::Result<Option<(String, u32)>> {
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if !meta.is_file() || meta.nlink() != 1 || meta.len() > 1024 * 1024 {
        return Err(invalid("the file is a link or unusual"));
    }
    Ok(Some((
        fs::read_to_string(path)?,
        meta.permissions().mode() & 0o777,
    )))
}

/// The compositor of this list that runs the current session.
pub(super) fn current() -> Option<&'static Compositor> {
    env::var_os("WAYLAND_DISPLAY").filter(|v| !v.is_empty())?;
    let named = |c: &&Compositor| desktop::running(c.name);
    let socket = |c: &&Compositor| !c.session.is_empty() && env::var_os(c.session).is_some();
    let known = COMPOSITORS.iter().find(named);
    let known = known.or_else(|| COMPOSITORS.iter().find(socket));
    if known.is_some() || desktop::running("GNOME") || desktop::running("KDE") {
        return known;
    }
    // river tells its programs nothing about itself.
    let processes = doctor::processes();
    let runs = |c: &&Compositor| processes.iter().any(|p| c.programs.contains(&p.as_str()));
    COMPOSITORS
        .iter()
        .filter(|c| c.session.is_empty())
        .find(runs)
}

impl Layout {
    fn wayland(&self) -> PathBuf {
        self.base.join("nboard-wayland")
    }
    fn cosmic(&self) -> PathBuf {
        self.config().join("autostart/nboard-wayland.desktop")
    }
    /// How to do it by hand.
    fn advise(&self, c: &Compositor, file: &File, why: &str) {
        let program = self.wayland().display().to_string();
        eprintln!(
            "{}: {why}. Add this line to {}:\n    {}{program}{}",
            c.name,
            self.config().join(file.path).display(),
            file.start.0,
            file.start.1
        );
    }
    fn set_compositor(&self, c: &Compositor) -> io::Result<bool> {
        if c.files.is_empty() {
            let entry = format!(
                "[Desktop Entry]\nType=Application\nName=NBoard Telex\nExec=\"{}\"\n\
                 OnlyShowIn={};\nNoDisplay=true\nX-NBoard-Managed=true\n",
                self.wayland().display().to_string().replace('%', "%%"),
                c.name
            );
            write(&self.cosmic(), entry.as_bytes(), 0o644)?;
            return Ok(true);
        }
        let exists = |f: &&File| self.config().join(f.path).symlink_metadata().is_ok();
        let old = |f: &File| f.system.filter(|(p, _)| Path::new(p).is_file());
        let new = |f: &&File| f.system.is_some() && (f.first || old(f).is_some());
        let files = c.files.iter();
        let Some(file) = files
            .clone()
            .find(exists)
            .or_else(|| files.clone().find(new))
        else {
            // With any file there, these would not write their own, and the
            // user would find no terminal and no shortcuts.
            if ["Hyprland", "niri"].contains(&c.name) {
                eprintln!(
                    "{0}: no configuration yet. Log in to {0} once, it then writes one. \
                     After that run: nboard default",
                    c.name
                );
            } else if let Some(file) = c.files.last() {
                self.advise(c, file, "no configuration yet");
            }
            return Ok(false);
        };
        let path = self.config().join(file.path);
        let (text, mode, include) = match read(&path) {
            Ok(Some((text, mode))) => (text, Some(mode), None),
            Ok(None) => (String::new(), None, old(file).map(|(_, line)| line)),
            Err(e) => {
                if !fs::read_to_string(&path).is_ok_and(|text| file.by_hand(&text)) {
                    self.advise(c, file, &e.to_string());
                    return Ok(false);
                }
                return Ok(true);
            }
        };
        let own = cut(&text)?;
        // Keep the line that reads the file of the system.
        let include = include.or_else(|| {
            let (_, line) = file.system?;
            let block = &text[text.find(BEGIN)?..text.find(END)?];
            block.lines().any(|l| l == line).then_some(line)
        });
        let rest = own.unwrap_or_else(|| text.clone());
        if file.by_hand(&rest) {
            return Ok(true);
        }
        let program = self.wayland();
        let Some(program) = plain(&program) else {
            self.advise(c, file, "the path needs quotes");
            return Ok(false);
        };
        let new = file.insert(&rest, &file.block(program, include));
        if new != text {
            write_config(&path, new.as_bytes(), mode)?;
        }
        Ok(true)
    }
    fn unset_compositor(&self, c: &Compositor) -> io::Result<()> {
        if c.files.is_empty() && Self::own(&self.cosmic()) {
            fs::remove_file(self.cosmic())?;
        }
        for file in c.files {
            let path = self.config().join(file.path);
            let Ok(Some((text, mode))) = read(&path) else {
                continue;
            };
            // Leave customized or incomplete blocks alone during rollback.
            if let Ok(Some(rest)) = cut(&text) {
                if rest.is_empty() {
                    fs::remove_file(&path)?;
                } else {
                    write_config(&path, rest.as_bytes(), Some(mode))?;
                }
            }
        }
        Ok(())
    }
    fn has_compositor(&self, c: &Compositor) -> bool {
        if c.files.is_empty() {
            return Self::own(&self.cosmic());
        }
        c.files.iter().any(|file| {
            fs::read_to_string(self.config().join(file.path)).is_ok_and(|text| file.by_hand(&text))
        })
    }

    /// The copies of NBoard that serve this session.
    fn serving(&self) -> Vec<String> {
        let display = env::var("WAYLAND_DISPLAY").unwrap_or_default();
        let here = format!("WAYLAND_DISPLAY={display}");
        let program = self.wayland().display().to_string();
        let all = fs::read_dir("/proc").into_iter().flatten().flatten();
        all.filter(|p| {
            if fs::read(p.path().join("cmdline"))
                .is_ok_and(|args| args.split(|v| *v == 0).nth(1) == Some(b"--accessibility"))
            {
                return false;
            }
            // An update leaves the old program running: "... (deleted)".
            let exe = fs::read_link(p.path().join("exe")).unwrap_or_default();
            let exe = exe.to_string_lossy();
            exe.strip_prefix(&program)
                .is_some_and(|rest| rest.is_empty() || rest == " (deleted)")
                && fs::read(p.path().join("environ"))
                    .is_ok_and(|all| all.split(|b| *b == 0).any(|v| v == here.as_bytes()))
        })
        .filter_map(|p| p.file_name().into_string().ok())
        .collect()
    }
    fn stop_serving(&self) {
        for pid in self.serving() {
            let _ = Command::new("kill").arg(&pid).status();
            for _ in 0..50 {
                if !Path::new("/proc").join(&pid).join("exe").exists() {
                    break;
                }
                sleep(Duration::from_millis(10));
            }
        }
    }
    /// Serve the session that runs now. The keyboard may be taken already.
    fn serve(&self) -> bool {
        self.stop_serving();
        let child = Command::new(self.wayland())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn();
        sleep(Duration::from_millis(400));
        child.is_ok_and(|mut child| matches!(child.try_wait(), Ok(None)))
    }

    pub(super) fn set_compositors(&self) {
        if !self.wayland().is_file() {
            return;
        }
        for c in &COMPOSITORS {
            if !c.programs.iter().any(|p| desktop::found(p)) {
                continue;
            }
            match self.set_compositor(c) {
                Ok(false) => {}
                Err(e) => eprintln!("{}: {e}", c.name),
                Ok(true) if current().is_some_and(|now| now.name == c.name) => {
                    if self.serve() {
                        println!("{}: ready now, and at every login.", c.name);
                    } else {
                        println!(
                            "{}: another input method has the keyboard. NBoard starts at the \
                             next login; stop the other one until then.",
                            c.name
                        );
                    }
                }
                Ok(true) => println!("{}: ready at the next login.", c.name),
            }
        }
    }
    pub(super) fn unset_compositors(&self) -> io::Result<()> {
        if current().is_some_and(|c| self.has_compositor(c)) {
            self.stop_serving();
        }
        COMPOSITORS
            .iter()
            .try_for_each(|c| self.unset_compositor(c))
    }
    pub(super) fn compositors(&self) -> impl Iterator<Item = &'static str> + '_ {
        let all = COMPOSITORS.iter();
        all.filter(|c| self.has_compositor(c)).map(|c| c.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str) -> &'static File {
        let all = COMPOSITORS.iter().flat_map(|c| c.files);
        all.into_iter().find(|f| f.path == path).unwrap()
    }

    #[test]
    fn blocks_go_in_and_out_without_a_trace() {
        let program = "/home/a/.local/share/nboard-rust/nboard-wayland";
        for c in &COMPOSITORS {
            for file in c.files {
                for text in ["", "a\n", "a\nb", "#!/bin/sh", "#!/bin/sh\na\nexec b\n"] {
                    let new = file.insert(text, &file.block(program, None));
                    assert!(file.by_hand(&new), "{new}");
                    assert_eq!(cut(&new).unwrap().as_deref(), Some(text));
                    assert_eq!(text.starts_with("#!"), new.starts_with("#!"));
                }
            }
        }
        // `exec` ends a script: the block has to come before it.
        let river = file("river/init");
        let new = river.insert("#!/bin/sh\nexec b\n", &river.block(program, None));
        assert!(new.find(program) < new.find("exec b"));
        let lua = file("hypr/hyprland.lua").block(program, None);
        assert!(lua.contains(&format!("function() hl.exec_cmd(\"{program}\") end)\n")));
    }

    #[test]
    fn a_line_of_the_user_counts_and_a_comment_does_not() {
        let sway = file("sway/config");
        assert!(sway.by_hand("exec ~/.local/share/nboard-rust/nboard-wayland\n"));
        assert!(!sway.by_hand("  # exec nboard-wayland\n"));
        assert!(!file("niri/config.kdl").by_hand("// spawn-at-startup \"nboard-wayland\"\n"));
        assert_eq!(cut("no block here\n").unwrap(), None);
    }

    #[test]
    fn malformed_blocks_are_not_removed() {
        for text in [
            format!("# {END}\n# {BEGIN}\n"),
            format!("# {BEGIN}\n# {BEGIN}\n# {END}\n"),
            format!("# {BEGIN}\n# {END}\n# {END}\n"),
            format!("# {BEGIN}\n"),
        ] {
            assert!(cut(&text).is_err());
        }
    }

    #[test]
    fn files_of_the_user_stay_as_they_are() {
        let root = env::temp_dir().join(format!("nboard-compositor-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let real = root.join("dotfiles");
        fs::write(&real, "x\n").unwrap();
        let link = root.join("config");
        symlink(&real, &link).unwrap();
        assert!(read(&link).is_err());
        assert_eq!(read(&real).unwrap().unwrap().0, "x\n");
        assert!(read(&root.join("none")).unwrap().is_none());
        assert_eq!(plain(Path::new("/home/thử/a.b")), Some("/home/thử/a.b"));
        assert_eq!(plain(Path::new("/home/a b/$x")), None);
        fs::remove_dir_all(&root).unwrap();
    }

    /// Every file comes back byte for byte, also with odd ends of lines.
    #[test]
    fn any_file_comes_back_byte_for_byte() {
        let mut seed = 0x4a5a5u64;
        let mut random = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as usize % n
        };
        let parts = [
            "\n",
            "\r\n",
            "#!/bin/sh",
            "a",
            "exec b",
            "exec",
            " ",
            "# x",
            "đ",
            "\t",
            "}",
            "\n\n",
            "--",
        ];
        for c in &COMPOSITORS {
            for file in c.files {
                let block = file.block("/home/a/nboard-wayland", None);
                for _ in 0..1_500 {
                    let text: String = (0..random(9)).map(|_| parts[random(parts.len())]).collect();
                    let new = file.insert(&text, &block);
                    assert_eq!(cut(&new).unwrap().as_deref(), Some(&*text), "{}", file.path);
                    assert!(file.by_hand(&new), "{} {text:?}", file.path);
                }
            }
        }
    }
}
