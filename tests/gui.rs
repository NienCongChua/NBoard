//! GTK3 integration smoke test. The parent always starts a fresh Xvfb.
//! XTest delivers real events to that display only.
#[path = "gui/chromium.rs"]
mod chromium;
#[path = "gui/code.rs"]
mod code;
#[path = "gui/firefox.rs"]
mod firefox;
#[path = "gui/gnome.rs"]
mod gnome;
#[path = "gui/latency.rs"]
mod latency;
#[path = "gui/office.rs"]
mod office;
#[path = "gui/slow.rs"]
mod slow;
#[path = "gui/sway.rs"]
mod sway;
#[path = "gui/wayland.rs"]
mod wayland;
#[path = "gui/xim.rs"]
mod xim;
use std::ffi::{c_char, c_void, CStr, CString};
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;
use std::{
    env, fs,
    process::Command,
    ptr, thread,
    time::{Duration, Instant},
};

type P = *mut c_void;
#[link(name = "libgtk-3.so.0", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn gtk_init(argc: P, argv: P);
    fn gtk_window_new(kind: i32) -> P;
    fn gtk_entry_new() -> P;
    fn gtk_container_add(container: P, child: P);
    fn gtk_widget_show_all(w: P);
    fn gtk_window_present(w: P);
    fn gtk_widget_grab_focus(w: P);
    fn gtk_widget_destroy(w: P);
    fn gtk_events_pending() -> i32;
    fn gtk_main_iteration_do(block: i32) -> i32;
    fn gtk_entry_get_text(w: P) -> *const c_char;
    fn gtk_entry_set_text(w: P, data: *const c_char);
    fn gtk_entry_set_visibility(w: P, show: i32);
    fn gtk_editable_set_position(w: P, pos: i32);
    fn gtk_editable_select_region(w: P, start: i32, end: i32);
    fn gtk_widget_get_window(w: P) -> P;
}
#[link(name = "libgdk-3.so.0", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn gdk_x11_window_get_xid(window: P) -> usize;
}
#[link(name = "libX11.so.6", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn XOpenDisplay(name: *const c_char) -> P;
    fn XSetInputFocus(d: P, w: usize, revert: i32, time: usize) -> i32;
    fn XKeysymToKeycode(d: P, sym: usize) -> u8;
    fn XSync(d: P, discard: i32) -> i32;
    fn XCloseDisplay(d: P) -> i32;
}
#[link(name = "libXtst.so.6", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn XTestFakeKeyEvent(d: P, code: u32, down: i32, delay: usize) -> i32;
    fn XTestFakeMotionEvent(d: P, screen: i32, x: i32, y: i32, delay: usize) -> i32;
    fn XTestFakeButtonEvent(d: P, button: u32, down: i32, delay: usize) -> i32;
}

/// Chromium, or a browser made from it.
fn browser() -> std::ffi::OsString {
    env::var_os("NBOARD_TEST_BROWSER").unwrap_or_else(|| "chromium".into())
}

unsafe fn pump() {
    let until = Instant::now() + Duration::from_millis(45);
    while Instant::now() < until {
        // A saturated GTK queue on an emulated CPU can stay nonempty
        // for seconds. Return to the caller to measure actual progress.
        while gtk_events_pending() != 0 && Instant::now() < until {
            gtk_main_iteration_do(0);
        }
        thread::sleep(Duration::from_millis(1));
    }
}
unsafe fn test_field() {
    gtk_init(ptr::null_mut(), ptr::null_mut());
    let win = gtk_window_new(0);
    let entry = gtk_entry_new();
    gtk_container_add(win, entry);
    gtk_widget_show_all(win);
    gtk_window_present(win);
    gtk_widget_grab_focus(entry);
    pump();
    let d = XOpenDisplay(ptr::null());
    assert!(!d.is_null());
    XSetInputFocus(d, gdk_x11_window_get_xid(gtk_widget_get_window(win)), 2, 0);
    XSync(d, 0);
    pump();
    let set = |s: &str| {
        let text = CString::new(s).unwrap();
        gtk_entry_set_text(entry, text.as_ptr());
        gtk_editable_set_position(entry, -1);
    };
    let type_keys = |keys: &str| {
        for c in keys.chars() {
            let sym = if c == '\x08' { 0xff08 } else { c as usize };
            let code = XKeysymToKeycode(d, sym);
            assert_ne!(code, 0);
            let shift = XKeysymToKeycode(d, 0xffe1);
            let codes = [shift, code];
            let codes = &codes[usize::from(c != '@')..];
            for code in codes {
                assert_ne!(XTestFakeKeyEvent(d, (*code).into(), 1, 0), 0);
            }
            for code in codes.iter().rev() {
                assert_ne!(XTestFakeKeyEvent(d, (*code).into(), 0, 0), 0);
            }
        }
        XSync(d, 0);
    };
    let check = |keys: &str, expected: &str| {
        type_keys(keys);
        // On an emulated CPU, both the GTK and XIM 50-word bursts may
        // still be advancing after three seconds.
        // Only a longer *correct* prefix buys time. Repeated echoes or an
        // incorrect suffix cannot keep this test alive indefinitely.
        let burst = keys.len() > 100;
        let started = Instant::now();
        let limit = Duration::from_secs(3);
        let mut deadline = started + limit;
        let mut matched = 0;
        loop {
            pump();
            let text = CStr::from_ptr(gtk_entry_get_text(entry)).to_bytes();
            if text == expected.as_bytes() {
                break;
            }
            if burst {
                let prefix = text
                    .iter()
                    .zip(expected.as_bytes())
                    .take_while(|(a, b)| a == b)
                    .count();
                if prefix > matched {
                    matched = prefix;
                    deadline = (Instant::now() + limit).min(started + Duration::from_secs(12));
                }
            }
            if Instant::now() >= deadline {
                break;
            }
        }
        assert_eq!(
            CStr::from_ptr(gtk_entry_get_text(entry)).to_str().unwrap(),
            expected
        );
        if burst {
            println!(
                "{} burst settled after {} ms",
                env::var("GTK_IM_MODULE").unwrap(),
                started.elapsed().as_millis()
            );
        }
    };
    if latency::wanted() {
        let place = format!("GTK 3 X11 {}", env::var("GTK_IM_MODULE").unwrap());
        latency::entry(d, entry, &place);
        gtk_widget_destroy(win);
        XCloseDisplay(d);
        return;
    }
    if env::var_os("NBOARD_TEST_SETTINGS").is_some() {
        settings(d, entry, set, check);
        gtk_widget_destroy(win);
        XCloseDisplay(d);
        return;
    }
    check("visu\x08su", "visu");
    check("al ", "visual ");
    // XIM used to forward Shift and Ctrl presses back to Xlib, which sent
    // them again forever and then ignored every key.
    set("");
    let modifier = |sym: usize, down: i32| {
        let code = XKeysymToKeycode(d, sym);
        assert_ne!(code, 0);
        assert_ne!(XTestFakeKeyEvent(d, code.into(), down, 0), 0);
        XSync(d, 0);
    };
    modifier(0xffe1, 1);
    type_keys("dd");
    modifier(0xffe1, 0);
    check("aay vieetj", "Đây việt");
    modifier(0xffe3, 1);
    type_keys("a");
    modifier(0xffe3, 0);
    // End the word: plain XIM cannot see set("") clear the field below.
    check("x ", "x ");
    set("");
    check("daauf \x08ds", "đấu");
    if env::var("GTK_IM_MODULE").unwrap() == "xim" {
        extern "C" {
            fn gdk_window_get_origin(window: P, x: *mut i32, y: *mut i32) -> i32;
        }
        let (mut x, mut y) = (0, 0);
        gdk_window_get_origin(gtk_widget_get_window(win), &mut x, &mut y);
        XTestFakeMotionEvent(d, -1, x + 9, y + 16, 0);
        for down in [1, 0] {
            XTestFakeButtonEvent(d, 1, down, 0);
        }
        XSync(d, 0);
        pump();
        check("s", "sđấu");
        set("");
        check(" tir\x08eengs ddas\x08auf", " tiếng đầu");
        set("");
        check(" ddaaus", " đấu");
        check(" tieengs", " đấu tiếng");
        check(
            &" daauf \x08d".repeat(50),
            &format!(" đấu tiếng{}", " đầu".repeat(50)),
        );
        let companion = env::var_os("NBOARD_XIM_FD").is_some();
        if env::var_os("NBOARD_TEST_EXPECT_COMPANION").is_some() {
            assert!(companion);
        }
        if companion {
            set("ban");
            pump();
            xim::click(d, gtk_widget_get_window(win), 105, 16);
            check("s", "bán");
            set("ban");
            gtk_entry_set_visibility(entry, 0);
            pump();
            xim::click(d, gtk_widget_get_window(win), 82, 16);
            check("s", "bans");
            gtk_entry_set_visibility(entry, 1);
            set("mua dầu");
            pump();
            xim::click(d, gtk_widget_get_window(win), 120, 16);
            pump();
            gtk_editable_select_region(entry, 4, 7);
            check("s", "mua s");
            xim::entry(d, entry, set, type_keys, check);
        }
        gtk_widget_destroy(win);
        xim::multiline(d, companion, type_keys);
        XCloseDisplay(d);
        return;
    }
    set("");
    check("tir\x08eengs ddas\x08auf", "tiếng đầu");
    set("🙂 tie\u{302}\u{301}ng kia");
    gtk_editable_set_position(entry, 4);
    check("f", "🙂 tiềng kia");
    set("🙂 da\u{302}\u{300}u kia");
    gtk_editable_set_position(entry, 7);
    check("d", "🙂 đầu kia");
    if env::var("GTK_IM_MODULE").unwrap().starts_with("nboard") {
        set("cũ");
        gtk_editable_select_region(entry, 0, -1);
        check("wngs", "ứng");
    }
    set("🙂 mua dầu ăn");
    gtk_editable_set_position(entry, 9);
    check("d", "🙂 mua đầu ăn");
    // GTK 3 tells IBus about the caret, not about a selection.
    if env::var("GTK_IM_MODULE").unwrap() != "ibus" {
        gtk_editable_select_region(entry, 6, 9);
        check("s", "🙂 mua s ăn");
        gtk_editable_select_region(entry, 0, -1);
    } else {
        chromium::key(d, 'a' as usize, true);
    }
    check(
        "masssachusetts, cofffee, asssistant.",
        "massachusetts, coffee, assistant.",
    );
    set("");
    check("muaw luuw vieet \x08j", "mưa lưu việt");
    set("");
    check("thuow \x08r windows,", "thuở windows,");
    set("");
    gtk_entry_set_visibility(entry, 0);
    check("ddaauf", "ddaauf");
    gtk_entry_set_visibility(entry, 1);
    set("");
    check(
        "vans@vieetj.com ddawng.nhaapj@a.vn ",
        "vans@vieetj.com ddawng.nhaapj@a.vn ",
    );
    set("");
    check(&"tieengs ".repeat(50), &"tiếng ".repeat(50));
    gtk_widget_destroy(win);
    XCloseDisplay(d);
}
// The files are edited while the program runs, as the settings window does.
unsafe fn settings(d: P, entry: P, set: impl Fn(&str), check: impl Fn(&str, &str)) {
    let dir = PathBuf::from(env::var_os("XDG_CONFIG_HOME").unwrap()).join("nboard");
    let write = |config: &str| {
        fs::write(dir.join("config"), config).unwrap();
        thread::sleep(Duration::from_millis(600));
    };
    // XIM without a companion only learns about the field from the keys.
    let fresh = || {
        chromium::key(d, 0xff0d, false);
        pump();
        set("");
        pump();
    };
    check("open ddaay ", "open ddaay ");
    // Switching on converts the words just typed, and Backspace takes that
    // back.
    chromium::key(d, 0x20, true);
    check("", "open đây ");
    check("\x08", "open ddaay ");
    check("laf ", "open ddaay là ");
    write("");
    fresh();
    check("coongty dduowjcd ", "công ty được ");
    check("\x08", "công ty dduowjcd");
    check(" nhes ", "công ty dduowjcd nhé ");
    fresh();
    check("vn \x08\x08", "v");
    write("latex = on\nchat = on\nshort = on\ntypo = on\n");
    fresh();
    check("ko \\ne khoog phmi ", "không ≠ không phim ");
    write("guess = on\n");
    fresh();
    check("toi di hoc sinh ", "tôi đi học sinh ");
    check("\x08", "tôi đi học sinh");
    write("");
    fresh();
    check("ddaay laf vn ", "đây là Việt Nam ");
    fresh();
    check(
        "toois nay hocj react hooks owr nhaf ",
        "tối nay học react hooks ở nhà ",
    );
    fresh();
    check("cd /usr/share/fonts ", "cd /usr/share/fonts ");
    fresh();
    check("main.ts dduowjcd ", "main.ts được ");
    write("method = vni\ntone = new\n");
    fresh();
    check("tieng61 viet65 hoa2 d9uong72 ", "tiếng việt hoà đường ");
    fresh();
    check("nam 2026 ", "nam 2026 ");
    write("vim = on\n");
    fresh();
    check("ddi", "đi");
    chromium::key(d, 0xff1b, false);
    // The entry has no modes, so it shows the commands. "f" takes an
    // argument, and typing goes on after "a".
    check("jfsa", "đijfsa");
    fresh();
    check("aas", "ấ");
    println!("PASS settings, {}", env::var("GTK_IM_MODULE").unwrap());
    let _ = entry;
}
struct Workspace(PathBuf);
impl Drop for Workspace {
    fn drop(&mut self) {
        // Private directory, created by this test. Desktop services may
        // finish writing cache files just after the session bus exits.
        for _ in 0..10 {
            if fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            thread::sleep(Duration::from_millis(40));
        }
        eprintln!("Temporary test directory remains at {}", self.0.display());
    }
}
// `nboard use` in a home directory without spaces, which im-config needs.
fn switch_input_methods(parent: &std::path::Path) {
    let plain = env::temp_dir().join(format!("nboard-use-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&plain).unwrap();
    assert!(parent.is_dir());
    let run = |exe: &std::ffi::OsStr, args: &[&str]| {
        Command::new(exe)
            .args(args)
            .env_clear()
            .env("HOME", &plain)
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap()
    };
    let bin = plain.join(".local/bin/nboard");
    let ok = |args: &[&str]| {
        let out = run(bin.as_os_str(), args);
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let login = || {
        let out = Command::new("sh")
            .args([
                "-ec",
                ". \"$HOME/.xsessionrc\"; echo \"${GTK_IM_MODULE-unset}\"",
            ])
            .env_clear()
            .env("HOME", &plain)
            .env("PATH", "/usr/bin:/bin")
            .env("DISPLAY", ":9999")
            .env("XDG_SESSION_TYPE", "x11")
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    };
    assert!(run(env!("CARGO_BIN_EXE_nboard").as_ref(), &["install"])
        .status
        .success());
    fs::write(plain.join(".xsessionrc"), "export MINE=1\n").unwrap();
    // A previous framework is replaced, remembered and given back.
    ok(&["use", "xim"]);
    assert!(ok(&["status"]).contains("xim at next X11 login"));
    ok(&["default"]);
    assert!(fs::read_to_string(plain.join(".xinputrc"))
        .unwrap()
        .contains("run_im none"));
    assert_eq!(login(), "nboard:ibus\n");
    ok(&["use", "xim"]);
    assert_eq!(login(), "unset\n");
    assert!(!run(bin.as_os_str(), &["use", "no-such-im"])
        .status
        .success());
    ok(&["use", "nboard"]);
    assert!(ok(&["status"]).contains("default at next X11 login"));
    assert_eq!(login(), "nboard:ibus\n");
    ok(&["rollback"]);
    assert!(fs::read_to_string(plain.join(".xinputrc"))
        .unwrap()
        .contains("run_im xim"));
    assert_eq!(
        fs::read_to_string(plain.join(".xsessionrc")).unwrap(),
        "export MINE=1\n"
    );
    ok(&["uninstall"]);
    fs::remove_dir_all(&plain).unwrap();
    println!("PASS nboard use with im-config: xim, nboard, rollback");
}

fn plain_session() -> &'static str {
    if env::var_os("NBOARD_TEST_PLAIN").is_some() {
        "0"
    } else {
        "1"
    }
}

const BUS: &str = r#"<!DOCTYPE busconfig PUBLIC
 "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen>
<policy context="default"><allow send_destination="*" eavesdrop="true"/>
<allow eavesdrop="true"/><allow own="*"/></policy></busconfig>
"#;

/// NBoard itself. It must not find the service of this computer if there is
/// none in the session, while GTK needs its data all the same.
fn nboard_wayland(home: &std::path::Path) -> Command {
    let mut command = Command::new(home.join("data/nboard-rust/nboard-wayland"));
    if env::var_os("NBOARD_TEST_NO_ATSPI").is_some() {
        command.env("XDG_DATA_DIRS", "/nowhere");
    }
    command
}

fn main() {
    if env::var_os("NBOARD_TEST_CODE_LOAD").is_some() {
        code::load();
        return;
    }
    if env::args().nth(1).as_deref() == Some("--firefox") {
        let home = PathBuf::from(env::var_os("HOME").unwrap());
        unsafe { firefox::run(&home) };
        return;
    }
    if env::args().nth(1).as_deref() == Some("--office") {
        let home = PathBuf::from(env::var_os("HOME").unwrap());
        unsafe { office::run(&home) };
        return;
    }
    if env::args().nth(1).as_deref() == Some("--code") {
        let home = PathBuf::from(env::var_os("HOME").unwrap());
        unsafe { code::run(&home) };
        return;
    }
    if env::args().nth(1).as_deref() == Some("--wayland") {
        let home = PathBuf::from(env::var_os("HOME").unwrap());
        unsafe {
            if env::var_os("NBOARD_TEST_GNOME").is_some() {
                gnome::run(&home);
            } else if env::var_os("NBOARD_TEST_KWIN").is_some() {
                wayland::kwin(&home);
            } else if env::var_os("NBOARD_TEST_SWAY").is_some() {
                sway::run(&home);
            } else {
                wayland::run(&home);
            }
        }
        return;
    }
    if env::args().nth(1).as_deref() == Some("--chromium") {
        let home = PathBuf::from(env::var_os("HOME").unwrap());
        unsafe {
            if latency::wanted() {
                latency::chromium(&home);
            } else {
                chromium::run(&home);
            }
        }
        return;
    }
    if env::args().nth(1).as_deref() == Some("--child") {
        let home = PathBuf::from(env::var_os("HOME").unwrap());
        assert!(home.join("private-test").is_file());
        assert!(matches!(
            env::var("GTK_IM_MODULE").unwrap().as_str(),
            "nboard" | "nboard:ibus" | "xim" | "ibus"
        ));
        assert!(env::var_os("XAUTHORITY").is_some());
        unsafe {
            test_field();
            if !latency::wanted() && env::var("GTK_IM_MODULE").unwrap() == "nboard" {
                sway::stubborn(0, "GTK 3 on X11");
            }
        }
        return;
    }
    let base = env::temp_dir().join(format!("NBoard 'thử' {}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&base).unwrap();
    let workspace = Workspace(base);
    let home = &workspace.0;
    fs::write(home.join("private-test"), b"").unwrap();
    let runtime = home.join("run");
    fs::DirBuilder::new().mode(0o700).create(&runtime).unwrap();
    let spawn = |exe: &std::ffi::OsStr| {
        let mut cmd = Command::new(exe);
        cmd.env("HOME", home)
            .env("XDG_DATA_HOME", home.join("data"))
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_CACHE_HOME", home.join("cache"))
            .env("XDG_RUNTIME_DIR", &runtime)
            .env("GDK_BACKEND", "x11")
            .env("GSETTINGS_BACKEND", "memory")
            .env("GIO_USE_VFS", "local")
            .env("NO_AT_BRIDGE", "1")
            .env("GTK_IM_MODULE", "simple")
            .env("XDG_SESSION_TYPE", "x11")
            // Chromium builds its accessibility tree where a session of
            // Debian, Ubuntu or Mint sets this variable.
            .env("QT_ACCESSIBILITY", plain_session())
            .env_remove("ACCESSIBILITY_ENABLED")
            .env_remove("GNOME_ACCESSIBILITY")
            .env_remove("NBOARD_SESSION")
            .env_remove("NBOARD_XIM_FD")
            .env_remove("NBOARD_TEST_EXPECT_COMPANION")
            .env_remove("IBUS_ADDRESS_FILE")
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_SOCKET")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("XAUTHORITY")
            .env_remove("SESSION_MANAGER")
            .env_remove("DBUS_SESSION_BUS_ADDRESS");
        cmd
    };
    let bin = home.join(".local/bin/nboard");
    assert!(spawn(env!("CARGO_BIN_EXE_nboard").as_ref())
        .arg("install")
        .status()
        .unwrap()
        .success());
    let cli = |cmd: &str| assert!(spawn(bin.as_os_str()).arg(cmd).status().unwrap().success());
    let compositors = [
        "NBOARD_TEST_WAYLAND",
        "NBOARD_TEST_SWAY",
        "NBOARD_TEST_GNOME",
    ];
    if compositors.iter().any(|v| env::var_os(v).is_some()) {
        let mut bus = None;
        if env::var_os("NBOARD_TEST_NO_ATSPI").is_some() {
            // Nothing can be started, as on a computer without at-spi2-core.
            let path = home.join("bus.conf");
            let mut config = BUS.to_owned();
            if env::var_os("NBOARD_TEST_EARLY_GTK").is_some() {
                let services = home.join("services");
                fs::create_dir(&services).unwrap();
                let helper = home.join("data/nboard-rust/nboard-wayland");
                fs::write(
                    services.join("org.a11y.Bus.service"),
                    format!(
                        "[D-BUS Service]\nName=org.a11y.Bus\nExec=/usr/bin/env XDG_DATA_DIRS=/nowhere \"{}\" --accessibility\n",
                        helper.display()
                    ),
                )
                .unwrap();
                config = config.replace(
                    "</busconfig>",
                    &format!(
                        "<servicedir>{}</servicedir></busconfig>",
                        services.display()
                    ),
                );
            }
            fs::write(&path, config).unwrap();
            bus = Some(format!("--config-file={}", path.display()));
        }
        assert!(spawn("xvfb-run".as_ref())
            .args(["-a", "-s", "-screen 0 1280x1024x24", "dbus-run-session"])
            .args(bus)
            .args(["--", "timeout", "240"])
            .arg(env::current_exe().unwrap())
            .arg("--wayland")
            .status()
            .unwrap()
            .success());
        cli("uninstall");
        assert!(!home.join("data/nboard-rust/nboard-wayland").exists());
        assert!(!home.join("data/applications/nboard-kwin.desktop").exists());
        return;
    }
    if latency::wanted() && env::var_os("NBOARD_TEST_CHROMIUM").is_none() {
        for mode in ["run", "xim"] {
            assert!(spawn("xvfb-run".as_ref())
                .args(["-a", "dbus-run-session", "--", "timeout", "240"])
                .arg(&bin)
                .arg(mode)
                .arg(env::current_exe().unwrap())
                .arg("--child")
                .status()
                .unwrap()
                .success());
        }
        cli("uninstall");
        return;
    }
    if env::var_os("NBOARD_TEST_FLATPAK").is_some() {
        cli("default");
        assert!(spawn("xvfb-run".as_ref())
            .args(["-a", "dbus-run-session", "--", "timeout", "60", "sh", "-c"])
            .args([include_str!("gui/flatpak.sh"), "sh"])
            .arg(env::current_exe().unwrap())
            .status()
            .unwrap()
            .success());
        cli("uninstall");
        println!("PASS GTK 3 in a Flatpak build sandbox through the IBus portal");
        return;
    }
    if env::var_os("NBOARD_TEST_PORTAL").is_some() {
        // As a program in a sandbox: it only sees the session bus, which
        // has to start NBoard.
        cli("default");
        let service = home.join("data/dbus-1/services/org.freedesktop.portal.IBus.service");
        assert!(service.is_file());
        // Keys that come while the bus is still at it go to the field directly.
        let start = r#"dbus-send --session --print-reply --dest=org.freedesktop.DBus / \
            org.freedesktop.DBus.StartServiceByName \
            string:org.freedesktop.portal.IBus uint32:0; sleep 0.3; exec "$1" --child"#;
        assert!(spawn("xvfb-run".as_ref())
            .args(["-a", "dbus-run-session", "--", "timeout", "60", "sh", "-c"])
            .args([start, "sh"])
            .arg(env::current_exe().unwrap())
            .env("GTK_IM_MODULE", "ibus")
            .env("IBUS_USE_PORTAL", "1")
            .status()
            .unwrap()
            .success());
        println!("PASS GTK 3 through the IBus portal");
        // A Snap may only reach these two folders, and newer versions of the
        // module give no key to a service without its name on the session bus.
        let plain = PathBuf::from(format!("/tmp/nboard-snap-{}", std::process::id()));
        fs::create_dir_all(&plain).unwrap();
        let login = spawn("xvfb-run".as_ref())
            .args(["-a", "dbus-run-session", "--", "timeout", "60", "sh", "-ec"])
            .arg(
                r#"IBUS_ADDRESS_FILE=$(HOME=$3 "$1" --login $$); export IBUS_ADDRESS_FILE
                case $IBUS_ADDRESS_FILE in "$3"/.config/ibus/bus/*) ;; *) exit 3 ;; esac
                grep -q "unix:path=$3/.cache/ibus/dbus-" "$IBUS_ADDRESS_FILE"
                sleep 0.5
                ! command -v dbus-send || dbus-send --session --print-reply --dest=org.freedesktop.DBus / \
                    org.freedesktop.DBus.GetNameOwner string:org.freedesktop.IBus
                "$2" --child"#,
            )
            .arg("sh")
            .arg(home.join("data/nboard-rust/nboard-qt"))
            .arg(env::current_exe().unwrap())
            .arg(&plain)
            .env("GTK_IM_MODULE", "ibus")
            .env("IBUS_ENABLE_SYNC_MODE", "1")
            .status()
            .unwrap();
        assert!(login.success());
        let left = || {
            let dirs = [".config/ibus/bus", ".cache/ibus"].map(|dir| plain.join(dir));
            dirs.iter()
                .any(|dir| fs::read_dir(dir).unwrap().next().is_some())
        };
        let end = Instant::now() + Duration::from_secs(5);
        while left() && Instant::now() < end {
            thread::sleep(Duration::from_millis(100));
        }
        assert!(!left(), "the login service left its files");
        fs::remove_dir_all(&plain).unwrap();
        println!("PASS GTK 3 through the service for Qt, where a Snap can reach it");
        cli("uninstall");
        assert!(!service.exists());
        assert!(!home.join("config/autostart/nboard-portal.desktop").exists());
        return;
    }
    let app = [
        ("NBOARD_TEST_CODE", "--code"),
        ("NBOARD_TEST_FIREFOX", "--firefox"),
        ("NBOARD_TEST_OFFICE", "--office"),
        ("NBOARD_TEST_CHROMIUM", "--chromium"),
    ]
    .into_iter()
    .find(|(variable, _)| env::var_os(variable).is_some());
    if let Some((_, child)) = app {
        assert!(spawn("xvfb-run".as_ref())
            .args(["-a", "dbus-run-session", "--", "timeout", "240"])
            .arg(&bin)
            .arg("run")
            .arg(env::current_exe().unwrap())
            .arg(child)
            .status()
            .unwrap()
            .success());
        cli("uninstall");
        return;
    }
    cli("rollback");
    let previous = spawn(bin.as_os_str())
        .args(["run", "printenv", "GTK_IM_MODULE"])
        .output()
        .unwrap();
    assert_eq!(previous.stdout, b"simple\n");
    cli("enable");
    let rc = home.join(".xsessionrc");
    let alias = home.join("data/nboard-rust/qt-protocol/ibus-daemon");
    assert_eq!(
        fs::read_link(&alias).unwrap(),
        PathBuf::from("../nboard-qt")
    );
    let identity = spawn(alias.as_os_str()).arg("--version").output().unwrap();
    assert!(identity.status.success() && identity.stdout.starts_with(b"NBoard "));
    let qt_path = spawn(bin.as_os_str())
        .args(["qt", "printenv", "PATH"])
        .output()
        .unwrap();
    assert!(qt_path.status.success());
    assert!(String::from_utf8(qt_path.stdout)
        .unwrap()
        .trim_end()
        .ends_with("/nboard-rust/qt-protocol"));
    cli("default");
    cli("rollback");
    assert!(!rc.exists());
    let original = b"# custom\nexport CUSTOM_TEST=original";
    fs::write(&rc, original).unwrap();
    cli("enable");
    let enabled = fs::read(&rc).unwrap();
    cli("default");
    assert_eq!(fs::read(&rc).unwrap(), enabled);
    // Simulate the shell used by the display manager with pre-set Fcitx
    // environment. Confirm repeated sourcing starts only one Qt endpoint.
    assert!(spawn("xvfb-run".as_ref())
        .args([
            "-a",
            "dbus-run-session",
            "--",
            "timeout",
            "20",
            "sh",
            "-ec",
            r#"
            export GTK_IM_MODULE=fcitx QT_IM_MODULE=fcitx XMODIFIERS=@im=fcitx
            . "$HOME/.xsessionrc"
            old="$IBUS_ADDRESS_FILE"
            . "$HOME/.xsessionrc"
            test "$CUSTOM_TEST" = original
            test "$GTK_IM_MODULE" = nboard:ibus
            test "$QT_IM_MODULE" = ibus
            test "${PATH##*:}" = "$NBOARD_SESSION/qt-protocol"
            test -x "${PATH##*:}/ibus-daemon"
            test -f "$old" && test "$old" = "$IBUS_ADDRESS_FILE"
            test "${XMODIFIERS#@im=nboard_}" != "$XMODIFIERS"
            "$1" --child
            unset GTK_IM_MODULE_FILE
            GTK_IM_MODULE=xim "$1" --child
        "#,
            "nboard-test"
        ])
        .arg(env::current_exe().unwrap())
        .status()
        .unwrap()
        .success());
    cli("rollback");
    assert_eq!(fs::read(&rc).unwrap(), original);
    cli("enable");
    let mut extended = enabled;
    extended.extend_from_slice(b"\n# user addition\n");
    fs::write(&rc, extended).unwrap();
    // Choosing another framework with im-config makes the login block step
    // aside, and `nboard use nboard` takes over again. xim is the one choice
    // im-config offers without installing IBus or Fcitx.
    let im_config = Command::new("im-config").arg("-l").output();
    if im_config.is_ok_and(|o| {
        String::from_utf8_lossy(&o.stdout)
            .split_whitespace()
            .any(|n| n == "xim")
    }) {
        // im-config leaves $HOME unquoted. With this test's spaces it would
        // write elsewhere, so NBoard must refuse before running it.
        let stray = PathBuf::from(home.to_str().unwrap().split(' ').next().unwrap());
        assert!(!spawn(bin.as_os_str())
            .args(["use", "xim"])
            .status()
            .unwrap()
            .success());
        assert!(!stray.exists() || stray.is_dir());
        switch_input_methods(&workspace.0);
    }
    for mode in ["run", "xim"] {
        let mut launcher = spawn("xvfb-run".as_ref());
        if mode == "xim" {
            launcher.env("NBOARD_TEST_EXPECT_COMPANION", "1");
        }
        assert!(launcher
            .args(["-a", "dbus-run-session", "--", "timeout", "15"])
            .arg(&bin)
            .arg(mode)
            .arg(env::current_exe().unwrap())
            .arg("--child")
            .status()
            .unwrap()
            .success());
    }
    let config = home.join("config/nboard");
    fs::create_dir_all(&config).unwrap();
    let name = env::current_exe().unwrap();
    let name = name.file_name().unwrap().to_str().unwrap();
    for mode in ["run", "xim"] {
        assert!(spawn(bin.as_os_str())
            .args(["macro", "add", "vn", "Việt Nam"])
            .status()
            .unwrap()
            .success());
        fs::write(
            config.join("config"),
            format!("[{name}]\nvietnamese = off\n"),
        )
        .unwrap();
        assert!(spawn("xvfb-run".as_ref())
            .env("NBOARD_TEST_SETTINGS", "1")
            .args(["-a", "dbus-run-session", "--", "timeout", "40"])
            .arg(&bin)
            .arg(mode)
            .arg(env::current_exe().unwrap())
            .arg("--child")
            .status()
            .unwrap()
            .success());
    }
    cli("uninstall");
    assert!(alias.symlink_metadata().is_err());
    assert_eq!(
        fs::read(&rc).unwrap(),
        [&original[..], b"\n# user addition\n"].concat()
    );
    assert!(!bin.exists());
    println!("PASS GTK + XIM input, selection, password, burst, installation and rollback");
}
