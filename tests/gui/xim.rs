//! Real X11 input on GTK 3's XIM backend. The session-wide
//! endpoint must leave button events with GTK even without a companion.
use super::*;
use std::mem::MaybeUninit;

type Iter = [usize; 14];
extern "C" {
    fn gdk_window_get_origin(window: P, x: *mut i32, y: *mut i32) -> i32;
    fn gtk_widget_set_size_request(w: P, width: i32, height: i32);
    fn gtk_entry_set_input_purpose(w: P, purpose: i32);
    fn gtk_text_view_set_input_purpose(w: P, purpose: i32);
    fn gtk_text_view_new() -> P;
    fn gtk_text_view_get_buffer(w: P) -> P;
    fn gtk_text_view_get_window(w: P, kind: i32) -> P;
    fn gtk_text_view_get_iter_location(w: P, iter: *const Iter, rect: *mut i32);
    fn gtk_text_buffer_set_text(b: P, text: *const c_char, n: i32);
    fn gtk_text_buffer_get_iter_at_offset(b: P, iter: *mut Iter, pos: i32);
    fn gtk_text_buffer_get_insert(b: P) -> P;
    fn gtk_text_buffer_get_iter_at_mark(b: P, iter: *mut Iter, mark: P);
    fn gtk_text_iter_get_offset(iter: *const Iter) -> i32;
    fn gtk_text_iter_get_char(iter: *const Iter) -> u32;
    fn gtk_text_iter_forward_char(iter: *mut Iter) -> i32;
}

pub(super) unsafe fn entry(
    d: P,
    w: P,
    set: impl Fn(&str),
    send: impl Fn(&str),
    check: impl Fn(&str, &str),
) {
    // An empty context packet alone cannot protect a password. The
    // keystrokes themselves must bypass Telex, even without a focus change.
    set("");
    gtk_entry_set_visibility(w, 0);
    check("ddaauf", "ddaauf");
    gtk_entry_set_visibility(w, 1);
    for purpose in [8, 9, 2] {
        set("");
        gtk_entry_set_input_purpose(w, purpose);
        check("ddaauf", "ddaauf");
    }
    gtk_entry_set_input_purpose(w, 0);
    set("");
    check("ddaauf", "đầu");

    // No event loop turns between movements and the first Telex key.
    let left = || {
        for _ in 0..5 {
            chromium::key(d, 0xff51, false);
        }
    };
    set("mua dầu cuối");
    pump();
    left();
    check("ds", "mua đấu cuối");
    set("ban");
    gtk_editable_set_position(w, 0);
    pump();
    chromium::key(d, 0xff57, false);
    check("s", "bán");
    set("");
    pump();
    send("daauf cuoi");
    left();
    check("ds", "đấu cuoi");
    set("");
    check("windows truowngf", "windows trường");
    println!("PASS XIM private fields, caret movement and queued edits");
}

pub(super) unsafe fn click(d: P, window: P, dx: i32, dy: i32) {
    let (mut x, mut y) = (0, 0);
    assert_ne!(gdk_window_get_origin(window, &mut x, &mut y), 0);
    assert_ne!(XTestFakeMotionEvent(d, -1, x + dx, y + dy, 0), 0);
    for down in [1, 0] {
        assert_ne!(XTestFakeButtonEvent(d, 1, down, 0), 0);
    }
    XSync(d, 0);
}

unsafe fn text(b: P) -> String {
    let mut iter = MaybeUninit::<Iter>::uninit();
    gtk_text_buffer_get_iter_at_offset(b, iter.as_mut_ptr(), 0);
    let mut s = String::new();
    for _ in 0..64 {
        let c = gtk_text_iter_get_char(iter.as_ptr());
        if c == 0 {
            break;
        }
        s.push(char::from_u32(c).unwrap());
        if gtk_text_iter_forward_char(iter.as_mut_ptr()) == 0 {
            break;
        }
    }
    s
}

pub(super) unsafe fn multiline(d: P, companion: bool, send: impl Fn(&str)) {
    let win = gtk_window_new(0);
    let view = gtk_text_view_new();
    gtk_widget_set_size_request(view, 420, 140);
    gtk_container_add(win, view);
    gtk_widget_show_all(win);
    gtk_window_present(win);
    gtk_widget_grab_focus(view);
    pump();
    XSetInputFocus(d, gdk_x11_window_get_xid(gtk_widget_get_window(win)), 2, 0);
    XSync(d, 0);
    pump();
    let b = gtk_text_view_get_buffer(view);
    let prefix = "thử\n🙂 dầu";
    let offset = prefix.chars().count() as i32;
    let content = CString::new(format!("{prefix} cuối")).unwrap();
    gtk_text_buffer_set_text(b, content.as_ptr(), -1);
    pump();
    let mut iter = MaybeUninit::<Iter>::uninit();
    gtk_text_buffer_get_iter_at_offset(b, iter.as_mut_ptr(), offset);
    let mut rect = [0; 4];
    gtk_text_view_get_iter_location(view, iter.as_ptr(), rect.as_mut_ptr());
    let window = gtk_text_view_get_window(view, 2); // GTK_TEXT_WINDOW_TEXT
    assert!(!window.is_null());
    click(d, window, rect[0], rect[1] + rect[3] / 2);
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        pump();
        gtk_text_buffer_get_iter_at_mark(b, iter.as_mut_ptr(), gtk_text_buffer_get_insert(b));
        if gtk_text_iter_get_offset(iter.as_ptr()) == offset {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "XIM intercepted the GtkTextView click"
        );
    }
    if companion {
        send("ds");
        let deadline = Instant::now() + Duration::from_secs(3);
        while text(b) != "thử\n🙂 đấu cuối" && Instant::now() < deadline {
            pump();
        }
        assert_eq!(text(b), "thử\n🙂 đấu cuối");
        gtk_text_view_set_input_purpose(view, 8);
        gtk_text_buffer_set_text(b, b"\0".as_ptr().cast(), 0);
        send("ddaauf");
        let deadline = Instant::now() + Duration::from_secs(3);
        while text(b) != "ddaauf" && Instant::now() < deadline {
            pump();
        }
        assert_eq!(text(b), "ddaauf");
    }
    gtk_widget_destroy(win);
    println!("PASS XIM multiline click, companion={companion}");
}
