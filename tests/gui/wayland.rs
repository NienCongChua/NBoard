//! Chromium on private compositors nested in Xvfb. Only the test
//! compositor receives XTest input. The browser talks native Wayland.
use super::{chromium::key, *};
use std::{
    path::Path,
    process::{Child, Stdio},
};

pub(super) struct Process(pub(super) Child);
impl Drop for Process {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}
pub(super) fn wait_for<T>(label: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(Instant::now() < deadline, "Timed out waiting for {label}");
        thread::sleep(Duration::from_millis(40));
    }
}
fn last_value(path: &Path) -> Option<String> {
    let data = fs::read_to_string(path).ok()?;
    let value = data.lines().rev().find_map(|line| {
        line.split_once("\"NB-FIXTURE[")?
            .1
            .split_once("]\"")
            .map(|v| v.0)
    })?;
    Some(value.to_owned())
}

pub unsafe fn run(home: &Path) {
    assert!(home.join("private-test").is_file());
    assert!(env::var_os("XAUTHORITY").is_some());
    assert_eq!(env::var("GTK_IM_MODULE").unwrap(), "simple");
    let runtime = home.join("run");
    let config = home.join("weston.ini");
    let client = env::var("NBOARD_TEST_WESTON_SHELL")
        .map(|path| format!("client={path}\n"))
        .unwrap_or_default();
    fs::write(&config,format!("[shell]\n{client}locking=false\npanel-position=none\n[input-method]\npath=./data/nboard-rust/nboard-wayland --backspace\n")).unwrap();
    let mut weston = Process(
        Command::new("weston")
            .current_dir(home)
            .args([
                "--backend=x11",
                "--shell=desktop-shell.so",
                "--renderer=pixman",
                "--socket=nboard-way",
                "--width=800",
                "--height=500",
            ])
            .arg(format!("--config={}", config.display()))
            .spawn()
            .expect("Weston required for make wayland"),
    );
    let window = wait_for("Weston", || {
        assert!(
            weston.0.try_wait().unwrap().is_none(),
            "Weston exited early"
        );
        if !runtime.join("nboard-way").exists() {
            return None;
        }
        let info = Command::new("xwininfo")
            .args(["-root", "-tree"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&info.stdout);
        let line = text
            .lines()
            .find(|l| l.to_ascii_lowercase().contains("weston"))?;
        usize::from_str_radix(line.split_whitespace().next()?.trim_start_matches("0x"), 16).ok()
    });
    browser(home, window, "nboard-way", 1);
}

pub(super) unsafe fn kwin(home: &Path) {
    assert!(home.join("private-test").is_file());
    assert!(env::var_os("XAUTHORITY").is_some());
    assert_eq!(env::var("GTK_IM_MODULE").unwrap(), "simple");
    let desktop = home.join("data/applications/nboard-kwin.desktop");
    assert!(fs::read_to_string(&desktop)
        .unwrap()
        .contains("X-KDE-Wayland-VirtualKeyboard=true"));
    let config = home.join("config");
    fs::create_dir_all(&config).unwrap();
    fs::write(
        config.join("kwinrc"),
        format!(
            "[Wayland]\nInputMethod={}\nVirtualKeyboardEnabled=true\n",
            desktop.display()
        ),
    )
    .unwrap();
    let display = "nboard-kwin";
    let mut kwin = Process(
        Command::new("kwin_wayland")
            .args([
                "--socket",
                display,
                "--no-lockscreen",
                "--width",
                "1024",
                "--height",
                "720",
                "--x11-display",
            ])
            .arg(env::var_os("DISPLAY").unwrap())
            .env(
                "DBUS_SYSTEM_BUS_ADDRESS",
                env::var_os("DBUS_SESSION_BUS_ADDRESS").unwrap(),
            )
            .env("KWIN_COMPOSE", "Q")
            .env("KWIN_EFFECTS_FORCE_ANIMATIONS", "0")
            .env("QT_QUICK_BACKEND", "software")
            .env_remove("QT_QPA_PLATFORM")
            .spawn()
            .expect("kwin_wayland required for make kwin"),
    );
    let window = wait_for("KWin X11 backend", || {
        assert!(kwin.0.try_wait().unwrap().is_none(), "KWin exited early");
        if !home.join("run").join(display).exists() {
            return None;
        }
        let tree = Command::new("xwininfo")
            .args(["-root", "-tree"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&tree.stdout);
        let line = text
            .lines()
            .filter(|s| s.contains("1024x720"))
            // KWin 6 does not name its socket.
            .find(|s| s.contains(display) || s.contains("KDE Wayland Compositor"))?;
        usize::from_str_radix(line.split_whitespace().next()?.trim_start_matches("0x"), 16).ok()
    });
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
    sway::gtk_test(window, "KWin");
    sway::stubborn(window, "KWin");
    assert!(kwin.0.try_wait().unwrap().is_none());
}

fn compositor() -> &'static str {
    let set = |name| env::var_os(name).is_some();
    if set("NBOARD_TEST_GNOME") {
        "GNOME"
    } else if set("NBOARD_TEST_KWIN") {
        "KWin"
    } else if set("NBOARD_TEST_SWAY") {
        "Sway"
    } else {
        "Weston"
    }
}

pub(super) unsafe fn browser(home: &Path, window: usize, display: &str, version: usize) {
    let log = home.join("local-browser.log");
    // Keep the test page path simple even when HOME contains quotes or spaces.
    let paired = version == 3 && env::var_os("NBOARD_TEST_SWAY_BROWSER").is_some();
    let kwin = env::var_os("NBOARD_TEST_KWIN").is_some();
    let mouse = paired || kwin;
    let extra = if mouse {
        concat!(
            "<style>body{margin:0}input{position:absolute;left:0;top:0;width:780px;height:150px;",
            "font:24px monospace;padding:0;border:none}input[id=g]{top:160px}input[id=p]{top:320px}</style>",
            "<input id=g value='xin dầu cuối'>"
        )
    } else {
        ""
    };
    let extra = if latency::wanted() { "" } else { extra };
    let measure = if latency::wanted() {
        latency::SCRIPT
    } else {
        ""
    };
    let url = chromium::local_page(format!(
        concat!(
            "<!doctype html><meta charset=utf-8>",
            "<input autofocus id=f>{}<input type=password id=p>",
            "<script>const tag='NB-'+'FIXTURE[';let report=()=>console.log(tag+f.value+']');",
            "f.oninput=window.onload=report;",
            "f.addEventListener('input',()=>{{if(f.value==='xin c'){{",
            "const stop=performance.now()+360;while(performance.now()<stop){{}}}}}});",
            "f.addEventListener('input',()=>{{if(f.value==='xin da')setTimeout(()=>{{",
            "f.blur();setTimeout(()=>{{f.focus();console.log(tag+'refocused]')}},1)}},2)}});",
            "if(window.g)g.oninput=()=>console.log(tag+g.value+']');",
            "if(window.g)document.onmousemove=e=>console.log('NB-'+'OFF['+(235-e.clientY)+']');",
            "p.oninput=()=>{{if(p.value==='ddaauf')console.log(tag+'protected]')}}</script>{}"
        ),
        extra, measure
    ));
    let mut launch = if paired {
        let mut cmd = super::nboard_wayland(home);
        cmd.args(["--v2", "--chromium"]).env_remove("NO_AT_BRIDGE");
        cmd
    } else {
        let mut cmd = Command::new(super::browser());
        cmd.args([
            "--ozone-platform=wayland",
            "--enable-wayland-ime",
            &format!("--wayland-text-input-version={version}"),
        ]);
        cmd
    };
    let mut browser = Process(
        launch
            .env("WAYLAND_DISPLAY", display)
            .env("XDG_SESSION_TYPE", "wayland")
            .env("GDK_BACKEND", "wayland")
            .args([
                "--disable-background-networking",
                "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1",
                "--disable-sync",
                "--disable-extensions",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-gpu",
                "--password-store=basic",
                "--enable-logging=stderr",
            ])
            .arg(format!(
                "--user-data-dir={}",
                home.join("chromium").display()
            ))
            .arg(format!("--app={url}"))
            .stdout(Stdio::null())
            .stderr(fs::File::create(&log).unwrap())
            .spawn()
            .unwrap(),
    );
    wait_for("local Chromium input", || {
        assert!(
            browser.0.try_wait().unwrap().is_none(),
            "Chromium exited early"
        );
        last_value(&log)
    });
    let d = XOpenDisplay(ptr::null());
    assert!(!d.is_null());
    XSetInputFocus(d, window, 2, 0);
    XSync(d, 0);
    let sleep = |ms| thread::sleep(Duration::from_millis(ms));
    let check = |keys: &str, delay: u64, expected: &str| {
        for c in keys.chars() {
            let sym = if c == '\x08' { 0xff08 } else { c as usize };
            key(d, sym, false);
            sleep(delay);
        }
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            sleep(40);
            let value = last_value(&log);
            if value.as_deref() == Some(expected) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "Wayland at {delay} ms: {value:?}, expected {expected:?}"
            );
        }
    };
    // Page load can precede a second activation on slow compositors.
    // Allow separate startup and steady-state runs without changing the IM.
    let startup_ms = env::var("NBOARD_TEST_STARTUP_MS")
        .map(|s| {
            s.parse()
                .expect("NBOARD_TEST_STARTUP_MS must be milliseconds")
        })
        .unwrap_or(500);
    sleep(startup_ms);
    if latency::wanted() {
        latency::page(d, &log, &format!("Chromium {}", compositor()));
        XCloseDisplay(d);
        return;
    }
    check("daauf ", 30, "dầu ");
    check("\x08d", 0, "đầu");
    check(" cuoi", 10, "đầu cuoi");
    for _ in 0..5 {
        key(d, 0xff51, false);
    }
    sleep(100);
    check("s", 0, "đấu cuoi");
    if kwin {
        // The page stalls after 'c'. The 'u' is in flight when both 'o'
        // keys arrive. Dropping the word on timeout would yield "cuoois".
        key(d, 'a' as usize, true);
        sleep(100);
        check("xin cuoois", 10, "xin cuối");
        println!("PASS KWin Telex after a delayed renderer reply");
        // Chromium may acknowledge the insertion after focus returns,
        // while ignoring the deletion of the old 'a'. Wait until the
        // page really has focus before submitting the deciding key.
        key(d, 'a' as usize, true);
        sleep(100);
        check("xin da", 30, "refocused");
        sleep(60);
        check("auf ", 30, "xin dầu ");
        println!("PASS KWin replacement after a temporary blur in Chromium");
    }
    for delay in [5, 1, 0] {
        for (input,expected) in [
            ("Ddaay laf ddaif tieengs nois Vieetj Nam, phats thanh tuwf ddaif truyeenf hinhf  Haf Nooij.","Đây là đài tiếng nói Việt Nam, phát thanh từ đài truyền hình  Hà Nội."),
            ("Masssachusetts, cofffee, asssistant.","Massachusetts, coffee, assistant."),
            ("tooi vans@vieetj.com nhes.","tôi vans@vieetj.com nhé."),
            ("ddaauf \x08s daauf \x08d thuow \x08r","đấu đầu thuở"),
            ("tir\x08eengs Vier\x08etj ddas\x08auf","tiếng Việt đầu"),
        ] {
            key(d,'a' as usize,true);
            sleep(100);
            check(input,delay,expected);
        }
    }
    if mouse {
        // Click after "dầu" in a second field supplied by the HTML page.
        // We have never typed into it or moved the caret with the keyboard.
        // The bars above the page differ between versions of Chromium, so the
        // page tells how far the pointer is from the line of text.
        XTestFakeMotionEvent(d, -1, 102, 292, 0);
        XSync(d, 0);
        sleep(150);
        let text = fs::read_to_string(&log).unwrap_or_default();
        let off = text
            .rsplit("NB-OFF[")
            .next()
            .and_then(|t| t.split(']').next());
        let off = off.and_then(|t| t.parse::<f64>().ok()).unwrap_or(0.0);
        XTestFakeMotionEvent(d, -1, 102, 292 + off as i32, 0);
        XTestFakeButtonEvent(d, 1, 1, 0);
        XTestFakeButtonEvent(d, 1, 0, 0);
        XSync(d, 0);
        sleep(250);
        check("d", 0, "xin đầu cuối");
        check("s", 0, "xin đấu cuối");
        // Between "cu" and "ối": the letter to change is after the caret.
        // The click itself may land inside a word, so start at the end.
        for sym in [0xff57, 0xff51, 0xff51] {
            key(d, sym, false);
        }
        sleep(150);
        check("f", 0, "xin đấu cuồi");
        println!("PASS Chromium native Wayland mouse correction in prefilled input");
    }
    key(d, 0xff09, false);
    sleep(150);
    check("ddaauf", 20, "protected");
    key(d, 'w' as usize, true);
    XCloseDisplay(d);
    for _ in 0..80 {
        if browser.0.try_wait().unwrap().is_some() {
            break;
        }
        sleep(50);
    }
    if paired {
        assert!(
            browser.0.try_wait().unwrap().is_some_and(|s| s.success()),
            "The companion should stop when Chromium exits"
        );
    }
    println!("PASS Chromium text-input-v{version} burst, navigation, selection, password and word boundaries");
}
