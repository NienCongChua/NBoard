//! Private Sway on Xvfb with an actual GTK 3 entry and Chromium. Sway's
//! X11 backend is the sole X client at the time we locate its window.
use super::{
    chromium::key,
    wayland::{browser, wait_for, Process},
    *,
};
use std::os::unix::fs::FileTypeExt;
use std::path::Path;

pub unsafe fn run(home: &Path) {
    assert!(home.join("private-test").is_file());
    assert!(env::var_os("XAUTHORITY").is_some());
    assert_eq!(env::var("GTK_IM_MODULE").unwrap(), "simple");
    let config = home.join("sway.conf");
    fs::write(&config, "xwayland disable\nfocus_follows_mouse no\noutput * mode 1024x720\ndefault_border none\nseat seat0 fallback true\n").unwrap();
    let mut sway = Process(
        Command::new("sway")
            .arg("-c")
            .arg(config)
            .env_remove("SWAYSOCK")
            .env("WLR_BACKENDS", "x11")
            .env("WLR_RENDERER", "pixman")
            .env("WLR_LIBINPUT_NO_DEVICES", "1")
            .spawn()
            .expect("Sway required for make sway"),
    );
    let (display, window) = wait_for("Sway X11 backend", || {
        assert!(sway.0.try_wait().unwrap().is_none(), "Sway exited early");
        let entry = fs::read_dir(home.join("run"))
            .unwrap()
            .flatten()
            .find(|e| {
                e.file_name().as_encoded_bytes().starts_with(b"wayland-")
                    && e.file_type().is_ok_and(|t| t.is_socket())
            })?;
        let windows = Command::new("xwininfo")
            .args(["-root", "-tree"])
            .output()
            .unwrap();
        let lines = String::from_utf8_lossy(&windows.stdout);
        let id = lines
            .lines()
            .find(|s| s.contains("1024x720+0+0"))?
            .split_whitespace()
            .next()?;
        Some((
            entry.file_name().into_string().unwrap(),
            usize::from_str_radix(id.trim_start_matches("0x"), 16).ok()?,
        ))
    });
    if env::var_os("NBOARD_TEST_SWAY_BROWSER").is_some() {
        browser(home, window, &display, 3);
        return;
    }
    let mut im = Process(
        Command::new(home.join("data/nboard-rust/nboard-wayland"))
            .arg("--v2")
            .env("WAYLAND_DISPLAY", &display)
            .spawn()
            .unwrap(),
    );
    thread::sleep(Duration::from_millis(200));
    assert!(im.0.try_wait().unwrap().is_none());
    // A second copy must report unavailable, never displace the first.
    let other = Command::new("timeout")
        .args(["3"])
        .arg(home.join("data/nboard-rust/nboard-wayland"))
        .arg("--v2")
        .env("WAYLAND_DISPLAY", &display)
        .output()
        .unwrap();
    assert!(
        !other.status.success() && String::from_utf8_lossy(&other.stderr).contains("unavailable"),
        "{other:?}"
    );
    browser(home, window, &display, 3);
    env::set_var("WAYLAND_DISPLAY", display);
    env::set_var("GDK_BACKEND", "wayland");
    env::set_var("GTK_IM_MODULE", "wayland");
    env::set_var("XDG_SESSION_TYPE", "wayland");
    gtk_test(window, "Sway");
    assert!(im.0.try_wait().unwrap().is_none());
}

pub(super) unsafe fn gtk_test(window: usize, compositor: &str) {
    extern "C" {
        fn gtk_window_fullscreen(window: P);
        fn gtk_entry_get_layout(entry: P) -> P;
        fn gtk_entry_get_layout_offsets(entry: P, x: *mut i32, y: *mut i32);
        fn gtk_box_new(orientation: i32, gap: i32) -> P;
        fn gtk_entry_set_input_purpose(entry: P, purpose: i32);
    }
    #[link(name = "libpango-1.0.so.0", kind = "dylib", modifiers = "+verbatim")]
    extern "C" {
        fn pango_layout_index_to_pos(layout: P, index: i32, rect: *mut i32);
        fn pango_layout_get_text(layout: P) -> *const std::ffi::c_char;
    }
    gtk_init(ptr::null_mut(), ptr::null_mut());
    let win = gtk_window_new(0);
    let col = gtk_box_new(1, 0);
    let field = gtk_entry_new();
    let password = gtk_entry_new();
    gtk_entry_set_visibility(password, 0);
    gtk_entry_set_input_purpose(password, 8);
    gtk_container_add(win, col);
    gtk_container_add(col, field);
    gtk_container_add(col, password);
    gtk_widget_show_all(win);
    if compositor == "KWin" {
        gtk_window_fullscreen(win);
    }
    gtk_window_present(win);
    gtk_widget_grab_focus(field);
    let d = XOpenDisplay(ptr::null());
    assert!(!d.is_null());
    XSetInputFocus(d, window, 2, 0);
    XSync(d, 0);
    let settle = || {
        for _ in 0..5 {
            pump();
        }
    };
    let check = |entry: P, input: &str, expected: &str, delay: u64| {
        for c in input.chars() {
            key(d, if c == '\x08' { 0xff08 } else { c as usize }, false);
            if delay > 0 {
                thread::sleep(Duration::from_millis(delay));
                while gtk_events_pending() != 0 {
                    gtk_main_iteration_do(0);
                }
            }
        }
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            pump();
            let value = CStr::from_ptr(gtk_entry_get_text(entry)).to_str().unwrap();
            // What is on the screen, with a word that is still composed.
            let shown = CStr::from_ptr(pango_layout_get_text(gtk_entry_get_layout(entry)));
            if value == expected || shown.to_str() == Ok(expected) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "GTK on {compositor} at {delay} ms, got {value:?}, expected {expected:?}"
            );
        }
    };
    settle();
    if latency::wanted() {
        latency::entry(d, field, &format!("GTK 3 {compositor}"));
        gtk_widget_destroy(win);
        XCloseDisplay(d);
        return;
    }
    for delay in [0, 1, 10] {
        for (input,want) in [
            ("daauf \x08ds","đấu"),
            ("Ddaay laf ddaif tieengs nois Vieetj Nam, phats thanh tuwf ddaif truyeenf hinhf  Haf Nooij.","Đây là đài tiếng nói Việt Nam, phát thanh từ đài truyền hình  Hà Nội."),
            ("ddaauf \x08s daauf \x08d thuow \x08r","đấu đầu thuở"),
            ("tir\x08eengs Vier\x08etj ddas\x08auf","tiếng Việt đầu"),
            ("Masssachusetts, cofffee, asssistant.","Massachusetts, coffee, assistant."),
        ] {
            key(d,'a' as usize,true);
            pump();
            check(field,input,want,delay);
        }
    }
    key(d, 'a' as usize, true);
    pump();
    check(field, "thuow \x08r", "thuở", 2);
    // GTK does not tell when the program or a click ends a composed word, so
    // KWin's input method cannot know. End the word before.
    let end = || {
        key(d, 0xff57, false);
        settle();
    };
    end();
    gtk_entry_set_text(field, b"\0".as_ptr().cast());
    settle();
    check(field, "Masssachusetts", "Massachusetts", 1);
    end();
    let original = CString::new("🙂 dầu cuối").unwrap();
    gtk_entry_set_text(field, original.as_ptr());
    gtk_editable_set_position(field, -1);
    settle();
    let (mut x, mut y, mut rect) = (0, 0, [0; 4]);
    gtk_entry_get_layout_offsets(field, &mut x, &mut y);
    pango_layout_index_to_pos(
        gtk_entry_get_layout(field),
        "🙂 dầu".len() as i32,
        rect.as_mut_ptr(),
    );
    XTestFakeMotionEvent(d, -1, x + rect[0] / 1024, y + rect[3] / 2048, 0);
    XTestFakeButtonEvent(d, 1, 1, 0);
    XTestFakeButtonEvent(d, 1, 0, 0);
    XSync(d, 0);
    settle();
    check(field, "d", "🙂 đầu cuối", 0);
    check(field, "s", "🙂 đấu cuối", 0);
    gtk_widget_grab_focus(password);
    settle();
    check(password, "ddaauf", "ddaauf", 5);
    gtk_widget_grab_focus(field);
    settle();
    key(d, 'a' as usize, true);
    pump();
    check(field, "ddaauf", "đầu", 1);
    gtk_widget_destroy(win);
    pump();
    XCloseDisplay(d);
    println!(
        "PASS GTK 3 on {compositor} with bursts, click after emoji, password and focus changes"
    );
}
