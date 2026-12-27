//! Opt-in companion for a single Chromium process. No path is bound and
//! no other process needs to listen on a desktop bus for key events.
use std::ffi::{c_char, c_void, OsString};
use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::UnixDatagram;
use std::os::unix::process::CommandExt;
use std::process::Command;

pub struct Browser {
    socket: UnixDatagram,
    ready: bool,
    serial: u64,
    started: bool,
}

pub enum Reply {
    Ignore,
    Context(Option<String>),
    Closed,
}

impl Browser {
    pub fn open(args: Vec<OsString>) -> io::Result<Self> {
        let exe = std::env::current_exe()?;
        let base = exe
            .parent()
            .ok_or_else(|| io::Error::other("Missing executable directory"))?;
        let module = [
            base.join("gtk/4.0.0/immodules/libim-nboard.so"),
            base.join("libnboard_gtk.so"),
        ]
        .into_iter()
        .find(|file| file.is_file())
        .ok_or_else(|| io::Error::other("Missing NBoard GTK module"))?;
        // Chromium can discard GTK_MODULES before initializing GTK. Use the
        // GTK 3 list for this companion and leave the shared list untouched.
        let mut modules = vec![module];
        if let Some(other) = std::env::var_os("GTK3_MODULES") {
            modules.extend(std::env::split_paths(&other));
        }
        let (socket, peer) = UnixDatagram::pair()?;
        socket.set_nonblocking(true)?;
        let fd = peer.as_raw_fd();
        if fd < 3 {
            return Err(io::Error::other("A standard descriptor is closed"));
        }
        let mut app = Command::new("chromium");
        app.args([
            "--ozone-platform=wayland",
            "--enable-wayland-ime",
            "--wayland-text-input-version=3",
            "--gtk-version=3",
            "--force-renderer-accessibility",
        ])
        .args(args)
        .env(
            "GTK3_MODULES",
            std::env::join_paths(modules).map_err(io::Error::other)?,
        )
        .env("NBOARD_CHROMIUM_FD", fd.to_string())
        .env("GTK_IM_MODULE", "wayland")
        .env("GDK_BACKEND", "wayland");
        // Clear FD_CLOEXEC only for this end and only in the child.
        unsafe {
            app.pre_exec(move || {
                extern "C" {
                    fn fcntl(fd: i32, op: i32, ...) -> i32;
                }
                if fcntl(fd, 2, 0) == 0 {
                    Ok(())
                } else {
                    Err(io::Error::last_os_error())
                }
            });
        }
        // Reap the browser and wake an idle compositor loop as soon as
        // this particular process exits, even when it reused an old window.
        let mut child = app.spawn()?;
        std::thread::Builder::new()
            .name("nboard-chromium".into())
            .stack_size(128 * 1024)
            .spawn(move || {
                let _ = child.wait();
                let _ = peer.send(&[]);
            })?;
        Ok(Self {
            socket,
            ready: false,
            serial: 0,
            started: false,
        })
    }

    pub fn activate(&mut self) {
        if !self.started {
            self.started = true;
            // Chromium publishes the active-frame state after the accessibility
            // registry is initialized. Never wait for the registry on the IM loop.
            let _ = std::thread::Builder::new()
                .name("nboard-atspi".into())
                .spawn(|| unsafe { activate() });
        }
    }

    pub fn request(&mut self) -> Option<u64> {
        if !self.ready {
            return None;
        }
        self.serial = self.serial.wrapping_add(1);
        self.socket.send(&self.serial.to_le_bytes()).ok()?;
        Some(self.serial)
    }

    pub fn fd(&self) -> RawFd {
        self.socket.as_raw_fd()
    }

    pub fn reply(&mut self, pending: Option<u64>) -> Reply {
        let mut msg = [0u8; 138];
        match self.socket.recv(&mut msg) {
            Ok(0) => Reply::Closed,
            Ok(1) if msg[0] == 1 => {
                self.ready = true;
                Reply::Ignore
            }
            Ok(n) => context(&msg[..n], pending),
            Err(_) => Reply::Ignore,
        }
    }
}

// A slow response to an earlier request must never reach a new field.
fn context(msg: &[u8], pending: Option<u64>) -> Reply {
    let Some(serial) = pending else {
        return Reply::Ignore;
    };
    if !(9..=137).contains(&msg.len()) || msg[..8] != serial.to_le_bytes() {
        return Reply::Ignore;
    }
    let prefix = std::str::from_utf8(&msg[9..])
        .ok()
        .filter(|s| msg[8] == 1 && nboard::correction_prefix(s) == *s && s.chars().count() <= 32)
        .map(str::to_owned);
    Reply::Context(prefix)
}

// Optional runtime dependency. Obtain the registry root once, without
// inspecting its applications or registering any accessibility listeners.
unsafe fn activate() {
    type P = *mut c_void;
    #[link(name = "dl")]
    extern "C" {
        fn dlopen(file: *const c_char, flags: i32) -> P;
        fn dlsym(handle: P, symbol: *const c_char) -> P;
    }
    let lib = dlopen(b"libatspi.so.0\0".as_ptr().cast(), 2);
    if lib.is_null() {
        return;
    }
    macro_rules! get {
        ($name:literal,$signature:ty) => {{
            let sym = dlsym(lib, concat!($name, "\0").as_ptr().cast());
            if sym.is_null() {
                return;
            }
            std::mem::transmute::<P, $signature>(sym)
        }};
    }
    let init = get!("atspi_init", unsafe extern "C" fn() -> i32);
    let desktop = get!("atspi_get_desktop", unsafe extern "C" fn(i32) -> P);
    let release = get!("g_object_unref", unsafe extern "C" fn(P));
    let exit = get!("atspi_exit", unsafe extern "C" fn() -> i32);
    if init() == 0 {
        let root = desktop(0);
        if !root.is_null() {
            release(root);
        }
        exit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_send_a_single_word_and_its_trailing_spaces() {
        for (phrase, expected) in [
            ("🙂 xin dầu", "dầu"),
            ("xin dầu  ", "dầu  "),
            ("đầu\u{a0}", "đầu\u{a0}"),
            ("first\nsecond\t", ""),
            ("đầu, ", " "),
            ("🙂", ""),
        ] {
            assert_eq!(nboard::correction_prefix(phrase), expected);
        }
    }

    #[test]
    fn discard_unrequested_and_outdated_browser_replies() {
        let mut bytes = 42u64.to_le_bytes().to_vec();
        bytes.push(1);
        bytes.extend("dầu ".as_bytes());
        assert!(matches!(context(&bytes, None), Reply::Ignore));
        assert!(matches!(context(&bytes, Some(43)), Reply::Ignore));
        assert!(matches!(context(&bytes[..8], Some(42)), Reply::Ignore));
        assert!(matches!(context(&bytes,Some(42)),Reply::Context(Some(p)) if p=="dầu "));
        bytes.extend(b"xyz");
        assert!(matches!(context(&bytes, Some(42)), Reply::Context(None)));
        bytes.truncate(9);
        bytes.push(0xff);
        assert!(matches!(context(&bytes, Some(42)), Reply::Context(None)));
        bytes.truncate(9);
        bytes.extend([b'a'; 33]);
        assert!(matches!(context(&bytes, Some(42)), Reply::Context(None)));
    }
}
