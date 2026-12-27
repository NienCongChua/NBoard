//! Optional GTK 3 companion for nboard xim. There is no
//! listening socket. Only the launcher has the other end of this socketpair.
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
