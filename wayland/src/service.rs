//! What a password field in an old version of GTK can be recognised by, where
//! the computer lacks it. Without at-spi2-core this is a small accessibility
//! service: programs connect to it just the same, and only NBoard asks them.
//! A GTK 3 program told not to connect (`NO_AT_BRIDGE`) does so all the same once
//! it loads the module of NBoard, which `org.gtk.Settings` can ask it to.
use super::gio::{Bus, Gio, Object, Value, P};
use std::ffi::{c_int, CStr, CString};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

/// The programs that are connected, by the names they were given.
pub struct Programs(Mutex<Vec<(Object, Bus)>>);
static PROGRAMS: OnceLock<Programs> = OnceLock::new();
/// Not if another service turned out to be there.
static OWNED: AtomicBool = AtomicBool::new(true);
static SESSION: OnceLock<Session> = OnceLock::new();

struct Session {
    gio: &'static Gio,
    bus: Mutex<Bus>,
    socket: String,
    address: String,
    module: Option<String>,
}

const REQUEST: &str = "org.freedesktop.DBus.RequestName";
const ROOT: &str = "/org/a11y/atspi/accessible/root";

fn bus() -> Object {
    Object::new("org.freedesktop.DBus", "/org/freedesktop/DBus")
}

impl Programs {
    /// Those that are still there.
    fn list(&self) -> std::sync::MutexGuard<'_, Vec<(Object, Bus)>> {
        let mut list = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        list.retain(|(_, program)| !program.closed());
        list
    }
    pub fn roots(&self) -> Vec<Object> {
        self.list()
            .iter()
            .filter(|(root, _)| !root.path.is_empty())
            .map(|(root, _)| root.clone())
            .collect()
    }
    fn with<T>(&self, name: &str, f: impl FnOnce(&Bus) -> T) -> Option<T> {
        // Another program can come or go while this one thinks.
        let program = {
            let list = self.list();
            let (_, program) = list.iter().find(|(root, _)| root.name == name)?;
            program.again()
        };
        Some(f(&program))
    }
    pub fn pid(&self, name: &str) -> Option<u32> {
        self.with(name, Bus::peer)?
    }
    pub fn call(&self, to: &Object, method: &str, args: &str, ms: i32) -> Option<Value> {
        let there = Object::new("", &to.path);
        self.with(&to.name, |program| program.call(&there, method, args, ms))?
    }
}

/// The programs here, if NBoard is the service they connect to.
pub fn programs() -> Option<&'static Programs> {
    PROGRAMS.get().filter(|_| OWNED.load(Relaxed))
}

/// The versions of GTK 3 that do not describe a field any other way.
fn mute(library: &str) -> bool {
    matches!(library, "libgtk-3.so.0.2404.29" | "libgtk-3.so.0.2404.30")
}

/// Whether programs on this computer use one of them.
fn mute_gtk() -> bool {
    let own = std::env::var_os("LD_LIBRARY_PATH").unwrap_or_default();
    let arch = std::env::consts::ARCH;
    let usual = [
        format!("/usr/lib/{arch}-linux-gnu"),
        "/usr/lib64".into(),
        "/usr/lib".into(),
    ];
    let mut dirs = std::env::split_paths(&own).chain(usual.iter().map(Into::into));
    dirs.any(|dir| {
        let file = std::fs::read_link(dir.join("libgtk-3.so.0"));
        file.is_ok_and(|f| f.file_name().and_then(|n| n.to_str()).is_some_and(mute))
    })
}

/// Prepare before the first program starts.
pub fn start() {
    let _ = std::thread::Builder::new()
        .name("nboard-service".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            if mute_gtk() {
                offer_module();
            }
            let Some(session) = session() else { return };
            // Installed systems use D-Bus activation, even before the
            // keyboard starts. A standalone build may need to start it here.
            if !session.startable("org.a11y.Bus") && !session.running() {
                if let Ok(exe) = std::env::current_exe() {
                    use std::os::unix::process::CommandExt;
                    if let Ok(mut child) = Command::new(exe)
                        .arg("--accessibility")
                        .process_group(0)
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                    {
                        let _ = child.wait();
                    }
                }
            }
        });
}

/// Connections belong to the login session, independent of the keyboard.
pub fn run() {
    let Some(session) = session() else { return };
    if mute_gtk() {
        offer_module();
    }
    let _ = std::thread::Builder::new().spawn(move || loop {
        std::thread::sleep(Duration::from_secs(1));
        if session
            .bus
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .closed()
        {
            let _ = std::fs::remove_file(&session.socket);
            std::process::exit(0);
        }
    });
    unsafe { serve() };
}

/// GTK 3 programs load the module from now on.
fn offer_module() {
    if let Some(session) = session().filter(|s| s.module.is_some()) {
        session.own("org.gtk.Settings");
    }
}

fn module() -> Option<String> {
    let here = std::env::current_exe().ok()?;
    let file = here.parent()?.join("gtk/4.0.0/immodules/libim-nboard.so");
    let path = file.to_str()?;
    // GTK takes a list with colons, and trims it.
    let plain = !path.contains([':', '\n']) && file.is_file();
    plain.then(|| path.to_owned())
}

/// The way D-Bus writes a path.
fn address(path: &str) -> String {
    let mut out = String::from("unix:path=");
    for &b in path.as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.".contains(&b) {
            out.push(char::from(b));
        } else {
            out += &format!("%{b:02x}");
        }
    }
    out
}

fn session() -> Option<&'static Session> {
    if let Some(session) = SESSION.get() {
        return Some(session);
    }
    let gio = unsafe { Gio::load() }?;
    let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
    if !runtime.starts_with('/') {
        return None;
    }
    // Only the user can get there.
    let socket = format!("{runtime}/nboard-accessibility-{}", std::process::id());
    let _ = SESSION.set(Session {
        gio,
        bus: Mutex::new(Bus::session(gio)?),
        address: address(&socket),
        socket,
        module: module(),
    });
    let session = SESSION.get()?;
    let bus = session.bus.lock().ok()?.raw();
    unsafe { (gio.filter)(bus, asked, std::ptr::null_mut(), std::ptr::null_mut()) };
    Some(session)
}

impl Session {
    fn running(&self) -> bool {
        let conn = self.bus.lock().unwrap_or_else(PoisonError::into_inner);
        conn.call(
            &bus(),
            "org.freedesktop.DBus.GetNameOwner",
            "('org.a11y.Bus',)",
            1000,
        )
        .is_some()
    }
    fn startable(&self, name: &str) -> bool {
        let method = "org.freedesktop.DBus.ListActivatableNames";
        let bus_name = bus();
        let bus = self.bus.lock().unwrap_or_else(PoisonError::into_inner);
        let names = bus.call(&bus_name, method, "()", 1000);
        let names = names.and_then(|v| v.at(0)).into_iter();
        names
            .flat_map(Value::parts)
            .any(|n| n.text().as_deref() == Some(name))
    }
    fn own(&self, name: &str) -> bool {
        // Never wait behind another program or take its place, and leave it
        // to one that is made for it.
        let args = format!("('{name}', uint32 {})", 1 | 4);
        let bus_name = bus();
        let bus = self.bus.lock().unwrap_or_else(PoisonError::into_inner);
        let owned = bus.call(&bus_name, REQUEST, &args, 1000);
        // Already owned counts as well.
        matches!(owned.and_then(|v| v.at(0)?.uint()), Some(1 | 4))
    }
}

/// Only returns if that is not possible or there is another service.
unsafe fn serve() -> Option<()> {
    let session = session()?;
    // What does not fit is no socket.
    let path = &session.socket;
    if !path.starts_with('/') || path.len() > 107 {
        return None;
    }

    let gio = session.gio;
    let none = std::ptr::null_mut;
    let address = CString::new(session.address.as_str()).ok()?;
    // New programs are noticed here, and only those of the same user.
    let context = (gio.context)();
    (gio.enter)(context);
    let guid = (gio.guid)();
    let server = (gio.server)(address.as_ptr(), 4, guid, none(), none(), none());
    (gio.free)(guid.cast());
    if server.is_null() {
        return None;
    }
    let signal = b"new-connection\0".as_ptr().cast();
    (gio.signal)(server, signal, connected as P, none(), none(), 0);
    (gio.start)(server);
    // Something may have started the service in another way.
    let _ = PROGRAMS.set(Programs(Mutex::default()));
    if !session.own("org.a11y.Bus") {
        OWNED.store(false, Relaxed);
        (gio.drop)(server);
        let _ = std::fs::remove_file(path);
        return None;
    }
    loop {
        (gio.iterate)(context, 1);
    }
}

static LAST: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn connected(_: P, connection: P, _: P) -> c_int {
    let Some(session) = SESSION.get() else {
        return 0;
    };
    let id = LAST.fetch_add(1, Relaxed) + 1;
    (session.gio.filter)(connection, called, id as P, std::ptr::null_mut());
    // The server only lends it. The list keeps it from now on.
    let program = Bus::keep(connection, session.gio);
    if let Some(programs) = PROGRAMS.get() {
        let name = Object::new(&format!(":1.{id}"), ROOT);
        programs.list().push((name, program));
    }
    1
}

/// A method that was called, with its arguments.
struct Call<'a> {
    member: &'a [u8],
    body: Option<Value>,
}
impl Call<'_> {
    fn text(&self, i: usize) -> Option<String> {
        self.body.as_ref()?.at(i)?.text()
    }
}

/// Answer a method call with a value or an error, and drop the rest.
unsafe fn answer(gio: &'static Gio, to: P, msg: P, find: impl FnOnce(Call) -> Option<String>) {
    const CALL: c_int = 1;
    const NO_REPLY: c_int = 1;
    let member = (gio.member)(msg);
    if (gio.message_type)(msg) != CALL || member.is_null() {
        return;
    }
    let body = (gio.body)(msg);
    let call = Call {
        member: CStr::from_ptr(member).to_bytes(),
        body: (!body.is_null()).then(|| Value((gio.sink)(body), gio)),
    };
    let found = find(call).and_then(|text| gio.value(&text));
    if (gio.flags)(msg) & NO_REPLY != 0 {
        return;
    }
    let reply = match found {
        Some(value) => {
            let reply = (gio.reply)(msg);
            (gio.set_body)(reply, value.0);
            reply
        }
        None => (gio.refuse)(msg, UNKNOWN.as_ptr().cast(), UNKNOWN.as_ptr().cast()),
    };
    if !reply.is_null() {
        let none = std::ptr::null_mut;
        (gio.send)(to, reply, 0, none(), none());
        (gio.drop)(reply);
    }
}
const UNKNOWN: &[u8] = b"org.freedesktop.DBus.Error.UnknownMethod\0";

/// A program calls the bus or the registry, which are both here.
unsafe extern "C" fn called(connection: P, msg: P, incoming: c_int, id: P) -> P {
    let Some(session) = SESSION.get().filter(|_| incoming != 0) else {
        return msg;
    };
    let gio = session.gio;
    const REPLY: c_int = 2;
    const ERROR: c_int = 3;
    if matches!((gio.message_type)(msg), REPLY | ERROR) {
        return msg;
    }
    let name = format!(":1.{}", id as usize);
    // GIO runs all filters on one worker. Querying the applications from
    // that worker would block their replies. Only our own reader can ask.
    let member = (gio.member)(msg);
    if !member.is_null() && CStr::from_ptr(member).to_bytes() == b"NBoardWord" {
        let peer = Bus::keep(connection, gio);
        let exe = peer
            .peer()
            .and_then(|pid| std::fs::read_link(format!("/proc/{pid}/exe")).ok());
        if exe.is_some() && exe == std::env::current_exe().ok() {
            if let Some(programs) = programs() {
                if let Some((root, _)) =
                    programs.list().iter_mut().find(|(obj, _)| obj.name == name)
                {
                    root.path.clear();
                }
            }
            let owned = msg as usize;
            if std::thread::Builder::new()
                .stack_size(256 * 1024)
                .spawn(move || {
                    let msg = owned as P;
                    answer(gio, peer.raw(), msg, |call| {
                        let pid = call.body?.at(0)?.uint()?;
                        let (flags, left, right) =
                            super::browser::local_word(programs()?, (pid != 0).then_some(pid));
                        Some(format!(
                            "(uint32 {flags}, {}, {})",
                            quoted(&left),
                            quoted(&right)
                        ))
                    });
                    (gio.drop)(msg);
                })
                .is_ok()
            {
                return std::ptr::null_mut();
            }
        }
    }
    answer(gio, connection, msg, |call| match call.member {
        b"Hello" => Some(format!("('{name}',)")),
        b"AddMatch" | b"RemoveMatch" => Some("()".into()),
        b"Embed" => {
            let path = call.body.as_ref()?.at(0)?.at(1)?.text()?;
            let programs = PROGRAMS.get()?;
            let mut list = programs.list();
            let (root, _) = list.iter_mut().find(|(root, _)| root.name == name)?;
            root.path = path;
            Some(format!(
                "(('org.a11y.atspi.Registry', objectpath '{ROOT}'),)"
            ))
        }
        // Nobody listens to anything.
        b"GetRegisteredEvents" => Some("(@a(ss) [],)".into()),
        b"GetKeystrokeListeners" | b"GetDeviceEventListeners" => Some("(@a(s) [],)".into()),
        _ => None,
    });
    (gio.drop)(msg);
    std::ptr::null_mut()
}

/// Somebody asks for one of the names on the session bus.
unsafe extern "C" fn asked(connection: P, msg: P, incoming: c_int, _: P) -> P {
    let Some(session) = SESSION.get().filter(|_| incoming != 0) else {
        return msg;
    };
    let gio = session.gio;
    if (gio.message_type)(msg) != 1 {
        return msg;
    }
    answer(gio, connection, msg, |call| {
        let interface = call.text(0);
        let status = interface.as_deref() == Some("org.a11y.Status");
        match call.member {
            b"GetAddress" if PROGRAMS.get().is_some() => Some(format!("('{}',)", session.address)),
            b"Get" if status => Some("(<false>,)".into()),
            b"GetAll" if status => {
                Some("({'IsEnabled': <false>, 'ScreenReaderEnabled': <false>},)".into())
            }
            b"GetAll" if interface.as_deref() == Some("org.gtk.Settings") => {
                let module = quoted(session.module.as_deref()?);
                let sender = (gio.sender)(msg);
                if !sender.is_null() {
                    announce(session, CStr::from_ptr(sender).to_owned(), &module);
                }
                Some(format!("({{'Modules': <{module}>}},)"))
            }
            _ => None,
        }
    });
    (gio.drop)(msg);
    std::ptr::null_mut()
}

/// GTK keeps the answer to itself until it hears of a change. It listens
/// only a moment after it asked, and a second time does no harm.
fn announce(session: &'static Session, to: CString, module: &str) {
    let args = format!("('org.gtk.Settings', {{'Modules': <{module}>}}, @as [])");
    let path = CString::new("/org/gtk/Settings").unwrap_or_default();
    let _ = std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(move || {
            for ms in [40, 400] {
                std::thread::sleep(std::time::Duration::from_millis(ms));
                let bus = session.bus.lock().unwrap_or_else(PoisonError::into_inner);
                bus.changed(&to, &path, &args);
            }
        });
}

fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_versions_that_say_nothing_get_the_module() {
        // 3.24.33 and 3.24.34, as in the module itself.
        assert!(mute("libgtk-3.so.0.2404.29") && mute("libgtk-3.so.0.2404.30"));
        assert!(!mute("libgtk-3.so.0.2404.28") && !mute("libgtk-3.so.0.2409.32"));
    }

    #[test]
    fn an_address_has_only_plain_letters() {
        let text = address("/run/a b/thử'-1,x=y");
        assert_eq!(text, "unix:path=/run/a%20b/th%e1%bb%ad%27-1%2cx%3dy");
    }

    #[test]
    fn a_path_cannot_leave_its_quotes() {
        assert_eq!(quoted("/home/a b/it's\\n"), "'/home/a b/it\\'s\\\\n'");
    }
}
