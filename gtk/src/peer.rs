//! What this library does as a general module of GTK 3. For nboard xim there is
//! no listening socket. Only the launcher has the other end of this socketpair.
use super::*;
use std::ffi::c_int;
#[path = "xim.rs"]
mod xim;

#[repr(C)]
#[derive(Default)]
struct Credentials {
    pid: i32,
    uid: u32,
    gid: u32,
}

extern "C" {
    fn getppid() -> i32;
    fn getuid() -> u32;
    fn getsockopt(fd: i32, level: i32, opt: i32, value: Ptr, size: *mut u32) -> i32;
    fn fcntl(fd: i32, op: i32, ...) -> i32;
    fn send(fd: i32, data: *const u8, len: usize, flags: i32) -> isize;
}

// GTK owns the main loop and invokes this on its UI thread. Never take
// ownership of a numeric descriptor supplied by the process environment.
#[no_mangle]
pub unsafe extern "C" fn gtk_module_init(_: *mut c_int, _: *mut *mut *mut c_char) {
    describe();
    if std::env::var_os("GTK_IM_MODULE").as_deref() != Some("xim".as_ref()) {
        return;
    }
    let Some(fd) = std::env::var("NBOARD_XIM_FD")
        .ok()
        .and_then(|v| v.parse::<i32>().ok())
        .filter(|fd| *fd >= 3)
    else {
        return;
    };
    let mut kind = 0i32;
    let mut bytes = 4u32;
    if getsockopt(fd, 1, 3, std::ptr::addr_of_mut!(kind).cast(), &mut bytes) != 0 || kind != 2 {
        return;
    }
    let mut cred = Credentials::default();
    let mut size = std::mem::size_of::<Credentials>() as u32;
    // Linux SOL_SOCKET / SO_PEERCRED. Ignore inherited environment variables
    // in other processes. Prevent inheritance by future execs of this one.
    if getsockopt(fd, 1, 17, std::ptr::addr_of_mut!(cred).cast(), &mut size) != 0
        || size != std::mem::size_of::<Credentials>() as u32
        || cred.pid != getppid()
        || cred.uid != getuid()
        || fcntl(fd, 2, 1) != 0
    {
        return;
    }
    xim::listen(fd);
}

/// On Wayland GTK 3.24.33 of Ubuntu 22.04 and 3.24.34 do not say that a field
/// is for a password. NBoard then asks the accessibility service, and asked
/// GTK for this module if programs here are told not to connect to it.
unsafe fn describe() {
    extern "C" {
        static mut environ: *mut *mut c_char;
        fn g_type_name_from_instance(object: Ptr) -> Str;
    }
    // GTK 2 has no such versions.
    let number = |f: Option<unsafe extern "C" fn() -> u32>| f.map_or(0, |f| f());
    let minor = number(symbol!(
        "gtk_get_minor_version",
        unsafe extern "C" fn() -> u32
    ));
    let micro = number(symbol!(
        "gtk_get_micro_version",
        unsafe extern "C" fn() -> u32
    ));
    let display = symbol!("gdk_display_get_default", unsafe extern "C" fn() -> Ptr);
    let display = display.map_or(nil(), |f| f());
    if !mute(minor, micro)
        || display.is_null()
        || CStr::from_ptr(g_type_name_from_instance(display)).to_bytes() != b"GdkWaylandDisplay"
    {
        return;
    }
    let Some(connect) = symbol!(
        "atk_bridge_adaptor_init",
        unsafe extern "C" fn(Ptr, Ptr) -> i32
    ) else {
        return;
    };
    // Other threads may read the environment. They see the old list or this
    // one, and neither is ever changed or freed.
    let old = environ;
    if old.is_null() {
        return;
    }
    let all = (0..).map(|i| *old.add(i)).take_while(|v| !v.is_null());
    let is = |v: &*mut c_char| CStr::from_ptr(*v).to_bytes().starts_with(b"NO_AT_BRIDGE=");
    let mut rest: Vec<_> = all.collect();
    let before = rest.len();
    rest.retain(|v| !is(v));
    if rest.len() == before {
        return;
    }
    rest.push(std::ptr::null_mut());
    environ = Box::leak(rest.into_boxed_slice()).as_mut_ptr();
    connect(nil(), nil());
    // Programs started from here are told the same as before.
    environ = old;
}

fn mute(minor: u32, micro: u32) -> bool {
    minor == 24 && (33..35).contains(&micro)
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_versions_that_say_nothing_are_helped() {
        assert!(super::mute(24, 33) && super::mute(24, 34));
        assert!(!super::mute(24, 32) && !super::mute(24, 35) && !super::mute(22, 33));
    }
}
