//! `nboard direct` with a program that knows nothing of input methods: two
//! fields, filled from the symbols of key presses alone. The keys come from a
//! keyboard device of its own, as those of a user do, and not from XTEST,
//! which is where NBoard sends its text. Everything runs on a fresh Xvfb.
use std::ffi::{c_char, c_void, CStr};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{env, fs, mem, ptr, thread};

type P = *mut c_void;
type Id = usize;
#[repr(C)]
struct DeviceInfo {
    id: Id,
    kind: Id,
    name: *const c_char,
    classes: i32,
    using: i32,
    list: P,
}
#[link(name = "libX11.so.6", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn XOpenDisplay(name: *const c_char) -> P;
    fn XDefaultRootWindow(d: P) -> Id;
    fn XCreateSimpleWindow(
        d: P,
        parent: Id,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        border: u32,
        line: Id,
        back: Id,
    ) -> Id;
    fn XInternAtom(d: P, name: *const c_char, only: i32) -> Id;
    fn XChangeProperty(
        d: P,
        w: Id,
        name: Id,
        kind: Id,
        format: i32,
        mode: i32,
        data: P,
        n: i32,
    ) -> i32;
    fn XSelectInput(d: P, w: Id, mask: isize) -> i32;
    fn XCloseDisplay(d: P) -> i32;
    fn XReparentWindow(d: P, w: Id, parent: Id, x: i32, y: i32) -> i32;
    fn XChangeKeyboardMapping(d: P, first: i32, per: i32, syms: *const Id, n: i32) -> i32;
    fn XMapWindow(d: P, w: Id) -> i32;
    fn XListProperties(d: P, w: Id, n: *mut i32) -> *mut Id;
    fn XSetInputFocus(d: P, w: Id, revert: i32, time: Id) -> i32;
    fn XGetInputFocus(d: P, w: *mut Id, revert: *mut i32) -> i32;
    fn XNextEvent(d: P, event: P) -> i32;
    fn XLookupString(event: P, text: P, n: i32, sym: *mut Id, state: P) -> i32;
    fn XRefreshKeyboardMapping(event: P) -> i32;
    fn XKeysymToKeycode(d: P, sym: Id) -> u8;
    fn XkbKeycodeToKeysym(d: P, code: u8, group: i32, level: i32) -> Id;
    fn XGetKeyboardMapping(d: P, first: u8, n: i32, per: *mut i32) -> *mut Id;
    fn XQueryKeymap(d: P, keys: *mut u8) -> i32;
    fn XGrabKeyboard(d: P, w: Id, owner: i32, pointer: i32, keys: i32, time: Id) -> i32;
    fn XUngrabKeyboard(d: P, time: Id) -> i32;
    fn XSync(d: P, discard: i32) -> i32;
}
#[link(name = "libXi.so.6", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn XListInputDevices(d: P, n: *mut i32) -> *mut DeviceInfo;
    fn XOpenDevice(d: P, id: Id) -> P;
}
#[link(name = "libXtst.so.6", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn XTestFakeDeviceKeyEvent(
        d: P,
        device: P,
        code: u32,
        down: i32,
        axes: *const i32,
        n: i32,
        delay: Id,
    ) -> i32;
    fn XTestFakeMotionEvent(d: P, screen: i32, x: i32, y: i32, delay: Id) -> i32;
    fn XTestFakeButtonEvent(d: P, button: u32, down: i32, delay: Id) -> i32;
}

const SHIFT: Id = 0xffe1;
const CTRL: Id = 0xffe3;
const ALTGR: Id = 0xfe03;
const TAB: Id = 0xff09;
const BACK: Id = 0xff08;
const RETURN: Id = 0xff0d;
const END: Id = 0xff57;

fn character(sym: Id) -> Option<char> {
    let old = match sym {
        0x1e3 => 0x103,
        0x1c3 => 0x102,
        0x1f0 => 0x111,
        0x1d0 => 0x110,
        0x3b5 => 0x129,
        0x3a5 => 0x128,
        0x3fd => 0x169,
        0x3dd => 0x168,
        0x20..=0x7e | 0xa0..=0xff => sym,
        0x0100_0100..=0x0110_ffff => sym - 0x0100_0000,
        _ => return None,
    };
    char::from_u32(old as u32)
}

/// The program. It prints its two fields after each change.
unsafe fn field() {
    // The second window gets the number of the first one.
    while window() {}
}
unsafe fn window() -> bool {
    let d = XOpenDisplay(ptr::null());
    assert!(!d.is_null());
    let w = XCreateSimpleWindow(d, XDefaultRootWindow(d), 20, 20, 400, 200, 0, 0, 0xff_ffff);
    let atom = |name: &[u8]| XInternAtom(d, name.as_ptr().cast(), 0);
    let mut pid = std::process::id() as Id;
    let data = ptr::addr_of_mut!(pid).cast();
    XChangeProperty(d, w, atom(b"_NET_WM_PID\0"), 6, 32, 0, data, 1);
    if env::var_os("TEST_SERVED").is_some() {
        XChangeProperty(d, w, atom(b"_NBOARD_XIM\0"), 6, 32, 0, data, 1);
        let mut one: Id = 1;
        let one = ptr::addr_of_mut!(one).cast();
        XChangeProperty(d, w, atom(b"_NBOARD_XIM\0"), 6, 32, 0, one, 1);
    }
    let terminal = env::var_os("TEST_TERMINAL").map(|_| hidden_line());
    // Key presses, buttons, structure
    XSelectInput(d, w, 1 | 1 << 2 | 1 << 17);
    // As a window manager does.
    let frame = env::var("TEST_FRAME").ok();
    let frame = frame.map(|id| id.parse::<Id>().unwrap());
    if let Some(frame) = frame {
        XReparentWindow(d, w, frame, 0, 0);
    }
    XMapWindow(d, w);
    let mut fields = [("<", ">"), ("[", "]")].map(|(a, b)| (a.to_owned(), b.to_owned()));
    let mut at = 0;
    loop {
        let mut event = [0usize; 24];
        let p = event.as_mut_ptr().cast::<c_void>();
        XNextEvent(d, p);
        match *p.cast::<i32>() {
            2 => {
                let mut sym = 0;
                XLookupString(p, ptr::null_mut(), 0, &mut sym, ptr::null_mut());
                // XKeyEvent: x, y, x_root, y_root, state
                let state = event_state(p);
                let (left, right) = &mut fields[at];
                match sym {
                    _ if state & 4 != 0 => {
                        println!("shortcut {sym:x}");
                        continue;
                    }
                    BACK => drop(left.pop()),
                    RETURN => left.push('~'),
                    TAB => at = 1 - at,
                    END if frame.is_some() => {
                        XCloseDisplay(d);
                        return true;
                    }
                    END => left.push_str(&mem::take(right)),
                    _ => match character(sym) {
                        Some(c) => left.push(c),
                        None => continue,
                    },
                }
            }
            4 => at = usize::from(event_y(p) > 100),
            19 => {
                XSetInputFocus(d, w, 2, 0);
                XSync(d, 0);
            }
            34 => {
                XRefreshKeyboardMapping(p);
                continue;
            }
            _ => continue,
        }
        let [(a, b), (c, e)] = &fields;
        println!("{a}|{b} {c}|{e}");
        let _ = &terminal;
    }
}
/// What wlroots does with the windows that no window manager handles.
fn lend_focus(end: &AtomicBool) {
    unsafe {
        let d = XOpenDisplay(ptr::null());
        assert!(!d.is_null());
        let root = XDefaultRootWindow(d);
        // SubstructureNotify
        XSelectInput(d, root, 1 << 19);
        let kind = XInternAtom(d, b"_NET_WM_WINDOW_TYPE\0".as_ptr().cast(), 0);
        while !end.load(Ordering::Relaxed) {
            if XPending(d) == 0 {
                thread::sleep(Duration::from_millis(1));
                continue;
            }
            let mut event = [0usize; 24];
            let p = event.as_mut_ptr().cast::<c_void>();
            XNextEvent(d, p);
            // UnmapNotify and MapNotify: serial, send_event, display, event, window
            if !matches!(*p.cast::<i32>(), 18 | 19) {
                continue;
            }
            let w = event[5] as Id;
            let mut n = 0;
            let all = XListProperties(d, w, &mut n);
            let typed = !all.is_null() && (0..n as usize).any(|i| *all.add(i) == kind);
            if !typed {
                let (mut focus, mut revert) = (0, 0);
                XGetInputFocus(d, &mut focus, &mut revert);
                XSetInputFocus(d, 0, 0, 0);
                XSetInputFocus(d, focus, revert, 0);
                XSync(d, 0);
            }
        }
    }
}
#[repr(C)]
struct KeyEvent {
    kind: i32,
    serial: Id,
    sent: i32,
    display: P,
    window: Id,
    root: Id,
    child: Id,
    time: Id,
    x: i32,
    y: i32,
    root_x: i32,
    root_y: i32,
    state: u32,
}
unsafe fn event_state(p: P) -> u32 {
    (*p.cast::<KeyEvent>()).state
}
unsafe fn event_y(p: P) -> i32 {
    (*p.cast::<KeyEvent>()).y
}

/// A terminal in which something asks for a password, like `read -s`.
fn hidden_line() -> (fs::File, fs::File) {
    use std::os::fd::AsRawFd;
    extern "C" {
        fn grantpt(fd: i32) -> i32;
        fn unlockpt(fd: i32) -> i32;
        fn ptsname(fd: i32) -> *const c_char;
        fn tcgetattr(fd: i32, to: *mut u32) -> i32;
        fn tcsetattr(fd: i32, when: i32, to: *const u32) -> i32;
    }
    let open = |path: &str| {
        let mut how = fs::OpenOptions::new();
        how.read(true).write(true);
        // O_NOCTTY
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut how, 0o400);
        how.open(path).unwrap()
    };
    let main = open("/dev/ptmx");
    let mut all = [0u32; 32];
    let line = unsafe {
        assert_eq!(grantpt(main.as_raw_fd()) | unlockpt(main.as_raw_fd()), 0);
        let name = CStr::from_ptr(ptsname(main.as_raw_fd()));
        let line = open(name.to_str().unwrap());
        assert_eq!(tcgetattr(line.as_raw_fd(), all.as_mut_ptr()), 0);
        // ECHO
        all[3] &= !0o10;
        assert_eq!(tcsetattr(line.as_raw_fd(), 0, all.as_ptr()), 0);
        line
    };
    (main, line)
}

/// The keyboard of the user, and what can be seen of the display.
struct Desk {
    d: P,
    keyboard: P,
    id: String,
}
impl Desk {
    unsafe fn new() -> Self {
        let d = XOpenDisplay(ptr::null());
        assert!(!d.is_null());
        let mut n = 0;
        let list = XListInputDevices(d, &mut n);
        assert!(!list.is_null(), "no XInput");
        let all = std::slice::from_raw_parts(list, n as usize);
        let found = all.iter().find(|i| {
            // IsXExtensionKeyboard
            i.using == 3 && !CStr::from_ptr(i.name).to_string_lossy().contains("XTEST")
        });
        let id = found.expect("no keyboard but XTEST").id;
        let keyboard = XOpenDevice(d, id);
        assert!(!keyboard.is_null());
        let id = id.to_string();
        Self { d, keyboard, id }
    }
    unsafe fn code(&self, sym: Id) -> u8 {
        let code = XKeysymToKeycode(self.d, sym);
        assert_ne!(code, 0, "{sym:x}");
        code
    }
    unsafe fn press(&self, sym: Id, down: bool) {
        let axes = [0i32];
        let code = self.code(sym).into();
        XTestFakeDeviceKeyEvent(
            self.d,
            self.keyboard,
            code,
            down.into(),
            axes.as_ptr(),
            0,
            0,
        );
        XSync(self.d, 0);
    }
    unsafe fn tap(&self, sym: Id, ms: u64) {
        let shift = XkbKeycodeToKeysym(self.d, self.code(sym), 0, 0) != sym;
        if shift {
            self.press(SHIFT, true);
        }
        self.press(sym, true);
        thread::sleep(Duration::from_millis(ms / 2));
        self.press(sym, false);
        if shift {
            self.press(SHIFT, false);
        }
        thread::sleep(Duration::from_millis(ms - ms / 2));
    }
    unsafe fn text(&self, keys: &str, ms: u64) {
        for c in keys.chars() {
            let sym = match c {
                '\t' => TAB,
                '\n' => RETURN,
                '\x08' => BACK,
                c => c as Id,
            };
            self.tap(sym, ms);
        }
    }
    unsafe fn toggle(&self) {
        self.switch();
        thread::sleep(Duration::from_millis(80));
    }
    unsafe fn switch(&self) {
        self.press(CTRL, true);
        self.tap(' ' as Id, 4);
        self.press(CTRL, false);
    }
    unsafe fn click(&self, x: i32, y: i32) {
        XTestFakeMotionEvent(self.d, -1, x, y, 0);
        XTestFakeButtonEvent(self.d, 1, 1, 0);
        XTestFakeButtonEvent(self.d, 1, 0, 0);
        XSync(self.d, 0);
    }
    unsafe fn map(&self) -> Vec<Id> {
        let mut per = 0;
        let all = XGetKeyboardMapping(self.d, 8, 248, &mut per);
        let all = std::slice::from_raw_parts(all, 248 * per as usize);
        // The server may keep the wider table that the letters needed.
        let mut rows = vec![];
        for row in all.chunks(per as usize) {
            let n = row.iter().rposition(|&s| s != 0).map_or(0, |i| i + 1);
            rows.push(n);
            rows.extend(&row[..n]);
        }
        rows
    }
    unsafe fn quiet(&self) -> bool {
        let mut keys = [0u8; 32];
        XQueryKeymap(self.d, keys.as_mut_ptr());
        keys == [0; 32]
    }
}

struct Program {
    launcher: Child,
    lines: Receiver<String>,
    last: String,
}
impl Program {
    fn start(nboard: &Path, keep: bool, env: &[(&str, &str)]) -> Self {
        let mut launcher = Command::new(nboard)
            .arg("--direct")
            .args(keep.then_some("--keep"))
            .arg(env::current_exe().unwrap())
            .arg("--field")
            .envs(env.iter().copied())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let out = BufReader::new(launcher.stdout.take().unwrap());
        let (tx, lines) = channel();
        thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut program = Self {
            launcher,
            lines,
            last: String::new(),
        };
        program.expect("<|> [|]");
        // The worker has to see the window first.
        thread::sleep(Duration::from_millis(500));
        program
    }
    fn expect(&mut self, wanted: &str) {
        let end = Instant::now() + Duration::from_secs(4);
        while self.last != wanted && Instant::now() < end {
            if let Ok(line) = self.lines.recv_timeout(Duration::from_millis(50)) {
                self.last = line;
            }
        }
        // Nothing may follow.
        while let Ok(line) = self.lines.recv_timeout(Duration::from_millis(150)) {
            self.last = line;
        }
        assert_eq!(self.last, wanted);
    }
    /// The process that types, or the program.
    fn child(&self, worker: bool) -> u32 {
        let id = self.launcher.id();
        let all = fs::read_to_string(format!("/proc/{id}/task/{id}/children")).unwrap();
        let find = |pid: &&str| {
            let line = fs::read(format!("/proc/{pid}/cmdline")).unwrap();
            String::from_utf8_lossy(&line).contains("--direct-worker") == worker
        };
        all.split_whitespace().find(find).unwrap().parse().unwrap()
    }
    fn stop(mut self) {
        signal(self.child(false), "TERM");
        self.launcher.wait().unwrap();
    }
}
fn signal(pid: u32, name: &str) {
    let sent = Command::new("kill")
        .args(["-s", name, &pid.to_string()])
        .status();
    assert!(sent.unwrap().success());
}

unsafe fn child(nboard: &Path) {
    let desk = Desk::new();
    let map = desk.map();
    let normal = |p: Program| {
        p.stop();
        assert!(desk.quiet(), "a key stayed down");
        assert!(desk.map() == map, "the map of the keyboard changed");
    };

    // Off at first: every key as it is.
    let mut p = Program::start(nboard, true, &[]);
    desk.text("tieengs ", 5);
    p.expect("<tieengs |> [|]");
    normal(p);

    for ms in [0, 15, 50] {
        let mut p = Program::start(nboard, true, &[]);
        desk.toggle();
        desk.text("tieengs Vieetj ", ms);
        p.expect("<tiếng Việt |> [|]");
        desk.text("DDUWOWCJ hoaf dd ", ms);
        p.expect("<tiếng Việt ĐƯỢC hòa đ |> [|]");
        normal(p);
    }

    let mut p = Program::start(nboard, true, &[]);
    desk.toggle();
    desk.text("tooi vans@example.com cd /home/user/src ", 5);
    p.expect("<tôi vans@example.com cd /home/user/src |> [|]");
    // A word that waits is corrected before the program knows of it.
    desk.text("tieengs\x08\x08m ", 5);
    p.expect("<tôi vans@example.com cd /home/user/src tiếm |> [|]");
    normal(p);

    // Whatever may move the caret sends the word first.
    let mut p = Program::start(nboard, true, &[]);
    desk.toggle();
    desk.text("aasm", 5);
    desk.tap(END, 5);
    p.expect("<ấm>| [|]");
    desk.text("tieengs\tVieetj ", 5);
    p.expect("<ấm>tiếng| [Việt |]");
    desk.text("tieeng", 5);
    desk.click(120, 60);
    desk.text("s ", 5);
    p.expect("<ấm>tiếngs | [Việt tiêng|]");
    desk.text("coos\n", 5);
    p.expect("<ấm>tiếngs cố~| [Việt tiêng|]");
    desk.press(CTRL, true);
    desk.tap('s' as Id, 5);
    desk.press(CTRL, false);
    p.expect("shortcut 73");
    normal(p);
    // A click that comes right after the keys may not overtake them.
    for _ in 0..10 {
        let mut p = Program::start(nboard, true, &[]);
        desk.toggle();
        desk.text("tieengs", 0);
        desk.click(120, 180);
        desk.text("Vieetj ", 0);
        p.expect("<tiếng|> [Việt |]");
        normal(p);
    }
    println!("PASS words, keys that end them, clicks and shortcuts");

    // Sway gives the focus to a window without a type for a moment, although
    // it asked to be left alone.
    let mut p = Program::start(nboard, true, &[]);
    let end = Arc::new(AtomicBool::new(false));
    let like_sway = thread::spawn({
        let end = end.clone();
        move || lend_focus(&end)
    });
    thread::sleep(Duration::from_millis(100));
    desk.toggle();
    for ms in [0, 2, 15] {
        for _ in 0..5 {
            desk.text("tieengs Vieetj\t", ms);
        }
    }
    let typed = "tiếng Việt";
    let first = typed.repeat(8);
    p.expect(&format!("<{first}|> [{}|]", typed.repeat(7)));
    end.store(true, Ordering::Relaxed);
    like_sway.join().unwrap();
    normal(p);
    println!("PASS the window with the word does not disturb the focus");

    // Without --keep, the next field may be for a password.
    for click in [false, true] {
        let mut p = Program::start(nboard, false, &[]);
        desk.toggle();
        desk.text("tieengs ddos", 5);
        if click {
            desk.click(120, 180);
        } else {
            desk.tap(TAB, 5);
        }
        desk.text("ddaauf ", 5);
        p.expect("<tiếng đó|> [ddaauf |]");
        normal(p);
    }
    // No key is lost or doubled while the keyboard changes hands.
    let mut p = Program::start(nboard, true, &[]);
    let mut all = String::new();
    for i in 0..30 {
        desk.switch();
        thread::sleep(Duration::from_millis(i % 7 * 9));
        desk.text("mai 12 ban, ", i % 3);
        all.push_str("mai 12 ban, ");
    }
    p.expect(&format!("<{all}|> [|]"));
    normal(p);
    let mut p = Program::start(nboard, false, &[("TEST_TERMINAL", "1")]);
    desk.toggle();
    desk.text("ddaauf ", 5);
    p.expect("<ddaauf |> [|]");
    normal(p);
    println!("PASS keys for a possible password stay as they are");

    // A lock screen takes the keyboard and not the focus.
    let mut p = Program::start(nboard, true, &[]);
    desk.toggle();
    desk.text("tieen", 5);
    assert_eq!(
        XGrabKeyboard(desk.d, XDefaultRootWindow(desk.d), 0, 1, 1, 0),
        0
    );
    XSelectInput(desk.d, XDefaultRootWindow(desk.d), 1);
    XSync(desk.d, 0);
    thread::sleep(Duration::from_millis(60));
    desk.text("ddaas ", 5);
    thread::sleep(Duration::from_millis(100));
    let mut seen = String::new();
    while XPending(desk.d) > 0 {
        let mut event = [0usize; 24];
        let e = event.as_mut_ptr().cast::<c_void>();
        XNextEvent(desk.d, e);
        if *e.cast::<i32>() == 2 {
            let mut sym = 0;
            XLookupString(e, ptr::null_mut(), 0, &mut sym, ptr::null_mut());
            seen.extend(character(sym));
        }
    }
    assert_eq!(seen, "ddaas ");
    XUngrabKeyboard(desk.d, 0);
    XSync(desk.d, 0);
    thread::sleep(Duration::from_millis(60));
    p.expect("<|> [|]");
    desk.text("ddos ", 5);
    p.expect("<đó |> [|]");
    println!("PASS a program that takes the whole keyboard gets the keys as they are");

    // Another window gets the focus in the middle of a word.
    desk.text("tieeng", 5);
    let root = XDefaultRootWindow(desk.d);
    let other = XCreateSimpleWindow(desk.d, root, 500, 20, 100, 100, 0, 0, 0);
    XMapWindow(desk.d, other);
    XSync(desk.d, 0);
    let (mut before, mut revert) = (0, 0);
    XGetInputFocus(desk.d, &mut before, &mut revert);
    XSelectInput(desk.d, other, 1);
    XSetInputFocus(desk.d, other, 2, 0);
    XSync(desk.d, 0);
    desk.text("s ", 5);
    thread::sleep(Duration::from_millis(100));
    XSetInputFocus(desk.d, before, 2, 0);
    XSync(desk.d, 0);
    thread::sleep(Duration::from_millis(100));
    p.expect("<đó |> [|]");
    normal(p);
    println!("PASS a word never goes to another window");

    // The process that types dies or hangs while keys are down.
    for name in ["KILL", "STOP"] {
        let mut p = Program::start(nboard, true, &[]);
        desk.toggle();
        desk.text("tieengs ", 5);
        p.expect("<tiếng |> [|]");
        desk.press(SHIFT, true);
        desk.press('a' as Id, true);
        thread::sleep(Duration::from_millis(40));
        signal(p.child(true), name);
        thread::sleep(Duration::from_millis(2500));
        desk.press('a' as Id, false);
        desk.press(SHIFT, false);
        thread::sleep(Duration::from_millis(100));
        assert!(desk.quiet(), "a key stayed down after {name}");
        assert!(desk.map() == map, "the map stayed changed after {name}");
        desk.text("ok", 5);
        p.expect("<tiếng ok|> [|]");
        normal(p);
    }
    // All of it at once, as Ctrl+C in a terminal would.
    let mut p = Program::start(nboard, true, &[]);
    desk.toggle();
    desk.text("tieengs", 5);
    desk.press(SHIFT, true);
    desk.press('a' as Id, true);
    thread::sleep(Duration::from_millis(40));
    signal(p.child(false), "KILL");
    signal(p.launcher.id(), "KILL");
    p.launcher.wait().unwrap();
    thread::sleep(Duration::from_millis(500));
    desk.press('a' as Id, false);
    desk.press(SHIFT, false);
    assert!(desk.quiet(), "a key stayed down");
    assert!(desk.map() == map, "the map stayed changed");
    println!("PASS a dead or stuck process gives the keyboard back");

    // Another layout takes the letters of NBoard away. The keyboard goes and
    // comes back. AltGr is part of a word.
    let run = |program: &str, args: &[&str]| {
        let done = Command::new(program).args(args).status();
        assert!(done.is_ok_and(|s| s.success()), "{program}");
        thread::sleep(Duration::from_millis(400));
    };
    let mut p = Program::start(nboard, true, &[]);
    desk.toggle();
    desk.text("tieeng", 5);
    run("setxkbmap", &["de"]);
    desk.text("s vieetj ", 5);
    p.expect("<tiếng việt |> [|]");
    desk.text("mai", 5);
    desk.press(ALTGR, true);
    desk.tap('q' as Id, 5);
    desk.press(ALTGR, false);
    desk.text("vans ", 5);
    p.expect("<tiếng việt mai@vans |> [|]");
    p.stop();
    assert!(desk.quiet(), "a key stayed down");
    run("setxkbmap", &["us"]);
    assert!(desk.map() == map, "the map of the keyboard changed");
    let mut p = Program::start(nboard, true, &[]);
    desk.toggle();
    desk.text("tieengs", 5);
    run("xinput", &["disable", &desk.id]);
    p.expect("<tiếng|> [|]");
    run("xinput", &["enable", &desk.id]);
    desk.text(" Vieetj ", 5);
    p.expect("<tiếng Việt |> [|]");
    normal(p);
    // On and off, with more letters than there are unused keycodes.
    let mut p = Program::start(nboard, true, &[]);
    let words = [
        ("ddeen thaays nhuwngx", "đên thấy những"),
        ("quowr trawngs ddoofng", "quở trắng đồng"),
        ("khoer ngoox vieejc", "khỏe ngỗ việc"),
        ("suwowng buwowcs cuwar", "sương bước cửa"),
        ("moojt hai ddieeuf", "một hai điều"),
    ];
    let mut all = String::new();
    desk.toggle();
    for _ in 0..4 {
        for (keys, text) in words {
            desk.text(keys, 20);
            desk.text(" ", 20);
            all.push_str(text);
            all.push(' ');
            p.expect(&format!("<{all}|> [|]"));
            desk.toggle();
            desk.text(". ", 5);
            all.push_str(". ");
            thread::sleep(Duration::from_millis(60));
            desk.toggle();
        }
    }
    normal(p);
    // A layout that was chosen while the keyboard was taken stays.
    let mut p = Program::start(nboard, true, &[]);
    desk.toggle();
    desk.text("dda ", 5);
    run("setxkbmap", &["de"]);
    desk.text("ddeer ", 5);
    p.expect("<đa để |> [|]");
    desk.toggle();
    let german = desk.code('z' as Id);
    desk.text("zy ", 5);
    p.expect("<đa để zy |> [|]");
    assert_eq!(desk.code('z' as Id), german, "the old layout came back");
    p.stop();
    desk.text("z", 5);
    assert_eq!(desk.code('z' as Id), german, "the old layout came back");
    run("setxkbmap", &["us"]);
    assert!(desk.map() == map, "the map of the keyboard changed");
    println!("PASS another layout, a keyboard that goes and comes back, AltGr");

    // The server gives the number of a window that is gone to the next one.
    let root = XDefaultRootWindow(desk.d);
    let frame = XCreateSimpleWindow(desk.d, root, 20, 20, 400, 200, 0, 0, 0);
    XMapWindow(desk.d, frame);
    XSync(desk.d, 0);
    let mut p = Program::start(nboard, true, &[("TEST_FRAME", &frame.to_string())]);
    desk.toggle();
    desk.text("dda", 5);
    desk.tap(' ' as Id, 5);
    p.expect("<đa |> [|]");
    desk.tap(END, 5);
    p.expect("<|> [|]");
    thread::sleep(Duration::from_millis(200));
    desk.text("dda ", 5);
    p.expect("<dda |> [|]");
    normal(p);
    // The letters of a process that is gone, and its window is another now.
    let mut per = 0;
    let all = XGetKeyboardMapping(desk.d, 8, 248, &mut per);
    let all = std::slice::from_raw_parts(all, 248 * per as usize).to_vec();
    let mut left: Vec<Id> = vec![];
    for (i, row) in all.chunks(per as usize).enumerate() {
        if row.iter().all(|&s| s == 0) {
            let (code, sym) = (8 + i, 0x0100_1ea0 + 2 * i);
            XChangeKeyboardMapping(desk.d, code as i32, 1, &sym, 1);
            left.extend([frame, code, sym]);
        }
    }
    assert!(!left.is_empty());
    let name = XInternAtom(desk.d, b"_NBOARD_DIRECT\0".as_ptr().cast(), 0);
    let n = left.len() as i32;
    XChangeProperty(desk.d, root, name, 6, 32, 0, left.as_mut_ptr().cast(), n);
    XSync(desk.d, 0);
    let mut p = Program::start(nboard, true, &[]);
    desk.toggle();
    desk.text("tieengs Vieetj ", 5);
    p.expect("<tiếng Việt |> [|]");
    normal(p);
    println!("PASS a window with the number of one that is gone");

    // Two programs, and the user goes back and forth.
    let focus = || {
        let (mut w, mut revert) = (0, 0);
        XGetInputFocus(desk.d, &mut w, &mut revert);
        w
    };
    let mut one = Program::start(nboard, true, &[]);
    let first = focus();
    desk.toggle();
    let mut two = Program::start(nboard, true, &[]);
    let second = focus();
    assert_ne!(first, second);
    desk.toggle();
    let mut all = String::new();
    for (keys, text) in words {
        all.push_str(text);
        all.push(' ');
        for (w, p) in [(first, &mut one), (second, &mut two)] {
            XSetInputFocus(desk.d, w, 2, 0);
            XSync(desk.d, 0);
            thread::sleep(Duration::from_millis(150));
            desk.text(keys, 5);
            desk.text(" ", 5);
            p.expect(&format!("<{all}|> [|]"));
        }
    }
    one.stop();
    XSetInputFocus(desk.d, second, 2, 0);
    XSync(desk.d, 0);
    thread::sleep(Duration::from_millis(150));
    desk.text("tieengs ", 5);
    two.expect(&format!("<{all}tiếng |> [|]"));
    normal(two);
    println!("PASS two programs at the same time");

    let mut p = Program::start(nboard, true, &[("TEST_SERVED", "1")]);
    desk.toggle();
    desk.text("tieengs ", 5);
    thread::sleep(Duration::from_millis(100));
    while let Ok(line) = p.lines.try_recv() {
        p.last = line;
    }
    assert!(p.last.ends_with("tieengs |> [|]"), "{}", p.last);
    normal(p);
    let refused = Command::new(nboard)
        .args(["--direct", "true"])
        .env("XMODIFIERS", "@im=fcitx")
        .stderr(Stdio::null())
        .status();
    assert!(!refused.unwrap().success());
    println!("PASS it stays away from programs that have an input method");
    let _ = std::io::stdout().flush();
}
#[link(name = "libX11.so.6", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn XPending(d: P) -> i32;
}

fn main() {
    let nboard = || {
        let test = env::current_exe().unwrap();
        let dir = test.ancestors().find(|p| p.join("nboard-xim").is_file());
        dir.expect("nboard-xim is not built").join("nboard-xim")
    };
    match env::args().nth(1).as_deref() {
        Some("--field") => return unsafe { field() },
        Some("--child") => return unsafe { child(&nboard()) },
        _ => {}
    }
    let home = PathBuf::from(format!("/tmp/nboard-direct-{}", std::process::id()));
    let run = home.join("run");
    fs::create_dir_all(&run).unwrap();
    fs::set_permissions(&run, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    let status = Command::new("xvfb-run")
        .args(["-a", "timeout", "240"])
        .arg(env::current_exe().unwrap())
        .arg("--child")
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_RUNTIME_DIR", &run)
        .env_remove("XMODIFIERS")
        .status()
        .unwrap();
    let left = fs::read_dir(&run).unwrap().count();
    fs::remove_dir_all(&home).unwrap();
    assert!(status.success());
    assert_eq!(left, 0, "a status file was left");
}
