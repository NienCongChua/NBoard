//! GNOME Shell nested in Xvfb. NBoard serves it the way the user service
//! does, and GTK 3 and Chromium talk to the shell in native Wayland.
use super::{
    chromium::key,
    sway::gtk_test,
    wayland::{browser, wait_for, Process},
    *,
};
use std::path::Path;

pub unsafe fn run(home: &Path) {
    assert!(home.join("private-test").is_file());
    assert!(env::var_os("XAUTHORITY").is_some());
    let display = "nboard-gnome";
    let bus = env::var_os("DBUS_SESSION_BUS_ADDRESS").unwrap();
    let mut im = Process(
        Command::new(home.join("data/nboard-rust/nboard-qt"))
            .arg("--gnome")
            .env("WAYLAND_DISPLAY", display)
            .spawn()
            .unwrap(),
    );
    wait_for("the address of NBoard", || {
        let files = fs::read_dir(home.join("config/ibus/bus")).ok()?;
        files.flatten().next()
    });
    let log = fs::File::create(home.join("shell.log")).unwrap();
    let mut shell = Process(
        Command::new("gnome-shell")
            .args(["--nested", "--wayland", "--no-x11", "--wayland-display"])
            .arg(display)
            .env("DBUS_SYSTEM_BUS_ADDRESS", bus)
            .env("XDG_CURRENT_DESKTOP", "GNOME")
            .env("MUTTER_DEBUG_DUMMY_MODE_SPECS", "1024x720")
            .env("LIBGL_ALWAYS_SOFTWARE", "1")
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .expect("GNOME Shell required for make gnome"),
    );
    let window = wait_for("GNOME Shell", || {
        assert!(shell.0.try_wait().unwrap().is_none(), "GNOME Shell exited");
        let ready = fs::read_to_string(home.join("shell.log")).ok()?;
        if !ready.contains("GNOME Shell started") {
            return None;
        }
        let tree = Command::new("xwininfo")
            .args(["-root", "-tree"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&tree.stdout);
        let line = text.lines().find(|s| s.contains("1024x720"))?;
        usize::from_str_radix(line.split_whitespace().next()?.trim_start_matches("0x"), 16).ok()
    });
    // The shell starts in the overview, which would take the keys.
    let d = XOpenDisplay(ptr::null());
    assert!(!d.is_null());
    XSetInputFocus(d, window, 2, 0);
    XSync(d, 0);
    thread::sleep(Duration::from_millis(1500));
    key(d, 0xff1b, false);
    thread::sleep(Duration::from_millis(500));
    XCloseDisplay(d);
    if super::slow::wanted() {
        super::slow::firefox(home, window, display);
        return;
    }
    if env::var_os("NBOARD_TEST_GTK_ONLY").is_none() {
        browser(home, window, display, 3);
    }
    env::set_var("WAYLAND_DISPLAY", display);
    env::set_var("GDK_BACKEND", "wayland");
    env::set_var("GTK_IM_MODULE", "wayland");
    env::set_var("XDG_SESSION_TYPE", "wayland");
    gtk_test(window, "GNOME");
    super::sway::stubborn(window, "GNOME");
    assert!(im.0.try_wait().unwrap().is_none());
    assert!(shell.0.try_wait().unwrap().is_none());
}
