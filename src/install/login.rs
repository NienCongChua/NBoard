//! All desktop changes are scoped to the user and reversible. LightDM sources
//! .xsessionrc before im-config and before exporting the D-Bus environment.
use super::*;
use std::iter;
use std::os::unix::fs::{MetadataExt, PermissionsExt};

const BEGIN: &str = "# >>> NBoard Telex (managed) >>>";
const END: &str = "# <<< NBoard Telex (managed) <<<";

impl Layout {
    pub(super) fn profile(&self) -> PathBuf {
        // Debian's Xsession reads .xsessionrc. Fedora keeps the choice of the
        // input method in .xinputrc. Elsewhere display managers read .xprofile.
        let name = if self.home.join(".xsessionrc").exists()
            || Path::new("/etc/X11/Xsession.d").is_dir()
        {
            ".xsessionrc"
        } else if Path::new("/etc/X11/xinit/xinitrc.d/50-xinput.sh").exists() {
            ".xinputrc"
        } else {
            ".xprofile"
        };
        self.home.join(name)
    }
    pub(super) fn preferences(&self) -> PathBuf {
        self.base.join("use-at-login")
    }

    // Minimal POSIX configuration, sourced by the display manager. Do not eval
    // the output of a command. If the Qt endpoint fails, keep prior Qt settings.
    // It steps aside when im-config, or the desktop's input method settings,
    // chose another framework in ~/.xinputrc ("run_im ibus", "run_im fcitx5").
    // im-config itself keeps hands off once GTK_IM_MODULE is set.
    // A Snap brings its own modules for GTK: there "ibus" reaches nboard-qt.
    fn block(&self) -> String {
        let base = self.base.to_str().unwrap().replace('\'', "'\\''");
        format!(
            r#"
{BEGIN}
_nboard_base='{base}'
_nboard_im=
for _nboard_rc in "$HOME/.xinputrc" /etc/X11/xinit/xinputrc; do
    if [ -r "$_nboard_rc" ]; then
        while IFS= read -r _nboard_line || [ -n "$_nboard_line" ]; do
            _nboard_line=${{_nboard_line#"${{_nboard_line%%[![:blank:]]*}}"}}
            case "$_nboard_line" in
            run_im[[:blank:]]*)
                _nboard_im=${{_nboard_line#run_im}}
                _nboard_im=${{_nboard_im#"${{_nboard_im%%[![:blank:]]*}}"}}
                _nboard_im=${{_nboard_im%%[[:blank:]#]*}}
                ;;
            esac
        done < "$_nboard_rc"
        break
    fi
done
case "$_nboard_im" in
''|none|default|auto|REMOVE|nboard) ;;
*) _nboard_base= ;;
esac
if [ -n "$_nboard_base" ] && [ -n "$DISPLAY" ] && [ "${{XDG_SESSION_TYPE:-x11}}" = x11 ] &&
   [ -r "$_nboard_base/immodules.cache" ] && [ -r "$_nboard_base/gtk/4.0.0/immodules/libim-nboard.so" ] &&
   [ ! -e "$_nboard_base/disabled" ] && [ "${{NBOARD_SESSION-}}" != "$_nboard_base" ]; then
    export NBOARD_SESSION="$_nboard_base"
    export GTK_IM_MODULE=nboard:ibus GTK_IM_MODULE_FILE="$_nboard_base/immodules.cache"
    export GTK_PATH="$_nboard_base/gtk${{GTK_PATH:+:$GTK_PATH}}"
    if [ -x "$_nboard_base/nboard-xim" ]; then
        "$_nboard_base/nboard-xim" --session "$$" </dev/null >/dev/null 2>&1 &
        export XMODIFIERS="@im=nboard_$!"
    fi
    if [ -x "$_nboard_base/nboard-qt" ] &&
       _nboard_address=$("$_nboard_base/nboard-qt" --login "$$") && [ -r "$_nboard_address" ]; then
        unset IBUS_USE_PORTAL
        export PATH="${{PATH:-/usr/bin:/bin}}:$_nboard_base/qt-protocol"
        export IBUS_ADDRESS_FILE="$_nboard_address" IBUS_ENABLE_SYNC_MODE=1
        export QT_IM_MODULE=ibus QT_IM_MODULES=ibus
    fi
    unset _nboard_address
fi
unset _nboard_base _nboard_im _nboard_rc _nboard_line
{END}
"#
        )
    }
    // The block of 0.2.26 to 0.2.29, which left out programs in a Snap.
    fn block_v2(&self) -> String {
        self.block()
            .replace("GTK_IM_MODULE=nboard:ibus", "GTK_IM_MODULE=nboard")
    }
    fn earlier(&self) -> [String; 2] {
        [self.block_v1(), self.block_v2()]
    }
    // The block written by 0.2.25 and earlier, byte for byte, so that an
    // upgrade can replace it and rollback can still remove it.
    fn block_v1(&self) -> String {
        let base = self.base.to_str().unwrap().replace('\'', "'\\''");
        format!(
            r#"
{BEGIN}
_nboard_base='{base}'
if [ -n "$DISPLAY" ] && [ "${{XDG_SESSION_TYPE:-x11}}" = x11 ] &&
   [ -r "$_nboard_base/immodules.cache" ] && [ -r "$_nboard_base/gtk/4.0.0/immodules/libim-nboard.so" ] &&
   [ ! -e "$_nboard_base/disabled" ] && [ "${{NBOARD_SESSION-}}" != "$_nboard_base" ]; then
    export NBOARD_SESSION="$_nboard_base"
    export GTK_IM_MODULE=nboard GTK_IM_MODULE_FILE="$_nboard_base/immodules.cache"
    export GTK_PATH="$_nboard_base/gtk${{GTK_PATH:+:$GTK_PATH}}"
    if [ -x "$_nboard_base/nboard-xim" ]; then
        "$_nboard_base/nboard-xim" --session "$$" </dev/null >/dev/null 2>&1 &
        export XMODIFIERS="@im=nboard_$!"
    fi
    if [ -x "$_nboard_base/nboard-qt" ] &&
       _nboard_address=$("$_nboard_base/nboard-qt" --login "$$") && [ -r "$_nboard_address" ]; then
        unset IBUS_USE_PORTAL
        export PATH="${{PATH:-/usr/bin:/bin}}:$_nboard_base/qt-protocol"
        export IBUS_ADDRESS_FILE="$_nboard_address" IBUS_ENABLE_SYNC_MODE=1
        export QT_IM_MODULE=ibus QT_IM_MODULES=ibus
    fi
    unset _nboard_address
fi
unset _nboard_base
{END}
"#
        )
    }
    fn original(&self) -> io::Result<Option<(Vec<u8>, u32)>> {
        let p = self.profile();
        let meta = match p.symlink_metadata() {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        if !meta.is_file() || meta.nlink() != 1 || meta.len() > 1024 * 1024 {
            return Err(invalid(
                "Refusing to replace a linked or unusual login file",
            ));
        }
        Ok(Some((fs::read(p)?, meta.permissions().mode() & 0o777)))
    }
    pub(super) fn active(&self) -> bool {
        self.original().ok().flatten().is_some_and(|(bytes, _)| {
            iter::once(self.block())
                .chain(self.earlier())
                .any(|b| find(&bytes, b.as_bytes()).is_some())
        })
    }
    fn im_before(&self) -> PathBuf {
        self.base.join("im-config-before")
    }
    // Select `name` in ~/.xinputrc with im-config, which the desktop's input
    // method settings also use. im-config leaves $HOME unquoted: with a space
    // it writes to another file, so refuse that before running it. Check
    // the result the way the login block reads it.
    fn can_select_im(&self) -> io::Result<Vec<String>> {
        if self.home.to_string_lossy().contains(char::is_whitespace) {
            return Err(invalid(
                "im-config cannot handle a home directory with spaces. Edit ~/.xinputrc instead",
            ));
        }
        im_config_list()
    }
    fn select_im(&self, name: &str) -> io::Result<()> {
        self.can_select_im()?;
        let status = Command::new("im-config")
            .args(["-n", name])
            .env("HOME", &self.home)
            .status()
            .map_err(|e| invalid(&format!("im-config is needed to switch input methods: {e}")))?;
        if !status.success() || self.im_choice() != name {
            return Err(invalid("im-config did not update ~/.xinputrc"));
        }
        Ok(())
    }
    /// The input method chosen with im-config, as the login scripts read it:
    /// the last `run_im NAME` of ~/.xinputrc, else of the system file.
    pub(super) fn im_choice(&self) -> String {
        for path in [self.home.join(".xinputrc"), PathBuf::from(SYSTEM_XINPUTRC)] {
            if let Ok(bytes) = fs::read(&path) {
                return last_run_im(&String::from_utf8_lossy(&bytes));
            }
        }
        String::new()
    }
    // Another framework chosen in ~/.xinputrc makes the login block step
    // aside. Choosing NBoard resets that choice to "none" with im-config and
    // remembers it for rollback. Without im-config nothing reads the file.
    fn prefer_nboard(&self) -> io::Result<()> {
        let current = self.im_choice();
        if nboard_im(&current) {
            return Ok(());
        }
        if !self.home.join(".xinputrc").is_file() {
            return Err(invalid(&format!(
                "{SYSTEM_XINPUTRC} selects {current}. Run: im-config -n none"
            )));
        }
        if self.im_before().symlink_metadata().is_err() {
            write(&self.im_before(), format!("{current}\n").as_bytes(), 0o600)?;
        }
        self.select_im("none")?;
        println!("Input method: {current} -> NBoard (nboard rollback restores {current})");
        Ok(())
    }
    /// Use another input method framework from the next X11 login. NBoard
    /// stays installed: its launchers keep working, and `nboard use nboard`
    /// switches back.
    pub(super) fn use_other(&self, name: &str) -> io::Result<()> {
        if nboard_im(name) {
            return self.make_default();
        }
        self.unset_desktops()?;
        // Without im-config, giving the login file back is all there is.
        if im_config_list().is_err() {
            self.restore()?;
            println!("NBoard no longer replaces {name}. Switch back: nboard use nboard");
            return Ok(());
        }
        let available = self.can_select_im()?;
        if !available.iter().any(|a| a == name) {
            return Err(invalid(&format!(
                "{name} is not installed. Available with im-config: {}",
                available.join(", ")
            )));
        }
        self.select_im(name)?;
        if self.im_before().exists() {
            fs::remove_file(self.im_before())?;
        }
        println!(
            "{name} will be the input method at next X11 login. Switch back: nboard use nboard"
        );
        Ok(())
    }
    /// Every kind of session this computer offers.
    pub(super) fn make_default(&self) -> io::Result<()> {
        self.set_enabled(true)?;
        let login = self.activate();
        let desktops = self.set_desktops();
        // X11 and Wayland are independent: one that cannot be set up must not
        // keep the other from working.
        if self.desktops().is_empty() {
            login?;
        } else if let Err(e) = login {
            eprintln!("X11 login: {e}");
        }
        desktops
    }
    pub(super) fn activate(&self) -> io::Result<()> {
        self.verify()?;
        if !self.library().is_file() || !self.base.join("immodules.cache").is_file() {
            return Err(invalid("Missing GTK module. Reinstall NBoard first."));
        }
        let backup = self.base.join("login-backup");
        let original = self.original()?;
        let absent = original.is_none();
        let (mut bytes, mode) = original.unwrap_or((Vec::new(), 0o600));
        let block = self.block();
        let old = (self.earlier().into_iter())
            .find(|b| find(&bytes, b.as_bytes()).is_some())
            .unwrap_or_else(|| self.block_v1());
        // Before changing anything, make sure the im-config choice can be
        // set to NBoard as well (see prefer_nboard).
        let current = self.im_choice();
        if !nboard_im(&current) {
            if !self.home.join(".xinputrc").is_file() {
                return Err(invalid(&format!(
                    "{SYSTEM_XINPUTRC} selects {current}. Run: im-config -n none"
                )));
            }
            self.can_select_im()?;
        }
        if let Some(pos) = find(&bytes, old.as_bytes()) {
            // Upgrade the block of an earlier version in place. The backup of
            // the original .xsessionrc from that activation stays valid.
            bytes.splice(pos..pos + old.len(), block.bytes());
            write_atomic(&self.profile(), &bytes, mode, !absent)?;
            println!("Updated the NBoard login block");
        } else if find(&bytes, block.as_bytes()).is_none() {
            if find(&bytes, BEGIN.as_bytes()).is_some() || find(&bytes, END.as_bytes()).is_some() {
                return Err(invalid(
                    "NBoard block was customized. Leaving the login file untouched.",
                ));
            }
            // One immutable backup per activation. Preserve exact bytes, even
            // for files without a final newline. Never replace a previous backup.
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(io::Error::other)?
                .as_nanos();
            let version = backup.join(format!("{stamp}-{}", std::process::id()));
            fs::create_dir_all(&backup)?;
            fs::create_dir(&version)?;
            write(
                &version.join(if absent { "absent" } else { "xsessionrc" }),
                &bytes,
                0o600,
            )?;
            write(
                &version.join("mode"),
                format!("{mode:o}\n").as_bytes(),
                0o600,
            )?;
            write(
                &self.base.join("login-origin"),
                if absent { b"absent" } else { b"existing" },
                0o600,
            )?;
            bytes.extend_from_slice(block.as_bytes());
            write_atomic(&self.profile(), &bytes, mode, !absent)?;
            println!("Login backup: {}", version.display());
        }
        self.prefer_nboard()?;
        write(&self.preferences(), b"x11\n", 0o600)?;
        self.set_enabled(true)?;
        println!("NBoard will be the default for GTK and supported Qt apps at next X11 login.");
        Ok(())
    }
    pub(super) fn restore(&self) -> io::Result<()> {
        if !self.base.join("login-origin").exists() && !self.preferences().exists() {
            return Ok(());
        }
        let Some((mut bytes, mode)) = self.original()? else {
            return Ok(());
        };
        self.restore_im()?;
        let found = iter::once(self.block())
            .chain(self.earlier())
            .find_map(|b| find(&bytes, b.as_bytes()).map(|pos| (pos, b.len())));
        if let Some((pos, len)) = found {
            bytes.drain(pos..pos + len);
            if bytes.is_empty() && fs::read(self.base.join("login-origin"))? == b"absent" {
                fs::remove_file(self.profile())?;
            } else {
                write_atomic(&self.profile(), &bytes, mode, true)?;
            }
        } else if find(&bytes, BEGIN.as_bytes()).is_some() || find(&bytes, END.as_bytes()).is_some()
        {
            return Err(invalid(
                "NBoard login block was edited. Preserving the login file and the backup.",
            ));
        }
        Ok(())
    }
    // Give back the framework that NBoard replaced, unless the user has
    // chosen something else since.
    fn restore_im(&self) -> io::Result<()> {
        let Ok(before) = fs::read_to_string(self.im_before()) else {
            return Ok(());
        };
        let before = before.trim();
        if !before.is_empty() && !nboard_im(before) && nboard_im(&self.im_choice()) {
            self.select_im(before)?;
            println!("Input method: {before} restored for the next X11 login");
        }
        fs::remove_file(self.im_before())
    }
    pub(super) fn set_enabled(&self, on: bool) -> io::Result<()> {
        let path = self.base.join("disabled");
        if !on {
            write(&path, b"disabled\n", 0o600)?;
        } else if path.exists() {
            fs::remove_file(path)?;
        }
        Ok(())
    }
}
const SYSTEM_XINPUTRC: &str = "/etc/X11/xinit/xinputrc";

/// The im-config choices that leave X11 input to NBoard.
pub(super) fn nboard_im(name: &str) -> bool {
    matches!(name, "" | "none" | "default" | "auto" | "REMOVE" | "nboard")
}

// Same reading as the login block: the last `run_im NAME`, ignoring
// leading blanks and anything after the name.
fn last_run_im(text: &str) -> String {
    let blank = [' ', '\t'];
    let mut name = String::new();
    for line in text.lines() {
        let Some(rest) = line.trim_start_matches(blank).strip_prefix("run_im") else {
            continue;
        };
        if rest.starts_with(blank) {
            let rest = rest.trim_start_matches(blank);
            name = rest
                .split([' ', '\t', '#'])
                .next()
                .unwrap_or_default()
                .to_owned();
        }
    }
    name
}

pub(super) fn im_config_list() -> io::Result<Vec<String>> {
    let out = Command::new("im-config")
        .arg("-l")
        .output()
        .map_err(|e| invalid(&format!("im-config is needed to switch input methods: {e}")))?;
    Ok(String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .map(str::to_owned)
        .collect())
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|part| part == needle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn layout(root: &Path) -> Layout {
        let data = root.join("data");
        Layout {
            home: root.to_path_buf(),
            bin: root.join(".local/bin/nboard"),
            base: data.join("nboard-rust"),
            apps: data.join("applications"),
        }
    }
    fn scratch(name: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!("nboard-login-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_the_last_run_im_like_the_login_scripts() {
        assert_eq!(last_run_im("# im-config\nrun_im ibus\n# sig"), "ibus");
        assert_eq!(last_run_im("run_im fcitx5\nrun_im none"), "none");
        assert_eq!(last_run_im("  \trun_im\tfcitx5 # comment"), "fcitx5");
        assert_eq!(last_run_im("run_imx ibus\n#run_im ibus\nrun_im"), "");
        assert_eq!(last_run_im("run_im ibus#x"), "ibus");
        for own in ["", "none", "default", "auto", "REMOVE", "nboard"] {
            assert!(nboard_im(own));
        }
        for other in ["ibus", "fcitx5", "fcitx", "xim", "uim"] {
            assert!(!nboard_im(other));
        }
    }

    // Source the real login block in the shells there are, with errexit like
    // Xsession, and compare with the Rust reading of the same file.
    #[test]
    fn login_block_steps_aside_for_another_framework() {
        let root = scratch("block");
        let l = layout(&root);
        let modules = l.base.join("gtk/4.0.0/immodules");
        fs::create_dir_all(&modules).unwrap();
        fs::write(modules.join("libim-nboard.so"), b"").unwrap();
        fs::write(l.base.join("immodules.cache"), b"").unwrap();
        fs::write(root.join("rc"), l.block()).unwrap();
        let shells: Vec<_> = ["sh", "dash", "bash"]
            .into_iter()
            .filter(|s| Command::new(s).arg("-c").arg(":").status().is_ok())
            .collect();
        assert!(!shells.is_empty());
        for (xinputrc, own) in [
            (Some("run_im ibus\n"), false),
            (
                Some("# im-config\nrun_im fcitx5\n# im-config signature: x  -\n"),
                false,
            ),
            (Some("  run_im\txim"), false),
            (Some("run_im none\n"), true),
            (Some("run_im default\n"), true),
            (Some("run_im ibus\nrun_im none\n"), true),
            (Some(""), true),
        ] {
            let _ = fs::remove_file(root.join(".xinputrc"));
            if let Some(text) = xinputrc {
                fs::write(root.join(".xinputrc"), text).unwrap();
            }
            assert_eq!(nboard_im(&l.im_choice()), own, "{xinputrc:?}");
            for shell in &shells {
                let out = Command::new(shell)
                    .args([
                        "-ec",
                        ". \"$HOME/rc\"; echo \"${GTK_IM_MODULE-unset}|$#|$1|${_nboard_im-gone}\"",
                        "x",
                        "arg",
                    ])
                    .env_clear()
                    .env("HOME", &root)
                    .env("DISPLAY", ":9999")
                    .env("XDG_SESSION_TYPE", "x11")
                    .env("PATH", "/usr/bin:/bin")
                    .output()
                    .unwrap();
                let printed = String::from_utf8_lossy(&out.stdout);
                let want = if own {
                    "nboard:ibus|1|arg|gone\n"
                } else {
                    "unset|1|arg|gone\n"
                };
                assert!(out.status.success(), "{shell} {xinputrc:?}: {out:?}");
                assert_eq!(printed, want, "{shell} {xinputrc:?}");
            }
        }
        fs::remove_dir_all(root).unwrap();
    }

    // A login block from an earlier version is replaced in place, keeping
    // the user's own lines, and rollback removes the new block.
    #[test]
    fn upgrades_and_removes_an_earlier_login_block() {
        let root = scratch("upgrade");
        let l = layout(&root);
        let modules = l.base.join("gtk/4.0.0/immodules");
        fs::create_dir_all(&modules).unwrap();
        fs::write(modules.join("libim-nboard.so"), b"").unwrap();
        fs::write(l.base.join("immodules.cache"), b"").unwrap();
        fs::write(l.marker(), MARKER).unwrap();
        fs::write(root.join(".xinputrc"), "run_im none\n").unwrap();
        fs::write(l.base.join("login-origin"), b"existing").unwrap();
        let mut upgraded = String::new();
        for old in l.earlier() {
            fs::write(l.profile(), format!("# mine\n{old}# after\n")).unwrap();
            // Even a common umask of 022 would remove group write access
            // if replacing the file used only the creation mode.
            fs::set_permissions(l.profile(), fs::Permissions::from_mode(0o760)).unwrap();
            assert!(l.active());
            l.activate().unwrap();
            assert_eq!(l.original().unwrap().unwrap().1, 0o760);
            upgraded = fs::read_to_string(l.profile()).unwrap();
            assert_eq!(upgraded, format!("# mine\n{}# after\n", l.block()));
            assert!(l.active());
        }
        // Idempotent.
        l.activate().unwrap();
        assert_eq!(fs::read_to_string(l.profile()).unwrap(), upgraded);
        l.restore().unwrap();
        assert_eq!(l.original().unwrap().unwrap().1, 0o760);
        assert_eq!(
            fs::read_to_string(l.profile()).unwrap(),
            "# mine\n# after\n"
        );
        // An earlier block alone is removed too.
        fs::write(l.profile(), format!("# mine\n{}", l.block_v1())).unwrap();
        l.restore().unwrap();
        assert_eq!(fs::read_to_string(l.profile()).unwrap(), "# mine\n");
        fs::remove_dir_all(root).unwrap();
    }
}
