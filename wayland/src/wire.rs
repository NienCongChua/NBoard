//! Minimal libwayland-client ABI and the v1 adapter. All proxies are
//! owned by one connection on one thread. No global keyboard hook.
use crate::{
    editing::{emptied, Action, Aside, Editor},
    keyboard::Layout,
};
use nboard::compose::Composer;
use nboard::turn::{is_tab, tail, Turn};
use nboard::Key;
use std::ffi::{c_char, c_void, CStr, CString};
use std::fs::File;
use std::io;
use std::os::fd::FromRawFd;
use std::ptr::null_mut;
use std::time::{Duration, Instant};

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
    static wl_callback_interface: Interface;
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

/// Keys the compositor may not have taken. It drops what is sent for a field
/// that lost the focus meanwhile: a key would be missing, and one that is never
/// released stays down, so that the next press of it does nothing.
#[derive(Default)]
struct Way {
    sent: std::collections::VecDeque<(Event, Instant)>,
    lost: Vec<(Event, Instant)>,
}
impl Way {
    /// The compositor has read everything up to the first of these.
    fn arrived(&mut self) {
        self.sent.pop_front();
    }
    fn is_key(event: Event) -> bool {
        matches!(event, Event::Key(..))
    }
    /// The field is gone, with these keys still waiting for it.
    fn leave(&mut self, waiting: impl Iterator<Item = Event>, now: Instant) {
        self.lost.extend(self.sent.drain(..));
        let waiting = waiting.filter(|e| Self::is_key(*e));
        self.lost.extend(waiting.map(|e| (e, now)));
    }
    /// What the next field gets. A release always counts, a press only if the
    /// focus moved on at once. No key stays down: between two fields KWin does
    /// not send keys here, so its release may have passed unseen, and the key
    /// would repeat for ever. A second release does nothing.
    fn again(&mut self, now: Instant) -> Vec<Event> {
        let soon = |t: Instant| now.saturating_duration_since(t) < Duration::from_millis(500);
        let lost = std::mem::take(&mut self.lost).into_iter();
        let mut keys: Vec<_> = lost
            .filter(|(e, t)| matches!(e, Event::Key(_, _, _, 0)) || soon(*t))
            .map(|(e, _)| e)
            .collect();
        for i in 0..keys.len() {
            let Event::Key(serial, time, code, 1) = keys[i] else {
                continue;
            };
            let up = |e: &Event| matches!(e, Event::Key(_, _, c, 0) if *c == code);
            if !keys[i..].iter().any(up) {
                keys.push(Event::Key(serial, time, code, 0));
            }
        }
        keys
    }
}

#[path = "kwin.rs"]
mod kwin;

#[path = "sway.rs"]
mod sway;

#[path = "v2.rs"]
mod v2;

/// How long the first letter in an empty field may take to be reported.
const PROBE: Duration = Duration::from_millis(100);
/// Firefox may have to be asked for it.
const PROBE_ASK: Duration = Duration::from_millis(20);

struct Input {
    display: Obj,
    way: Way,
    /// Answers of the compositor for fields that are gone.
    stale: usize,
    method: Obj,
    context: Obj,
    keyboard: Obj,
    layout: Layout,
    editor: Editor,
    serial: u32,
    protected: bool,
    terminal: bool,
    /// It shows dots instead of its text.
    masked: bool,
    /// Some text was reported in this field.
    reports: bool,
    /// Words went into this field, and it still reports none.
    mute: bool,
    /// The last word that was composed, until a report confirms it.
    word: String,
    moved: bool,
    /// The application has told some text of this field.
    heard: bool,
    /// A text-input-v2 client (Qt), which applies a deletion only together
    /// with text. KWin sends the language for these.
    whole: bool,
    /// Direct edits went wrong here.
    failed: bool,
    composer: Composer,
    composed: bool,
    /// The first letter went straight into an empty field, to see whether the
    /// application reports it until then.
    probe: Option<(char, Instant)>,
    /// When to ask for it.
    probe_ask: Instant,
    probed: bool,
    /// The last words may still be converted by a report until then.
    late: Option<Instant>,
    /// Without any report, convert them from memory at this time.
    blind: Option<Instant>,
    disabled: bool,
    aside: Aside,
    backspace: bool,
    kwin: Option<kwin::Queue>,
    turn: Turn,
    eaten: std::collections::HashSet<u32>,
}

fn allowed(hint: u32, purpose: u32) -> bool {
    hint & 0xc0 == 0 && matches!(purpose, 0 | 1 | 5..=7)
}
/// Terminals, which are numbered differently in the two protocols.
const TERMINAL: u32 = 12;

impl Input {
    fn new(display: Obj, backspace: bool) -> Self {
        Self {
            display,
            way: Way::default(),
            stale: 0,
            method: null_mut(),
            context: null_mut(),
            keyboard: null_mut(),
            layout: Layout::default(),
            editor: Editor::default(),
            serial: 0,
            protected: true,
            terminal: false,
            masked: false,
            reports: false,
            mute: false,
            word: String::new(),
            moved: false,
            heard: false,
            whole: false,
            failed: false,
            composer: Composer::default(),
            composed: false,
            probe: None,
            probe_ask: Instant::now(),
            probed: false,
            late: None,
            blind: None,
            disabled: !nboard::settings::starts_vietnamese(""),
            aside: Aside::default(),
            backspace,
            kwin: None,
            turn: Turn::default(),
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
        self.turn.field();
        self.stale += self.way.sent.len();
        let waiting = self.kwin.iter().flat_map(|q| q.waiting_keys());
        self.way.leave(waiting, Instant::now());
        if let Some(q) = &mut self.kwin {
            *q = kwin::Queue::default();
        }
        self.protected = true;
        self.masked = false;
        self.eaten.clear();
        self.editor.focus();
        self.layout = Layout::default();
    }

    /// Pass on what the field before did not get.
    unsafe fn hand_over(&mut self) {
        let lost = self.way.again(Instant::now());
        if lost.is_empty() || self.kwin.is_none() {
            return;
        }
        // KWin only takes keys while the keyboard is grabbed, and not every
        // version can take it back before the field is left. If this one is for
        // a password, its keys are passed on as they are.
        if self.grab() < 0 {
            return;
        }
        for event in lost {
            self.forward(event);
        }
    }

    unsafe fn grab(&mut self) -> i32 {
        self.keyboard = wl_proxy_marshal_constructor_versioned(
            self.context,
            9,
            &wl_keyboard_interface,
            1,
            null_mut::<c_void>(),
        );
        listen(
            self.keyboard,
            std::ptr::addr_of_mut!(*self).cast(),
            keyboard,
        )
    }

    /// Pass a key on as it is.
    unsafe fn forward(&mut self, event: Event) {
        let Event::Key(serial, time, code, pressed) = event else {
            return;
        };
        wl_proxy_marshal(self.context, 10, serial, time, code, pressed);
        let answer = wl_proxy_marshal_constructor_versioned(
            self.display,
            0,
            &wl_callback_interface,
            1,
            null_mut::<c_void>(),
        );
        if listen(answer, std::ptr::addr_of_mut!(*self).cast(), arrived) >= 0 {
            self.way.sent.push_back((event, Instant::now()));
        }
    }

    unsafe fn deliver(&mut self, event: Event) {
        match event {
            Event::Key(_, time, code, pressed) => {
                if self.key(code, pressed, time) {
                    return;
                }
                if let Some(q) = &mut self.kwin {
                    let mask = q.before_forward(self.layout.key(code));
                    self.tell(mask);
                }
                self.forward(event);
                let mask = self.kwin.as_mut().and_then(|q| q.after_forward());
                self.tell(mask);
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

    unsafe fn tell(&self, mask: Option<Event>) {
        if let Some(Event::Modifiers(s, down, latched, locked, group)) = mask {
            wl_proxy_marshal(self.context, 11, s, down, latched, locked, group);
        }
    }

    /// KWin cannot say that an application does not report its text, and an
    /// edit in there would go wrong. Words are composed as preedit text until
    /// the first report. Only fields that start out empty are concerned.
    fn composing(&self) -> bool {
        self.kwin.is_some() && !self.terminal && !(self.reports && self.composer.idle())
    }
    /// Whether the reports can be used to edit the text. Firefox gives KWin an
    /// old text with a wrong caret.
    fn believe(&mut self, text: &str, cursor: u32) {
        let left = text.get(..cursor as usize).unwrap_or_default();
        // A moved caret makes every application report its text anew.
        if self.failed && !self.moved {
            return;
        }
        let word = self.word.trim_end();
        // After a key like Left the caret is elsewhere.
        let here = left.ends_with(self.word.as_str()) || (self.moved && text.contains(word));
        // A space tells nothing by itself, but GTK does not say which text was
        // there before the first key.
        let news = self.kwin.as_ref().is_some_and(|q| q.news(text));
        let space = !self.failed && !self.word.is_empty() && !left.trim().is_empty() && news;
        if !self.composed || ((!word.is_empty() || space) && here) {
            self.reports |= !text.is_empty();
        }
    }
    /// GTK drops a composed word when the field is left, and KWin cannot tell
    /// in time: the word was gone after a click elsewhere. GTK does report its
    /// text, but an empty field looks the same as one that never will.
    unsafe fn try_letter(&mut self, key: Key) -> bool {
        let Key::Char(c) = key else { return false };
        // Qt keeps such a word by itself.
        if !c.is_ascii_alphabetic()
            || self.kwin.is_none()
            || self.whole
            || self.terminal
            || self.heard
            || self.composed
            || self.probed
            || !self.composer.idle()
        {
            return false;
        }
        self.probed = true;
        self.composed = true;
        // It was typed, not found there: "coffee" needs to know all the keys.
        self.editor.reset();
        self.editor.press(key);
        self.word = c.to_string();
        self.commit(&c.to_string());
        self.probe = Some((c, Instant::now() + PROBE));
        self.probe_ask = Instant::now() + PROBE_ASK;
        if let Some(q) = &mut self.kwin {
            q.probing = true;
        }
        true
    }
    /// Until when the next key has to wait for the first letter. Without an
    /// answer, compose that letter after all.
    unsafe fn probing(&mut self, now: Instant) -> Option<Instant> {
        let (c, until) = self.probe?;
        if !self.reports && now < until {
            if now < self.probe_ask {
                return Some(self.probe_ask);
            }
            self.probe_ask = now + PROBE_ASK;
            self.commit("");
            return Some(self.probe_ask.min(until));
        }
        self.probe = None;
        if self.reports {
            return None;
        }
        for down in [1u32, 0] {
            wl_proxy_marshal(self.context, 10, self.serial, 0u32, 14u32, down);
        }
        self.word.clear();
        self.editor.reset();
        self.composed = false;
        if let Some(q) = &mut self.kwin {
            q.probing = false;
        }
        // Text would overtake the key.
        Some(now + self.kwin.as_mut()?.compose_later(c, now))
    }
    /// An edit was not confirmed. Do not try another one in this field.
    fn distrust(&mut self) {
        self.reports = false;
        self.failed = true;
        self.composed = true;
        self.mute = true;
    }
    unsafe fn compose(&mut self, key: Key) -> bool {
        self.mute |= self.composed && !self.reports;
        let mut step = self.composer.key(key);
        if key == Key::Char(' ') && !self.mute {
            step.commit += &self.composer.take();
            step.show.clear();
        }
        if !step.commit.is_empty() {
            self.composed = true;
            // Every word anew: a report may be right by chance.
            self.reports = false;
            self.word.clone_from(&step.commit);
        }
        self.moved = !step.consumed;
        self.show(&step.show);
        if !step.commit.is_empty() {
            self.commit(&step.commit);
        }
        step.consumed
    }
    unsafe fn commit(&mut self, text: &str) {
        self.turn.send(Instant::now());
        if let Ok(text) = CString::new(text) {
            wl_proxy_marshal(self.context, 1, self.serial, text.as_ptr());
        }
    }
    unsafe fn show(&mut self, text: &str) {
        self.turn.send(Instant::now());
        let end = text.len() as u32;
        if let Ok(text) = CString::new(text) {
            // zwp_text_input_v1.preedit_style.none. A client can still
            // apply its own rendering, independent of this request.
            const STYLE_NONE: u32 = 1;
            wl_proxy_marshal(self.context, 3, 0u32, end, STYLE_NONE);
            wl_proxy_marshal(self.context, 4, end as i32);
            // The second copy stays in the field if it loses the focus.
            wl_proxy_marshal(self.context, 2, self.serial, text.as_ptr(), text.as_ptr());
        }
    }

    unsafe fn replace(&mut self, action: &Action, after: usize, time: u32) -> bool {
        self.turn.send(Instant::now());
        if self.terminal {
            // A terminal hands the text to its program as it is.
            let all = "\x7f".repeat(action.count) + &action.text;
            let Ok(all) = CString::new(all) else {
                return false;
            };
            wl_proxy_marshal(self.context, 1, self.serial, all.as_ptr());
            return true;
        }
        let Ok(text) = CString::new(action.text.as_str()) else {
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
        } else if action.bytes + after != 0 {
            let all = (action.bytes + after) as u32;
            wl_proxy_marshal(self.context, 5, -(action.bytes as i32), all);
        }
        wl_proxy_marshal(self.context, 1, self.serial, text.as_ptr());
        true
    }

    unsafe fn key(&mut self, code: u32, pressed: u32, time: u32) -> bool {
        if pressed == 0 {
            return self.eaten.remove(&code);
        }
        if self.protected || self.masked {
            return false;
        }
        let Some((sym, flags)) = self.layout.key(code) else {
            return false;
        };
        if (0xffe1..=0xffee).contains(&sym) {
            return false;
        }
        if nboard::is_toggle(sym, flags) {
            self.disabled = !self.disabled;
            self.late = None;
            self.blind = None;
            self.editor.reset();
            let rest = self.composer.take();
            if !rest.is_empty() {
                self.show("");
                self.commit(&rest);
            }
            if self.disabled {
                self.aside.clear();
            } else if let Some(action) = self.aside.finish(&mut self.editor) {
                if !self.replace(&action, 0, time) {
                    self.editor.reset();
                }
            } else if self.kwin.is_some() && self.aside.asks() {
                // Firefox reports late, or when text is committed.
                let now = Instant::now();
                self.late = Some(now + Duration::from_millis(1500));
                // Qt always reports, though sometimes later than this. Only
                // Konsole never does.
                let soon = now + self.aside.patience(!self.mute);
                self.blind = (!self.whole || !self.aside.reported()).then_some(soon);
                if !self.terminal {
                    self.commit("");
                }
            }
        } else {
            let key = Key::from_sym(sym, flags);
            self.late = None;
            self.blind = None;
            if self.disabled {
                self.aside.key(key);
                return false;
            }
            if self.turn.key(Instant::now()) {
                self.editor.reset();
                return false;
            }
            if is_tab((sym, flags)) && !self.terminal {
                let known = self.heard && !self.composing();
                let word = known.then(|| tail(self.editor.left()));
                self.turn.leave(word, Instant::now());
            }
            if self.mute && self.reports && matches!(key, Key::Char(_)) {
                // Edit directly only within a word that is already there.
                // The reports may stop at any time in such an application.
                // A mark of its own is no letter, but part of one.
                let part = |c: char| c.is_alphabetic() || ('\u{300}'..='\u{36f}').contains(&c);
                self.reports = self.editor.left().ends_with(part);
            }
            if self.composing() {
                let command = self.composer.vim_command(key);
                if !command && self.try_letter(key) {
                    self.eaten.insert(code);
                    return true;
                }
                if command || !self.compose(key) {
                    // A slow page may not have told anything yet. Of the
                    // applications that never do, only Konsole, a Qt program,
                    // often stays in the same field.
                    if is_tab((sym, flags)) && (self.heard || !self.whole) {
                        self.turn.leave(Some(&self.word), Instant::now());
                    }
                    return false;
                }
                self.eaten.insert(code);
                return true;
            }
            if self.editor.vim_command(key) {
                return false;
            }
            let report = self.kwin.as_ref().and_then(|q| q.report());
            let (mut action, after) = if self.backspace || self.terminal {
                (self.editor.press_backspace_client(key), 0)
            } else {
                let (action, right) = self.editor.press_reported(key, report.as_ref());
                (action, right.len())
            };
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
            if action.bytes + after != 0 {
                if let Some(q) = self.kwin.as_mut().filter(|_| !self.terminal) {
                    if !self.whole && q.erase(&action, after) {
                        let n = action.bytes;
                        wl_proxy_marshal(self.context, 5, -(n as i32), (n + after) as u32);
                        self.eaten.insert(code);
                        return true;
                    }
                    if !self.whole && !action.forward && !action.text.is_empty() {
                        // Nothing to compare with: an edit could go wrong.
                        self.editor.reset();
                        self.distrust();
                        if !self.compose(key) {
                            return false;
                        }
                        self.eaten.insert(code);
                        return true;
                    }
                    q.replacing(action.bytes, after, &action.text);
                }
            }
            if !self.replace(&action, after, time) {
                self.editor.reset();
                return false;
            }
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
/// The compositor has read the key that was sent before this question.
unsafe extern "C" fn arrived(
    state: Obj,
    answer: Obj,
    _: u32,
    _: *const Message,
    _: *const Arg,
) -> i32 {
    let im = &mut *state.cast::<Input>();
    wl_proxy_destroy(answer);
    if im.stale > 0 {
        im.stale -= 1;
    } else {
        im.way.arrived();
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
        im.aside.clear();
        (im.late, im.blind, im.probe) = (None, None, None);
        im.probed = false;
        im.composer.forget();
        (im.reports, im.mute, im.composed) = (false, false, false);
        im.word.clear();
        (im.failed, im.whole, im.heard) = (false, false, false);
        im.context = ctx;
        let result = listen(ctx, state, context);
        im.hand_over();
        return result;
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
        // A terminal reports an empty text, whatever it shows.
        0 if !im.protected && !im.terminal => {
            if let Ok(value) = CStr::from_ptr((*a).text).to_str() {
                let cursor = (*a.add(1)).u;
                let anchor = (*a.add(2)).u;
                if !value.is_empty() {
                    im.masked = nboard::masked(value);
                }
                if im.masked {
                    let rest = im.composer.take();
                    if !rest.is_empty() {
                        im.show("");
                        im.commit(&rest);
                    }
                    im.aside.clear();
                    im.editor.reset();
                    if let Some(q) = &mut im.kwin {
                        q.reset();
                    }
                    return 0;
                }
                im.believe(value, cursor);
                im.heard |= !value.is_empty();
                im.turn.hear(value, Instant::now());
                if im.late.is_some_and(|t| Instant::now() < t) {
                    im.aside.hear(value, cursor, anchor);
                    if let Some(action) = im.aside.finish(&mut im.editor) {
                        im.late = None;
                        im.blind = None;
                        im.replace(&action, 0, 0);
                        return 0;
                    }
                }
                if im.disabled {
                    im.aside.hear(value, cursor, anchor);
                } else if let Some(q) = &mut im.kwin {
                    q.update(value, cursor, anchor);
                } else {
                    im.editor.sync(value, cursor, anchor);
                }
            } else {
                im.aside.clear();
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
            im.terminal = (*a.add(1)).u == TERMINAL;
            im.protected = !allowed((*a).u, if im.terminal { 0 } else { (*a.add(1)).u });
            if im.protected {
                im.editor.reset();
                if let Some(q) = &mut im.kwin {
                    *q = kwin::Queue::default();
                }
            } else if im.keyboard.is_null() {
                return im.grab();
            }
        }
        5 => im.whole = true,
        4 => {
            im.serial = (*a).u;
            im.turn.answer(Instant::now());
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
    if let Event::Key(_, time, _, 1) = event {
        im.turn.stamp(time, Instant::now());
    }
    if let Some(q) = &mut im.kwin {
        q.push(event);
        let mask = q.released();
        im.tell(mask);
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
        println!("NBoard Wayland {}\n  nboard-wayland                 the protocol of this compositor\n  nboard-wayland --backspace     input-method-v1\n  nboard-wayland --kwin          KWin input-method-v1\n  nboard-wayland --v2            input-method-v2 + virtual-keyboard-v1\n  nboard-wayland --v2 --chromium [ARGS]  launch Chromium with local caret support",env!("CARGO_PKG_VERSION"));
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
        let mut im = Input::new(display, backspace);
        if kwin {
            im.kwin = Some(kwin::Queue::default());
        }
        let mut other = false;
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
            // Sway and its relatives have the newer protocol only.
            other = option.is_none();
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
        let result = if other {
            v2::run(display, None)
        } else {
            result
        };
        wl_display_disconnect(display);
        result
    }
}

#[test]
fn keys_for_a_field_that_is_gone_go_to_the_next() {
    let key = |code, down| Event::Key(0, 0, code, down);
    let codes = |way: &mut Way, now| {
        let list = way.again(now).into_iter();
        list.map(|e| match e {
            Event::Key(_, _, code, down) => (code, down),
            Event::Modifiers(..) => unreachable!(),
        })
        .collect::<Vec<_>>()
    };
    let now = Instant::now();
    let mut way = Way::default();
    way.sent.extend([(key(15, 1), now), (key(15, 0), now)]);
    way.sent.push_back((key(50, 1), now));
    way.arrived();
    let mask = Event::Modifiers(0, 1, 0, 0, 0);
    way.leave([mask, key(50, 0), key(30, 1)].into_iter(), now);
    let soon = now + Duration::from_millis(100);
    let all = [(15, 0), (50, 1), (50, 0), (30, 1), (30, 0)];
    assert_eq!(codes(&mut way, soon), all);
    assert!(codes(&mut way, soon).is_empty());
    way.leave([key(30, 1), key(30, 0)].into_iter(), now);
    assert_eq!(codes(&mut way, now + Duration::from_secs(2)), [(30, 0)]);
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
