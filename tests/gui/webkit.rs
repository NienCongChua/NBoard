//! WebKitGTK 6 uses GTK 4. Run it in a different executable from GTK 3.
//! Only synthetic input in a temporary X11 session reaches the web view.
use std::ffi::{c_char, c_void, CStr, CString};
use std::os::unix::fs::DirBuilderExt;
use std::{
    env, fs,
    process::Command,
    ptr, thread,
    time::{Duration, Instant},
};

type P = *mut c_void;
#[link(name = "libgtk-4.so.1", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn gtk_init();
    fn gtk_window_new() -> P;
    fn gtk_window_set_child(window: P, view: P);
    fn gtk_window_set_decorated(window: P, decorated: i32);
    fn gtk_window_set_default_size(window: P, width: i32, height: i32);
    fn gtk_window_present(window: P);
    fn gtk_window_destroy(window: P);
    fn gtk_widget_grab_focus(view: P) -> i32;
    fn gtk_native_get_surface(window: P) -> P;
    fn gdk_x11_surface_get_xid(surface: P) -> usize;
}
#[link(name = "libglib-2.0.so.0", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn g_main_context_iteration(ctx: P, blocking: i32) -> i32;
}
#[link(
    name = "libwebkitgtk-6.0.so.4",
    kind = "dylib",
    modifiers = "+verbatim"
)]
extern "C" {
    fn webkit_web_view_new() -> P;
    fn webkit_web_view_load_html(view: P, content: *const c_char, uri: *const c_char);
    fn webkit_web_view_get_title(view: P) -> *const c_char;
}
#[link(name = "libX11.so.6", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn XOpenDisplay(name: *const c_char) -> P;
    fn XSetInputFocus(d: P, w: usize, revert: i32, time: usize) -> i32;
    fn XKeysymToKeycode(d: P, sym: usize) -> u8;
    fn XFlush(d: P) -> i32;
    fn XCloseDisplay(d: P) -> i32;
}
#[link(name = "libXtst.so.6", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn XTestFakeKeyEvent(d: P, key: u32, down: i32, delay: usize) -> i32;
    fn XTestFakeMotionEvent(d: P, screen: i32, x: i32, y: i32, delay: usize) -> i32;
    fn XTestFakeButtonEvent(d: P, button: u32, down: i32, delay: usize) -> i32;
}

unsafe fn pump(ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        while g_main_context_iteration(ptr::null_mut(), 0) != 0 {}
        thread::sleep(Duration::from_millis(1));
    }
}

struct Test {
    d: P,
    view: P,
}

impl Test {
    unsafe fn expect(&self, text: &str) {
        let end = Instant::now() + Duration::from_secs(6);
        let mut matched = None;
        loop {
            pump(10);
            let title = webkit_web_view_get_title(self.view);
            if !title.is_null() {
                let actual = CStr::from_ptr(title).to_str().unwrap().replace('·', " ");
                if actual == text {
                    if matched.get_or_insert_with(Instant::now).elapsed()
                        >= Duration::from_millis(130)
                    {
                        break;
                    }
                } else {
                    matched = None;
                }
                if Instant::now() >= end {
                    assert_eq!(actual, text);
                }
            }
            assert!(Instant::now() < end, "WebKit did not settle at {text:?}");
        }
    }

    unsafe fn key(&self, sym: usize, modifier: Option<usize>) {
        let send = |x: usize, down: i32| {
            let code = XKeysymToKeycode(self.d, x);
            assert_ne!(code, 0);
            assert_ne!(XTestFakeKeyEvent(self.d, code.into(), down, 0), 0);
        };
        if let Some(m) = modifier {
            send(m, 1)
        }
        send(sym, 1);
        send(sym, 0);
        if let Some(m) = modifier {
            send(m, 0)
        }
        XFlush(self.d);
    }

    unsafe fn type_keys(&self, raw: &str, delay: u64) {
        for c in raw.chars() {
            let sym = match c {
                '\x08' => 0xff08,
                '\t' => 0xff09,
                '\n' => 0xff0d,
                _ => c.to_ascii_lowercase() as usize,
            };
            self.key(sym, c.is_ascii_uppercase().then_some(0xffe1));
            pump(delay);
        }
    }

    unsafe fn toggle(&self) {
        self.key(32, Some(0xffe3));
    }

    unsafe fn click(&self, y: i32, held: &str) {
        // The undecorated Xvfb window starts at (0,0). The page uses a
        // fixed-width font, with the caret after "mua dầu" at x=84.
        assert_ne!(XTestFakeMotionEvent(self.d, -1, 84, y, 0), 0);
        assert_ne!(XTestFakeButtonEvent(self.d, 1, 1, 0), 0);
        self.type_keys(held, 0);
        assert_ne!(XTestFakeButtonEvent(self.d, 1, 0, 0), 0);
        XFlush(self.d);
    }

    unsafe fn page(&self, id: usize, initial: &str, cursor: usize, multiline: bool) {
        // HTML normalizes consecutive spaces in titles. Encode each space
        // before the title reaches WebKit so the test compares both of them.
        let tag = if multiline { "textarea" } else { "input" };
        let page=CString::new(format!(r#"<meta charset=utf-8>
<style>body{{margin:0}}input{{display:block;font:20px monospace;border:0;padding:0;margin:0;width:98%;height:44px}}</style>
<{tag} id=f autofocus></{tag}><input id=p type=password>
<script>
let update=()=>document.title=("{id}["+f.value+"|"+p.value+"]").replaceAll(" ","·").replaceAll("\n","/");
f.oninput=p.oninput=update;
if ({id} === 17) f.onmousedown=()=>{{const end=performance.now()+120;while(performance.now()<end){{}}}};
onload=()=>{{ f.value="{initial}";f.focus();f.setSelectionRange({cursor},{cursor});update() }};
</script>"#)).unwrap();
        webkit_web_view_load_html(self.view, page.as_ptr(), ptr::null());
        self.expect(&format!("{id}[{initial}|]"));
    }

    unsafe fn run(&self) {
        self.page(1, "🙂 dầu cuối", 6, false);
        self.type_keys("ds", 0);
        self.expect("1[🙂 đấu cuối|]");
        self.page(2, "", 0, false);
        self.type_keys("daauf \x08ds", 0);
        self.expect("2[đấu|]");
        self.page(3, "", 0, false);
        self.type_keys("daauf an", 0);
        for _ in 0..3 {
            self.key(0xff51, None)
        }
        self.type_keys("d", 0);
        self.expect("3[đầu an|]");
        self.key('a' as usize, Some(0xffe3));
        self.type_keys("daauf", 0);
        self.expect("3[dầu|]");
        self.page(4, "", 0, false);
        self.type_keys("daauf\tddaauf", 0);
        self.expect("4[dầu|ddaauf]");
        self.page(5, "", 0, true);
        self.type_keys("ddaauf tieengs\ndaauf", 0);
        self.expect("5[đầu tiếng/dầu|]");
        self.page(6, "", 0, false);
        self.type_keys("windows, Charlottesville ", 5);
        self.expect("6[windows, Charlottesville |]");
        for (id, gap) in [(7, 0), (8, 15)] {
            self.page(id, "", 0, false);
            self.type_keys("Ddaay laf ddaif tieengs nois Vieetj Nam, phats thanh tuwf ddaif truyeenf hinhf  Haf Nooij.",gap);
            self.expect(&format!(
                "{id}[Đây là đài tiếng nói Việt Nam, phát thanh từ đài truyền hình  Hà Nội.|]"
            ));
        }
        self.page(9, "", 0, false);
        self.toggle();
        self.type_keys("daauf", 0);
        self.toggle();
        self.type_keys(" daauf", 0);
        self.expect("9[daauf dầu|]");
        self.page(10, "mua dầu ăn", 7, false);
        self.toggle();
        self.toggle();
        self.type_keys("ds", 0);
        self.expect("10[mua đấu ăn|]");
        self.page(11, "", 0, false);
        self.type_keys("daauf\t", 0);
        self.toggle();
        self.toggle();
        self.type_keys("ddaauf", 0);
        self.expect("11[dầu|ddaauf]");
        for (id, held) in [(12, ""), (13, "d")] {
            self.page(id, "", 0, false);
            self.type_keys("mua daauf an", 0);
            self.click(20, held);
            self.type_keys(if held.is_empty() { "ds" } else { "s" }, 0);
            self.expect(&format!("{id}[mua đấu an|]"));
            pump(450); // Separate physical clicks across page loads.
        }
        self.page(14, "mua dầu an", 10, false);
        self.click(20, "");
        self.type_keys("d\tddaauf", 0);
        self.expect("14[mua đầu an|ddaauf]");
        self.page(15, "mua dầu an", 10, false);
        self.click(64, "");
        self.type_keys("ddaauf", 0);
        self.expect("15[mua dầu an|ddaauf]");
        self.page(16, "mua dầu an", 10, false);
        self.click(20, "");
        self.key('a' as usize, Some(0xffe3));
        self.toggle();
        self.type_keys("ddaauf", 0);
        self.toggle();
        self.type_keys(" ddaauf", 0);
        self.expect("16[ddaauf đầu|]");
        pump(450);
        self.page(17, "", 0, false);
        self.type_keys("mua daauf an", 0);
        self.click(20, "");
        self.type_keys("ds", 0);
        self.expect("17[mua đấu an|]");
    }
}

unsafe fn child() {
    assert!(std::path::Path::new(&env::var_os("HOME").unwrap())
        .join("private-test")
        .is_file());
    assert_eq!(env::var("GTK_IM_MODULE").unwrap(), "nboard");
    assert!(env::var_os("XAUTHORITY").is_some());
    gtk_init();
    let window = gtk_window_new();
    let view = webkit_web_view_new();
    gtk_window_set_decorated(window, 0);
    gtk_window_set_default_size(window, 1000, 320);
    gtk_window_set_child(window, view);
    gtk_window_present(window);
    gtk_widget_grab_focus(view);
    pump(250);
    let d = XOpenDisplay(ptr::null());
    assert!(!d.is_null());
    XSetInputFocus(
        d,
        gdk_x11_surface_get_xid(gtk_native_get_surface(window)),
        2,
        0,
    );
    XFlush(d);
    pump(100);
    Test { d, view }.run();
    gtk_window_destroy(window);
    XCloseDisplay(d);
    println!("PASS WebKitGTK 6 Telex, clicks, mode switching, password, multiline and rapid input");
}

fn main() {
    if env::args().nth(1).as_deref() == Some("--child") {
        unsafe { child() }
        return;
    }
    let home = env::temp_dir().join(format!("nboard-webkit-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&home).unwrap();
    let runtime = home.join("run");
    fs::DirBuilder::new().mode(0o700).create(&runtime).unwrap();
    fs::write(home.join("private-test"), []).unwrap();
    let run = || {
        let mut cmd = Command::new("xvfb-run");
        cmd.args([
            "-a",
            "dbus-run-session",
            "--",
            "timeout",
            "75",
            "sh",
            "-ec",
            r#"
            "$1" install
            exec "$HOME/.local/bin/nboard" run "$2" --child
        "#,
            "test",
            env!("CARGO_BIN_EXE_nboard"),
        ])
        .arg(env::current_exe().unwrap())
        .env("HOME", &home)
        .env("XDG_RUNTIME_DIR", &runtime)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        .env("XDG_SESSION_TYPE", "x11")
        .env("GDK_BACKEND", "x11")
        .env("GTK_A11Y", "none")
        .env("GSK_RENDERER", "cairo")
        .env("WEBKIT_DISABLE_COMPOSITING_MODE", "1")
        .env("GSETTINGS_BACKEND", "memory")
        .env("GIO_USE_VFS", "local");
        for k in [
            "DISPLAY",
            "XAUTHORITY",
            "SESSION_MANAGER",
            "DBUS_SESSION_BUS_ADDRESS",
            "GTK_PATH",
            "GTK_IM_MODULE_FILE",
            "GTK_MODULES",
            "NBOARD_SESSION",
            "WAYLAND_DISPLAY",
            "WAYLAND_SOCKET",
        ] {
            cmd.env_remove(k);
        }
        cmd.status()
    };
    let result = run();
    fs::remove_dir_all(home).unwrap();
    assert!(result.unwrap().success());
}
