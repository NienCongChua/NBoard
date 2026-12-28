//! Press keys again in the window of this program that has the focus. Unlike
//! Xlib, xcb does not end the program if that window is gone by then.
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
        let conn = find!(lib, "xcb_connect", unsafe extern "C" fn(Str, Ptr) -> Ptr)(nil(), nil());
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

thread_local!(static SERVER: Option<Server> = unsafe { Server::connect() });

/// Whether a window of this program has the focus on an X server.
pub(crate) unsafe fn ready() -> bool {
    press(&[])
}

/// Whether the keys were pressed. GTK calls this on one thread only.
pub(crate) unsafe fn press(keys: &[(u16, u32)]) -> bool {
    SERVER.with(|server| server.as_ref().and_then(|s| s.press(keys)).is_some())
}

/// The key that has this symbol without a modifier.
pub(crate) unsafe fn key_code(sym: u32) -> Option<u16> {
    #[repr(C)]
    struct Place {
        code: u32,
        group: i32,
        level: i32,
    }
    extern "C" {
        fn g_free(p: Ptr);
    }
    let map = symbol!("gdk_keymap_get_default", unsafe extern "C" fn() -> Ptr)?;
    let find = symbol!(
        "gdk_keymap_get_entries_for_keyval",
        unsafe extern "C" fn(Ptr, u32, *mut *mut Place, *mut i32) -> i32
    )?;
    let (mut places, mut count) = (nil(), 0);
    if find(map(), sym, &mut places, &mut count) == 0 || places.is_null() {
        return None;
    }
    let all = std::slice::from_raw_parts(places, usize::try_from(count).unwrap_or(0));
    let code = all.iter().find(|p| p.level == 0).map(|p| p.code);
    g_free(places.cast());
    code.and_then(|code| u16::try_from(code).ok())
}
