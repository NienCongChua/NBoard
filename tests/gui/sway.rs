//! Private Sway on Xvfb with an actual GTK 3 entry and Chromium. Sway's
//! X11 backend is the sole X client at the time we locate its window.
//! NBOARD_TEST_COMPOSITOR names another compositor to put in its place.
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
    let program = env::var("NBOARD_TEST_COMPOSITOR").unwrap_or_else(|_| "sway".into());
    let place = if program == "sway" { "Sway" } else { &program };
    let mut command = Command::new(&program);
    match program.as_str() {
        "sway" => drop(command.arg("-c").arg(config)),
        "river" => drop(command.args(["-c", "exec sleep 1000"])),
        "niri" => {
            let config = home.join("niri.kdl");
            let text = "window-rule {\n open-fullscreen true\n}\n\
                        hotkey-overlay {\n skip-at-startup\n}\n";
            fs::write(&config, text).unwrap();
            command.arg("-c").arg(config);
        }
        _ => {}
    }
    let mut sway = Process(
        command
            .env_remove("SWAYSOCK")
            .env("WLR_BACKENDS", "x11")
            .env("LIBGL_ALWAYS_SOFTWARE", "1")
            .env("WLR_RENDERER", "pixman")
            .env("WLR_LIBINPUT_NO_DEVICES", "1")
            .spawn()
            .expect("the compositor is not installed"),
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
            .find(|s| match place {
                "Sway" => s.contains("1024x720+0+0"),
                _ => {
                    s.starts_with("     0x")
                        && ["x720+", "x768+", "x800+"].iter().any(|n| s.contains(n))
                }
            })?
            .split_whitespace()
            .next()?;
        Some((
            entry.file_name().into_string().unwrap(),
            usize::from_str_radix(id.trim_start_matches("0x"), 16).ok()?,
        ))
    });
    // NBoard asks these which program has the keyboard, as in a real session.
    for entry in fs::read_dir(home.join("run")).unwrap().flatten() {
        let name = entry.file_name();
        for (start, var) in [("sway-ipc.", "SWAYSOCK"), ("niri.", "NIRI_SOCKET")] {
            if name.as_encoded_bytes().starts_with(start.as_bytes()) {
                env::set_var(var, entry.path());
            }
        }
    }
    if super::slow::wanted() {
        let _im = Process(
            super::nboard_wayland(home)
                .env("WAYLAND_DISPLAY", &display)
                .spawn()
                .unwrap(),
        );
        super::slow::firefox(home, window, &display);
        return;
    }
    if env::var_os("NBOARD_TEST_SWAY_BROWSER").is_some() {
        browser(home, window, &display, 3);
        return;
    }
    // Model a sandbox that cannot load host modules and has no AT bridge.
    if env::var_os("NBOARD_TEST_ISOLATED_GTK").is_some() {
        assert_eq!(env::var("NO_AT_BRIDGE").unwrap(), "1");
        fs::remove_file(home.join("data/nboard-rust/gtk/4.0.0/immodules/libim-nboard.so")).unwrap();
    }
    let early = env::var_os("NBOARD_TEST_EARLY_GTK").is_some();
    if early {
        env::set_var("WAYLAND_DISPLAY", &display);
        env::set_var("GDK_BACKEND", "wayland");
        env::set_var("GTK_IM_MODULE", "wayland");
        env::remove_var("NO_AT_BRIDGE");
        gtk_init(ptr::null_mut(), ptr::null_mut());
        for _ in 0..5 {
            pump();
        }
    }
    let start = || {
        Process(
            super::nboard_wayland(home)
                .arg("--v2")
                .env("WAYLAND_DISPLAY", &display)
                .spawn()
                .unwrap(),
        )
    };
    let mut im = start();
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
    let stall = env::var_os("NBOARD_TEST_SWAY_STALL").is_some();
    if !stall && env::var_os("NBOARD_TEST_SWAY_NO_BROWSER").is_none() {
        browser(home, window, &display, 3);
    }
    if early {
        drop(im);
        im = start();
        thread::sleep(Duration::from_millis(300));
    }
    env::set_var("WAYLAND_DISPLAY", &display);
    env::set_var("GDK_BACKEND", "wayland");
    env::set_var("GTK_IM_MODULE", "wayland");
    env::set_var("XDG_SESSION_TYPE", "wayland");
    // The real one describes itself to the accessibility service.
    if env::var_os("NBOARD_TEST_ATSPI").is_some() {
        env::remove_var("NO_AT_BRIDGE");
    }
    if stall {
        gtk_init(ptr::null_mut(), ptr::null_mut());
        for (stop, go) in [(150, 1), (400, 3)] {
            stalled(window, place, sway.0.id(), stop, go);
            terminal(home, window, place, sway.0.id(), stop, go);
        }
        return;
    }
    // Match the GTK 3 input module selected by `nboard run PROGRAM`.
    if env::var_os("NBOARD_TEST_SWAY_GTK_MODULE").is_some() {
        env::set_var("GTK_IM_MODULE", "nboard");
        env::set_var(
            "GTK_IM_MODULE_FILE",
            home.join("data/nboard-rust/immodules.cache"),
        );
    }
    gtk_test(window, place);
    if latency::wanted() {
        return;
    }
    terminal(home, window, place, sway.0.id(), 0, 0);
    stubborn(window, place);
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
    if compositor != "Sway" {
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
    if env::var_os("NBOARD_TEST_ISOLATED_GTK").is_some() {
        gtk_widget_grab_focus(password);
        settle();
        check(password, "ddaauf", "ddaauf", 0);
        gtk_widget_grab_focus(field);
        settle();
        check(field, "ddaauf", "ddaauf", 0);
        gtk_entry_set_input_purpose(password, 0);
        gtk_entry_set_text(password, b"\0".as_ptr().cast());
        gtk_widget_grab_focus(password);
        settle();
        check(password, "tieengs", "tieengs", 0);
        gtk_widget_destroy(win);
        pump();
        XCloseDisplay(d);
        println!("PASS isolated GTK fields preserve raw keys without a toggle");
        return;
    }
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
            ("tooi vans@vieetj.com nhes.","tôi vans@vieetj.com nhé."),
        ] {
            key(d,'a' as usize,true);
            pump();
            check(field,input,want,delay);
        }
    }
    if compositor != "KWin" {
        // There "đăng." has left the composed word for good.
        let address = "ddawng.nhaapj@vieetj.vn ";
        key(d, 'a' as usize, true);
        pump();
        check(field, address, address, 2);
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
    // GTK of Ubuntu 22.04 tells neither the text of a field, needed to correct
    // a word that was not just typed, nor whether it is for a password. NBoard
    // finds out all the same, whatever the application was told (NO_AT_BRIDGE).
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
    // Correct a decomposed cluster on either side without losing neighbours.
    let words = ["🙂 tiếng cuối", "🙂 tie\u{302}\u{301}ng cuối"];
    if matches!(compositor, "Sway" | "KWin") {
        for (word, position) in [(words[0], 4), (words[1], 4), (words[1], 7)] {
            gtk_entry_set_text(field, CString::new(word).unwrap().as_ptr());
            gtk_editable_set_position(field, position);
            settle();
            check(field, "f", "🙂 tiềng cuối", 0);
        }
    }
    gtk_widget_grab_focus(password);
    settle();
    check(password, "ddaauf", "ddaauf", 5);
    gtk_widget_grab_focus(field);
    settle();
    key(d, 'a' as usize, true);
    pump();
    check(field, "ddaauf", "đầu", 1);
    // One that hides its text without saying that it is for a password.
    gtk_widget_grab_focus(password);
    gtk_entry_set_text(password, b"\0".as_ptr().cast());
    gtk_entry_set_input_purpose(password, 0);
    settle();
    check(password, "ddaauf", "ddaauf", 5);
    gtk_widget_grab_focus(field);
    settle();
    if compositor == "GNOME" {
        // After a restart of NBoard the shell may not say that its field on
        // the lock screen is one for a password.
        for (locked, typed, want) in [("true", "ddaauf", "ddaauf"), ("false", "ddaauf", "đầu")] {
            let signal = "org.gnome.ScreenSaver.ActiveChanged";
            let status = Command::new("gdbus")
                .args([
                    "emit",
                    "--session",
                    "--object-path",
                    "/org/gnome/ScreenSaver",
                ])
                .args(["--signal", signal, locked])
                .status();
            assert!(status.expect("gdbus required for make gnome").success());
            settle();
            key(d, 'a' as usize, true);
            pump();
            check(field, typed, want, 5);
        }
    }
    gtk_widget_destroy(win);
    pump();
    XCloseDisplay(d);
    println!(
        "PASS GTK 3 on {compositor} with bursts, click after emoji, password and focus changes"
    );
}

/// Stops the compositor again and again.
struct Stalls(std::sync::mpsc::Sender<()>, Option<thread::JoinHandle<()>>);
impl Stalls {
    fn new(pid: u32, stop: u64, go: u64) -> Self {
        extern "C" {
            fn kill(pid: i32, signal: i32) -> i32;
        }
        const CONT: i32 = 18;
        const STOP: i32 = 19;
        let (done, wait) = std::sync::mpsc::channel();
        let thread = thread::spawn(move || {
            use std::sync::mpsc::RecvTimeoutError::Timeout;
            while stop > 0 && wait.recv_timeout(Duration::from_millis(go)) == Err(Timeout) {
                unsafe { kill(pid as i32, STOP) };
                thread::sleep(Duration::from_millis(stop));
                unsafe { kill(pid as i32, CONT) };
            }
        });
        Self(done, Some(thread))
    }
}
impl Drop for Stalls {
    fn drop(&mut self) {
        let _ = self.0.send(());
        let _ = self.1.take().unwrap().join();
    }
}

/// foot does not report its text, and a program there reads what is typed.
unsafe fn terminal(home: &Path, window: usize, compositor: &str, pid: u32, stop: u64, go: u64) {
    let file = home.join(format!("foot-{stop}"));
    let mut command = Command::new("foot");
    let script = format!("cat >'{}'", file.to_str().unwrap().replace('\'', "'\\''"));
    command.args(["-c", "/dev/null", "sh", "-c", &script]);
    let Ok(foot) = command.spawn() else {
        println!("SKIP foot is not installed");
        return;
    };
    let _foot = Process(foot);
    wait_for("foot", || file.is_file().then_some(()));
    thread::sleep(Duration::from_millis(500));
    let d = XOpenDisplay(ptr::null());
    XSetInputFocus(d, window, 2, 0);
    let stalls = Stalls::new(pid, stop, go);
    for c in "Ddaay laf ddaif tieengs nois Vieetj Nam, dduowcj roofi\r".chars() {
        key(d, if c == '\r' { 0xff0d } else { c as usize }, false);
        thread::sleep(Duration::from_millis(60));
    }
    let deadline = Instant::now() + Duration::from_secs(40);
    let text = || fs::read_to_string(&file).unwrap();
    while !text().ends_with('\n') && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    drop(stalls);
    XCloseDisplay(d);
    assert_eq!(
        text(),
        "Đây là đài tiếng nói Việt Nam, được rồi\n",
        "foot on {compositor}, {stop} ms stalls"
    );
    println!("PASS foot on {compositor}, standing still for {stop} ms at a time");
}

/// A compositor without a graphics card, or on a busy computer, can take a
/// second for one picture. Until then nothing reaches the application, and
/// that it does not answer means nothing.
unsafe fn stalled(window: usize, compositor: &str, pid: u32, stop: u64, go: u64) {
    let win = gtk_window_new(0);
    let field = gtk_entry_new();
    gtk_container_add(win, field);
    gtk_widget_show_all(win);
    gtk_window_present(win);
    gtk_widget_grab_focus(field);
    let d = XOpenDisplay(ptr::null());
    XSetInputFocus(d, window, 2, 0);
    for _ in 0..10 {
        pump();
    }
    let stalls = Stalls::new(pid, stop, go);
    let want = "Đây là đài tiếng nói Việt Nam, được rồi thuở đầu";
    for c in "Ddaay laf ddaif tieengs nois Vieetj Nam, dduowcj roofi thuowr ddaauf".chars() {
        key(d, c as usize, false);
        let until = Instant::now() + Duration::from_millis(60);
        while Instant::now() < until {
            pump();
        }
    }
    let deadline = Instant::now() + Duration::from_secs(40);
    let text = || CStr::from_ptr(gtk_entry_get_text(field)).to_str().unwrap();
    while text() != want && Instant::now() < deadline {
        pump();
    }
    let got = text().to_owned();
    drop(stalls);
    assert_eq!(got, want, "{compositor}, {stop} ms stalls");
    gtk_widget_destroy(win);
    pump();
    XCloseDisplay(d);
    println!("PASS {compositor} standing still for {stop} ms at a time");
}

/// The text of a program that inserts text but does not delete any.
struct Stubborn {
    text: String,
    preedit: String,
}
unsafe extern "C" fn stubborn_commit(_: P, text: *const std::ffi::c_char, s: *mut Stubborn) {
    (*s).text.push_str(CStr::from_ptr(text).to_str().unwrap());
}
unsafe extern "C" fn stubborn_preedit(ctx: P, s: *mut Stubborn) {
    #[link(name = "libglib-2.0.so.0", kind = "dylib", modifiers = "+verbatim")]
    extern "C" {
        fn g_free(p: P);
    }
    extern "C" {
        fn gtk_im_context_get_preedit_string(ctx: P, text: *mut P, attrs: *mut P, at: *mut i32);
    }
    let (mut text, mut at) = (ptr::null_mut(), 0);
    gtk_im_context_get_preedit_string(ctx, &mut text, ptr::null_mut(), &mut at);
    (*s).preedit = CStr::from_ptr(text.cast()).to_str().unwrap().to_owned();
    g_free(text);
}
unsafe extern "C" fn stubborn_surrounding(ctx: P, s: *mut Stubborn) -> i32 {
    extern "C" {
        fn gtk_im_context_set_surrounding(ctx: P, text: P, len: i32, cursor: i32);
    }
    let text = &mut (*s).text;
    let n = text.len() as i32;
    gtk_im_context_set_surrounding(ctx, text.as_mut_ptr().cast(), n, n);
    1
}
unsafe extern "C" fn stubborn_delete(_: P, _: i32, _: i32, _: *mut Stubborn) -> i32 {
    1
}
unsafe extern "C" fn stubborn_key(_: P, event: P, data: *mut (P, *mut Stubborn)) -> i32 {
    extern "C" {
        fn gtk_im_context_filter_keypress(ctx: P, event: P) -> i32;
        fn gdk_event_get_keyval(event: P, keyval: *mut u32) -> i32;
        fn gdk_keyval_to_unicode(keyval: u32) -> u32;
    }
    let (ctx, s) = *data;
    if gtk_im_context_filter_keypress(ctx, event) == 0 {
        let mut sym = 0;
        gdk_event_get_keyval(event, &mut sym);
        match (sym, char::from_u32(gdk_keyval_to_unicode(sym))) {
            (0xff08, _) => drop((*s).text.pop()),
            (_, Some(c)) if c >= ' ' => (*s).text.push(c),
            _ => {}
        }
    }
    1
}

/// Editing cannot work in such a program. After a few words NBoard has to
/// notice and to compose the rest instead.
pub(super) unsafe fn stubborn(window: usize, compositor: &str) {
    #[link(name = "libgobject-2.0.so.0", kind = "dylib", modifiers = "+verbatim")]
    extern "C" {
        fn g_signal_connect_data(
            object: P,
            name: *const std::ffi::c_char,
            call: P,
            data: P,
            destroy: P,
            flags: i32,
        ) -> usize;
    }
    extern "C" {
        fn gtk_im_multicontext_new() -> P;
        fn gtk_im_context_set_client_window(ctx: P, window: P);
        fn gtk_im_context_focus_in(ctx: P);
        fn gtk_widget_get_window(widget: P) -> P;
        fn gtk_widget_realize(widget: P);
    }
    let win = gtk_window_new(0);
    let mut state = Box::new(Stubborn {
        text: String::new(),
        preedit: String::new(),
    });
    let s: *mut Stubborn = &mut *state;
    let ctx = gtk_im_multicontext_new();
    let mut both = Box::new((ctx, s));
    let signals: [(&[u8], P); 4] = [
        (b"commit\0", stubborn_commit as P),
        (b"preedit-changed\0", stubborn_preedit as P),
        (b"retrieve-surrounding\0", stubborn_surrounding as P),
        (b"delete-surrounding\0", stubborn_delete as P),
    ];
    for (name, call) in signals {
        g_signal_connect_data(
            ctx,
            name.as_ptr().cast(),
            call,
            s.cast(),
            ptr::null_mut(),
            0,
        );
    }
    let data: *mut (P, *mut Stubborn) = &mut *both;
    let name = b"key-press-event\0".as_ptr().cast();
    let call = stubborn_key as P;
    g_signal_connect_data(win, name, call, data.cast(), ptr::null_mut(), 0);
    // Sway only tells a context about the focus that existed before.
    gtk_widget_realize(win);
    gtk_im_context_set_client_window(ctx, gtk_widget_get_window(win));
    gtk_widget_show_all(win);
    gtk_window_present(win);
    for _ in 0..5 {
        pump();
    }
    gtk_im_context_focus_in(ctx);
    let d = XOpenDisplay(ptr::null());
    let window = if window == 0 {
        gdk_x11_window_get_xid(gtk_widget_get_window(win))
    } else {
        window
    };
    XSetInputFocus(d, window, 2, 0);
    for _ in 0..5 {
        pump();
    }
    // This widget has no accessible text or role. On old GTK even its
    // purpose is missing, just as when the sandbox blocks accessibility.
    if compositor == "Sway"
        && env::var_os("NBOARD_TEST_MUTE_GTK").is_some()
        && env::var_os("NBOARD_TEST_SWAY_GTK_MODULE").is_none()
    {
        for c in "ddaauf ".chars() {
            key(d, c as usize, false);
        }
        // The keys wait a moment for the widget to say something.
        let end = Instant::now() + Duration::from_secs(3);
        while state.text != "ddaauf " && Instant::now() < end {
            pump();
        }
        assert_eq!(state.text, "ddaauf ");
        let shift = XKeysymToKeycode(d, 0xffe1);
        XTestFakeKeyEvent(d, shift.into(), 1, 0);
        key(d, 32, true);
        XTestFakeKeyEvent(d, shift.into(), 0, 0);
        XSync(d, 0);
        pump();
    }
    let want = "tiếng Việt đầu tiên ";
    for c in "tieengs Vieetj ddaauf tieen tieengs Vieetj ddaauf tieen ".chars() {
        key(d, c as usize, false);
        let until = Instant::now() + Duration::from_millis(60);
        while Instant::now() < until {
            pump();
        }
    }
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        pump();
        let shown = format!("{}{}", state.text, state.preedit);
        if shown.ends_with(want) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "{compositor}: a program without deletion shows {shown:?}"
        );
    }
    gtk_widget_destroy(win);
    pump();
    XCloseDisplay(d);
    println!("PASS {compositor} composes words where deletions are ignored");
}
