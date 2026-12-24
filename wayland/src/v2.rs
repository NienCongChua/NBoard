//! input-method-v2 for text-input-v3 clients. Only a focused, enabled
//! text field can own a grab. Return unhandled events through the same
//! seat's virtual keyboard, never to another display or through uinput.
use super::*;
use crate::browser::{Browser, Reply};
use std::collections::VecDeque;
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant};

extern "C" {
    static wl_seat_interface: Interface;
}

macro_rules! interface {
    ($name:literal, [$($req:expr),* $(,)?], [$($evt:expr),* $(,)?]) => {{
        static METHODS: &[Message] = &[$($req),*];
        static EVENTS: &[Message] = &[$($evt),*];
        Interface {
            name: name!($name), version: 1,
            requests: METHODS.len() as i32, methods: METHODS.as_ptr(),
            count: EVENTS.len() as i32, events: EVENTS.as_ptr(),
        }
    }};
}

static GRAB: Interface = interface!(
    "zwp_input_method_keyboard_grab_v2",
    [msg!("release", "")],
    [
        msg!("keymap", "uhu"),
        msg!("key", "uuuu"),
        msg!("modifiers", "uuuuu"),
        msg!("repeat_info", "ii")
    ]
);
static GRAB_ID: [Option<&Interface>; 1] = [Some(&GRAB)];
static IM: Interface = interface!(
    "zwp_input_method_v2",
    [
        msg!("commit_string", "s"),
        msg!("set_preedit_string", "sii"),
        msg!("delete_surrounding_text", "uu"),
        msg!("commit", "u"),
        msg!("get_input_popup_surface", "no"),
        msg!("grab_keyboard", "n", GRAB_ID),
        msg!("destroy", "")
    ],
    [
        msg!("activate", ""),
        msg!("deactivate", ""),
        msg!("surrounding_text", "suu"),
        msg!("text_change_cause", "u"),
        msg!("content_type", "uu"),
        msg!("done", ""),
        msg!("unavailable", "")
    ]
);
static VK: Interface = interface!(
    "zwp_virtual_keyboard_v1",
    [
        msg!("keymap", "uhu"),
        msg!("key", "uuu"),
        msg!("modifiers", "uuuu"),
        msg!("destroy", "")
    ],
    []
);
static SEAT_IM: [Option<&Interface>; 2] = [Some(unsafe { &wl_seat_interface }), Some(&IM)];
static SEAT_VK: [Option<&Interface>; 2] = [Some(unsafe { &wl_seat_interface }), Some(&VK)];
static IM_MANAGER: Interface = interface!(
    "zwp_input_method_manager_v2",
    [msg!("get_input_method", "on", SEAT_IM), msg!("destroy", "")],
    []
);
static VK_MANAGER: Interface = interface!(
    "zwp_virtual_keyboard_manager_v1",
    [msg!("create_virtual_keyboard", "on", SEAT_VK)],
    []
);

// Changes are a transaction. In particular, a surrounding_text event may
// precede content_type in the same group. Do not feed it to the composer
// until done confirms the focus and privacy flags for this group.
#[derive(Default)]
struct Update {
    activation: Option<bool>,
    allowed: Option<bool>,
    text: Option<(String, u32, u32)>,
    external: bool,
}

#[derive(Default)]
struct Field {
    active: bool,
    allowed: bool,
    surrounding: bool,
    selecting: bool,
    activated: Option<Instant>,
    last_key: Option<Instant>,
    refreshing: bool,
    skip_refresh: bool,
    disabled: bool,
    serial: u32,
    waiting: Option<Instant>,
    probe: Option<u64>,
    editor: Editor,
    pending: Update,
}
impl Field {
    fn done(&mut self) -> bool {
        self.serial = self.serial.wrapping_add(1);
        let change = std::mem::take(&mut self.pending);
        if let Some(active) = change.activation {
            self.active = active;
            self.allowed = false;
            self.surrounding = false;
            self.selecting = false;
            self.last_key = None;
            self.activated = active.then(Instant::now);
            self.refreshing = false;
            self.skip_refresh = false;
            self.waiting = None;
            self.probe = None;
            self.editor.reset();
        }
        if let Some(allowed) = change.allowed {
            self.allowed = allowed;
        }
        let listen = self.active && self.allowed;
        if !listen || self.disabled {
            self.editor.reset();
            self.refreshing = false;
            self.waiting = None;
            self.probe = None;
        } else if !self.surrounding && change.text.is_none() {
            // Chromium may acknowledge a commit with only content_type
            // and done. Use that new serial for the next conversion.
            if self.probe.is_none() {
                self.waiting = None;
            }
        } else if let Some((text, cursor, anchor)) = change.text {
            if self.probe.take().is_some() {
                self.waiting = None;
            }
            self.surrounding = true;
            if self.waiting.is_some()
                && !self.refreshing
                && !change.external
                && !self.editor.confirmed(&text, cursor, anchor)
            {
                // Replacement may echo the deletion before the insertion.
                return listen;
            }
            self.waiting = None;
            if self.refreshing {
                self.last_key = Some(Instant::now());
                self.refreshing = false;
            }
            self.editor.sync(&text, cursor, anchor);
        }
        listen
    }
}

enum Event {
    Key(u32, u32, u32),
    Modifiers(u32, u32, u32, u32),
}

struct Client {
    browser: Option<Browser>,
    seat_name: Option<u32>,
    seat: Obj,
    manager: Obj,
    vk_manager: Obj,
    method: Obj,
    grab: Obj,
    virtual_kb: Obj,
    layout: Layout,
    field: Field,
    queue: VecDeque<Event>,
    eaten: std::collections::HashSet<u32>,
    held: std::collections::HashSet<u32>,
    error: Option<&'static str>,
}

unsafe fn bind(reg: Obj, id: u32, kind: &'static Interface) -> Obj {
    wl_proxy_marshal_constructor_versioned(
        reg,
        0,
        kind,
        1,
        id,
        kind.name,
        1u32,
        null_mut::<c_void>(),
    )
}
unsafe extern "C" fn seat_event(_: Obj, _: Obj, _: u32, _: *const Message, _: *const Arg) -> i32 {
    0
}
unsafe extern "C" fn registry(
    data: Obj,
    reg: Obj,
    event: u32,
    _: *const Message,
    a: *const Arg,
) -> i32 {
    let c = &mut *data.cast::<Client>();
    let id = (*a).u;
    if event != 0 {
        if c.seat_name == Some(id) {
            c.error = Some("Wayland seat removed");
        }
        return 0;
    }
    let name = CStr::from_ptr((*a.add(1)).text);
    if name == CStr::from_ptr(IM_MANAGER.name) && c.manager.is_null() {
        c.manager = bind(reg, id, &IM_MANAGER);
    } else if name == CStr::from_ptr(VK_MANAGER.name) && c.vk_manager.is_null() {
        c.vk_manager = bind(reg, id, &VK_MANAGER);
    } else if name == CStr::from_ptr(wl_seat_interface.name) && c.seat.is_null() {
        c.seat_name = Some(id);
        c.seat = bind(reg, id, &wl_seat_interface);
        return listen(c.seat, data, seat_event);
    }
    0
}

impl Client {
    fn new() -> Self {
        Self {
            browser: None,
            seat_name: None,
            seat: null_mut(),
            manager: null_mut(),
            vk_manager: null_mut(),
            method: null_mut(),
            grab: null_mut(),
            virtual_kb: null_mut(),
            layout: Layout::default(),
            field: Field::default(),
            queue: VecDeque::new(),
            eaten: Default::default(),
            held: Default::default(),
            error: None,
        }
    }
    unsafe fn release(&mut self) {
        if !self.grab.is_null() {
            wl_proxy_marshal(self.grab, 0);
            wl_proxy_destroy(self.grab);
            self.grab = null_mut();
        }
        self.eaten.clear();
        self.queue.clear();
        // Removing and recreating the virtual device can trigger a new
        // wl_keyboard.leave/enter pair on Sway, making Chromium reactivate
        // its text input in a loop. Keep the idle output device only.
        // A pressed key must not remain down while another widget has focus.
        if !self.held.is_empty() {
            self.drop_keyboard();
        }
        self.layout.modifiers(0, 0, 0, 0);
    }
    unsafe fn drop_keyboard(&mut self) {
        self.held.clear();
        if !self.virtual_kb.is_null() {
            wl_proxy_marshal(self.virtual_kb, 3);
            wl_proxy_destroy(self.virtual_kb);
            self.virtual_kb = null_mut();
        }
    }

    unsafe fn forward(&mut self, time: u32, code: u32, down: u32) {
        if down == 0 {
            self.held.remove(&code);
        } else {
            self.held.insert(code);
        }
        wl_proxy_marshal(self.virtual_kb, 1, time, code, down);
    }

    unsafe fn drain(&mut self) {
        while !self.queue.is_empty() && self.error.is_none() {
            if let Some(deadline) = self.field.waiting {
                if Instant::now() < deadline && self.queue.len() < 512 {
                    return;
                }
                // Do not replace text relative to an unconfirmed caret.
                if self.field.probe.take().is_some() {
                    // Resume this key once even if its entire wait exceeded
                    // the pause threshold. Never retry it in a loop.
                    self.field.last_key = Some(Instant::now());
                }
                if self.field.refreshing {
                    self.field.skip_refresh = true;
                    self.field.refreshing = false;
                } else if self.field.surrounding {
                    self.field.editor.reset();
                }
                self.field.waiting = None;
            }
            match self.queue.pop_front() {
                Some(Event::Key(time, code, down)) => self.dispatch_key(time, code, down),
                Some(Event::Modifiers(d, l, k, g)) => {
                    self.layout.modifiers(d, l, k, g);
                    if !self.virtual_kb.is_null() {
                        wl_proxy_marshal(self.virtual_kb, 2, d, l, k, g);
                    }
                }
                None => return,
            }
        }
    }

    unsafe fn dispatch_key(&mut self, time: u32, code: u32, down: u32) {
        let vk = self.virtual_kb;
        if vk.is_null() {
            self.error = Some("No active Wayland keyboard map");
            return;
        }
        if down == 0 {
            if !self.eaten.remove(&code) {
                self.forward(time, code, down);
            }
            return;
        }
        if let Some((sym, flags)) = self.layout.key(code) {
            if sym == 32 && flags == 4 {
                self.field.disabled = !self.field.disabled;
                self.field.editor.reset();
                self.eaten.insert(code);
                return;
            }
            if !self.field.disabled && !(0xffe1..=0xffee).contains(&sym) {
                let key = Key::from_sym(sym, flags);
                let initial_delete = key == Key::Backspace && self.field.last_key.is_none();
                // A new browser activation can precede the corresponding ATK
                // caret by several frames. Query after those updates, not while
                // an older prefix could cause us to delete the wrong letters.
                if initial_delete && self.browser.is_some() && !self.field.surrounding {
                    if let Some(at) = self.field.activated.take() {
                        let until = at + Duration::from_millis(75);
                        if Instant::now() < until {
                            self.queue.push_front(Event::Key(time, code, down));
                            self.field.waiting = Some(until);
                            return;
                        }
                    }
                }
                let paused = self
                    .field
                    .last_key
                    .replace(Instant::now())
                    .map_or(true, |t| t.elapsed() >= Duration::from_millis(120));
                if paused
                    && !self.field.surrounding
                    && !self.field.selecting
                    && matches!(key, Key::Char(_) | Key::Backspace)
                {
                    if let Some(id) = self.browser.as_mut().and_then(Browser::request) {
                        self.queue.push_front(Event::Key(time, code, down));
                        self.field.probe = Some(id);
                        // During browser startup an activation can fall between
                        // Space and Backspace before the renderer is responsive.
                        let ms = if initial_delete { 45 } else { 30 };
                        self.field.waiting = Some(Instant::now() + Duration::from_millis(ms));
                        return;
                    }
                }
                if paused
                    && self.field.surrounding
                    && !self.field.selecting
                    && !self.field.skip_refresh
                    && matches!(key, Key::Char(_))
                {
                    // Some GTK clients publish a cursor after key events
                    // but not after clicks. An empty commit asks for fresh
                    // context. Even a plain consonant may move a tone
                    // or complete a horn pair in the old word.
                    self.queue.push_front(Event::Key(time, code, down));
                    self.field.refreshing = true;
                    self.field.waiting = Some(Instant::now() + Duration::from_millis(35));
                    wl_proxy_marshal(self.method, 0, name!(""));
                    wl_proxy_marshal(self.method, 3, self.field.serial);
                    return;
                }
                // GTK 3 can announce both ends of a selection as two
                // collapsed cursors. Preserve the intent of Ctrl+A and
                // Shift+navigation until the next non-modifier key.
                if self.field.selecting {
                    self.field.editor.press(Key::Select);
                }
                self.field.selecting = key == Key::Select;
                let action = self.field.editor.press(key);
                // GTK can process input-method commits before physical
                // key events. Serialize both streams against its echoes.
                if self.field.surrounding && matches!(key, Key::Char(_) | Key::Backspace) {
                    self.field.waiting = Some(Instant::now() + Duration::from_millis(100));
                }
                if action.bytes != 0 || !action.text.is_empty() {
                    let Ok(text) = CString::new(action.text) else {
                        self.field.editor.reset();
                        self.forward(time, code, down);
                        return;
                    };
                    if action.bytes != 0 && !self.field.surrounding {
                        // A client that omits surrounding_text may ignore
                        // byte deletions. Only use the physical Backspace
                        // when this layout really maps it to BackSpace.
                        const BACKSPACE: u32 = 14;
                        if !matches!(self.layout.key(BACKSPACE), Some((0xff08, 0 | 1))) {
                            self.field.editor.reset();
                            self.forward(time, code, down);
                            return;
                        }
                        for _ in 0..action.count {
                            wl_proxy_marshal(vk, 1, time, BACKSPACE, 1u32);
                            wl_proxy_marshal(vk, 1, time, BACKSPACE, 0u32);
                        }
                    } else if action.bytes != 0 {
                        wl_proxy_marshal(self.method, 2, action.bytes as u32, 0u32);
                    }
                    if !text.as_bytes().is_empty() {
                        wl_proxy_marshal(self.method, 0, text.as_ptr());
                    }
                    wl_proxy_marshal(self.method, 3, self.field.serial);
                    if !self.field.surrounding && !action.forward {
                        self.field.waiting = Some(Instant::now() + Duration::from_millis(35));
                    }
                }
                if !action.forward {
                    self.eaten.insert(code);
                    return;
                }
            }
        }
        self.forward(time, code, down);
    }
}

unsafe extern "C" fn method(
    data: Obj,
    im: Obj,
    event: u32,
    _: *const Message,
    a: *const Arg,
) -> i32 {
    let c = &mut *data.cast::<Client>();
    let next = &mut c.field.pending;
    match event {
        0 | 1 => {
            *next = Update {
                activation: Some(event == 0),
                ..Update::default()
            }
        }
        2 => {
            let bytes = CStr::from_ptr((*a).text).to_bytes();
            if bytes.len() <= 4000 && next.allowed != Some(false) && !c.field.disabled {
                next.text = std::str::from_utf8(bytes)
                    .ok()
                    .map(|s| (s.to_owned(), (*a.add(1)).u, (*a.add(2)).u));
            }
        }
        3 => next.external = (*a).u != 0,
        4 => next.allowed = Some(allowed((*a).u, (*a.add(1)).u)),
        5 => {
            if next.activation.is_some() {
                c.queue.clear();
            }
            if !c.field.done() {
                c.release();
            } else if c.grab.is_null() {
                if let Some(browser) = &mut c.browser {
                    browser.activate();
                }
                c.grab =
                    wl_proxy_marshal_constructor_versioned(im, 5, &GRAB, 1, null_mut::<c_void>());
                return listen(c.grab, data, keyboard);
            }
        }
        6 => {
            c.release();
            c.error = Some("Wayland input method unavailable on this seat");
        }
        _ => {}
    }
    0
}

unsafe extern "C" fn keyboard(
    data: Obj,
    kb: Obj,
    event: u32,
    _: *const Message,
    a: *const Arg,
) -> i32 {
    let c = &mut *data.cast::<Client>();
    let u = |i| (*a.add(i)).u;
    if event == 0 {
        let fd = (*a.add(1)).fd;
        if fd < 0 {
            return -1;
        }
        let file = File::from_raw_fd(fd);
        if kb != c.grab {
            return 0;
        }
        let Some(changed) = c.layout.load(&file, u(0), u(2)) else {
            c.error = Some("Unsupported Wayland keyboard map");
            return 0;
        };
        let fresh = c.virtual_kb.is_null();
        if fresh {
            c.virtual_kb = wl_proxy_marshal_constructor_versioned(
                c.vk_manager,
                0,
                &VK,
                1,
                c.seat,
                null_mut::<c_void>(),
            );
            if c.virtual_kb.is_null() {
                return -1;
            }
        }
        if fresh || changed {
            wl_proxy_marshal(c.virtual_kb, 0, u(0), file.as_raw_fd(), u(2));
        }
    } else if kb == c.grab && c.error.is_none() {
        match event {
            1 => c.queue.push_back(Event::Key(u(1), u(2), u(3))),
            2 => c.queue.push_back(Event::Modifiers(u(1), u(2), u(3), u(4))),
            _ => {}
        }
        c.drain();
    }
    0
}

pub(super) unsafe fn run(display: Obj, app: Option<Vec<std::ffi::OsString>>) -> io::Result<()> {
    let mut client = Client::new();
    // Keep the allocation stable and do not hold Rust references into
    // the state while dispatching callbacks through libwayland.
    let c = std::ptr::addr_of_mut!(client);
    let data = c.cast();
    let reg = wl_proxy_marshal_constructor_versioned(
        display,
        1,
        &wl_registry_interface,
        1,
        null_mut::<c_void>(),
    );
    let result = (|| {
        if listen(reg, data, registry) < 0 || wl_display_roundtrip(display) < 0 {
            return Err(io::Error::other("Cannot query Wayland globals"));
        }
        if (*c).manager.is_null() || (*c).seat.is_null() || (*c).vk_manager.is_null() {
            return Err(io::Error::other(
                "Need input-method-v2, virtual-keyboard-v1 and wl_seat",
            ));
        }
        (*c).method = wl_proxy_marshal_constructor_versioned(
            (*c).manager,
            0,
            &IM,
            1,
            (*c).seat,
            null_mut::<c_void>(),
        );
        if listen((*c).method, data, method) < 0 {
            return Err(io::Error::other("Cannot create Wayland input method"));
        }
        if let Some(args) = app {
            // Check for a conflicting method before launching any application.
            if wl_display_roundtrip(display) < 0 || (*c).error.is_some() {
                return Err(io::Error::other(
                    "Wayland input method unavailable on this seat",
                ));
            }
            (*c).browser = Some(Browser::open(args)?);
        }
        while (*c).error.is_none() {
            (*c).drain();
            let deadline = (*c).field.waiting.filter(|_| !(*c).queue.is_empty());
            let browser = (*c).browser.as_ref().map(Browser::fd);
            if deadline.is_some() || browser.is_some() {
                match readable(display, deadline, browser)? {
                    Ready::Compositor => {}
                    Ready::Timeout => continue,
                    Ready::Browser => {
                        let Some(browser) = (*c).browser.as_mut() else {
                            continue;
                        };
                        let field = &mut (*c).field;
                        match browser.reply(field.probe) {
                            Reply::Ignore => {}
                            Reply::Closed => break,
                            Reply::Context(prefix) => {
                                field.probe = None;
                                field.waiting = None;
                                field.last_key = Some(Instant::now());
                                if let Some(text) = prefix {
                                    field.editor.refresh_prefix(&text);
                                }
                            }
                        }
                        continue;
                    }
                }
            }
            if wl_display_dispatch(display) < 0 {
                break;
            }
        }
        (*c).error.map_or(Ok(()), |s| Err(io::Error::other(s)))
    })();
    let c = &mut client;
    c.release();
    c.drop_keyboard();
    for proxy in [c.method, c.manager, c.vk_manager, c.seat, reg] {
        if !proxy.is_null() {
            wl_proxy_destroy(proxy);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn activation(text: &str, permitted: bool) -> Update {
        let end = text.len() as u32;
        Update {
            activation: Some(true),
            allowed: Some(permitted),
            text: Some((text.to_owned(), end, end)),
            ..Update::default()
        }
    }

    #[test]
    fn privacy_is_applied_before_surrounding_text() {
        let mut field = Field {
            pending: activation("dầu", false),
            ..Field::default()
        };
        assert!(!field.done());
        assert!(field.editor.press(Key::Char('d')).forward);
        field.pending = activation("dầu", true);
        assert!(field.done());
        assert_eq!(field.editor.press(Key::Char('d')).text, "đầu");
        field.waiting = Some(Instant::now());
        field.pending.activation = Some(false);
        assert!(!field.done());
        assert!(field.waiting.is_none());
        field.pending.activation = Some(true);
        assert!(!field.done()); // No purpose information in the new field.
        assert_eq!(field.serial, 4);
        assert!(field.editor.press(Key::Char('s')).forward);
    }

    #[test]
    fn deletion_echo_is_not_the_replacement() {
        let mut field = Field {
            pending: activation("🙂 dầu", true),
            ..Field::default()
        };
        assert!(field.done());
        let edit = field.editor.press(Key::Char('d'));
        assert_eq!((edit.bytes, edit.text.as_str()), (5, "đầu"));
        field.waiting = Some(Instant::now() + Duration::from_millis(100));
        field.pending.text = Some(("🙂 ".into(), 5, 5));
        assert!(field.done());
        assert!(field.waiting.is_some());
        field.pending.text = Some(("🙂 đầu".into(), 11, 11));
        assert!(field.done());
        assert!(field.waiting.is_none());
        assert_eq!(field.editor.press(Key::Char('s')).text, "ấu");
    }

    #[test]
    fn done_without_text_advances_the_serial() {
        let mut field = Field {
            serial: u32::MAX,
            ..Field::default()
        };
        field.pending.activation = Some(true);
        field.pending.allowed = Some(true);
        assert!(field.done());
        assert_eq!(field.serial, 0);
        field.waiting = Some(Instant::now());
        assert!(field.done());
        assert_eq!(field.serial, 1);
        assert!(field.waiting.is_none());
    }
}
