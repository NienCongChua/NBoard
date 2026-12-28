//! NBoard's Linux GtkIMContext implementation. All pointers are GTK-owned
//! unless annotated. GTK calls into each context on its UI thread only.
#![allow(clippy::missing_safety_doc)]
use nboard::{Key, Session};
use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr::{addr_of, null_mut as nil};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

type Ptr = *mut c_void;
type Str = *const c_char;
type Type = usize;

macro_rules! cstr {
    ($s:literal) => {
        concat!($s, "\0").as_ptr().cast::<c_char>()
    };
}
macro_rules! symbol {
    ($name:literal, $signature:ty) => {{
        static SYMBOL: std::sync::atomic::AtomicPtr<c_void> =
            std::sync::atomic::AtomicPtr::new(nil());
        let mut p = SYMBOL.load(Relaxed);
        if p.is_null() {
            p = dlsym(nil(), cstr!($name));
            SYMBOL.store(p, Relaxed);
        }
        if p.is_null() {
            None
        } else {
            Some(std::mem::transmute::<Ptr, $signature>(p))
        }
    }};
}

#[repr(C)]
struct Query {
    type_id: Type,
    name: Str,
    class: u32,
    instance: u32,
}
impl Default for Query {
    fn default() -> Self {
        Self {
            type_id: 0,
            name: std::ptr::null(),
            class: 0,
            instance: 0,
        }
    }
}
#[repr(C)]
struct Info {
    class_size: u16,
    base_init: Ptr,
    base_finalize: Ptr,
    class_init: Ptr,
    class_finalize: Ptr,
    class_data: Ptr,
    instance_size: u16,
    prealloc: u16,
    instance_init: Ptr,
    values: Ptr,
}
#[repr(C)]
struct Event {
    kind: i32,
    window: Ptr,
    synthetic: i8,
    time: u32,
    state: u32,
    key: u32,
    len: i32,
    string: Str,
    code: u16,
    group: u8,
}
extern "C" {
    fn dlsym(handle: Ptr, name: Str) -> Ptr;
    fn g_type_module_register_type(
        module: Ptr,
        parent: Type,
        name: Str,
        info: *const Info,
        flags: u32,
    ) -> Type;
    fn g_type_query(ty: Type, out: *mut Query);
    fn g_type_parent(ty: Type) -> Type;
    fn g_type_check_instance_is_a(obj: Ptr, ty: Type) -> i32;

    fn g_object_new(ty: Type, first: Str, ...) -> Ptr;
    fn g_object_get(obj: Ptr, name: Str, ...);
    fn g_object_set_data_full(obj: Ptr, name: Str, data: Ptr, drop: unsafe extern "C" fn(Ptr));
    fn g_object_get_data(obj: Ptr, name: Str) -> Ptr;
    fn g_object_add_weak_pointer(obj: Ptr, addr: *mut Ptr);
    fn g_object_remove_weak_pointer(obj: Ptr, addr: *mut Ptr);
    fn g_signal_emit_by_name(obj: Ptr, signal: Str, ...);
    fn g_free(p: Ptr);
    fn g_strdup(s: Str) -> Str;
    fn g_strnfill(length: usize, fill: c_char) -> Str;
    fn g_malloc0(n: usize) -> Ptr;
    fn gtk_im_context_get_type() -> Type;
    fn gtk_im_context_get_surrounding(ctx: Ptr, data: *mut *mut c_char, cursor: *mut i32) -> i32;
    fn gtk_im_context_delete_surrounding(ctx: Ptr, offset: i32, count: i32) -> i32;
    fn gtk_editable_get_type() -> Type;
    fn gtk_editable_get_selection_bounds(obj: Ptr, start: *mut i32, end: *mut i32) -> i32;
    fn gtk_entry_get_type() -> Type;
    fn gtk_entry_get_visibility(obj: Ptr) -> i32;
    fn gtk_text_view_get_type() -> Type;
    fn gtk_text_view_get_buffer(view: Ptr) -> Ptr;
    fn gtk_text_buffer_get_has_selection(buf: Ptr) -> i32;
}

static TYPE: AtomicUsize = AtomicUsize::new(0);
static MAJOR: AtomicUsize = AtomicUsize::new(3);
static ENABLED: AtomicBool = AtomicBool::new(true);
static PARENT: AtomicUsize = AtomicUsize::new(0);

/// The file name of the running program, as used in the settings.
fn app() -> &'static str {
    static APP: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    APP.get_or_init(|| {
        std::env::current_exe()
            .ok()
            .and_then(|p| Some(p.file_name()?.to_str()?.to_owned()))
            .unwrap_or_default()
    })
}
/// Returns whether Vietnamese was on before.
fn toggle_language() -> bool {
    let was = ENABLED.fetch_xor(true, Relaxed);
    nboard::settings::toggled(app(), !was);
    was
}

struct State {
    input: RefCell<Session>,
    widget: Cell<Ptr>,
    cached: Cell<Ptr>,
    timer_ms: Cell<u32>,
    busy: Cell<bool>,
    after_enter: Cell<Option<std::time::Instant>>,
    function_key: Cell<Option<std::time::Instant>>,
    missed: Cell<Option<std::time::Instant>>,
    breaking: Cell<bool>,
    deferred: RefCell<String>,
    /// Our own BackSpace keys that are on their way, see `Pending::erase`.
    /// They no longer mean anything once the focus is elsewhere.
    erasing: Cell<i32>,
    astray: Cell<i32>,
    // Tab went out and the next field does not have the focus yet.
    crossing: RefCell<Option<accessible::Crossing>>,
    web_edit: Cell<Option<std::time::Instant>>,
    webkit: webkit::Commands,
    select_all_until: Cell<Option<std::time::Instant>>,
    completion: Cell<Option<(i32, i32)>>,
    // CLICKS at the last letter, if no other key came since.
    lettered: Cell<Option<usize>>,
    pending: RefCell<Option<accessible::Pending>>,
    suspended: Cell<Option<Box<accessible::Suspended>>>,
    startup: startup::Startup,
    inline: Cell<i32>,
    terminal: accessible::Terminal,
    preedit: preedit::Preedit,
    // The text before the caret if the program ignores the last deletion,
    // and how many deletions in a row it ignored or refused.
    ignored: RefCell<Option<String>>,
    strikes: Cell<u8>,
    office: office::Queue,
    // When this context last swallowed a key, see accessible::settling.
    swallowed: Cell<Option<std::time::Instant>>,
    // When the pending timer last ran, see accessible::Pending::thaw.
    ticked: Cell<Option<std::time::Instant>>,
    // A field seen clearing itself on Space, e.g. a typing test. Only it
    // gets one commit per word. Weak, like `widget` and `cached`.
    splits: Cell<Ptr>,
    // Firefox reports a stale caret after our synthetic BackSpace: CLICKS
    // at that edit. Until a click or a caret key, trust the local field.
    moz_local: Cell<Option<usize>>,
    // Firefox: the text before the caret after the last letter, the text
    // behind it before that letter, and CLICKS. See `completed`.
    moz_typed: RefCell<Option<(String, String, usize)>>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            input: RefCell::default(),
            widget: Cell::new(nil()),
            cached: Cell::new(nil()),
            timer_ms: Cell::new(0),
            busy: Cell::new(false),
            after_enter: Cell::new(None),
            function_key: Cell::new(None),
            missed: Cell::new(None),
            breaking: Cell::new(false),
            deferred: RefCell::default(),
            erasing: Cell::new(0),
            astray: Cell::new(0),
            crossing: RefCell::new(None),
            ignored: RefCell::default(),
            strikes: Cell::new(0),
            web_edit: Cell::new(None),
            webkit: webkit::Commands::default(),
            select_all_until: Cell::new(None),
            completion: Cell::new(None),
            lettered: Cell::new(None),
            pending: RefCell::new(None),
            suspended: Cell::default(),
            startup: startup::Startup::new(),
            inline: Cell::new(0),
            terminal: accessible::Terminal::default(),
            preedit: preedit::Preedit::default(),
            office: office::Queue::default(),
            swallowed: Cell::new(None),
            ticked: Cell::new(None),
            splits: Cell::new(nil()),
            moz_local: Cell::new(None),
            moz_typed: RefCell::default(),
        }
    }
}

impl State {
    unsafe fn track(slot: &Cell<Ptr>, w: Ptr) {
        if slot.get() == w {
            return;
        }
        if !slot.get().is_null() {
            g_object_remove_weak_pointer(slot.get(), slot.as_ptr());
        }
        slot.set(w);
        if !w.is_null() {
            g_object_add_weak_pointer(w, slot.as_ptr());
        }
    }
}

unsafe extern "C" fn destroy(data: Ptr) {
    let state = Box::from_raw(data.cast::<State>());
    State::track(&state.widget, nil());
    State::track(&state.cached, nil());
    State::track(&state.splits, nil());
}
unsafe extern "C" fn init(ctx: Ptr, _class: Ptr) {
    let ptr = Box::into_raw(Box::<State>::default());
    g_object_set_data_full(ctx, cstr!("nboard-state"), ptr.cast(), destroy);
}
unsafe fn state<'a>(ctx: Ptr) -> &'a State {
    &*g_object_get_data(ctx, cstr!("nboard-state")).cast::<State>()
}
unsafe extern "C" fn client(ctx: Ptr, window: Ptr) {
    let s = state(ctx);
    let mut w = window;
    if !window.is_null() && MAJOR.load(Relaxed) < 4 {
        w = nil();
        if let Some(get) = symbol!(
            "gdk_window_get_user_data",
            unsafe extern "C" fn(Ptr, *mut Ptr)
        ) {
            get(window, &mut w);
        }
    }
    if s.widget.get() != w {
        s.moz_local.set(None);
        if is_widget(w, cstr!("MozContainer")) {
            count_clicks();
        }
        s.preedit.new_field();
        s.ignored.take();
        s.strikes.set(0);
        s.office.clear();
        s.terminal.cancel(s);
        s.webkit.clear();
        s.web_edit.set(None);
        s.startup.close();
        s.suspended.set(None);
        s.completion.set(None);
        s.lettered.set(None);
        s.input.borrow_mut().clear();
        s.webkit.client(ctx, s.widget.get(), w);
        State::track(&s.widget, w);
    }
}
unsafe extern "C" fn enter(ctx: Ptr) {
    if state(ctx).preedit.on() {
        return;
    }
    if state(ctx).widget.get().is_null() {
        accessible::crossed(state(ctx), true);
        state(ctx).startup.enter();
        accessible::activate();
        accessible::resume_batch(ctx, state(ctx));
    }
}
unsafe extern "C" fn reset(ctx: Ptr) {
    if state(ctx).preedit.on() {
        state(ctx).preedit.forget();
        return;
    }
    if !startup::Startup::chromium() {
        return;
    }
    state(ctx).completion.set(None);
    state(ctx).lettered.set(None);
    accessible::reset_batch(state(ctx));
    state(ctx).startup.reset();
}
unsafe extern "C" fn leave(ctx: Ptr) {
    // A browser can switch editable fields without changing its GTK
    // client window. Re-evaluate automatic fallback on the next focus.
    state(ctx).preedit.new_field();
    state(ctx).ignored.take();
    state(ctx).strikes.set(0);
    state(ctx).office.clear();
    state(ctx).webkit.clear();
    state(ctx).moz_local.set(None);
    state(ctx).terminal.cancel(state(ctx));
    state(ctx).startup.leave(ctx);
    accessible::suspend_batch(ctx, state(ctx));
    State::track(&state(ctx).cached, nil());
    state(ctx).web_edit.set(None);
    state(ctx).after_enter.set(None);
    state(ctx).function_key.set(None);
    state(ctx).missed.set(None);
    state(ctx).breaking.set(false);
    state(ctx).terminal.drop_held();
    let lost = state(ctx).erasing.take();
    state(ctx).astray.set(state(ctx).astray.get() + lost);
    if !accessible::crossed(state(ctx), false) {
        state(ctx).deferred.borrow_mut().clear();
    }
    state(ctx).select_all_until.set(None);
    state(ctx).completion.set(None);
    state(ctx).lettered.set(None);
    state(ctx).moz_typed.take();
    state(ctx).input.borrow_mut().clear();
}

unsafe fn input_properties(obj: Ptr) -> (i32, u32) {
    let (mut purpose, mut hints) = (0i32, 0u32);
    g_object_get(
        obj,
        cstr!("input-purpose"),
        &mut purpose,
        cstr!("input-hints"),
        &mut hints,
        std::ptr::null::<c_char>(),
    );
    (purpose, hints)
}

fn private_input((purpose, hints): (i32, u32)) -> bool {
    matches!(purpose, 2..=4 | 8 | 9) || hints & 2048 != 0
}

unsafe fn hidden_entry(w: Ptr) -> bool {
    !w.is_null()
        && g_type_check_instance_is_a(w, gtk_entry_get_type()) != 0
        && gtk_entry_get_visibility(w) == 0
}

unsafe fn sensitive(ctx: Ptr, w: Ptr) -> bool {
    (MAJOR.load(Relaxed) >= 3 && private_input(input_properties(ctx)))
        || hidden_entry(w)
        || is_widget(w, cstr!("VteTerminal")) && asks_secret(w)
}

// `sudo`, `ssh` and `read -s` read whole lines and show nothing of them. A
// shell that edits its own line turns off both.
fn hides_line(local: u32) -> bool {
    const ICANON: u32 = 0o2;
    const ECHO: u32 = 0o10;
    local & (ICANON | ECHO) == ICANON
}

// The master side of a terminal tells the settings of the program in it.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
unsafe fn asks_secret(w: Ptr) -> bool {
    extern "C" {
        fn tcgetattr(fd: i32, to: *mut u32) -> i32;
    }
    let pty = symbol!("vte_terminal_get_pty", unsafe extern "C" fn(Ptr) -> Ptr);
    let fd = symbol!("vte_pty_get_fd", unsafe extern "C" fn(Ptr) -> i32);
    let (Some(pty), Some(fd)) = (pty, fd) else {
        return false;
    };
    let pty = pty(w);
    // Larger than any `struct termios`: input, output, control, local, ...
    let mut settings = [0u32; 64];
    !pty.is_null() && tcgetattr(fd(pty), settings.as_mut_ptr()) == 0 && hides_line(settings[3])
}
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
unsafe fn asks_secret(_: Ptr) -> bool {
    false
}

unsafe fn selected(w: Ptr) -> bool {
    if w.is_null() {
        return false;
    }
    if g_type_check_instance_is_a(w, gtk_editable_get_type()) != 0 {
        let (mut a, mut b) = (0, 0);
        gtk_editable_get_selection_bounds(w, &mut a, &mut b) != 0
    } else {
        g_type_check_instance_is_a(w, gtk_text_view_get_type()) != 0
            && gtk_text_buffer_get_has_selection(gtk_text_view_get_buffer(w)) != 0
    }
}

unsafe fn sync(ctx: Ptr, s: &State) -> bool {
    surrounding(ctx, |left, right, selected| {
        sync_left(s, left, right, selected)
    })
}

fn sync_left(s: &State, left: &str, right: &str, selected: bool) {
    let mut input = s.input.borrow_mut();
    match restore_spaces(input.prefix(), left, right, selected) {
        Some(left) => input.sync(&left, right, selected),
        None => input.sync(left, right, selected),
    }
}

// LibreOffice leaves out the spaces just before the caret from its
// surrounding text, and may capitalize the word before them on Space.
// The next letter then continued that word ("đài", Space, "t" became
// "Đaìt"). Keep the spaces we typed when the report is otherwise the
// same text before them, ignoring case. Anything else is a real change.
fn restore_spaces(prefix: &str, left: &str, right: &str, selected: bool) -> Option<String> {
    let kept = prefix.trim_end_matches(' ');
    if selected || !right.is_empty() || kept.is_empty() || kept.len() == prefix.len() {
        return None;
    }
    if left.is_empty() || left.ends_with(char::is_whitespace) {
        return None;
    }
    let (a, b) = (left.to_lowercase(), kept.to_lowercase());
    let same = if a.len() >= b.len() {
        a.ends_with(&b)
    } else {
        b.ends_with(&a)
    };
    same.then(|| format!("{left}{}", &prefix[kept.len()..]))
}

unsafe fn surrounding(ctx: Ptr, receive: impl FnOnce(&str, &str, bool)) -> bool {
    let (mut text, mut pos, mut anchor) = (nil(), 0, 0);
    let ok = if let Some(get) = symbol!(
        "gtk_im_context_get_surrounding_with_selection",
        unsafe extern "C" fn(Ptr, *mut *mut c_char, *mut i32, *mut i32) -> i32
    ) {
        get(ctx, &mut text, &mut pos, &mut anchor)
    } else {
        let r = gtk_im_context_get_surrounding(ctx, &mut text, &mut pos);
        anchor = pos;
        r
    };
    if ok == 0 || text.is_null() {
        return false;
    }
    let valid = if let Ok(value) = CStr::from_ptr(text).to_str() {
        if value.is_char_boundary(pos as usize) {
            let (left, right) = value.split_at(pos as usize);
            receive(left, right, pos != anchor);
            true
        } else {
            false
        }
    } else {
        false
    };
    g_free(text.cast());
    valid
}

unsafe fn key(event: Ptr) -> Option<(u32, u32)> {
    if MAJOR.load(Relaxed) == 4 {
        let kind = symbol!("gdk_event_get_event_type", unsafe extern "C" fn(Ptr) -> i32)?;
        if kind(event) != 4 {
            return None;
        }
        let sym = symbol!("gdk_key_event_get_keyval", unsafe extern "C" fn(Ptr) -> u32)?;
        let flags = symbol!(
            "gdk_event_get_modifier_state",
            unsafe extern "C" fn(Ptr) -> u32
        )?;
        Some((sym(event), flags(event)))
    } else {
        let e = &*event.cast::<Event>();
        (e.kind == 8).then_some((e.key, e.state))
    }
}

unsafe fn process(
    ctx: Ptr,
    event: Ptr,
    s: &State,
    sym: u32,
    flags: u32,
    native: &mut bool,
) -> bool {
    s.suspended.set(None);
    if nboard::is_toggle(sym, flags) {
        s.terminal.finish(ctx, s);
        s.terminal.cancel(s);
        s.webkit.toggle();
        let was = toggle_language();
        if was {
            s.web_edit.set(None);
        }
        s.startup.close();
        s.pending.take();
        s.select_all_until.set(None);
        s.completion.set(None);
        s.lettered.set(None);
        let typed = std::mem::take(&mut *s.input.borrow_mut());
        if !was {
            rescue(ctx, event, s, typed);
        }
        return true;
    }
    let enabled = ENABLED.load(Relaxed);
    let webkit4 = MAJOR.load(Relaxed) == 4 && is_widget(s.widget.get(), cstr!("WebKitWebView"));
    if (!enabled && !webkit4) || sensitive(ctx, s.widget.get()) {
        s.terminal.cancel(s);
        s.webkit.clear();
        let last = s.web_edit.take();
        s.startup.close();
        s.pending.take();
        s.select_all_until.set(None);
        s.completion.set(None);
        s.lettered.set(None);
        if enabled || webkit4 || sensitive(ctx, s.widget.get()) {
            s.input.borrow_mut().clear();
        } else if (0xffe1..=0xffee).contains(&sym) {
            // Ctrl of the switch belongs to the same burst.
            s.web_edit.set(last);
        } else {
            s.input.borrow_mut().observe(Key::from_sym(sym, flags));
            s.web_edit.set(Some(std::time::Instant::now()));
        }
        return false;
    }
    if (0xffe1..=0xffee).contains(&sym) {
        return false;
    }
    if s.input.borrow_mut().vim_command(Key::from_sym(sym, flags)) {
        return false;
    }
    if webkit4 {
        return webkit::press(ctx, s, event, sym, flags, enabled);
    }
    let k = Key::from_sym(sym, flags);
    if matches!(k, Key::Char(_) | Key::Backspace) {
        accessible::beat();
    }
    // Only the next printable key may continue a confirmed URL prefix.
    let completion = s.completion.take().filter(|_| matches!(k, Key::Char(_)));
    let clicks = matches!(k, Key::Char(_)).then(|| CLICKS.load(Relaxed));
    let typing = s.lettered.replace(clicks) == clicks && clicks.is_some();
    // Ctrl+A is forwarded to Chromium. Its ATK snapshot can still describe
    // the old, unselected word when the first replacement key arrives.
    let mut replacing_all = false;
    if s.widget.get().is_null() {
        if flags & 13 == 4 && matches!(sym, 65 | 97) {
            s.select_all_until.set(Some(
                std::time::Instant::now() + std::time::Duration::from_millis(200),
            ));
        } else if !(flags & 13 == 4 && matches!(sym, 67 | 99)) {
            let select_all = s
                .select_all_until
                .get()
                .is_some_and(|until| std::time::Instant::now() < until);
            if s.select_all_until.get().is_some()
                && matches!(k, Key::Backspace | Key::Delete)
                && accessible::code_profile()
                && accessible::focused(s).is_some_and(|field| {
                    field.code_editor() && (select_all || field.all_selected())
                })
            {
                // Monaco can still report the previous word when Ctrl+A
                // and Backspace arrive together. Let it delete the whole
                // selection, then verify the next commit at the new caret.
                s.pending.take();
                s.input.borrow_mut().clear();
                // A busy renderer can report the old, unselected text
                // for much longer than a normal Ctrl+A shortcut. Only the
                // next character can use this, with the usual suffix check.
                s.select_all_until.set(Some(
                    std::time::Instant::now() + std::time::Duration::from_secs(2),
                ));
                return false;
            }
            replacing_all = matches!(k, Key::Char(_)) && select_all;
            s.select_all_until.set(None);
        }
    }
    // A page can move focus asynchronously on a function key. Keep an
    // immediately following printable key in the same native event stream:
    // a delayed ATK replacement could land in the newly focused field.
    if s.widget.get().is_null() && startup::Startup::chromium() {
        let function = (0xffbe..=0xffe0).contains(&sym);
        let previous = s
            .function_key
            .replace(function.then(std::time::Instant::now));
        if matches!(k, Key::Char(_))
            && previous.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(40))
        {
            s.pending.take();
            s.input.borrow_mut().clear();
            // Returning false here would still call commit_plain in the
            // outer filter. Let Chromium deliver the physical key instead.
            *native = true;
            return true;
        }
    }
    if s.widget.get().is_null() && accessible::code_terminal(ctx, s, k, event, native) {
        return true;
    }
    if let Some(consumed) = s.startup.extend(ctx, k, replacing_all) {
        return consumed;
    }
    // Giving the keys back is an edit like that of a letter.
    let undo = k == Key::Backspace && s.input.borrow().undoable();
    if k == Key::Backspace && !undo && s.widget.get().is_null() && accessible::deleting(ctx, s) {
        return false;
    }
    if replacing_all {
        // The next character supersedes the entire selection, including
        // any suffix still queued for the old word. Never append it there.
        s.pending.take();
    }
    if accessible::extend(ctx, s, k, editor_save(sym, flags)) {
        return true;
    }
    if selected(s.widget.get()) {
        let mut input = s.input.borrow_mut();
        input.sync("", "", true);
        let edit = input.press(k);
        drop(input);
        // Commit through the widget, which owns the selection.
        return apply(ctx, event, s, edit, false, false);
    }
    let web = is_widget(s.widget.get(), cstr!("WebKitWebView"))
        || is_widget(s.widget.get(), cstr!("MozContainer"));
    // A web process can report the state before the last few keypresses.
    // Prefer our local prediction during a continuous burst, and always
    // re-query after navigation or a pause. There is no expiry of the text.
    let continuing = if web {
        let now = std::time::Instant::now();
        // Firefox can still report the submitted message on the next
        // key. Break finalizes and clears the session. Keep that empty
        // prefix for the first keys of the new line, including Shift+Enter.
        let typing = matches!(k, Key::Char(_) | Key::Backspace)
            || (k == Key::Break && matches!(sym, 0xff0d | 0xff8d));
        let previous = s.web_edit.replace(typing.then_some(now));
        let gap = s.webkit.event_gap(event);
        typing && webkit::same_burst(previous, now, gap)
    } else {
        false
    };
    let moz = is_widget(s.widget.get(), cstr!("MozContainer"));
    if moz && !matches!(k, Key::Char(_) | Key::Backspace | Key::Break) {
        s.moz_local.set(None);
    }
    if !matches!(k, Key::Char(_)) {
        s.moz_typed.take();
    }
    // After our synthetic BackSpace Firefox can report the right text with
    // its caret too far right, for as long as nothing else moves it. A
    // tone key in a clicked word ("đâ|y", f, z) then deleted the wrong
    // letters. Keep the local caret while the text still matches it.
    let local = !continuing
        && moz
        && matches!(k, Key::Char(_) | Key::Break)
        && s.moz_local.get() == Some(CLICKS.load(Relaxed))
        && local_matches(ctx, s);
    // A burst keeps the local caret; only a failed check clears it.
    if !local && !continuing && matches!(k, Key::Char(_) | Key::Break) {
        s.moz_local.set(None);
    }
    let edits = undo || matches!(k, Key::Char(_) | Key::Break);
    if downgrade(ctx, s, k) {
        return s.preedit.filter(ctx, s, sym, flags);
    }
    let known = !continuing && !local && edits && sync(ctx, s);
    let mut field = if !known && s.widget.get().is_null() && edits {
        accessible::focused(s)
    } else {
        None
    };
    if field.as_ref().is_some_and(|f| f.mute()) {
        s.input.borrow_mut().clear();
        s.preedit.enable_editor();
        return s.preedit.filter(ctx, s, sym, flags);
    }
    if let Some(f) = field.as_mut().filter(|_| typing) {
        f.offer(s.input.borrow().prefix());
    }
    if let Some(f) = &field {
        if (replacing_all && !f.selected)
            || (matches!(k, Key::Char(_))
                && s.after_enter
                    .get()
                    .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(200)))
        {
            s.input.borrow_mut().clear();
        } else {
            f.sync(s, completion);
        }
    } else if !known && s.widget.get().is_null() && matches!(k, Key::Char(_)) {
        s.input.borrow_mut().clear();
        // An Electron program builds no accessibility tree unless the
        // desktop or the program itself turns it on. Compose words in the
        // preedit string instead of passing raw Telex keys. Never do this
        // for VS Code and its variants unless NBOARD_PREEDIT=1 forces it:
        // an unreadable field there must fall back to plain key passthrough,
        // not a simulated or guessed edit. Chromium itself builds its tree
        // a moment after it starts, but only where the session asks for one.
        let compose = if accessible::code_profile() {
            preedit::wanted()
        } else {
            accessible::tree_empty() && !(startup::Startup::chromium() && accessible::announced())
        };
        if compose {
            s.preedit.enable();
            return s.preedit.filter(ctx, s, sym, flags);
        }
        return s.startup.begin(ctx, k);
    }
    // Native editable widgets have just provided both sides of the caret.
    // Browser Backspace emulation can only edit to the left.
    let w = s.widget.get();
    let ranged = known
        && !web
        && !w.is_null()
        && (g_type_check_instance_is_a(w, gtk_editable_get_type()) != 0
            || g_type_check_instance_is_a(w, gtk_text_view_get_type()) != 0);
    let mut right = 0;
    let edit = if ranged {
        let (mut edit, after) = s.input.borrow_mut().press_range(k);
        if after > 0 {
            if !delete(ctx, s, edit.remove as i32, after as i32, &edit.text) {
                s.input.borrow_mut().clear();
                return false;
            }
            edit.remove = 0;
        }
        edit
    } else if let Some(f) = field.as_ref().filter(|_| !replacing_all) {
        let (edit, after) = s.input.borrow_mut().press_with_suffix(k, || f.suffix());
        right = after as i32;
        edit
    } else if web || is_widget(w, cstr!("VteTerminal")) {
        s.input.borrow_mut().press_backspace_client(k)
    } else {
        s.input.borrow_mut().press(k)
    };
    if let Some(f) = field {
        if let Key::Char(c) = k {
            let mut text = edit.text;
            if edit.forward {
                text.push(c);
            }
            return f.submit(ctx, s, edit.remove as i32, right, text, replacing_all);
        }
        if undo && !edit.forward {
            return f.submit(ctx, s, edit.remove as i32, 0, edit.text, false);
        }
        // An invalid syllable can need restoring even after its last
        // commit was acknowledged, e.g. "vieet" followed by Enter.
        if k == Key::Break && edit.remove != 0 {
            if f.submit(ctx, s, edit.remove as i32, 0, edit.text, false) {
                accessible::extend(ctx, s, k, false);
            }
            return false;
        }
    }
    let typed = match k {
        Key::Char(c) if moz => typed_text(ctx, &edit, c),
        _ => None,
    };
    let consumed = apply(ctx, event, s, edit, known, web);
    s.moz_typed.replace(typed);
    consumed
}

// What `completed` compares the next report with.
unsafe fn typed_text(ctx: Ptr, edit: &nboard::Edit, c: char) -> Option<(String, String, usize)> {
    let mut typed = None;
    surrounding(ctx, |left, right, _| {
        let kept = left.chars().count().saturating_sub(edit.remove);
        let mut now: String = left.chars().take(kept).collect();
        now.push_str(&edit.text);
        if edit.forward {
            now.push(c);
        }
        typed = Some((now, right.to_owned(), CLICKS.load(Relaxed)));
    });
    typed
}

// `left` ends with `typed`, which does not go on with an older word.
fn ends_apart(left: &str, typed: &str) -> bool {
    let left = left.replace('\u{a0}', " ");
    let old = |before: &str| before.ends_with(char::is_alphanumeric);
    left.strip_suffix(typed)
        .is_some_and(|before| !typed.starts_with(char::is_alphanumeric) || !old(before))
}

// Convert the words typed just before Vietnamese was switched on, only where
// they still stand before the caret.
unsafe fn rescue(ctx: Ptr, event: Ptr, s: &State, mut input: Session) {
    let typed = input.prefix().to_owned();
    let w = s.widget.get();
    if typed.trim().is_empty() || sensitive(ctx, w) || selected(w) {
        return;
    }
    let (mut here, mut selection) = (false, false);
    let known = surrounding(ctx, |left, _, selected| {
        selection = selected;
        here = !selected && ends_apart(left, &typed);
    });
    let web = is_widget(w, cstr!("WebKitWebView")) || is_widget(w, cstr!("MozContainer"));
    let last = s.web_edit.take();
    if web && !here && !selection {
        // The report can still lack the last keys, as in `process`.
        let gap = s.webkit.event_gap(event);
        here = webkit::same_burst(last, std::time::Instant::now(), gap);
    }
    let field = if !known && w.is_null() {
        accessible::focused(s)
    } else {
        None
    };
    if let Some(f) = &field {
        here = !f.code_terminal() && f.follows(&typed);
    } else if !known && !web {
        here = is_widget(w, cstr!("VteTerminal"));
    }
    if !here {
        return;
    }
    let edit = input.rescue();
    if edit.remove == 0 {
        return;
    }
    s.input.replace(input);
    if let Some(f) = field {
        f.submit(ctx, s, edit.remove as i32, 0, edit.text, false);
    } else {
        apply(ctx, event, s, edit, known, web);
        s.web_edit.set(web.then(std::time::Instant::now));
    }
}

// Delete `n` characters before the caret and remember how to tell later that
// nothing was deleted.
unsafe fn delete(ctx: Ptr, s: &State, n: i32, after: i32, text: &str) -> bool {
    let mut before = None;
    surrounding(ctx, |left, _, selected| {
        before = (!selected).then(|| left.to_owned());
    });
    let done = gtk_im_context_delete_surrounding(ctx, -n, n + after) != 0;
    if done {
        *s.ignored.borrow_mut() = before.map(|left| left + text);
    } else {
        s.strikes.set(s.strikes.get().saturating_add(1));
    }
    done
}

// A program can report its text and still not delete any of it. After two
// such edits compose the words instead, from the next one on.
unsafe fn downgrade(ctx: Ptr, s: &State, key: Key) -> bool {
    const STRIKES: u8 = 2;
    let ignored = s.ignored.take();
    if ignored.is_none() && s.strikes.get() < STRIKES || accessible::code_profile() {
        return false;
    }
    let mut between = false;
    surrounding(ctx, |left, _, _| {
        between = !left.ends_with(char::is_alphanumeric);
        if let Some(text) = ignored {
            let strikes = s.strikes.get().saturating_add(1);
            s.strikes.set(if left == text { strikes } else { 0 });
        }
    });
    if s.strikes.get() < STRIKES || !between || !matches!(key, Key::Char(_)) {
        return false;
    }
    s.input.borrow_mut().clear();
    s.preedit.enable();
    true
}

// Returns whether the key was consumed.
unsafe fn apply(
    ctx: Ptr,
    event: Ptr,
    s: &State,
    edit: nboard::Edit,
    known: bool,
    web: bool,
) -> bool {
    if edit.remove != 0 {
        let n = edit.remove as i32;
        let w = s.widget.get();
        let moz = is_widget(w, cstr!("MozContainer"));
        if is_widget(w, cstr!("VteTerminal")) && terminal(w, &edit) {
            return !edit.forward;
        }
        // Firefox's own delete-surrounding is not ordered with a page that
        // is still busy, so it gets BackSpace like WebKitGTK. See moz_local.
        let deleted = if web {
            let done = if moz {
                moz_delete(ctx, s, w, event, n)
            } else {
                web_delete(w, event, n)
            };
            if done && moz {
                s.moz_local.set(Some(CLICKS.load(Relaxed)));
            }
            done
        } else {
            known && delete(ctx, s, n, 0, &edit.text)
        };
        if !deleted {
            s.input.borrow_mut().clear();
            return false;
        }
    }
    if !edit.text.is_empty() {
        if let Ok(text) = CString::new(edit.text) {
            office::commit(ctx, s, &text);
        }
    }
    !edit.forward
}

// The field still holds exactly the text the session predicts, only
// with a different caret. Any other change, e.g. by the page, re-syncs.
unsafe fn local_matches(ctx: Ptr, s: &State) -> bool {
    let input = s.input.borrow();
    if !input.whole_line() {
        return false;
    }
    let (prefix, suffix) = (input.prefix(), input.suffix());
    let mut same = false;
    surrounding(ctx, |left, right, selected| {
        same = !selected
            && left.len() + right.len() == prefix.len() + suffix.len()
            && left != prefix
            && [left, right].concat() == [prefix, suffix.as_str()].concat();
    });
    same
}

// Button presses anywhere in this process. A click moves the caret, so
// Firefox's report is current again (see moz_local).
static CLICKS: AtomicUsize = AtomicUsize::new(0);
unsafe extern "C" fn clicked(_: Ptr, _: u32, _: Ptr, _: Ptr) -> i32 {
    CLICKS.fetch_add(1, Relaxed);
    1
}
unsafe fn count_clicks() {
    extern "C" {
        fn gtk_widget_get_type() -> Type;
        fn g_type_class_ref(ty: Type) -> Ptr;
        fn g_type_class_unref(class: Ptr);
        fn g_signal_lookup(name: Str, ty: Type) -> u32;
        fn g_signal_add_emission_hook(
            signal: u32,
            detail: u32,
            hook: unsafe extern "C" fn(Ptr, u32, Ptr, Ptr) -> i32,
            data: Ptr,
            drop: Ptr,
        ) -> usize;
    }
    static HOOKED: AtomicBool = AtomicBool::new(false);
    if MAJOR.load(Relaxed) != 3 || HOOKED.swap(true, Relaxed) {
        return;
    }
    let ty = gtk_widget_get_type();
    let class = g_type_class_ref(ty);
    let id = g_signal_lookup(cstr!("button-press-event"), ty);
    if id != 0 {
        g_signal_add_emission_hook(id, 0, clicked, nil(), nil());
    }
    g_type_class_unref(class);
}

fn editor_save(sym: u32, flags: u32) -> bool {
    matches!(sym, 83 | 115) && flags & 0x1c00_00cd == 4 && accessible::code_profile()
}

unsafe extern "C" fn filter(ctx: Ptr, event: Ptr) -> i32 {
    let Some((sym, flags)) = key(event) else {
        return 0;
    };
    let s = state(ctx);
    if sym == 0xff08 && s.astray.get() > 0 {
        s.astray.set(s.astray.get() - 1);
        return 1;
    }
    if sym == 0xff08 && s.erasing.get() > 0 {
        s.erasing.set(s.erasing.get() - 1);
        if s.erasing.get() == 0 {
            accessible::resume_erased(ctx);
        }
        return 0;
    }
    if s.preedit.on() {
        if !(0xffe1..=0xffee).contains(&sym) && s.terminal.behind(event) {
            return 1;
        }
        let tab = s.preedit.ends_word(sym, flags) && ENABLED.load(Relaxed);
        let consumed = s.preedit.filter(ctx, s, sym, flags) || commit_plain(ctx, s, sym, flags);
        if tab && !consumed && s.terminal.delay(ctx, event, accessible::SUGGESTION) {
            return 1;
        }
        return i32::from(consumed);
    }
    if s.busy.replace(true) {
        if s.breaking.get() && flags & 0x1c00_00cc == 0 && (32..=126).contains(&sym) {
            s.deferred.borrow_mut().push(sym as u8 as char);
            return 1;
        }
        return 0;
    }
    let office = office::document(s.widget.get()) && !(0xffe1..=0xffee).contains(&sym);
    if office && s.office.hold(event) {
        s.busy.set(false);
        return 1;
    }
    if !(0xffe1..=0xffee).contains(&sym) && s.terminal.behind(event) {
        s.busy.set(false);
        return 1;
    }
    if accessible::behind_erasing(s, sym, flags)
        && s.terminal.delay(ctx, event, std::time::Duration::ZERO)
    {
        s.busy.set(false);
        return 1;
    }
    if accessible::cross(ctx, s, sym, flags) {
        s.busy.set(false);
        return 1;
    }
    // Resolving an outstanding selection on Tab/Return or editor save can
    // dispatch GLib callbacks. Pin the context until the filter unwinds.
    extern "C" {
        fn g_object_ref(obj: Ptr) -> Ptr;
        fn g_object_unref(obj: Ptr);
    }
    let save = editor_save(sym, flags);
    let tab = nboard::turn::is_tab((sym, flags));
    let pin = (tab || matches!(sym, 0xff0d | 0xff8d) || save) && s.widget.get().is_null();
    // The letters behind it belong to the next field.
    let crosses = pin && tab && startup::Startup::chromium() && ENABLED.load(Relaxed);
    if pin {
        g_object_ref(ctx);
    }
    if s.widget.get().is_null()
        && ENABLED.load(Relaxed)
        && !(0xffe1..=0xffee).contains(&sym)
        && s.startup.unseen(s)
        && wait_for_field(ctx, s, sym, flags)
    {
        s.busy.set(false);
        return 1;
    }
    if !s.deferred.borrow().is_empty() {
        accessible::drain_chars(ctx, s);
    }
    s.breaking
        .set(pin && (crosses || matches!(sym, 0xff0d | 0xff8d) || save));
    let mut native = false;
    let mut consumed = process(ctx, event, s, sym, flags, &mut native);
    s.breaking.set(false);
    if matches!(sym, 0xff0d | 0xff8d) && !consumed && s.widget.get().is_null() {
        s.after_enter.set(Some(std::time::Instant::now()));
    }
    if crosses && !consumed {
        accessible::set_out(ctx, s);
    } else if !s.deferred.borrow().is_empty() && pin {
        accessible::resume_after_boundary(ctx);
    }
    if !consumed {
        consumed = commit_plain(ctx, s, sym, flags);
    }
    if office && !consumed {
        s.office.passed(ctx);
    }
    if consumed {
        s.swallowed.set(Some(std::time::Instant::now()));
    }
    s.busy.set(false);
    if pin {
        g_object_unref(ctx);
    }
    i32::from(consumed && !native)
}
// Keep a letter until the field shows the text before it. Backspace takes the
// last one back.
unsafe fn wait_for_field(ctx: Ptr, s: &State, sym: u32, flags: u32) -> bool {
    let mut chars = s.deferred.borrow_mut();
    let waiting = !chars.is_empty();
    match Key::from_sym(sym, flags) {
        Key::Char(c) if c.is_ascii() => chars.push(c),
        Key::Backspace if waiting => return chars.pop().is_some(),
        _ => return false,
    }
    if !waiting {
        accessible::resume_when_shown(ctx);
    }
    true
}
// Like GtkIMContextSimple, commit a printable key that has no modifier.
unsafe fn commit_plain(ctx: Ptr, s: &State, sym: u32, flags: u32) -> bool {
    if flags & (4 | 8 | 64 | 128 | 0x1c00_0000) != 0 {
        return false;
    }
    let unicode = if sym < 128 {
        sym
    } else {
        symbol!("gdk_keyval_to_unicode", unsafe extern "C" fn(u32) -> u32).map_or(0, |f| f(sym))
    };
    let Some(ch) = char::from_u32(unicode).filter(|v| !v.is_control()) else {
        return false;
    };
    let mut bytes = [0u8; 5];
    ch.encode_utf8(&mut bytes);
    office::commit(
        ctx,
        s,
        CStr::from_bytes_until_nul(&bytes).unwrap_or_default(),
    );
    true
}
unsafe extern "C" fn preedit_text(ctx: Ptr, text: *mut Str, attrs: *mut Ptr, pos: *mut i32) {
    if state(ctx).preedit.on() || state(ctx).preedit.showing() {
        state(ctx).preedit.get(text, attrs, pos);
    } else {
        inline_text(ctx, text, attrs, pos);
    }
}
unsafe extern "C" fn inline_text(ctx: Ptr, text: *mut Str, attrs: *mut Ptr, pos: *mut i32) {
    let width = state(ctx).inline.get();
    if !text.is_null() {
        *text = g_strnfill(width as usize, b' ' as c_char);
    }
    if !attrs.is_null() {
        extern "C" {
            fn pango_attr_list_new() -> Ptr;
        }
        *attrs = pango_attr_list_new();
    }
    if !pos.is_null() {
        *pos = width;
    }
}
unsafe extern "C" fn class_init(class: Ptr, _data: Ptr) {
    // The public GtkIMContextClass ABI has six signals before its vfuncs.
    let methods = class.cast::<u8>().add(PARENT.load(Relaxed)).cast::<Ptr>();
    *methods.add(6) = client as Ptr;
    // Any context can switch to composition, see preedit::Preedit::enable.
    // Otherwise this reports the same empty string as GtkIMContext, or the
    // terminal marker in the VS Code profile.
    *methods.add(7) = preedit_text as Ptr;
    *methods.add(8) = filter as Ptr;
    *methods.add(9) = enter as Ptr;
    *methods.add(10) = leave as Ptr;
    *methods.add(11) = reset as Ptr;
}
unsafe fn register(module: Ptr, major: usize) -> Type {
    let parent = gtk_im_context_get_type();
    let mut base = Query::default();
    let mut obj = Query::default();
    g_type_query(parent, &mut base);
    // GTK2 kept GtkObjectClass padding for binary compatibility even
    // though the instance derives from GObject.
    let class_parent = if major == 2 {
        let Some(get) = symbol!("gtk_object_get_type", unsafe extern "C" fn() -> Type) else {
            return 0;
        };
        get()
    } else {
        g_type_parent(parent)
    };
    g_type_query(class_parent, &mut obj);
    if obj.class == 0
        || (base.class as usize) < obj.class as usize + 11 * std::mem::size_of::<Ptr>()
    {
        return 0;
    }
    nboard::settings::watch(app());
    ENABLED.store(nboard::settings::starts_vietnamese(app()), Relaxed);
    PARENT.store(obj.class as usize, Relaxed);
    MAJOR.store(major, Relaxed);
    let info = Info {
        class_size: base.class as u16,
        base_init: nil(),
        base_finalize: nil(),
        class_init: class_init as Ptr,
        class_finalize: nil(),
        class_data: nil(),
        instance_size: base.instance as u16,
        prealloc: 0,
        instance_init: init as Ptr,
        values: nil(),
    };
    let ty = g_type_module_register_type(module, parent, cstr!("NBoardContext"), &info, 0);
    TYPE.store(ty, Relaxed);
    ty
}

#[no_mangle]
pub unsafe extern "C" fn im_module_init(module: Ptr) {
    let major = if symbol!("gtk_get_major_version", unsafe extern "C" fn() -> u32).is_some() {
        3
    } else {
        2
    };
    register(module, major);
}
#[no_mangle]
pub extern "C" fn im_module_exit() {}
#[no_mangle]
pub unsafe extern "C" fn im_module_create(id: Str) -> Ptr {
    if id.is_null() || CStr::from_ptr(id).to_bytes() != b"nboard" {
        return nil();
    }
    // Stock VS Code used to fall back to GtkIMContextSimple's plain key
    // path here, with NBOARD_PREEDIT=1 opting back into composition. It
    // now always gets NBoard's own context instead, which reads Monaco's
    // field directly over ATK, dedicated profile or not. Every other
    // program already got this same context; process() still decides
    // per keystroke, from the accessible tree, whether to compose instead.
    g_object_new(TYPE.load(Relaxed), std::ptr::null::<c_char>())
}

#[repr(transparent)]
struct Description([Str; 5]);
#[repr(transparent)]
struct ModuleList([Ptr; 1]);
// Read-only tables pointing exclusively to static strings or other tables.
unsafe impl Sync for Description {}
unsafe impl Sync for ModuleList {}
static DESC: Description = Description([
    cstr!("nboard"),
    cstr!("NBoard Telex"),
    cstr!("nboard"),
    cstr!(""),
    cstr!("vi"),
]);
static TABLE: ModuleList = ModuleList([addr_of!(DESC) as Ptr]);
#[no_mangle]
pub unsafe extern "C" fn im_module_list(out: *mut Ptr, count: *mut i32) {
    *out = addr_of!(TABLE) as Ptr;
    *count = 1;
}

#[no_mangle]
pub unsafe extern "C" fn g_io_module_load(module: Ptr) {
    if let Some(add) = symbol!(
        "g_io_extension_point_implement",
        unsafe extern "C" fn(Str, Type, Str, i32) -> Ptr
    ) {
        let ty = register(module, 4);
        if ty != 0 {
            add(cstr!("gtk-im-module"), ty, cstr!("nboard"), 0);
        }
    }
}
#[no_mangle]
pub extern "C" fn g_io_module_unload(_: Ptr) {}
#[no_mangle]
pub unsafe extern "C" fn g_io_module_query() -> *mut Str {
    let names = g_malloc0(std::mem::size_of::<Str>() * 2).cast::<Str>();
    *names = g_strdup(cstr!("gtk-im-module"));
    names
}
mod accessible;
mod office;
mod peer;
mod preedit;
mod startup;
mod webkit;
mod x11;
unsafe fn is_widget(w: Ptr, name: Str) -> bool {
    extern "C" {
        fn g_type_from_name(name: Str) -> Type;
    }
    if w.is_null() {
        return false;
    }
    let ty = g_type_from_name(name);
    ty != 0 && g_type_check_instance_is_a(w, ty) != 0
}

// Send the complete change as one byte stream to the active terminal.
// The PTY preserves order even under load. No shell command is executed here.
unsafe fn terminal(w: Ptr, edit: &nboard::Edit) -> bool {
    let Some(feed) = symbol!(
        "vte_terminal_feed_child",
        unsafe extern "C" fn(Ptr, Str, isize)
    ) else {
        return false;
    };
    let mut bytes = vec![0x7fu8; edit.remove];
    bytes.extend_from_slice(edit.text.as_bytes());
    feed(w, bytes.as_ptr().cast(), bytes.len() as isize);
    true
}

// Firefox's address bar completes a typed prefix and selects the rest. A
// BackSpace removes only that rest, so "do" + w became "doơ". The bar runs in
// this process. Before Firefox 162 it reports at once whether the letter before
// the caret is still there. A page answers later and never matches this pattern.
unsafe fn moz_delete(ctx: Ptr, s: &State, w: Ptr, event: Ptr, n: i32) -> bool {
    let report = || {
        let mut found = None;
        surrounding(ctx, |left, right, _| {
            found = Some((left.to_owned(), right.to_owned()));
        });
        found
    };
    let before = report();
    let typed = s.moz_typed.take();
    if let (Some(typed), Some((left, right))) = (&typed, &before) {
        if completed(typed, left, right, CLICKS.load(Relaxed)) {
            return web_delete(w, event, n + 1);
        }
    }
    if !web_delete(w, event, 1) {
        return false;
    }
    let rest = match (before, report()) {
        (Some((left, right)), Some(after))
            if after.0 == left && after.1.len() < right.len() && right.ends_with(&after.1) =>
        {
            n
        }
        _ => n - 1,
    };
    rest == 0 || web_delete(w, event, rest)
}

// Text behind the caret stays the same while letters are typed before it. A
// completion is used up letter by letter, or was not there before. A letter
// typed over a selection also leaves less text behind it, but the end of the
// same text: "xanh mới" becomes " mới".
fn completed(typed: &(String, String, usize), left: &str, right: &str, clicks: usize) -> bool {
    let (expected, behind, clicked) = typed;
    let replaced = behind.strip_suffix(right).is_some_and(|gone| {
        let used = expected.chars().next_back().map(char::to_lowercase);
        let mut gone = gone.chars();
        let first = gone.next().map(char::to_lowercase);
        gone.next().is_some() || !first.into_iter().flatten().eq(used.into_iter().flatten())
    });
    !right.is_empty() && right != behind && !replaced && left == expected && clicks == *clicked
}

// WebKitGTK versions that don't implement delete-surrounding still accept
// key events on their widget. Copy the GTK3 event, including device and seat.
unsafe fn web_delete(w: Ptr, event: Ptr, n: i32) -> bool {
    if MAJOR.load(Relaxed) != 3 {
        return false;
    }
    let Some(copy) = symbol!("gdk_event_copy", unsafe extern "C" fn(Ptr) -> Ptr) else {
        return false;
    };
    let Some(dispatch) = symbol!("gtk_widget_event", unsafe extern "C" fn(Ptr, Ptr) -> i32) else {
        return false;
    };
    let Some(free) = symbol!("gdk_event_free", unsafe extern "C" fn(Ptr)) else {
        return false;
    };
    let e = copy(event);
    if e.is_null() {
        return false;
    }
    let k = &mut *e.cast::<Event>();
    k.key = 0xff08;
    k.code = 22;
    k.state = 0;
    if !k.string.is_null() {
        g_free(k.string.cast_mut().cast());
    }
    k.string = g_strdup(cstr!("\x08"));
    k.len = 1;
    for _ in 0..n {
        k.kind = 8;
        dispatch(w, e);
        k.kind = 9;
        dispatch(w, e);
    }
    free(e);
    true
}

#[cfg(test)]
mod tests {
    use super::{completed, hides_line, restore_spaces};

    #[test]
    fn only_hidden_lines_are_secret() {
        let (icanon, echo) = (0o2, 0o10);
        assert!(hides_line(icanon));
        // A program that echoes, and a shell that edits the line itself.
        assert!(!hides_line(icanon | echo) && !hides_line(0) && !hides_line(echo));
    }

    #[test]
    fn only_a_completion_changes_behind_the_caret() {
        let typed = |left: &str, right: &str| (left.to_owned(), right.to_owned(), 1);
        assert!(completed(&typed("d", ""), "d", "ocs.vn/", 1));
        assert!(completed(&typed("do", "ocs.vn/"), "do", "cs.vn/", 1));
        // Letters typed inside a word or between brackets.
        assert!(!completed(&typed("đâ", "y"), "đâ", "y", 1));
        assert!(!completed(&typed("(a", ")"), "(a", ")", 1));
        // A letter over the selected "xanh" of "áo xanh mới".
        assert!(!completed(&typed("áo d", "xanh mới"), "áo d", " mới", 1));
        assert!(!completed(&typed("d", "x mới"), "d", " mới", 1));
        // The caret moved meanwhile, or the report is late.
        assert!(!completed(&typed("đây", ""), "đâ", "y", 1));
        assert!(!completed(&typed("d", ""), "d", "ocs.vn/", 2));
        assert!(!completed(&typed("do", "ocs.vn/"), "d", "ocs.vn/", 1));
        assert!(!completed(&typed("do", ""), "do", "", 1));
    }

    #[test]
    fn spaces_left_out_before_the_caret_are_kept() {
        let keep = |prefix, left| restore_spaces(prefix, left, "", false);
        // LibreOffice: "Abc " is reported as "Abc", "đài " as "Đài".
        assert_eq!(keep("Abc ", "Abc").as_deref(), Some("Abc "));
        assert_eq!(keep("đài ", "Đài").as_deref(), Some("Đài "));
        assert_eq!(keep("x  ", "x").as_deref(), Some("x  "));
        // The report covers more or less text than the session.
        assert_eq!(
            keep("là đài ", "đây là Đài").as_deref(),
            Some("đây là Đài ")
        );
        assert_eq!(keep("đây là đài ", "Đài").as_deref(), Some("Đài "));
        // A real edit, a click elsewhere or no typed space: trust the app.
        assert_eq!(keep("đài ", "đà"), None);
        assert_eq!(keep("đài ", "xin"), None);
        assert_eq!(keep("đài", "đài"), None);
        assert_eq!(keep(" ", ""), None);
        assert_eq!(keep("đài ", ""), None);
        assert_eq!(restore_spaces("đài ", "đài", " sau", false), None);
        assert_eq!(restore_spaces("đài ", "đài", "", true), None);
    }
}
