//! Per-user deployment. Only the explicit default command opts into X11 login.
mod compositors;
mod desktop;
pub mod doctor;
mod elf;
mod login;
mod zed;
use std::ffi::OsString;
use std::io::Write;
use std::os::unix::{
    fs::{symlink, OpenOptionsExt},
    process::CommandExt,
};
use std::path::{Path, PathBuf};
use std::{env, fs, io, process::Command};

const MODULE: &str = "libnboard_gtk.so";
const MARKER: &str = "NBoard Rust 0.2\n";

struct Layout {
    home: PathBuf,
    bin: PathBuf,
    base: PathBuf,
    apps: PathBuf,
}
fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg)
}

fn location() -> io::Result<Layout> {
    let home = PathBuf::from(env::var_os("HOME").ok_or_else(|| invalid("HOME is missing"))?);
    let data = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".local/share"));
    for path in [&home, &data] {
        let value = path.to_str().ok_or_else(|| invalid("Use UTF-8 paths"))?;
        if !path.is_absolute() || value.contains(['\n', '\r', ':', '"', '\\']) {
            return Err(invalid("Invalid GTK path"));
        }
    }
    Ok(Layout {
        bin: home.join(".local/bin/nboard"),
        base: data.join("nboard-rust"),
        apps: data.join("applications"),
        home,
    })
}

fn write(path: &Path, bytes: &[u8], mode: u32) -> io::Result<()> {
    write_atomic(path, bytes, mode, false)
}

fn write_config(path: &Path, bytes: &[u8], original_mode: Option<u32>) -> io::Result<()> {
    write_atomic(
        path,
        bytes,
        original_mode.unwrap_or(0o644),
        original_mode.is_some(),
    )
}

// Write atomically so that a running process can keep the old mapping.
fn write_atomic(path: &Path, bytes: &[u8], mode: u32, preserve_mode: bool) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let parent = path
        .parent()
        .ok_or_else(|| invalid("Invalid destination"))?;
    fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(".nboard-{}.tmp", std::process::id()));
    let mut out = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(if preserve_mode { 0o600 } else { mode })
        .open(&tmp)?;
    let result = out
        .write_all(bytes)
        .and_then(|_| {
            // umask applies to new files. Restore the original permissions
            // of an existing config only after its contents are complete.
            if preserve_mode {
                out.set_permissions(fs::Permissions::from_mode(mode))?;
            }
            out.sync_all()
        })
        .and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

impl Layout {
    fn marker(&self) -> PathBuf {
        self.base.join("managed")
    }
    fn verify(&self) -> io::Result<()> {
        if fs::read_to_string(self.marker()).as_deref().ok() != Some(MARKER) {
            return Err(invalid("Run nboard install first"));
        }
        Ok(())
    }
    fn launcher(&self, id: &str) -> PathBuf {
        self.apps.join(format!("nboard-{id}.desktop"))
    }
    fn library(&self) -> PathBuf {
        self.base.join("gtk/4.0.0/immodules/libim-nboard.so")
    }
    fn qt_alias(&self) -> PathBuf {
        self.base.join("qt-protocol/ibus-daemon")
    }
    // The user removed the Zed binding. Later installations respect that.
    fn zed_off(&self) -> PathBuf {
        self.base.join("zed-off")
    }
    fn enabled(&self) -> bool {
        !self.base.join("disabled").exists()
    }
    fn install(&self) -> io::Result<()> {
        let exe = env::current_exe()?;
        let bin = fs::read(&exe)?;
        let main = elf::inspect(&bin)
            .filter(|image| image.loader.is_some() && image.abi.libc.is_some())
            .ok_or_else(|| {
                invalid(
                    "Use the desktop package for your architecture and libc, not the static CLI",
                )
            })?;
        let validate = |bytes: &[u8], module: bool| {
            if elf::inspect(bytes)
                .is_some_and(|image| image.abi == main.abi && image.loader.is_none() == module)
            {
                Ok(())
            } else {
                Err(invalid("NBoard binaries must have matching architectures and libc. Extract one desktop package into an empty directory"))
            }
        };
        let mut helpers = Vec::new();
        for name in ["nboard-qt", "nboard-xim", "nboard-wayland"] {
            match fs::read(exe.with_file_name(name)) {
                Ok(bytes) => {
                    validate(&bytes, false)?;
                    helpers.push((name, bytes))
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    // Optional helpers from a previous install remain in use.
                    let existing = self.base.join(name);
                    if existing.is_file() {
                        validate(&fs::read(existing)?, false)?;
                    }
                }
                Err(e) => return Err(e),
            }
        }
        let lib = exe.with_file_name(MODULE);
        let so = fs::read(lib)
            .map_err(|_| invalid("Build the workspace with cargo build --release --workspace"))?;
        validate(&so, true)?;
        let real = self.base.join("nboard");
        let alias = self.qt_alias();
        let target = Path::new("../nboard-qt");
        if alias.symlink_metadata().is_ok() && fs::read_link(&alias).as_deref().ok() != Some(target)
        {
            return Err(invalid("Unmanaged Qt compatibility file exists"));
        }
        if self.base.exists() {
            self.verify()?;
        }
        if self.bin.symlink_metadata().is_ok()
            && fs::read_link(&self.bin).ok() != Some(real.clone())
        {
            return Err(invalid("An unrelated ~/.local/bin/nboard already exists"));
        }
        let mut entries = vec![
            (
                "editor",
                "NBoard Telex",
                "accessories-text-editor",
                "editor",
            ),
            (
                "settings",
                "NBoard – Cài đặt",
                "preferences-desktop-keyboard",
                "settings",
            ),
            ("rollback", "NBoard – Tắt bộ gõ", "edit-undo", "rollback"),
            (
                "enable",
                "NBoard – Bật lại Telex",
                "input-keyboard",
                "enable",
            ),
        ];
        if helpers.iter().any(|(name, _)| *name == "nboard-wayland") {
            entries.push(("kwin", "NBoard Telex (Wayland)", "input-keyboard", "kwin"));
        }
        for (id, _, _, _) in &entries {
            let f = self.launcher(id);
            if f.exists() && !fs::read_to_string(f)?.contains("X-NBoard-Managed=true\n") {
                return Err(invalid("Unmanaged desktop file exists"));
            }
        }
        write(&self.marker(), MARKER.as_bytes(), 0o600)?;
        write(&self.library(), &so, 0o755)?;
        // GTK 2 takes GTK_IM_MODULE for one name, not for a list.
        let cache = format!(
            "\"{}\"\n\"nboard\" \"NBoard Telex\" \"nboard\" \"\" \"vi\"\n\
             \"nboard:ibus\" \"NBoard Telex\" \"nboard\" \"\" \"\"\n\n",
            self.library().display()
        );
        write(&self.base.join("immodules.cache"), cache.as_bytes(), 0o600)?;
        write(
            &self.base.join("LICENSE"),
            include_bytes!("../LICENSE"),
            0o644,
        )?;
        write(
            &self.base.join("THIRD-PARTY.md"),
            include_bytes!("../THIRD-PARTY.md"),
            0o644,
        )?;
        for (name, bytes) in helpers {
            write(&self.base.join(name), &bytes, 0o755)?;
        }
        // Qt's platform input plugin looks for a protocol provider by this
        // name before consulting IBUS_ADDRESS_FILE. Keep the alias private
        // to NBoard's directory. No file in /usr/bin or ~/.local/bin changes.
        if self.base.join("nboard-qt").is_file() && alias.symlink_metadata().is_err() {
            fs::create_dir_all(alias.parent().unwrap())?;
            symlink(target, alias)?;
        }
        write(&real, &bin, 0o755)?;
        fs::create_dir_all(self.bin.parent().unwrap())?;
        if !self.bin.exists() {
            symlink(&real, &self.bin)?;
        }
        let cmd = self
            .bin
            .display()
            .to_string()
            .replace('%', "%%")
            .replace('$', "\\\\$")
            .replace('\u{60}', "\\\\\u{60}");
        for (id, name, icon, options) in entries {
            let mut entry=format!("[Desktop Entry]\nType=Application\nName={name}\nExec=\"{cmd}\" {options}\nIcon={icon}\nCategories=Utility;TextEditor;\nTerminal=false\nX-NBoard-Managed=true\n");
            if id == "kwin" {
                entry.push_str("NoDisplay=true\nX-KDE-Wayland-VirtualKeyboard=true\n");
            }
            write(&self.launcher(id), entry.as_bytes(), 0o644)?;
        }
        let old_code = self.launcher("code");
        if fs::symlink_metadata(&old_code).is_ok_and(|meta| !meta.file_type().is_symlink())
            && fs::read_to_string(&old_code)
                .is_ok_and(|txt| txt.lines().any(|line| line == "X-NBoard-Managed=true"))
        {
            fs::remove_file(&old_code)?;
        }
        println!("{}", self.bin.display());
        Ok(())
    }
    fn remove(&self) -> io::Result<()> {
        self.verify()?;
        self.restore()?;
        self.unset_desktops()?;
        // An unreadable Zed keymap must not keep NBoard installed.
        if let Err(e) = zed::unbind() {
            eprintln!("Could not change Zed's keymap: {e}");
        }
        let alias = self.qt_alias();
        if fs::read_link(&alias).as_deref().ok() == Some(Path::new("../nboard-qt")) {
            fs::remove_file(alias)?;
        }
        if fs::read_link(&self.bin).ok() == Some(self.base.join("nboard")) {
            fs::remove_file(&self.bin)?;
        }
        for id in ["editor", "code", "settings", "rollback", "enable", "kwin"] {
            let entry = self.launcher(id);
            if fs::read_to_string(&entry).is_ok_and(|e| e.contains("X-NBoard-Managed=true\n")) {
                fs::remove_file(entry)?;
            }
        }
        for f in [
            self.zed_off(),
            self.library(),
            self.base.join("immodules.cache"),
            self.base.join("nboard"),
            self.base.join("nboard-qt"),
            self.base.join("nboard-xim"),
            self.base.join("nboard-wayland"),
            self.base.join("LICENSE"),
            self.base.join("THIRD-PARTY.md"),
            self.base.join("disabled"),
            self.preferences(),
            self.base.join("login-origin"),
        ] {
            if f.exists() {
                fs::remove_file(f)?;
            }
        }
        // A VS Code profile from a previous version may still hold user work.
        let old_profile = self.base.join("code");
        if old_profile.exists() {
            println!("Kept previous VS Code profile in {}", old_profile.display());
        }
        Ok(())
    }
    fn launch(&self, action: &str, args: &[OsString]) -> io::Result<()> {
        self.verify()?;
        let enabled = self.enabled();
        let mut command = match action {
            "qt" | "xim" if enabled => {
                let mut c = Command::new(self.base.join(format!("nboard-{action}")));
                if action == "qt" {
                    let provider = self.base.join("qt-protocol");
                    let mut paths: Vec<_> = env::split_paths(
                        &env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into()),
                    )
                    .collect();
                    if !paths.contains(&provider) {
                        paths.push(provider);
                        c.env(
                            "PATH",
                            env::join_paths(paths).map_err(|_| invalid("Invalid PATH"))?,
                        );
                    }
                }
                c.args(args);
                c
            }
            "code" => {
                let mut c = Command::new("code");
                c.arg("--new-window").arg("--").args(args);
                c
            }
            "editor" => {
                let mut c = Command::new("xed");
                c.arg("--standalone").args(args);
                c
            }
            _ => {
                let (name, argv) = args
                    .split_first()
                    .ok_or_else(|| invalid("Usage: nboard run PROGRAM [ARGS]"))?;
                let mut c = Command::new(name);
                c.args(argv);
                c
            }
        };
        if enabled {
            if !self.library().is_file() {
                return Err(invalid("Missing GTK module"));
            }
            let mut paths = vec![self.base.join("gtk")];
            if let Some(old) = env::var_os("GTK_PATH") {
                paths.extend(env::split_paths(&old).filter(|p| p != &self.base.join("gtk")));
            }
            command
                .env(
                    "GTK_PATH",
                    env::join_paths(paths).map_err(|_| invalid("Invalid GTK_PATH"))?,
                )
                .env("GTK_IM_MODULE_FILE", self.base.join("immodules.cache"))
                .env("GTK_IM_MODULE", "nboard");
        }
        Err(command.exec())
    }
}
pub fn dispatch(action: &str, args: &[OsString]) -> io::Result<()> {
    let l = location()?;
    match action {
        "install" => {
            l.install()?;
            // Zed then works however it is started. It is optional, so a
            // keymap that cannot be read must not fail the installation.
            if zed::present() && !l.zed_off().exists() {
                if let Err(e) = zed::bind() {
                    eprintln!("Skipped the Zed key binding: {e}");
                }
            }
            Ok(())
        }
        "default" => l.make_default(),
        "doctor" => {
            let mut well = true;
            for f in doctor::examine() {
                well &= f.good;
                println!("{} {}", if f.good { "✓" } else { "✗" }, f.what);
                if !f.advice.is_empty() {
                    println!("  → {}", f.advice);
                }
            }
            if well {
                Ok(())
            } else {
                Err(io::Error::other("see the lines marked ✗"))
            }
        }
        "uninstall" => l.remove(),
        "kwin" => {
            l.verify()?;
            if !l.enabled() {
                return Ok(());
            }
            Err(Command::new(l.base.join("nboard-wayland"))
                .arg("--kwin")
                .exec())
        }
        "rollback" | "enable" => {
            l.verify()?;
            if action == "rollback" {
                l.restore()?;
                l.unset_desktops()?;
                l.set_enabled(false)?;
            } else if l.preferences().exists() {
                return l.make_default();
            } else {
                l.set_enabled(true)?;
            }
            println!("Reopen apps for launcher changes. Log out and back in for desktop changes.");
            Ok(())
        }
        "use" => {
            l.verify()?;
            match args
                .first()
                .map(|a| a.to_str().ok_or_else(|| invalid("Invalid name")))
            {
                Some(name) => l.use_other(name?),
                None => {
                    let choice = l.im_choice();
                    println!(
                        "im-config: {} • available: nboard {}",
                        if choice.is_empty() { "(none)" } else { &choice },
                        login::im_config_list().unwrap_or_default().join(" ")
                    );
                    println!("Usage: nboard use nboard | ibus | fcitx5 | ...");
                    Ok(())
                }
            }
        }
        "zed" => {
            l.verify()?;
            match args.first().and_then(|a| a.to_str()) {
                None => {
                    let _ = fs::remove_file(l.zed_off());
                    zed::bind()
                }
                Some("remove") => {
                    write(&l.zed_off(), b"", 0o600)?;
                    zed::unbind()
                }
                _ => Err(invalid("Usage: nboard zed [remove]")),
            }
        }
        "status" => {
            l.verify()?;
            let choice = l.im_choice();
            let other = (!login::nboard_im(&choice))
                .then(|| format!("{choice} at next X11 login (nboard use nboard switches back)"));
            println!(
                "NBoard {} • {}{} • {}",
                env!("CARGO_PKG_VERSION"),
                if let Some(other) = &other {
                    other
                } else if l.enabled() && l.active() {
                    "default at next X11 login"
                } else if l.enabled() {
                    "enabled for NBoard launchers"
                } else {
                    "system default"
                },
                l.desktops()
                    .iter()
                    .map(|name| format!(" • {name}"))
                    .collect::<String>(),
                l.base.display()
            );
            Ok(())
        }
        _ => l.launch(action, args),
    }
}
