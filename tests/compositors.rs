//! `nboard default`, `doctor` and `rollback` against real compositors without
//! a screen: the configuration they read has to start NBoard, and has to be
//! as before afterwards. Compositors that are not installed are left out.
use std::fs;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = Command::new("kill").arg(self.0.id().to_string()).status();
        let _ = self.0.wait();
    }
}
struct Home(PathBuf);
impl Home {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("nboard-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        fs::DirBuilder::new()
            .mode(0o700)
            .create(root.join("run"))
            .unwrap();
        Self(root)
    }
    fn command(&self, program: &Path) -> Command {
        let mut command = Command::new(program);
        command
            .env_clear()
            .env("HOME", &self.0)
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("XDG_RUNTIME_DIR", self.0.join("run"))
            .env("WLR_BACKENDS", "headless")
            .env("WLR_RENDERER", "pixman")
            .env("WLR_LIBINPUT_NO_DEVICES", "1")
            .stdin(Stdio::null());
        command
    }
    fn nboard(&self, action: &str, session: &[(String, String)]) -> String {
        let mut program = self.0.join(".local/bin/nboard");
        if action == "install" {
            program = env!("CARGO_BIN_EXE_nboard").into();
        }
        let mut command = self.command(&program);
        let out = command
            .arg(action)
            .envs(session.iter().cloned())
            .output()
            .unwrap();
        assert!(out.status.success(), "{action}: {out:?}");
        String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned()
    }
    /// The environment of the input method that the compositor has started.
    fn served(&self) -> Option<Vec<(String, String)>> {
        let program = self.0.join(".local/share/nboard-rust/nboard-wayland");
        let all = fs::read_dir("/proc").unwrap().flatten();
        let process = all
            .map(|p| p.path())
            .find(|p| fs::read_link(p.join("exe")).is_ok_and(|exe| exe == program))?;
        let env = fs::read(process.join("environ")).ok()?;
        let names = [
            "WAYLAND_DISPLAY",
            "SWAYSOCK",
            "LABWC_PID",
            "NIRI_SOCKET",
            "XDG_CURRENT_DESKTOP",
        ];
        let env: Vec<_> = env
            .split(|b| *b == 0)
            .filter_map(|v| std::str::from_utf8(v).ok()?.split_once('='))
            .filter(|(name, _)| names.contains(name))
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect();
        // It is empty for a moment while the program starts.
        env.iter()
            .any(|(name, _)| name == "WAYLAND_DISPLAY")
            .then_some(env)
    }
    fn wait(&self, wanted: bool) -> Option<Vec<(String, String)>> {
        let end = Instant::now() + Duration::from_secs(8);
        loop {
            let served = self.served();
            if served.is_some() == wanted || Instant::now() > end {
                return served;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn installed(program: &str) -> bool {
    let found = |dir: PathBuf| dir.join(program).is_file();
    std::env::split_paths(&std::env::var_os("PATH").unwrap()).any(found)
}

fn compositor(name: &str, program: &str, file: &str, before: Option<&str>) {
    if !installed(program) || program == "niri" && !installed("sway") {
        println!("SKIP {name} is not installed");
        return;
    }
    let version = Command::new(program).arg("--version").output().unwrap();
    if version.stdout.starts_with(b"labwc 0.7.1") {
        println!("SKIP {name} is too old for input methods");
        return;
    }
    let home = Home::new(&format!("{program}-{}", before.is_some()));
    let config = home.0.join(".config").join(file);
    if let Some(text) = before {
        fs::create_dir_all(config.parent().unwrap()).unwrap();
        fs::write(&config, text).unwrap();
        fs::set_permissions(&config, fs::Permissions::from_mode(0o740)).unwrap();
    }
    home.nboard("install", &[]);
    let said = home.nboard("default", &[]);
    if program == "sway" && before.is_none() && !Path::new("/etc/sway/config").is_file() {
        // Minimal distributions may ship Sway without a system config.
        // Installing an empty one would disable the user's key bindings.
        assert!(said.contains("Sway: no configuration yet"), "{said}");
        assert!(said.contains("nboard-wayland"), "{said}");
        assert!(!config.exists());
        home.nboard("uninstall", &[]);
        assert!(!config.exists());
        println!("PASS Sway missing system config leaves the user's config absent");
        return;
    }
    assert!(
        said.contains(&format!("{name}: ready at the next login")),
        "{said}"
    );
    let once = fs::read_to_string(&config).unwrap();
    home.nboard("default", &[]);
    assert_eq!(fs::read_to_string(&config).unwrap(), once, "added twice");

    let log = fs::File::create(home.0.join("log")).unwrap();
    let mut command = home.command(Path::new(program));
    let mut outer = None;
    if program == "niri" {
        // It has no mode without a screen, but runs in a window.
        let empty = home.0.join("empty");
        fs::write(&empty, "").unwrap();
        let mut sway = home.command(Path::new("sway"));
        sway.arg("-c").arg(empty);
        sway.stdout(Stdio::null()).stderr(Stdio::null());
        outer = Some(Running(sway.spawn().unwrap()));
        let end = Instant::now() + Duration::from_secs(5);
        while !home.0.join("run/wayland-1").exists() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(30));
        }
        command.env("WAYLAND_DISPLAY", "wayland-1");
        command.env("LIBGL_ALWAYS_SOFTWARE", "1");
    }
    let session = Running(command.stdout(Stdio::null()).stderr(log).spawn().unwrap());
    let served = home.wait(true);
    let log = fs::read_to_string(home.0.join("log")).unwrap();
    let served = served.unwrap_or_else(|| panic!("{name} did not start NBoard\n{log}"));
    std::thread::sleep(Duration::from_millis(300));
    assert!(home.served().is_some(), "{name} refused NBoard\n{log}");
    let doctor = home.nboard("doctor", &served);
    assert!(doctor.contains("nboard-wayland đang chạy"), "{doctor}");
    assert!(home.nboard("status", &[]).contains(name));

    // Going back and forth works in the session that is open.
    home.nboard("rollback", &served);
    assert!(home.wait(false).is_none(), "{name}: still running");
    let after = fs::read_to_string(&config).ok();
    assert_eq!(after.as_deref(), before);
    if before.is_some() {
        let mode = fs::metadata(&config).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o740);
    }
    let said = home.nboard("default", &served);
    assert!(said.contains(&format!("{name}: ready now")), "{said}");
    assert!(home.wait(true).is_some());
    home.nboard("uninstall", &served);
    assert!(home.wait(false).is_none(), "{name}: still running");
    assert_eq!(fs::read_to_string(&config).ok().as_deref(), before);
    drop(session);
    drop(outer);
    println!(
        "PASS {name} starts NBoard, own configuration: {}",
        before.is_some()
    );
}

#[test]
fn sway_with_a_configuration() {
    let text = "output * mode 800x600\n# nboard-wayland\nset $mod Mod4";
    compositor("Sway", "sway", "sway/config", Some(text));
}
#[test]
fn sway_without_one() {
    compositor("Sway", "sway", "sway/config", None);
}
#[test]
fn labwc_with_an_autostart_script() {
    let text = "#!/bin/sh\ntrue &\nexec sleep 1\n";
    compositor("labwc", "labwc", "labwc/autostart", Some(text));
}
#[test]
fn river_with_an_init_script() {
    let text = "#!/bin/sh\nexec sleep 1000";
    compositor("river", "river", "river/init", Some(text));
}
#[test]
fn niri_with_a_configuration() {
    let text = "// spawn-at-startup \"nboard-wayland\"\n";
    compositor("niri", "niri", "niri/config.kdl", Some(text));
}
#[test]
fn labwc_without_one() {
    compositor("labwc", "labwc", "labwc/autostart", None);
}
/// They write a first configuration with all the shortcuts, unless a file is
/// there. One with nothing but NBoard would leave the user without any.
#[test]
fn no_first_configuration_for_those_that_write_their_own() {
    for (name, program, folder) in [("niri", "niri", "niri"), ("Hyprland", "Hyprland", "hypr")] {
        if !installed(program) {
            println!("SKIP {name} is not installed");
            continue;
        }
        let home = Home::new(&format!("{program}-first"));
        home.nboard("install", &[]);
        let said = home.nboard("default", &[]);
        assert!(said.contains(&format!("Log in to {name} once")), "{said}");
        assert!(!home.0.join(".config").join(folder).exists());
        println!("PASS {name} writes its own first configuration");
    }
}
