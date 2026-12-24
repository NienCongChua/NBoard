//! LibreOffice documents. LibreOffice draws them in one plain GTK widget
//! and has two input queues of its own, which only show under load:
//!
//! - A commit of one character becomes a key press, and Writer buffers such
//!   letters while more input is waiting. Its surrounding text then lacks
//!   them and delete-surrounding removes older ones. A composition goes
//!   straight into the document, so commits other than Space use that path
//!   (see `commit`). Space stays a key press for AutoCorrect.
//! - Backspace and shortcuts run from the main loop after every key event
//!   already received. Even without an input method "ab", Backspace, "c"
//!   typed at once loses the c. Hold keys back until that has happened.
use super::*;
use std::collections::VecDeque;

// Runs after the events LibreOffice posts to itself, which come first.
const IDLE: i32 = 200;
// Never hold keys longer than this if the main loop stays busy.
const LIMIT_MS: u32 = 150;

#[derive(Default)]
pub(super) struct Queue {
    // The application has a key of its own to finish.
    waiting: Cell<bool>,
    replaying: Cell<bool>,
    // Discards the timers of an earlier wait.
    turn: Cell<usize>,
    events: RefCell<VecDeque<Held>>,
}

struct Held(Ptr);
impl Drop for Held {
    fn drop(&mut self) {
        unsafe {
            if let Some(free) = symbol!("gdk_event_free", unsafe extern "C" fn(Ptr)) {
                free(self.0);
            }
        }
    }
}

struct Wait {
    ctx: Ptr,
    turn: usize,
}

extern "C" {
    fn g_object_ref(p: Ptr) -> Ptr;
    fn g_object_unref(p: Ptr);
    fn g_timeout_add_full(
        priority: i32,
        interval: u32,
        tick: unsafe extern "C" fn(Ptr) -> i32,
        data: Ptr,
        drop: unsafe extern "C" fn(Ptr),
    ) -> u32;
    fn g_idle_add_full(
        priority: i32,
        tick: unsafe extern "C" fn(Ptr) -> i32,
        data: Ptr,
        drop: unsafe extern "C" fn(Ptr),
    ) -> u32;
}

pub(super) unsafe fn document(w: Ptr) -> bool {
    static OFFICE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let office = *OFFICE.get_or_init(|| {
        std::env::current_exe()
            .is_ok_and(|p| p.file_name().is_some_and(|name| name == "soffice.bin"))
    });
    // Dialogs use real GTK entries, which need none of this.
    office
        && MAJOR.load(Relaxed) == 3
        && !w.is_null()
        && g_type_check_instance_is_a(w, gtk_editable_get_type()) == 0
        && g_type_check_instance_is_a(w, gtk_text_view_get_type()) == 0
}

unsafe extern "C" fn drop_wait(data: Ptr) {
    let wait = Box::from_raw(data.cast::<Wait>());
    g_object_unref(wait.ctx);
}

unsafe extern "C" fn settled(data: Ptr) -> i32 {
    let wait = &*data.cast::<Wait>();
    let s = state(wait.ctx);
    if s.office.turn.get() == wait.turn && s.office.waiting.get() {
        s.office.replay(s);
    }
    0
}

impl Queue {
    /// Keep a key press that arrived before the application finished the
    /// previous one. Returns whether the key was taken.
    pub(super) unsafe fn hold(&self, event: Ptr) -> bool {
        if !self.waiting.get() || self.replaying.get() {
            return false;
        }
        let Some(copy) = symbol!("gdk_event_copy", unsafe extern "C" fn(Ptr) -> Ptr) else {
            return false;
        };
        let copy = copy(event);
        if copy.is_null() {
            return false;
        }
        self.events.borrow_mut().push_back(Held(copy));
        true
    }

    /// The application handles this key itself. Wait for it.
    pub(super) unsafe fn passed(&self, ctx: Ptr) {
        self.waiting.set(true);
        self.turn.set(self.turn.get().wrapping_add(1));
        let wait = || {
            Box::into_raw(Box::new(Wait {
                ctx: g_object_ref(ctx),
                turn: self.turn.get(),
            }))
            .cast()
        };
        g_idle_add_full(IDLE, settled, wait(), drop_wait);
        g_timeout_add_full(0, LIMIT_MS, settled, wait(), drop_wait);
    }

    unsafe fn replay(&self, s: &State) {
        self.waiting.set(false);
        if s.widget.get().is_null() {
            self.clear();
            return;
        }
        // GTK 4 has neither function. Linking to them directly would keep
        // the whole module from loading there.
        let (Some(toplevel), Some(dispatch)) = (
            symbol!("gtk_widget_get_toplevel", unsafe extern "C" fn(Ptr) -> Ptr),
            symbol!("gtk_widget_event", unsafe extern "C" fn(Ptr, Ptr) -> i32),
        ) else {
            self.clear();
            return;
        };
        let window = toplevel(s.widget.get());
        self.replaying.set(true);
        // Each key goes through the usual filter again, which starts
        // another wait when the application has to handle that key.
        while !self.waiting.get() {
            let next = self.events.borrow_mut().pop_front();
            let Some(event) = next else { break };
            dispatch(window, event.0);
        }
        self.replaying.set(false);
    }

    /// The document lost the focus. Its keys must not go anywhere else.
    pub(super) fn clear(&self) {
        self.waiting.set(false);
        self.events.borrow_mut().clear();
    }
}

pub(super) unsafe fn commit(ctx: Ptr, s: &State, text: &CStr) {
    if document(s.widget.get()) && text.to_bytes() != b" " {
        s.preedit.commit_composed(ctx, text);
    } else {
        g_signal_emit_by_name(ctx, cstr!("commit"), text.as_ptr());
    }
}
