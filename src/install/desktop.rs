//! Wayland desktops give the keyboard to one input method, chosen in the
//! settings of the desktop. NBoard sets that choice for this user only and
//! keeps what it replaced.
use super::*;

const UNIT: &str = "org.freedesktop.IBus.session.GNOME.service";
const QT_UNIT: &str = "nboard-qt-env.service";
/// Qt before 6.7 cannot use the protocol of GNOME for text. Its own plugin
/// for IBus reaches NBoard directly. Newer versions read the second variable
/// and prefer Wayland. Only GNOME may see these: elsewhere Qt would find
/// nobody to talk to. Applications inherit them from the shell, which starts
/// after this target.
const QT_TEXT: &str = "[Unit]\n\
    Description=NBoard Telex for Qt applications in GNOME\n\
    PartOf=graphical-session.target\n\
    Before=gnome-session-pre.target gnome-session-manager.target\n\n\
    [Service]\n\
    Type=oneshot\n\
    RemainAfterExit=yes\n\
    ExecStart=/usr/bin/env systemctl --user set-environment QT_IM_MODULE=ibus \"QT_IM_MODULES=wayland;ibus\"\n\
    ExecStop=/usr/bin/env systemctl --user unset-environment QT_IM_MODULE QT_IM_MODULES\n\n\
    [Install]\n\
    WantedBy=gnome-session-pre.target\n";
const PORTAL: &str = "org.freedesktop.portal.IBus.service";
const MANAGED: &str = "# X-NBoard-Managed=true\n";

pub(super) fn found(program: &str) -> bool {
    env::var_os("PATH")
        .is_some_and(|path| env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}
fn quiet(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}
pub(super) fn running(desktop: &str) -> bool {
    env::var("XDG_CURRENT_DESKTOP").is_ok_and(|names| {
        names
            .split(':')
            .any(|name| name.eq_ignore_ascii_case(desktop))
    })
}

impl Layout {
    pub(super) fn config(&self) -> PathBuf {
        env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| self.home.join(".config"))
    }
    fn unit(&self) -> PathBuf {
        self.config().join("systemd/user").join(UNIT)
    }
    fn unit_link(&self) -> PathBuf {
        self.config()
            .join("systemd/user/gnome-session.target.wants")
            .join(UNIT)
    }
    fn qt_unit(&self) -> PathBuf {
        self.config().join("systemd/user").join(QT_UNIT)
    }
    fn qt_link(&self) -> PathBuf {
        self.config()
            .join("systemd/user/gnome-session-pre.target.wants")
            .join(QT_UNIT)
    }
    fn autostart(&self) -> PathBuf {
        self.config().join("autostart/nboard-gnome.desktop")
    }
    /// The session bus starts this service when a program in the sandbox of
    /// Flatpak or Snap asks for IBus. The folder of the user counts first.
    fn portal(&self) -> PathBuf {
        let data = self.base.parent().unwrap_or(&self.home);
        data.join("dbus-1/services").join(PORTAL)
    }
    /// Only advertise the fallback on wlroots installations without a
    /// system launcher. Never replace a file belonging to another package.
    fn accessibility(&self, enable: bool) -> io::Result<()> {
        let file = self.portal().with_file_name("org.a11y.Bus.service");
        let program = self.base.join("nboard-wayland");
        if file.symlink_metadata().is_ok() && !Self::own(&file) {
            return Ok(());
        }
        if enable && program.is_file() {
            let text = format!(
                "{MANAGED}[D-BUS Service]\nName=org.a11y.Bus\nExec=\"{}\" --accessibility\n",
                program.display()
            );
            write(&file, text.as_bytes(), 0o644)?;
        } else if Self::own(&file) {
            fs::remove_file(file)?;
        }
        Ok(())
    }
    fn set_portal(&self) -> io::Result<()> {
        let program = self.base.join("nboard-qt");
        let file = self.portal();
        if !program.is_file() || file.symlink_metadata().is_ok() && !Self::own(&file) {
            return Ok(());
        }
        let text = format!(
            "{MANAGED}[D-BUS Service]\nName=org.freedesktop.portal.IBus\nExec=\"{}\" --portal\n",
            program.display()
        );
        write(&file, text.as_bytes(), 0o644)?;
        if !found("flatpak") && !found("snap") {
            return Ok(());
        }
        // GTK lets the bus start the service. Qt only looks whether it runs.
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=NBoard Telex (Flatpak, Snap)\n\
             Exec=\"{}\" --portal\nNoDisplay=true\nX-NBoard-Managed=true\n",
            program.display().to_string().replace('%', "%%")
        );
        write(&self.portal_start(), entry.as_bytes(), 0o644)?;
        self.stop_helper("nboard-qt", "--portal");
        if env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some() {
            // It leaves at once where another service has the name.
            let null = std::process::Stdio::null;
            let _ = Command::new(program)
                .arg("--portal")
                .stdin(null())
                .stdout(null())
                .stderr(null())
                .process_group(0)
                .spawn();
        }
        Ok(())
    }
    fn portal_start(&self) -> PathBuf {
        self.config().join("autostart/nboard-portal.desktop")
    }
    fn stop_helper(&self, name: &str, option: &str) {
        let program = self.base.join(name).display().to_string();
        let command = format!("{program}\0{option}\0");
        for process in fs::read_dir("/proc").into_iter().flatten().flatten() {
            let same = fs::read(process.path().join("cmdline"));
            if same.is_ok_and(|line| line == command.as_bytes()) {
                if let Some(pid) = process.file_name().to_str() {
                    quiet("kill", &[pid]);
                }
            }
        }
    }
    fn unset_portal(&self) -> io::Result<()> {
        for file in [self.portal(), self.portal_start()] {
            if Self::own(&file) {
                fs::remove_file(file)?;
            }
        }
        self.stop_helper("nboard-qt", "--portal");
        Ok(())
    }
    fn kwin_before(&self) -> PathBuf {
        self.base.join("kwin-before")
    }
    pub(super) fn own(path: &Path) -> bool {
        fs::read_to_string(path).is_ok_and(|text| text.contains("X-NBoard-Managed=true\n"))
    }

    /// GNOME Shell asks systemd for this unit before it looks for a daemon
    /// itself. The file of the user counts before the one of the system.
    fn unit_text(&self) -> String {
        let program = self
            .base
            .join("nboard-qt")
            .display()
            .to_string()
            .replace('%', "%%")
            .replace('$', "$$");
        format!(
            "{MANAGED}\
             [Unit]\n\
             Description=NBoard Telex for GNOME\n\
             CollectMode=inactive-or-failed\n\
             Requisite=gnome-session-initialized.target\n\
             After=gnome-session-initialized.target\n\
             PartOf=gnome-session-initialized.target\n\
             Before=gnome-session.target\n\n\
             [Service]\n\
             Type=dbus\n\
             BusName=org.freedesktop.IBus\n\
             ExecStart=\"{program}\" --gnome\n\
             Restart=on-failure\n\
             TimeoutStartSec=10\n\
             TimeoutStopSec=5\n\
             Slice=session.slice\n\n\
             [Install]\n\
             WantedBy=gnome-session.target\n"
        )
    }
    fn set_gnome(&self) -> io::Result<bool> {
        if !found("gnome-shell") || !self.base.join("nboard-qt").is_file() {
            return Ok(false);
        }
        if !Path::new("/run/systemd/system").is_dir() {
            // Without systemd the desktop starts it like other session helpers.
            let program = self.base.join("nboard-qt").display().to_string();
            let entry = format!(
                "[Desktop Entry]\nType=Application\nName=NBoard Telex\nExec=\"{}\" --gnome\n\
                 OnlyShowIn=GNOME;\nNoDisplay=true\nX-NBoard-Managed=true\n",
                program.replace('%', "%%")
            );
            write(&self.autostart(), entry.as_bytes(), 0o644)?;
            return Ok(true);
        }
        let unit = self.unit();
        if unit.symlink_metadata().is_ok() && !Self::own(&unit) {
            return Err(invalid(&format!(
                "{} is not from NBoard. Leaving it untouched",
                unit.display()
            )));
        }
        write(&unit, self.unit_text().as_bytes(), 0o644)?;
        let link = self.unit_link();
        if link.symlink_metadata().is_err() {
            fs::create_dir_all(link.parent().unwrap())?;
            symlink(Path::new("..").join(UNIT), link)?;
        }
        write(
            &self.qt_unit(),
            format!("{MANAGED}{QT_TEXT}").as_bytes(),
            0o644,
        )?;
        let link = self.qt_link();
        if link.symlink_metadata().is_err() {
            fs::create_dir_all(link.parent().unwrap())?;
            symlink(Path::new("..").join(QT_UNIT), link)?;
        }
        quiet("systemctl", &["--user", "daemon-reload"]);
        Ok(true)
    }
    /// Start serving the running session. No new login is needed.
    fn start_gnome(&self) -> bool {
        running("GNOME") && quiet("systemctl", &["--user", "restart", UNIT])
    }
    fn unset_gnome(&self) -> io::Result<()> {
        if Self::own(&self.autostart()) {
            fs::remove_file(self.autostart())?;
        }
        if Self::own(&self.qt_unit()) {
            if running("GNOME") {
                quiet("systemctl", &["--user", "stop", QT_UNIT]);
            }
            fs::remove_file(self.qt_unit())?;
            let link = self.qt_link();
            if fs::read_link(&link).is_ok_and(|to| to == Path::new("..").join(QT_UNIT)) {
                fs::remove_file(link)?;
            }
        }
        if !Self::own(&self.unit()) {
            return Ok(());
        }
        fs::remove_file(self.unit())?;
        let link = self.unit_link();
        if fs::read_link(&link).is_ok_and(|to| to == Path::new("..").join(UNIT)) {
            fs::remove_file(link)?;
        }
        if running("GNOME") {
            quiet("systemctl", &["--user", "stop", UNIT]);
        }
        quiet("systemctl", &["--user", "daemon-reload"]);
        // The daemon of the system comes back, where there is one.
        if running("GNOME") {
            quiet("systemctl", &["--user", "start", UNIT]);
        }
        Ok(())
    }

    fn kwin(&self) -> Option<(&'static str, &'static str)> {
        [
            ("kwriteconfig6", "kreadconfig6"),
            ("kwriteconfig5", "kreadconfig5"),
        ]
        .into_iter()
        .find(|(write, read)| found(write) && found(read) && found("kwin_wayland"))
    }
    fn kwin_choice(read: &str) -> String {
        Command::new(read)
            .args(["--file", "kwinrc", "--group", "Wayland", "--key"])
            .arg("InputMethod")
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
            .unwrap_or_default()
    }
    fn choose_kwin(write: &str, value: &str) -> bool {
        let mut args = vec!["--file", "kwinrc", "--group", "Wayland", "--key"];
        args.push("InputMethod");
        if value.is_empty() {
            args.push("--delete");
            // Some versions want a value even with --delete.
            args.push("");
        } else {
            args.push(value);
        }
        let mut notify = vec!["--notify"];
        notify.extend(&args);
        quiet(write, &notify) || quiet(write, &args)
    }
    fn set_kwin(&self) -> io::Result<bool> {
        let Some((write_to, read)) = self.kwin() else {
            return Ok(false);
        };
        let entry = self.launcher("kwin");
        let Some(own) = entry.to_str().filter(|_| entry.is_file()) else {
            return Ok(false);
        };
        let before = Self::kwin_choice(read);
        if before == own {
            return Ok(true);
        }
        if self.kwin_before().symlink_metadata().is_err() {
            write(&self.kwin_before(), before.as_bytes(), 0o600)?;
        }
        Ok(Self::choose_kwin(write_to, own) && Self::kwin_choice(read) == own)
    }
    fn unset_kwin(&self) -> io::Result<()> {
        let Ok(before) = fs::read_to_string(self.kwin_before()) else {
            return Ok(());
        };
        if let Some((write_to, read)) = self.kwin() {
            if Some(Self::kwin_choice(read).as_str()) == self.launcher("kwin").to_str() {
                Self::choose_kwin(write_to, before.trim());
            }
        }
        fs::remove_file(self.kwin_before())
    }

    pub(super) fn set_desktops(&self) -> io::Result<()> {
        if self.set_gnome()? {
            if self.start_gnome() {
                println!("GNOME: ready now, in the applications that are open too.");
            } else {
                println!("GNOME: ready at the next login.");
            }
        }
        if self.set_kwin()? {
            println!("KDE Plasma (Wayland): NBoard is the virtual keyboard.");
        }
        self.set_compositors();
        let dirs = env::var_os("XDG_DATA_DIRS").unwrap_or_default();
        let installed = env::split_paths(&dirs)
            .chain([
                PathBuf::from("/usr/local/share"),
                PathBuf::from("/usr/share"),
            ])
            .any(|d| d.is_absolute() && d.join("dbus-1/services/org.a11y.Bus.service").exists());
        self.accessibility(!installed && self.compositors().next().is_some())?;
        self.set_portal()?;
        Ok(())
    }
    pub(super) fn unset_desktops(&self) -> io::Result<()> {
        self.unset_gnome()?;
        self.unset_compositors()?;
        self.accessibility(false)?;
        self.stop_helper("nboard-wayland", "--accessibility");
        self.unset_portal()?;
        nboard::sandbox::restore(&self.base)?;
        self.unset_kwin()
    }
    pub(super) fn desktops(&self) -> Vec<&'static str> {
        let mut all = Vec::new();
        if Self::own(&self.unit()) || Self::own(&self.autostart()) {
            all.push("GNOME");
        }
        if let Some((_, read)) = self.kwin() {
            if Some(Self::kwin_choice(read).as_str()) == self.launcher("kwin").to_str() {
                all.push("KDE Plasma");
            }
        }
        all.extend(self.compositors());
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_belongs_to_this_user_and_leaves_no_trace() {
        let root = env::temp_dir().join(format!("nboard-desktop-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let l = Layout {
            home: root.join("a b%c"),
            bin: root.join("bin/nboard"),
            base: root.join("a b%c/nboard-rust"),
            apps: root.join("applications"),
        };
        let text = l.unit_text();
        assert!(text.starts_with(MANAGED));
        assert!(text.contains("a b%%c/nboard-rust/nboard-qt\" --gnome\n"));
        assert!(text.contains("BusName=org.freedesktop.IBus\n"));
        let file = root.join("unit");
        fs::create_dir_all(&root).unwrap();
        fs::write(&file, &text).unwrap();
        assert!(Layout::own(&file));
        fs::write(&file, "[Service]\nExecStart=/usr/bin/ibus-daemon\n").unwrap();
        assert!(!Layout::own(&file));
        assert!(!Layout::own(&root.join("none")));
        fs::create_dir_all(&l.base).unwrap();
        fs::write(l.base.join("nboard-wayland"), "").unwrap();
        let service = l.portal().with_file_name("org.a11y.Bus.service");
        l.accessibility(true).unwrap();
        assert!(fs::read_to_string(&service)
            .unwrap()
            .contains("nboard-wayland\" --accessibility"));
        l.accessibility(false).unwrap();
        assert!(!service.exists());
        fs::write(&service, "other").unwrap();
        l.accessibility(true).unwrap();
        l.accessibility(false).unwrap();
        assert_eq!(fs::read_to_string(service).unwrap(), "other");
        fs::remove_dir_all(&root).unwrap();
    }
}
