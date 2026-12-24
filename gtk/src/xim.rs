//! Local GTK 3 companion for direct nboard xim launches. Only the
//! focused widget supplies context, on the first edit after a change
//! of focus, a click or a caret movement.
use super::*;
use std::mem::MaybeUninit;

// GtkTextIter is opaque and caller-allocated. Its GTK 3 public ABI has
// five pointers and nine gint fields, with pointer alignment.
#[repr(C)]
struct Iter {
    storage: [usize; 14],
}
extern "C" {
    fn gtk_widget_get_type() -> Type;
    fn gtk_widget_has_focus(w: Ptr) -> i32;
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
    fn g_signal_connect_data(
        w: Ptr,
        name: Str,
        cb: *const (),
        data: Ptr,
        drop: Ptr,
        flags: u32,
    ) -> usize;
    fn g_object_set(w: Ptr, key: Str, ...);
    fn g_value_get_object(val: Ptr) -> Ptr;
    fn g_object_set_data(w: Ptr, key: Str, val: Ptr);
    fn gtk_editable_get_position(w: Ptr) -> i32;
    fn gtk_editable_get_editable(w: Ptr) -> i32;
    fn gtk_editable_get_chars(w: Ptr, start: i32, end: i32) -> *mut c_char;
    fn gtk_text_view_get_editable(w: Ptr) -> i32;
    fn gtk_text_buffer_get_insert(buf: Ptr) -> Ptr;
    fn gtk_text_buffer_get_iter_at_mark(buf: Ptr, iter: *mut Iter, mark: Ptr);
    fn gtk_text_iter_get_offset(iter: *const Iter) -> i32;
    fn gtk_text_iter_backward_chars(iter: *mut Iter, count: i32) -> i32;
    fn gtk_text_iter_get_visible_slice(start: *const Iter, end: *const Iter) -> *mut c_char;
}
pub(super) unsafe fn listen(fd: i32) {
    // Older GTK lacks input-purpose and input-hints. Do not request
    // context unless we can check these properties on both widgets.
    if !symbol!("gtk_get_major_version", unsafe extern "C" fn() -> u32).is_some_and(|v| v() == 3)
        || !symbol!("gtk_get_minor_version", unsafe extern "C" fn() -> u32)
            .is_some_and(|v| v() >= 6)
    {
        return;
    }
    let ty = gtk_widget_get_type();
    let class = g_type_class_ref(ty);
    if class.is_null() {
        return;
    }
    for name in [cstr!("button-press-event"), cstr!("focus-in-event")] {
        let id = g_signal_lookup(name, ty);
        if id != 0 {
            g_signal_add_emission_hook(id, 0, arm, fd as Ptr, nil());
        }
    }
    g_type_class_unref(class);
}

unsafe extern "C" fn arm(_: Ptr, n: u32, values: Ptr, data: Ptr) -> i32 {
    if n == 0 || values.is_null() {
        return 1;
    }
    let w = g_value_get_object(values);
    if w.is_null() {
        return 1;
    }
    let entry = g_type_check_instance_is_a(w, gtk_entry_get_type()) != 0;
    if !entry && g_type_check_instance_is_a(w, gtk_text_view_get_type()) == 0 {
        return 1;
    }
    if g_object_get_data(w, cstr!("nboard-xim-handler")).is_null() {
        g_object_set_data(w, cstr!("nboard-xim-handler"), data);
        for name in [cstr!("notify::input-purpose"), cstr!("notify::input-hints")] {
            g_signal_connect_data(w, name, protect as *const (), data, nil(), 0);
        }
        if entry {
            for name in [
                cstr!("notify::cursor-position"),
                cstr!("notify::selection-bound"),
            ] {
                g_signal_connect_data(w, name, moved as *const (), data, nil(), 0);
            }
            g_signal_connect_data(
                w,
                cstr!("notify::visibility"),
                protect as *const (),
                data,
                nil(),
                0,
            );
        }
        g_signal_connect_data(
            w,
            cstr!("key-press-event"),
            press as *const (),
            data,
            nil(),
            0,
        );
    }
    protect(w, nil(), data);
    1
}

// XIM does not know the purpose of a widget. Temporarily switch only
// default/XIM widgets to GTK's built-in context so no keys from a
// protected field are sent to NBoard. Preserve app-specific choices.
static EXPLICIT_XIM: u8 = 0;

unsafe extern "C" fn protect(w: Ptr, _: Ptr, data: Ptr) {
    let private = hidden_entry(w) || private_input(input_properties(w));
    let explicit = addr_of!(EXPLICIT_XIM).cast_mut().cast();
    let old = g_object_get_data(w, cstr!("nboard-xim-simple"));
    g_object_set_data(
        w,
        cstr!("nboard-xim-read"),
        if private { nil() } else { data },
    );
    if !private && old.is_null() {
        return;
    }
    let mut current: Str = std::ptr::null();
    g_object_get(
        w,
        cstr!("im-module"),
        &mut current,
        std::ptr::null::<c_char>(),
    );
    let name = if current.is_null() {
        None
    } else {
        Some(CStr::from_ptr(current).to_bytes())
    };
    let change = if private && (name.is_none() || name == Some(b"xim")) {
        g_object_set_data(
            w,
            cstr!("nboard-xim-simple"),
            if name.is_none() { data } else { explicit },
        );
        Some(cstr!("gtk-im-context-simple"))
    } else if !private {
        g_object_set_data(w, cstr!("nboard-xim-simple"), nil());
        (name == Some(b"gtk-im-context-simple")).then_some(if old == explicit {
            cstr!("xim")
        } else {
            std::ptr::null()
        })
    } else {
        None
    };
    g_free(current.cast_mut().cast());
    if let Some(name) = change {
        g_object_set(w, cstr!("im-module"), name, std::ptr::null::<c_char>());
    }
}

unsafe extern "C" fn moved(w: Ptr, _: Ptr, data: Ptr) {
    if g_object_get_data(w, cstr!("nboard-xim-busy")).is_null()
        && g_object_get_data(w, cstr!("nboard-xim-simple")).is_null()
    {
        // Programmatic caret changes can replace the whole line. During
        // event dispatch these notifications also fire for XIM's own
        // asynchronous commits and must not reset the Telex spelling.
        // This shared object also loads in GTK 4, where these GTK 3
        // symbols no longer exist. Resolve them only on this path.
        let (Some(current), Some(free)) = (
            symbol!("gtk_get_current_event", unsafe extern "C" fn() -> Ptr),
            symbol!("gdk_event_free", unsafe extern "C" fn(Ptr)),
        ) else {
            return;
        };
        let event = current();
        if event.is_null() {
            g_object_set_data(w, cstr!("nboard-xim-read"), data);
        } else {
            free(event);
        }
    }
}

unsafe extern "C" fn drained(w: Ptr) -> i32 {
    g_object_set_data(w, cstr!("nboard-xim-busy"), nil());
    0
}

unsafe extern "C" fn press(w: Ptr, e: *const Event, data: Ptr) -> i32 {
    let Some(e) = e.as_ref() else {
        return 0;
    };
    if (0xffe1..=0xffee).contains(&e.key)
        || !g_object_get_data(w, cstr!("nboard-xim-simple")).is_null()
    {
        return 0;
    }
    if e.kind != 8
        || e.synthetic != 0
        || e.time == 0
        || e.code > 255
        || e.window.is_null()
        || gtk_widget_has_focus(w) == 0
    {
        return 0;
    }
    let busy = !g_object_get_data(w, cstr!("nboard-xim-busy")).is_null();
    if matches!(e.key, 0xff50..=0xff57 | 0xff95..=0xff9c) {
        // The XIM echo has the original X11 timestamp. It can arrive
        // after an idle turn, even behind newer physical keys. Let it
        // reach the IM context for acknowledgement. Also keep repeats
        // sharing the same millisecond on the same path.
        let sent = g_object_get_data(w, cstr!("nboard-xim-nav")) as u32;
        if sent != 0 && e.time.wrapping_sub(sent) as i32 <= 0 {
            return 0;
        }
        // XIM forwards navigation asynchronously. With no outstanding
        // edits, use GTK's key binding now so the very next key sees
        // the moved caret. Otherwise keep the entire burst in XIM order.
        if busy {
            g_object_set_data(w, cstr!("nboard-xim-nav"), e.time as Ptr);
            return 0;
        }
        g_object_set_data(w, cstr!("nboard-xim-read"), data);
        if e.state & 0x1c00_00cc == 0 {
            if let Some(activate) = symbol!(
                "gtk_bindings_activate_event",
                unsafe extern "C" fn(Ptr, *const Event) -> i32
            ) {
                if activate(w, e) != 0 {
                    return 1;
                }
            }
        }
        g_object_set_data(w, cstr!("nboard-xim-nav"), e.time as Ptr);
        return 0;
    }
    if !busy {
        extern "C" {
            fn g_idle_add_full(
                priority: i32,
                cb: unsafe extern "C" fn(Ptr) -> i32,
                data: Ptr,
                drop: unsafe extern "C" fn(Ptr),
            ) -> u32;
            fn g_object_ref(ptr: Ptr) -> Ptr;
            fn g_object_unref(ptr: Ptr);
        }
        g_object_set_data(w, cstr!("nboard-xim-busy"), data);
        g_idle_add_full(200, drained, g_object_ref(w), g_object_unref);
    }
    if g_object_get_data(w, cstr!("nboard-xim-read")).is_null() {
        return 0;
    }
    g_object_set_data(w, cstr!("nboard-xim-read"), nil());
    let edit = match Key::from_sym(e.key, e.state) {
        Key::Char(c) if c.is_ascii_alphabetic() => true,
        Key::Backspace => true,
        _ => false,
    };
    let Some(xid) = symbol!("gdk_x11_window_get_xid", unsafe extern "C" fn(Ptr) -> usize) else {
        return 0;
    };
    let Some(kind) = symbol!("gdk_x11_window_get_type", unsafe extern "C" fn() -> Type) else {
        return 0;
    };
    if g_type_check_instance_is_a(e.window, kind()) == 0 {
        return 0;
    }
    let mut packet = [0u8; 73];
    packet[..4].copy_from_slice(&(xid(e.window) as u32).to_ne_bytes());
    packet[4..8].copy_from_slice(&e.time.to_ne_bytes());
    packet[8] = e.code as u8;
    let mut len = 9;
    if let Some(left) = (edit && !selected(w)).then(|| word(w)).flatten() {
        packet[9..9 + left.len()].copy_from_slice(left.as_bytes());
        len += left.len();
    }
    // An empty payload invalidates the old word without disclosing text.
    // MSG_DONTWAIT | MSG_NOSIGNAL. Never block this application's UI.
    send(data as i32, packet.as_ptr(), len, 0x4040);
    0
}

unsafe fn word(w: Ptr) -> Option<String> {
    let (purpose, hints) = input_properties(w);
    if !matches!(purpose, 0 | 1 | 7) || hints & 2048 != 0 {
        return None;
    }
    // One extra scalar distinguishes a long, partially read word from
    // a complete candidate. Never edit across hidden text or a selection.
    let (raw, count) = if g_type_check_instance_is_a(w, gtk_entry_get_type()) != 0 {
        if gtk_entry_get_visibility(w) == 0 || gtk_editable_get_editable(w) == 0 {
            return None;
        }
        let pos = gtk_editable_get_position(w);
        if pos <= 0 {
            return None;
        }
        let n = pos.min(17);
        (gtk_editable_get_chars(w, pos - n, pos), n)
    } else {
        if gtk_text_view_get_editable(w) == 0 {
            return None;
        }
        let buf = gtk_text_view_get_buffer(w);
        let mark = gtk_text_buffer_get_insert(buf);
        let mut begin = MaybeUninit::<Iter>::uninit();
        let mut end = MaybeUninit::<Iter>::uninit();
        gtk_text_buffer_get_iter_at_mark(buf, end.as_mut_ptr(), mark);
        let pos = gtk_text_iter_get_offset(end.as_ptr());
        if pos <= 0 {
            return None;
        }
        let n = pos.min(17);
        gtk_text_buffer_get_iter_at_mark(buf, begin.as_mut_ptr(), mark);
        gtk_text_iter_backward_chars(begin.as_mut_ptr(), n);
        (
            gtk_text_iter_get_visible_slice(begin.as_ptr(), end.as_ptr()),
            n,
        )
    };
    if raw.is_null() {
        return None;
    }
    let result = CStr::from_ptr(raw)
        .to_str()
        .ok()
        .filter(|v| v.chars().count() == count as usize)
        .map(nboard::correction_prefix)
        .filter(|s| !s.is_empty() && s.chars().count() <= 16)
        .map(str::to_owned);
    g_free(raw.cast());
    result
}
