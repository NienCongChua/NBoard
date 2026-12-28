//! Ordering Telex edits in the xterm.js helper textarea of the private
//! Code profile. The textarea receives DEL bytes as *text*, while the
//! terminal interprets them as erases. Its caret is not the shell cursor.
use super::*;

const RETRY: Duration = Duration::from_millis(12);
const QUIET: Duration = Duration::from_millis(78);
const AFTER_SPACE: Duration = Duration::from_millis(20);
const BATCH_LIMIT: Duration = Duration::from_millis(540);
// ATK may lag several keystrokes behind a newly opened terminal. Sending
// before xterm.js sees the marker can merge two different replacements.
// This limits waiting for the marker, independently of the batching limit.
const MARKER_LIMIT: Duration = Duration::from_millis(500);
const ECHO_LIMIT: Duration = Duration::from_millis(800);
const SUBMIT_GUARD: Duration = Duration::from_millis(45);
const NATIVE_GUARD: Duration = Duration::from_millis(260);
// How long Return may wait for the text before it.
const SUBMIT_LIMIT: Duration = Duration::from_millis(1200);
const ERASE: char = '\x7f';

// When a key such as Return beats xterm.js's deferred read, it consumes
// the range recorded by the last composition update. A one-space marker
// then delivers just the first character (often DEL). Keep the unstyled
// range the same length as the entire outgoing edit, including erases.
// Telex output, ASCII and DEL each occupy one UTF-16 code unit per scalar.
fn marker_width(text: &str) -> i32 {
    i32::try_from(text.chars().count().max(1)).unwrap_or(i32::MAX)
}

unsafe fn update_marker(ctx: Ptr, s: &State, width: i32) {
    let old = s.inline.replace(width);
    if old == 0 {
        g_signal_emit_by_name(ctx, cstr!("preedit-start"));
    }
    if old != width {
        g_signal_emit_by_name(ctx, cstr!("preedit-changed"));
    }
}

struct Change {
    field: Field,
    text: String,
    since: Instant,
    last: Instant,
}

// A second composition started during xterm.js's deferred read of the
// first one can repeat a suffix. Keep quick edits together, but still
// show progress for a long run without pauses.
fn batch_delay(age: Duration, idle: Duration, space: bool) -> Duration {
    let quiet = if space { AFTER_SPACE } else { QUIET };
    BATCH_LIMIT
        .saturating_sub(age)
        .min(quiet.saturating_sub(idle))
}

// Only cancel letters still in our queue. DELs that refer to text
// already sent to the terminal must remain in the outgoing stream.
fn append(text: &mut String, key: Key, edit: &nboard::Edit) {
    for _ in 0..edit.remove + usize::from(key == Key::Backspace && edit.forward) {
        if text.is_empty() || text.ends_with(ERASE) {
            text.push(ERASE);
        } else {
            text.pop();
        }
    }
    text.push_str(&edit.text);
    if let Key::Char(ch) = key {
        if edit.forward {
            text.push(ch);
        }
    }
}

struct Echo {
    sent: Instant,
    end: i32,
    suffix: String,
    /// The marker was in the textarea before this text replaced it.
    marked: bool,
}

impl Echo {
    fn new(start: i32, text: &str) -> Self {
        // Bound the amount of terminal text retained and read via ATK.
        let offset = text.char_indices().rev().nth(7).map_or(0, |(i, _)| i);
        Self {
            sent: Instant::now(),
            end: start.saturating_add(i32::try_from(text.chars().count()).unwrap_or(i32::MAX)),
            suffix: text[offset..].to_owned(),
            marked: false,
        }
    }

    // xterm.js empties its textarea once it has sent a composition to the
    // shell. That tells as much as seeing the text there, but only if the
    // marker was seen before: an empty textarea can also be an old report.
    fn taken(&self, age: Duration, caret: i32, selected: bool) -> bool {
        self.marked && age >= SUBMIT_GUARD && caret == 0 && !selected
    }

    // Whether Return can follow now.
    unsafe fn arrived(&self, field: &Field) -> bool {
        let age = self.sent.elapsed();
        self.taken(age, field.caret, field.selected) && field.is_empty()
            || !self.incomplete(age, field.caret, field.selected)
                && self.missing(field) == Some(false)
    }

    fn start(&self, caret: i32, selected: bool) -> Option<i32> {
        if selected || caret < self.end {
            return None;
        }
        Some(caret - self.suffix.chars().count() as i32)
    }

    // An expired timer does not make a short composition safe to submit.
    // If the renderer froze before the last letter, xterm.js can still be
    // one cell short when it processes Return. Only guard this first key:
    // the caller takes the echo and never replays a command automatically.
    fn incomplete(&self, age: Duration, caret: i32, selected: bool) -> bool {
        age < SUBMIT_GUARD || self.start(caret, selected).is_none()
    }

    unsafe fn waiting(&self, field: &Field) -> bool {
        // A terminal can reset its helper textarea on its own. Expiry
        // discards the prediction, never retries a commit or a deletion.
        if self.sent.elapsed() >= ECHO_LIMIT {
            return false;
        }
        self.missing(field) != Some(false)
    }

    // The marker is as long as the text, so the caret alone cannot tell
    // them apart. A frozen renderer may show the marker for any time.
    unsafe fn missing(&self, field: &Field) -> Option<bool> {
        let Some(start) = self.start(field.caret, field.selected) else {
            return Some(true);
        };
        field.read(start, field.caret, |s| s != self.suffix)
    }
}

#[derive(Default)]
pub(crate) struct Terminal {
    echo: Cell<Option<Echo>>,
    pending: RefCell<Option<Change>>,
    timer: Cell<Option<(Instant, u32)>>,
    /// Return and what was typed behind it, as key codes with modifiers.
    held: RefCell<Vec<(u16, u32)>>,
    holding: Cell<Option<Instant>>,
}

impl Terminal {
    // Schedule the next decision, not a poll every few milliseconds.
    // A space can bring the deadline forward. A later deadline is checked
    // by the existing source. GTK dispatches all of these on one thread.
    unsafe fn wake(&self, ctx: Ptr, delay: Duration) {
        extern "C" {
            fn g_source_remove(id: u32) -> i32;
        }
        let due = Instant::now() + delay;
        if self.timer.get().is_some_and(|(old, _)| old <= due) {
            return;
        }
        let ms = delay.as_micros().div_ceil(1000).max(1) as u32;
        let id = g_timeout_add_full(0, ms, tick, g_object_ref(ctx), g_object_unref);
        if let Some((_, old)) = self.timer.replace(Some((due, id))) {
            g_source_remove(old);
        }
    }

    /// Another window or field: these keys were not meant for it.
    pub(crate) fn drop_held(&self) {
        self.holding.set(None);
        self.held.borrow_mut().clear();
    }

    pub(crate) fn cancel(&self, s: &State) {
        self.echo.take();
        if self.pending.take().is_some() {
            s.inline.set(0);
        }
    }

    unsafe fn commit(&self, ctx: Ptr, start: i32, text: String, marked: bool) {
        self.echo.set((!text.is_empty()).then(|| Echo {
            marked,
            ..Echo::new(start, &text)
        }));
        if let Ok(text) = CString::new(text) {
            g_signal_emit_by_name(ctx, cstr!("commit"), text.as_ptr());
        }
    }

    pub(crate) unsafe fn finish(&self, ctx: Ptr, s: &State) {
        let Some(change) = self.pending.take() else {
            return;
        };
        let width = s.inline.replace(0);
        if s.cached.get() == change.field.obj
            && s.widget.get().is_null()
            && ENABLED.load(Relaxed)
            && !sensitive(ctx, nil())
        {
            if let Some(f) = check(change.field.obj).filter(|f| f.code_terminal()) {
                let marked = marked(&f, change.field.caret, width);
                self.commit(ctx, change.field.caret, change.text, marked);
            }
        }
        g_signal_emit_by_name(ctx, cstr!("preedit-changed"));
        g_signal_emit_by_name(ctx, cstr!("preedit-end"));
    }

    // Whether what came before Return has reached the shell, or will by the
    // time Return does: xterm.js then takes all of the marker's range.
    unsafe fn ready(&self, ctx: Ptr, s: &State, field: &Field) -> bool {
        let waiting = self.pending.borrow().as_ref().map(|p| p.field.caret);
        if let Some(start) = waiting {
            if marked(field, start, s.inline.get()) {
                self.finish(ctx, s);
                self.echo.take();
                return true;
            }
            return false;
        }
        let Some(echo) = self.echo.take() else {
            return true;
        };
        let arrived = echo.arrived(field);
        if !arrived {
            self.echo.set(Some(echo));
        }
        arrived
    }

    // Return submits what the shell has by then, so the text before it has to
    // arrive first. The browser only hears of that between two keys: keep
    // Return, and the keys behind it, and press them again a moment later.
    unsafe fn hold(&self, ctx: Ptr, code: u16, state: u32) {
        self.held.borrow_mut().push((code, state));
        self.holding.set(Some(Instant::now()));
        self.look(ctx);
    }

    unsafe fn look(&self, ctx: Ptr) {
        unsafe extern "C" fn look(ctx: Ptr) -> i32 {
            let s = state(ctx);
            if s.busy.replace(true) {
                return 1;
            }
            let again = s.terminal.release(ctx, s);
            s.busy.set(false);
            i32::from(again)
        }
        g_timeout_add_full(0, 4, look, g_object_ref(ctx), g_object_unref);
    }

    // Returns whether Return still has to wait.
    unsafe fn release(&self, ctx: Ptr, s: &State) -> bool {
        let Some(since) = self.holding.get() else {
            return false;
        };
        let field = check(s.cached.get()).filter(|f| f.code_terminal());
        let here = field.is_some() && ENABLED.load(Relaxed) && !sensitive(ctx, nil());
        let mut ready = false;
        if let Some(field) = field.filter(|_| here) {
            ready = self.ready(ctx, s, &field);
            if !ready && since.elapsed() < SUBMIT_LIMIT {
                return true;
            }
        }
        self.holding.set(None);
        let mut keys = self.held.take();
        if !ready {
            // A command cut short must never run.
            self.finish(ctx, s);
            keys.remove(0);
        }
        if here {
            x11::press(&keys);
        }
        false
    }

    /// Whether this key waits behind Return.
    pub(crate) unsafe fn behind(&self, event: Ptr) -> bool {
        let Some((code, state)) = self.holding.get().and_then(|_| hardware(event)) else {
            return false;
        };
        self.held.borrow_mut().push((code, state));
        true
    }
}

// The key as the X server knows it.
unsafe fn hardware(event: Ptr) -> Option<(u16, u32)> {
    if event.is_null() {
        return None;
    }
    if MAJOR.load(Relaxed) == 4 {
        let code = symbol!(
            "gdk_key_event_get_keycode",
            unsafe extern "C" fn(Ptr) -> u32
        )?;
        let state = symbol!(
            "gdk_event_get_modifier_state",
            unsafe extern "C" fn(Ptr) -> u32
        )?;
        return Some((u16::try_from(code(event)).ok()?, state(event)));
    }
    let event = &*event.cast::<Event>();
    Some((event.code, event.state))
}

/// Press keys again in the window of this program that has the focus. Unlike
/// Xlib, xcb does not end the program if that window is gone by then.
mod x11 {
    use super::*;

    extern "C" {
        fn dlopen(name: Str, flags: i32) -> Ptr;
        fn free(data: Ptr);
    }

    struct Server {
        lib: Ptr,
        conn: Ptr,
    }
    #[repr(C)]
    struct Reply {
        kind: u8,
        format: u8,
        serial: u16,
        length: u32,
        value: u32,
    }

    macro_rules! find {
        ($lib:expr, $name:literal, $signature:ty) => {{
            let found = dlsym($lib, cstr!($name));
            if found.is_null() {
                return None;
            }
            std::mem::transmute::<Ptr, $signature>(found)
        }};
    }

    impl Server {
        unsafe fn connect() -> Option<Self> {
            let lib = dlopen(cstr!("libxcb.so.1"), 1);
            if lib.is_null() {
                return None;
            }
            let conn =
                find!(lib, "xcb_connect", unsafe extern "C" fn(Str, Ptr) -> Ptr)(nil(), nil());
            let failed = find!(
                lib,
                "xcb_connection_has_error",
                unsafe extern "C" fn(Ptr) -> i32
            );
            (failed(conn) == 0).then_some(Self { lib, conn })
        }
        unsafe fn focus(&self) -> Option<u32> {
            let ask = find!(
                self.lib,
                "xcb_get_input_focus",
                unsafe extern "C" fn(Ptr) -> u32
            );
            let answer = find!(
                self.lib,
                "xcb_get_input_focus_reply",
                unsafe extern "C" fn(Ptr, u32, Ptr) -> *mut Reply
            );
            let reply = answer(self.conn, ask(self.conn), nil());
            let window = reply.as_ref()?.value;
            free(reply.cast());
            // Neither no window nor any.
            (window > 1).then_some(window)
        }
        /// The process of a window, as it says itself.
        unsafe fn process(&self, window: u32) -> Option<u32> {
            const NAME: &str = "_NET_WM_PID";
            const CARDINAL: u32 = 6;
            let ask = find!(
                self.lib,
                "xcb_intern_atom",
                unsafe extern "C" fn(Ptr, u8, u16, Str) -> u32
            );
            let answer = find!(
                self.lib,
                "xcb_intern_atom_reply",
                unsafe extern "C" fn(Ptr, u32, Ptr) -> *mut Reply
            );
            let asked = ask(self.conn, 1, NAME.len() as u16, NAME.as_ptr().cast());
            let reply = answer(self.conn, asked, nil());
            let atom = reply.as_ref()?.value;
            free(reply.cast());
            let ask = find!(
                self.lib,
                "xcb_get_property",
                unsafe extern "C" fn(Ptr, u8, u32, u32, u32, u32, u32) -> u32
            );
            let answer = find!(
                self.lib,
                "xcb_get_property_reply",
                unsafe extern "C" fn(Ptr, u32, Ptr) -> *mut Reply
            );
            let value = find!(
                self.lib,
                "xcb_get_property_value",
                unsafe extern "C" fn(*mut Reply) -> *const u32
            );
            let asked = ask(self.conn, 0, window, atom, CARDINAL, 0, 1);
            let reply = answer(self.conn, asked, nil());
            let known = reply.as_ref()?.format == 32 && (*reply).length == 1;
            let process = known.then(|| *value(reply));
            free(reply.cast());
            process
        }
        unsafe fn press(&self, keys: &[(u16, u32)]) -> Option<()> {
            let window = self.focus()?;
            if self.process(window) != Some(std::process::id()) {
                return None;
            }
            let send = find!(
                self.lib,
                "xcb_send_event",
                unsafe extern "C" fn(Ptr, u8, u32, u32, *const u8) -> u32
            );
            for (code, state) in keys {
                // KeyPress and KeyRelease, each to who listens for it.
                for (kind, mask) in [(2u8, 1u32), (3, 2)] {
                    let mut event = [0u8; 32];
                    (event[0], event[1]) = (kind, *code as u8);
                    event[12..16].copy_from_slice(&window.to_ne_bytes());
                    event[28..30].copy_from_slice(&(*state as u16).to_ne_bytes());
                    event[30] = 1;
                    send(self.conn, 0, window, mask, event.as_ptr());
                }
            }
            find!(self.lib, "xcb_flush", unsafe extern "C" fn(Ptr) -> i32)(self.conn);
            Some(())
        }
    }

    /// Whether the keys were pressed. GTK calls this on one thread only.
    pub(super) unsafe fn press(keys: &[(u16, u32)]) -> bool {
        thread_local!(static SERVER: Option<Server> = unsafe { Server::connect() });
        SERVER.with(|server| server.as_ref().and_then(|s| s.press(keys)).is_some())
    }
}

// Whether the textarea shows the marker of this width behind `start`.
unsafe fn marked(field: &Field, start: i32, width: i32) -> bool {
    width > 0
        && field.caret >= start.saturating_add(width)
        && field.read(field.caret - width, field.caret, |v| {
            v.len() == width as usize && v.bytes().all(|b| b == b' ')
        }) == Some(true)
}

unsafe extern "C" fn tick(ctx: Ptr) -> i32 {
    let s = state(ctx);
    s.terminal.timer.take();
    let Some((obj, start, since, last, space)) = s.terminal.pending.borrow().as_ref().map(|p| {
        (
            p.field.obj,
            p.field.caret,
            p.since,
            p.last,
            p.text.ends_with(' '),
        )
    }) else {
        return 0;
    };
    // A prior source may be firing for a cancelled composition. Never
    // let it end the new one before its first renderer update.
    let delay = batch_delay(since.elapsed(), last.elapsed(), space);
    if !delay.is_zero() || s.busy.replace(true) {
        s.terminal
            .wake(ctx, if delay.is_zero() { RETRY } else { delay });
        return 0;
    }
    let n = s.inline.get();
    let wait = since.elapsed() < MARKER_LIMIT
        && s.cached.get() == obj
        && s.widget.get().is_null()
        && ENABLED.load(Relaxed)
        && !sensitive(ctx, nil())
        && check(obj).is_some_and(|f| f.code_terminal() && !marked(&f, start, n));
    if wait {
        s.terminal.wake(ctx, RETRY);
    } else {
        s.terminal.finish(ctx, s);
    }
    s.busy.set(false);
    0
}

pub(crate) unsafe fn code_terminal(
    ctx: Ptr,
    s: &State,
    k: Key,
    event: Ptr,
    native: &mut bool,
) -> bool {
    if !code_profile() {
        return false;
    }
    let term = &s.terminal;
    let echo = term.echo.take();
    if !matches!(k, Key::Char(_) | Key::Backspace) {
        let target = s.cached.get();
        if k == Key::Break && !target.is_null() {
            let pending = term
                .pending
                .borrow()
                .as_ref()
                .is_some_and(|p| target == p.field.obj);
            let sent = echo.is_some();
            if pending || sent {
                term.echo.set(echo);
                if let Some(field) = check(target).filter(|f| f.code_terminal()) {
                    if term.ready(ctx, s, &field) {
                        return false;
                    }
                    if let Some((code, state)) = hardware(event) {
                        term.hold(ctx, code, state);
                    }
                    return true;
                }
                term.echo.take();
            }
        }
        term.finish(ctx, s);
        return false;
    }
    let previous = s.cached.get();
    let Some(field) = focused(s).filter(|f| f.code_terminal()) else {
        term.cancel(s);
        return false;
    };
    if previous != field.obj {
        term.cancel(s);
    }
    let edit = s.input.borrow_mut().press(k);
    let width = term.pending.borrow_mut().as_mut().map(|change| {
        append(&mut change.text, k, &edit);
        change.last = Instant::now();
        marker_width(&change.text)
    });
    if let Some(width) = width {
        if k == Key::Char(' ') {
            term.wake(ctx, AFTER_SPACE);
        }
        update_marker(ctx, s, width);
        return true;
    }
    // The textarea can already contain the full edit while xterm.js still
    // has a deferred read pending. A native key then cuts the edit short.
    // Continue via the IM during this interval, without blocking the UI.
    let waiting = previous == field.obj
        && echo.is_some_and(|e| e.sent.elapsed() < NATIVE_GUARD || e.waiting(&field));
    if !event.is_null() && !waiting && edit == nboard::Edit::PASS {
        *native = true;
        return true;
    }
    let mut text = String::new();
    append(&mut text, k, &edit);
    if waiting || edit.remove > 0 {
        // xterm.js schedules its textarea read on keydown. Wait for the
        // temporary marker to reach the renderer before committing.
        let now = Instant::now();
        let width = marker_width(&text);
        term.pending.replace(Some(Change {
            field,
            text,
            since: now,
            last: now,
        }));
        let delay = if k == Key::Char(' ') {
            AFTER_SPACE
        } else {
            QUIET
        };
        term.wake(ctx, delay);
        update_marker(ctx, s, width);
    } else {
        term.commit(ctx, field.caret, text, false);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typing_burst_cannot_defer_the_change_indefinitely() {
        let age = Duration::from_millis(97);
        assert_eq!(batch_delay(age, Duration::ZERO, false), QUIET);
        assert_eq!(batch_delay(age, Duration::ZERO, true), AFTER_SPACE);
        assert!(!batch_delay(age, AFTER_SPACE, false).is_zero());
        assert!(batch_delay(age, AFTER_SPACE, true).is_zero());
        assert!(batch_delay(age, QUIET, false).is_zero());
        assert!(batch_delay(BATCH_LIMIT, Duration::ZERO, false).is_zero());
        assert_eq!(
            batch_delay(BATCH_LIMIT - RETRY, Duration::ZERO, false),
            RETRY
        );
    }

    #[test]
    fn marker_spans_the_whole_terminal_replacement() {
        assert_eq!(marker_width(""), 1);
        assert_eq!(marker_width("\x7fđầu tiếng Việt"), 15);
        assert_eq!(marker_width("\x7f\x7fệt"), 4);
        assert_eq!(marker_width(&"ấ".repeat(350)), 350);
    }

    #[test]
    fn timeout_cannot_submit_a_truncated_command() {
        let echo = Echo::new(12, "Việt");
        for age in [MARKER_LIMIT, Duration::from_millis(577), ECHO_LIMIT] {
            assert!(echo.incomplete(age, 15, false));
            assert!(echo.incomplete(age, 16, true));
            assert!(!echo.incomplete(age, 16, false));
        }
        assert!(echo.incomplete(Duration::ZERO, 16, false));
    }

    #[test]
    fn an_emptied_textarea_has_sent_its_text() {
        let mut echo = Echo::new(0, "\x7f\x7fạn");
        // It may as well be a report from before the text.
        assert!(!echo.taken(ECHO_LIMIT, 0, false));
        echo.marked = true;
        assert!(!echo.taken(Duration::ZERO, 0, false));
        assert!(echo.taken(SUBMIT_GUARD, 0, false));
        assert!(!echo.taken(SUBMIT_GUARD, 2, false));
    }

    #[test]
    fn echo_needs_enough_scalars_and_no_selection() {
        let echo = Echo::new(3, "\x7f\x7fđầu");
        assert_eq!(echo.start(7, false), None);
        assert_eq!(echo.start(8, true), None);
        assert_eq!(echo.start(8, false), Some(3));
        let echo = Echo::new(7, "12345đầu tiếng");
        assert_eq!(echo.suffix, "ầu tiếng");
        assert_eq!(echo.start(echo.end, false), Some(13));
    }

    #[test]
    fn compact_only_the_uncommitted_suffix() {
        let mut session = Session::default();
        session.press(Key::Char('d'));
        let mut queued = String::new();
        for c in "daauf tieengs Vieetj".chars() {
            let k = Key::Char(c);
            append(&mut queued, k, &session.press(k));
        }
        assert_eq!(queued, "\x7fđầu tiếng Việt");
        for _ in 0..3 {
            append(&mut queued, Key::Backspace, &nboard::Edit::PASS);
        }
        assert_eq!(queued, "\x7fđầu tiếng V");
        queued.truncate(1);
        append(&mut queued, Key::Backspace, &nboard::Edit::PASS);
        assert_eq!(queued, "\x7f\x7f");
    }
}
