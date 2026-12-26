//! WebKitGTK 6 has neither GTK 3's mutable key events nor support for
//! GtkIMContext::delete-surrounding. A normal commit also queues behind
//! native key events, while editing commands go directly to the web process.
//! Keep the entire edit, including ordinary letters, on that same path.
use super::*;
use std::time::{Duration, Instant};

mod pointer;

const NATIVE_GAP: Duration = Duration::from_millis(12);
const BURST: Duration = Duration::from_millis(100);
// A busy renderer can acknowledge an actual newline well after the
// typing burst. This only extends the exact suffix check, never prediction.
const NEWLINE_WINDOW: Duration = Duration::from_millis(400);

#[derive(Default)]
pub(super) struct Commands {
    native: Cell<Option<Instant>>,
    last_key: Cell<Option<u32>>,
    line: Cell<Option<Box<Newline>>>,
    scheduled: Cell<bool>,
    pointer: pointer::Pointer,
}

impl Commands {
    pub(super) unsafe fn client(&self, ctx: Ptr, old: Ptr, widget: Ptr) {
        self.pointer.detach(old);
        if MAJOR.load(Relaxed) == 4 && is_widget(widget, cstr!("WebKitWebView")) {
            self.pointer.attach(ctx, widget);
        }
    }

    pub(super) fn clear(&self) {
        self.pointer.cancel();
        self.last_key.set(None);
        self.native.set(None);
        self.line.set(None);
    }

    // Ctrl+Space is handled locally. It neither starts nor cancels
    // the wait for a Tab or other native action already in flight.
    pub(super) fn toggle(&self) {
        self.line.set(None);
    }

    // GTK3 web views (including Firefox) and WebKitGTK 6 both deliver
    // the original event time even when their UI thread was stalled.
    pub(super) unsafe fn event_gap(&self, event: Ptr) -> Duration {
        let stamp = if event.is_null() {
            0
        } else {
            symbol!("gdk_event_get_time", unsafe extern "C" fn(Ptr) -> u32)
                .map_or(0, |get| get(event))
        };
        interval(&self.last_key, stamp)
    }

    fn native(&self) {
        self.native.set(Some(Instant::now()));
        self.line.set(None);
    }
}

pub(super) fn same_burst(last: Option<Instant>, now: Instant, gap: Duration) -> bool {
    last.is_some_and(|t| now.duration_since(t).min(gap) < BURST)
}

// GTK can deliver consecutive events far apart if the UI thread
// stalls. Use the original GDK timestamps as well as delivery time.
// Zero is GDK_CURRENT_TIME and the millisecond counter wraps.
fn interval(last_key: &Cell<Option<u32>>, stamp: u32) -> Duration {
    let stamp = (stamp != 0).then_some(stamp);
    last_key
        .replace(stamp)
        .zip(stamp)
        .map_or(Duration::MAX, |(prev, now)| {
            Duration::from_millis(now.wrapping_sub(prev).into())
        })
}

struct View {
    widget: Ptr,
    execute: unsafe extern "C" fn(Ptr, Str),
    insert: unsafe extern "C" fn(Ptr, Str, Str),
}

impl View {
    unsafe fn open(widget: Ptr) -> Option<Self> {
        Some(Self {
            widget,
            execute: symbol!(
                "webkit_web_view_execute_editing_command",
                unsafe extern "C" fn(Ptr, Str)
            )?,
            insert: symbol!(
                "webkit_web_view_execute_editing_command_with_argument",
                unsafe extern "C" fn(Ptr, Str, Str)
            )?,
        })
    }

    unsafe fn replace(&self, remove: usize, text: &str) {
        let Ok(text) = CString::new(text) else { return };
        for _ in 0..remove {
            (self.execute)(self.widget, cstr!("DeleteBackward"));
        }
        if !text.as_bytes().is_empty() {
            (self.insert)(self.widget, cstr!("InsertText"), text.as_ptr());
        }
    }
}

fn motion(key: Key, sym: u32, flags: u32) -> Option<Str> {
    let modifiers = flags & 0x1c00_00cd;
    Some(match (key, sym, modifiers) {
        (Key::Left, _, 0) => cstr!("MoveLeft"),
        (Key::Right, _, 0) => cstr!("MoveRight"),
        (Key::Home, _, 0) => cstr!("MoveToBeginningOfLine"),
        (Key::End, _, 0) => cstr!("MoveToEndOfLine"),
        (Key::Delete, _, 0) => cstr!("DeleteForward"),
        (Key::Select, 65 | 97, 4) => cstr!("SelectAll"),
        (Key::Select, 0xff51 | 0xff96, 1) => cstr!("MoveLeftAndModifySelection"),
        (Key::Select, 0xff53 | 0xff98, 1) => cstr!("MoveRightAndModifySelection"),
        _ => return None,
    })
}

pub(super) unsafe fn press(
    ctx: Ptr,
    s: &State,
    event: Ptr,
    sym: u32,
    flags: u32,
    enabled: bool,
) -> bool {
    let Some(view) = View::open(s.widget.get()) else {
        return false;
    };
    let keys = &s.webkit;
    let key = Key::from_sym(sym, flags);
    let interval = keys.event_gap(event);
    let now = Instant::now();
    // A native Tab may be entering a password field. Let the next keys
    // travel with it instead of inserting them in the previous field.
    if keys
        .native
        .take()
        .is_some_and(|t| now.duration_since(t).min(interval) < NATIVE_GAP)
    {
        keys.native.set(Some(now));
        if let (Some(mut line), Key::Char(c)) = (keys.line.take(), key) {
            if line.raw.len() < 128 && now < line.deadline {
                line.raw.push(c);
                keys.line.set(Some(line));
                if !keys.scheduled.replace(true) {
                    g_timeout_add_full(0, 15, check_line, g_object_ref(ctx), g_object_unref);
                }
            }
        }
        s.web_edit.set(None);
        s.input.borrow_mut().clear();
        return false;
    }
    keys.line.set(None);
    let op = motion(key, sym, flags);
    let editing = matches!(key, Key::Char(_) | Key::Backspace) || op.is_some();
    let continuing = same_burst(s.web_edit.take(), now, interval);
    if !enabled {
        s.input.borrow_mut().clear();
    } else if !continuing && !sync(ctx, s) {
        s.input.borrow_mut().clear();
        return false;
    }
    if !editing {
        // Preserve native shortcuts, form submission and focus navigation.
        keys.native();
        let mut input = std::mem::take(&mut *s.input.borrow_mut());
        if enabled && key == Key::Break {
            let edit = input.finish_word();
            if edit.remove != 0 || !edit.text.is_empty() {
                view.replace(edit.remove, &edit.text);
            }
            if matches!(sym, 0xff0d | 0xff8d) && !input.prefix().is_empty() {
                keys.line.set(Some(Box::new(Newline {
                    before: input.prefix().to_owned(),
                    raw: String::new(),
                    deadline: now + NEWLINE_WINDOW,
                })));
            }
        }
        return false;
    }
    s.web_edit.set(Some(now));
    // When disabled keep text on the same ordered path but never
    // read surrounding text or retain a copy of the literal keys.
    let mut edit = if enabled {
        s.input.borrow_mut().press_backspace_client(key)
    } else {
        nboard::Edit::PASS
    };
    if let Some(command) = op {
        (view.execute)(view.widget, command);
    } else {
        if let Key::Char(c) = key {
            if edit.forward {
                edit.text.push(c);
            }
        }
        let erased = key == Key::Backspace && (edit.forward || !enabled);
        view.replace(edit.remove + usize::from(erased), &edit.text);
    }
    true
}

extern "C" {
    fn g_timeout_add_full(
        priority: i32,
        interval: u32,
        tick: unsafe extern "C" fn(Ptr) -> i32,
        data: Ptr,
        drop: unsafe extern "C" fn(Ptr),
    ) -> u32;
    fn g_object_ref(obj: Ptr) -> Ptr;
    fn g_object_unref(obj: Ptr);
}

// The application owns Return. Never replay a key into a different field.
// If the editor actually inserted a newline, only its exact, already visible
// ASCII suffix may be corrected. A submitted message has no such prefix.
struct Newline {
    before: String,
    raw: String,
    deadline: Instant,
}

impl Newline {
    fn matches(&self, left: &str, selected: bool) -> bool {
        !selected
            && !self.raw.is_empty()
            && left
                .strip_suffix(&self.raw)
                .and_then(|s| s.strip_suffix('\n'))
                == Some(self.before.as_str())
    }
}

unsafe extern "C" fn check_line(ctx: Ptr) -> i32 {
    let s = state(ctx);
    let keys = &s.webkit;
    keys.scheduled.set(false);
    let Some(line) = keys.line.take() else {
        return 0;
    };
    let w = s.widget.get();
    if Instant::now() >= line.deadline
        || !ENABLED.load(Relaxed)
        || s.busy.get()
        || !is_widget(w, cstr!("WebKitWebView"))
        || sensitive(ctx, w)
    {
        return 0;
    }
    let mut confirmed = false;
    surrounding(ctx, |left, _, selected| {
        confirmed = line.matches(left, selected)
    });
    if !confirmed || keys.native.get().is_some_and(|t| t.elapsed() < NATIVE_GAP) {
        keys.line.set(Some(line));
        keys.scheduled.set(true);
        return 1;
    }
    let Some(view) = View::open(w) else { return 0 };
    keys.native.set(None);
    let mut input = Session::default();
    for c in line.raw.chars() {
        input.press(Key::Char(c));
    }
    if line.raw != input.prefix() {
        let common = line
            .raw
            .bytes()
            .zip(input.prefix().bytes())
            .take_while(|(a, b)| a == b)
            .count();
        view.replace(line.raw.len() - common, &input.prefix()[common..]);
        s.web_edit.set(Some(Instant::now()));
        *s.input.borrow_mut() = input;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn event_times_wrap_and_skip_unspecified_timestamps() {
        let last = Cell::new(None);
        assert_eq!(interval(&last, u32::MAX - 2), Duration::MAX);
        assert_eq!(interval(&last, 3), Duration::from_millis(6));
        assert_eq!(interval(&last, 0), Duration::MAX);
        assert_eq!(interval(&last, 8), Duration::MAX);
        last.set(None);
        assert_eq!(interval(&last, 9), Duration::MAX);
    }

    #[test]
    fn delayed_delivery_keeps_fast_keys_but_navigation_resets_prediction() {
        let first = Instant::now();
        let late = first + Duration::from_millis(240);
        let fast = Duration::from_millis(15);
        assert!(same_burst(Some(first), late, fast));
        assert!(!same_burst(None, late, fast));
        assert!(!same_burst(Some(first), late, Duration::MAX));
        assert!(!same_burst(Some(first), late, BURST));
        assert!(same_burst(Some(first), first + fast, Duration::MAX));
    }

    #[test]
    fn newline_requires_the_same_prefix_and_raw_keys() {
        let line = Newline {
            before: "🙂 đầu".into(),
            raw: "daauf".into(),
            deadline: Instant::now() + BURST,
        };
        assert!(line.matches("🙂 đầu\ndaauf", false));
        assert!(!line.matches("🙂 đầu\ndaauf", true));
        for other in [
            "daauf",
            "\ndaauf",
            "🙂 dầu\ndaauf",
            "🙂 đầu\ndaa",
            "🙂 đầu\ndaaufs",
        ] {
            assert!(!line.matches(other, false));
        }
    }

    #[test]
    fn leave_word_movement_and_other_shortcuts_to_webkit() {
        for (sym, flags) in [(0xff51, 4), (0xff53, 5), (97, 5), (0xffff, 1), (0xff09, 0)] {
            assert!(motion(Key::from_sym(sym, flags), sym, flags).is_none());
        }
    }
}
