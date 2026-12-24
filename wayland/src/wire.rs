//! Minimal libwayland-client ABI and the v1 adapter. All proxies are
//! owned by one connection on one thread. No global keyboard hook.
use crate::{editing::Editor, keyboard::Layout};
use nboard::Key;
use std::ffi::{c_char, c_void, CStr, CString};
use std::fs::File;
use std::io;
use std::os::fd::FromRawFd;
use std::ptr::null_mut;
use std::time::Instant;

type Obj = *mut c_void;
type Str = *const c_char;

#[repr(C)]
struct Message {
    name: Str,
    signature: Str,
    types: *const Option<&'static Interface>,
}
#[repr(C)]
struct Interface {
    name: Str,
    version: i32,
    requests: i32,
    methods: *const Message,
    count: i32,
    events: *const Message,
}
// The only instances shared across threads are immutable ABI descriptions.
// They refer exclusively to static strings, arrays and interface descriptors.
unsafe impl Sync for Message {}
unsafe impl Sync for Interface {}

#[repr(C)]
union Arg {
    u: u32,
    fd: i32,
    text: Str,
    obj: Obj,
}
type Handler = unsafe extern "C" fn(Obj, Obj, u32, *const Message, *const Arg) -> i32;

#[link(
    name = "libwayland-client.so.0",
    kind = "dylib",
    modifiers = "+verbatim"
)]
extern "C" {
    static wl_registry_interface: Interface;
    static wl_keyboard_interface: Interface;
    fn wl_display_connect(name: Str) -> Obj;
    fn wl_display_dispatch(display: Obj) -> i32;
    fn wl_display_roundtrip(display: Obj) -> i32;
    fn wl_display_disconnect(display: Obj);
    fn wl_proxy_marshal_constructor_versioned(
        proxy: Obj,
        opcode: u32,
        interface: *const Interface,
        version: u32,
        ...
    ) -> Obj;
    fn wl_proxy_marshal(proxy: Obj, opcode: u32, ...);
    fn wl_proxy_add_dispatcher(proxy: Obj, f: Handler, state: Obj, data: Obj) -> i32;
    fn wl_proxy_destroy(proxy: Obj);
}

macro_rules! name {
    ($n:literal) => {
        concat!($n, "\0").as_ptr().cast::<c_char>()
    };
}
macro_rules! msg {
    ($n:literal,$s:literal) => {
        msg!($n, $s, NONE)
    };
    ($n:literal,$s:literal,$types:ident) => {
        Message {
            name: name!($n),
            signature: name!($s),
            types: $types.as_ptr(),
        }
    };
}
static NONE: [Option<&Interface>; 5] = [None; 5];
static KB: [Option<&Interface>; 1] = [Some(unsafe { &wl_keyboard_interface })];
static CONTEXT: [Option<&Interface>; 1] = [Some(&INPUT)];
static REQUESTS: [Message; 14] = [
    msg!("destroy", ""),
    msg!("commit_string", "us"),
    msg!("preedit_string", "uss"),
    msg!("preedit_styling", "uuu"),
    msg!("preedit_cursor", "i"),
    msg!("delete_surrounding_text", "iu"),
    msg!("cursor_position", "ii"),
    msg!("modifiers_map", "a"),
    msg!("keysym", "uuuuu"),
    msg!("grab_keyboard", "n", KB),
    msg!("key", "uuuu"),
    msg!("modifiers", "uuuuu"),
    msg!("language", "us"),
    msg!("text_direction", "uu"),
];
static EVENTS: [Message; 6] = [
    msg!("surrounding_text", "suu"),
    msg!("reset", ""),
    msg!("content_type", "uu"),
    msg!("invoke_action", "uu"),
    msg!("commit_state", "u"),
    msg!("preferred_language", "s"),
];
static ACTIVATION: [Message; 2] = [
    msg!("activate", "n", CONTEXT),
    msg!("deactivate", "o", CONTEXT),
];
static INPUT: Interface = Interface {
    name: name!("zwp_input_method_context_v1"),
    version: 1,
    requests: REQUESTS.len() as i32,
    methods: REQUESTS.as_ptr(),
    count: EVENTS.len() as i32,
    events: EVENTS.as_ptr(),
};
static METHOD: Interface = Interface {
    name: name!("zwp_input_method_v1"),
    version: 1,
    requests: 0,
    methods: std::ptr::null(),
    count: ACTIVATION.len() as i32,
    events: ACTIVATION.as_ptr(),
};

// Single-threaded dispatch. Only arm a timeout when a key is queued
// behind a text-input commit. No periodic wakeups while idle.
enum Ready {
    Compositor,
    Browser,
    Timeout,
}
unsafe fn readable(
    display: Obj,
    deadline: Option<Instant>,
    browser: Option<i32>,
) -> io::Result<Ready> {
    #[repr(C)]
    struct PollFd {
        fd: i32,
        events: i16,
        revents: i16,
    }
    extern "C" {
        fn wl_display_get_fd(display: Obj) -> i32;
        fn wl_display_flush(display: Obj) -> i32;
        fn poll(fds: *mut PollFd, n: usize, ms: i32) -> i32;
    }
    let mut fds = [
        PollFd {
            fd: wl_display_get_fd(display),
            events: 1,
            revents: 0,
        },
        PollFd {
            fd: browser.unwrap_or(-1),
            events: 1,
            revents: 0,
        },
    ];
    loop {
        if wl_display_flush(display) < 0 {
            let e = io::Error::last_os_error();
            if e.kind() != io::ErrorKind::WouldBlock {
                return Err(e);
            }
            fds[0].events = 1 | 4;
        } else {
            fds[0].events = 1;
        }
        let timeout = if let Some(end) = deadline {
            let remaining = end.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Ok(Ready::Timeout);
            }
            remaining.as_millis() as i32 + 1
        } else {
            -1
        };
        let result = poll(fds.as_mut_ptr(), fds.len(), timeout);
        if result < 0 {
            let e = io::Error::last_os_error();
            if e.kind() != io::ErrorKind::Interrupted {
                return Err(e);
            }
        } else if result == 0 {
            return Ok(Ready::Timeout);
        } else if fds[0].revents & !4 != 0 {
            return Ok(Ready::Compositor);
        } else if fds[1].revents != 0 {
            return Ok(Ready::Browser);
        }
    }
}

#[derive(Clone, Copy)]
enum Event {
    Key(u32, u32, u32, u32),
    Modifiers(u32, u32, u32, u32, u32),
}

#[path = "kwin.rs"]
mod kwin;

#[path = "v2.rs"]
mod v2;

struct Input {
    method: Obj,
    context: Obj,
    keyboard: Obj,
    layout: Layout,
    editor: Editor,
    serial: u32,
    protected: bool,
    disabled: bool,
    backspace: bool,
    kwin: Option<kwin::Queue>,
    eaten: std::collections::HashSet<u32>,
}

fn allowed(hint: u32, purpose: u32) -> bool {
    hint & 0xc0 == 0 && matches!(purpose, 0 | 1 | 5..=7)
}

impl Input {
    fn new(backspace: bool) -> Self {
        Self {
            method: null_mut(),
            context: null_mut(),
            keyboard: null_mut(),
            layout: Layout::default(),
            editor: Editor::default(),
            serial: 0,
            protected: true,
            disabled: false,
            backspace,
            kwin: None,
            eaten: Default::default(),
        }
    }
    unsafe fn close(&mut self) {
        if !self.keyboard.is_null() {
            wl_proxy_destroy(self.keyboard);
            self.keyboard = null_mut();
        }
        if !self.context.is_null() {
            wl_proxy_marshal(self.context, 0);
            wl_proxy_destroy(self.context);
            self.context = null_mut();
        }
        self.serial = 0;
        if let Some(q) = &mut self.kwin {
            *q = kwin::Queue::default();
        }
        self.protected = true;
        self.eaten.clear();
        self.editor.reset();
        self.layout = Layout::default();
    }

    unsafe fn deliver(&mut self, event: Event) {
        match event {
            Event::Key(serial, time, code, pressed) => {
                if self.key(code, pressed, time) {
                    return;
                }
                if let Some(q) = &mut self.kwin {
                    if let Some(Event::Modifiers(s, down, latched, locked, group)) =
                        q.before_forward(self.layout.key(code))
                    {
                        wl_proxy_marshal(self.context, 11, s, down, latched, locked, group);
                    }
                }
                wl_proxy_marshal(self.context, 10, serial, time, code, pressed);
            }
            Event::Modifiers(serial, down, latched, locked, group) => {
                self.layout.modifiers(down, latched, locked, group);
                if self.kwin.as_mut().is_some_and(|q| q.defer_mask(event)) {
                    return;
                }
                wl_proxy_marshal(self.context, 11, serial, down, latched, locked, group);
            }
        }
    }

    unsafe fn key(&mut self, code: u32, pressed: u32, time: u32) -> bool {
        if pressed == 0 {
            return self.eaten.remove(&code);
        }
        if self.protected {
            return false;
        }
        let Some((sym, flags)) = self.layout.key(code) else {
            return false;
        };
        if (0xffe1..=0xffee).contains(&sym) {
            return false;
        }
        if sym == 32 && flags == 4 {
            self.disabled = !self.disabled;
            self.editor.reset();
        } else {
            if self.disabled {
                return false;
            }
            let key = Key::from_sym(sym, flags);
            let mut action = self.editor.press(key);
            if action.forward && action.bytes == 0 && action.text.is_empty() {
                // The physical Shift key may already have been released
                // when KWin delivers a queued letter to the application.
                if let (Some(_), Key::Char(c)) = (&self.kwin, key) {
                    action.text.push(c);
                    action.forward = false;
                } else {
                    return false;
                }
            }
            if action.bytes != 0 {
                if let Some(q) = &mut self.kwin {
                    q.replacing(action.bytes, &action.text);
                }
            }
            let Ok(text) = CString::new(action.text) else {
                self.editor.reset();
                return false;
            };
            if self.backspace {
                // Chromium 152 rejects v1 delete_surrounding_text in some
                // fields. Send ordered keysym pairs to this context only.
                for _ in 0..action.count {
                    for kind in [1u32, 0u32] {
                        wl_proxy_marshal(self.context, 8, self.serial, time, 0xff08u32, kind, 0u32);
                    }
                }
            } else if action.bytes != 0 {
                wl_proxy_marshal(self.context, 5, -(action.bytes as i32), action.bytes as u32);
            }
            wl_proxy_marshal(self.context, 1, self.serial, text.as_ptr());
            if action.forward {
                return false;
            }
        }
        self.eaten.insert(code);
        true
    }
}

unsafe fn listen(obj: Obj, state: Obj, handler: Handler) -> i32 {
    if obj.is_null() {
        return -1;
    }
    wl_proxy_add_dispatcher(obj, handler, state, null_mut())
}

// The dispatcher callbacks use the ABI signatures described above.
// libwayland invokes them only during dispatch/roundtrip. No callback
// dispatches recursively. The state is held stable until disconnect.
unsafe extern "C" fn registry(
    state: Obj,
    reg: Obj,
    event: u32,
    _: *const Message,
    a: *const Arg,
) -> i32 {
    let im = &mut *state.cast::<Input>();
    if event == 0
        && im.method.is_null()
        && CStr::from_ptr((*a.add(1)).text) == CStr::from_ptr(METHOD.name)
    {
        im.method = wl_proxy_marshal_constructor_versioned(
            reg,
            0,
            &METHOD,
            1,
            (*a).u,
            METHOD.name,
            1u32,
            null_mut::<c_void>(),
        );
        return listen(im.method, state, activation);
    }
    0
}
unsafe extern "C" fn activation(
    state: Obj,
    _: Obj,
    event: u32,
    _: *const Message,
    a: *const Arg,
) -> i32 {
    let im = &mut *state.cast::<Input>();
    let ctx = (*a).obj;
    if event == 0 {
        im.close();
        im.context = ctx;
        return listen(ctx, state, context);
    }
    if ctx == im.context {
        im.close();
    }
    0
}

unsafe extern "C" fn context(
    state: Obj,
    ctx: Obj,
    event: u32,
    _: *const Message,
    a: *const Arg,
) -> i32 {
    let im = &mut *state.cast::<Input>();
    if ctx != im.context {
        return 0;
    }
    match event {
        0 if !im.protected && !im.disabled => {
            if let Ok(value) = CStr::from_ptr((*a).text).to_str() {
                let cursor = (*a.add(1)).u;
                let anchor = (*a.add(2)).u;
                if let Some(q) = &mut im.kwin {
                    q.update(value, cursor, anchor);
                } else {
                    im.editor.sync(value, cursor, anchor);
                }
            } else {
                im.editor.reset();
                if let Some(q) = &mut im.kwin {
                    q.reset();
                }
            }
        }
        1 => {
            im.editor.reset();
            if let Some(q) = &mut im.kwin {
                q.reset();
            }
        }
        2 => {
            im.protected = !allowed((*a).u, (*a.add(1)).u);
            if im.protected {
                im.editor.reset();
                if let Some(q) = &mut im.kwin {
                    *q = kwin::Queue::default();
                }
            } else if im.keyboard.is_null() {
                im.keyboard = wl_proxy_marshal_constructor_versioned(
                    ctx,
                    9,
                    &wl_keyboard_interface,
                    1,
                    null_mut::<c_void>(),
                );
                return listen(im.keyboard, state, keyboard);
            }
        }
        4 => {
            im.serial = (*a).u;
            if let Some(q) = &mut im.kwin {
                q.commit(&mut im.editor);
            }
        }
        _ => {}
    }
    0
}

unsafe extern "C" fn keyboard(
    state: Obj,
    kb: Obj,
    event: u32,
    _: *const Message,
    a: *const Arg,
) -> i32 {
    let im = &mut *state.cast::<Input>();
    let u = |i| (*a.add(i)).u;
    if event == 0 {
        // The keymap descriptor belongs to the receiving client.
        let fd = (*a.add(1)).fd;
        if fd >= 0 {
            let file = File::from_raw_fd(fd);
            if im.keyboard == kb {
                im.layout.load(&file, u(0), u(2));
            }
        }
        return 0;
    }
    if im.keyboard != kb || im.context.is_null() {
        return 0;
    }
    let event = match event {
        3 => Event::Key(u(0), u(1), u(2), u(3)),
        4 => Event::Modifiers(u(0), u(1), u(2), u(3), u(4)),
        _ => return 0,
    };
    if let Some(q) = &mut im.kwin {
        q.push(event);
        im.drain();
    } else {
        im.deliver(event);
    }
    0
}

pub fn run() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let option = args.next();
    let v2 = option.as_ref().is_some_and(|arg| arg == "--v2");
    let backspace = option.as_ref().is_some_and(|arg| arg == "--backspace");
    let kwin = option.as_ref().is_some_and(|arg| arg == "--kwin");
    let next = args.next();
    let browser = v2 && next.as_ref().is_some_and(|arg| arg == "--chromium");
    if (next.is_some() && !browser) || (option.is_some() && !backspace && !v2 && !kwin) {
        println!("NBoard Wayland {}\n  nboard-wayland [--backspace]   input-method-v1\n  nboard-wayland --kwin          KWin input-method-v1\n  nboard-wayland --v2            input-method-v2 + virtual-keyboard-v1\n  nboard-wayland --v2 --chromium [ARGS]  launch Chromium with local caret support",env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    unsafe {
        let display = wl_display_connect(std::ptr::null());
        if display.is_null() {
            return Err(io::Error::other("Cannot connect to compositor"));
        }
        if v2 {
            let result = v2::run(display, browser.then(|| args.collect()));
            wl_display_disconnect(display);
            return result;
        }
        let mut im = Input::new(backspace);
        if kwin {
            im.kwin = Some(kwin::Queue::default());
        }
        let state = std::ptr::addr_of_mut!(im).cast();
        let reg = wl_proxy_marshal_constructor_versioned(
            display,
            1,
            &wl_registry_interface,
            1,
            null_mut::<c_void>(),
        );
        let result = if listen(reg, state, registry) < 0
            || wl_display_roundtrip(display) < 0
            || im.method.is_null()
        {
            Err(io::Error::other(
                "This compositor does not offer zwp_input_method_v1",
            ))
        } else {
            loop {
                // Qt text-input-v2 can send surrounding_text without
                // commit_state. Finish that batch after dispatch, once
                // any content_type change has also been handled.
                if let Some(q) = &mut im.kwin {
                    q.commit(&mut im.editor);
                }
                if let Some(deadline) = im.drain() {
                    match readable(display, Some(deadline), None) {
                        Ok(Ready::Timeout) => continue,
                        Err(e) => break Err(e),
                        _ => {}
                    }
                }
                if wl_display_dispatch(display) < 0 {
                    break Ok(());
                }
            }
        };
        im.close();
        if !im.method.is_null() {
            wl_proxy_destroy(im.method);
        }
        if !reg.is_null() {
            wl_proxy_destroy(reg);
        }
        wl_display_disconnect(display);
        result
    }
}

#[test]
fn protected_fields_are_excluded() {
    for purpose in [2, 3, 4, 8, 9, 10, 11, 12, 999] {
        assert!(!allowed(0, purpose));
    }
    for hint in [0x40, 0x80, 0xc0, 0x280] {
        assert!(!allowed(hint, 0));
    }
    assert!(allowed(4, 0));
    assert!(allowed(0, 5));
}
