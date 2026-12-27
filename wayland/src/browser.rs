//! The word before the caret, and whether a field is for a password, from
//! the accessibility service. It is asked about fields that do not say so
//! themselves: Chromium on wlroots, and some versions of GTK. Nothing is
//! registered there, so it never sends anything about other programs.
use std::ffi::{c_char, c_int, c_void, CStr, CString, OsString};
use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::UnixDatagram;
use std::process::Command;
use std::ptr::null_mut;
use std::time::{Duration, Instant};

pub struct Reader {
    socket: UnixDatagram,
    gone: bool,
    serial: u64,
    /// It belongs to a Chromium that was started here.
    pub chromium: bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct Answer {
    pub serial: u64,
    pub secret: bool,
    pub prefix: Option<String>,
}

pub enum Reply {
    Ignore,
    Context(Answer),
    Closed,
}

/// What a request is about: the active window of any program or only of the
/// Chromium started here.
const ANY: u8 = 1;
const FOUND: u8 = 1;
const SECRET: u8 = 2;
const GONE: u8 = 0;

impl Reader {
    pub fn open(args: Option<Vec<OsString>>) -> io::Result<Self> {
        let (socket, peer) = UnixDatagram::pair()?;
        socket.set_nonblocking(true)?;
        let chromium = args.is_some();
        let mut pid = None;
        if let Some(args) = args {
            // Reap the browser and wake an idle compositor loop as soon as
            // this particular process exits, even when it reused an old window.
            let mut child = Command::new("chromium")
                .args([
                    "--ozone-platform=wayland",
                    "--enable-wayland-ime",
                    "--wayland-text-input-version=3",
                    "--force-renderer-accessibility",
                ])
                .args(args)
                .env("GTK_IM_MODULE", "wayland")
                .env("GDK_BACKEND", "wayland")
                .spawn()?;
            pid = Some(child.id());
            let peer = peer.try_clone()?;
            std::thread::Builder::new()
                .name("nboard-chromium".into())
                .stack_size(128 * 1024)
                .spawn(move || {
                    let _ = child.wait();
                    let _ = peer.send(&[]);
                })?;
        }
        std::thread::Builder::new()
            .name("nboard-atspi".into())
            .stack_size(256 * 1024)
            .spawn(move || serve(&peer, pid))?;
        Ok(Self {
            socket,
            gone: false,
            serial: 0,
            chromium,
        })
    }

    /// Never wait for the service on the input method's own thread.
    pub fn request(&mut self, any: bool) -> Option<u64> {
        if self.gone {
            return None;
        }
        self.serial = self.serial.wrapping_add(1);
        let mut msg = [if any { ANY } else { 0 }; 9];
        msg[..8].copy_from_slice(&self.serial.to_le_bytes());
        self.socket.send(&msg).ok()?;
        Some(self.serial)
    }

    pub fn fd(&self) -> RawFd {
        self.socket.as_raw_fd()
    }

    pub fn reply(&mut self) -> Reply {
        let mut msg = [0u8; 138];
        match self.socket.recv(&mut msg) {
            Ok(0) => Reply::Closed,
            Ok(1) if msg[0] == GONE => {
                self.gone = true;
                // Nobody has to wait for the rest of the time.
                Reply::Context(Answer {
                    serial: self.serial,
                    ..Answer::default()
                })
            }
            Ok(n) => context(&msg[..n]).map_or(Reply::Ignore, Reply::Context),
            Err(_) => Reply::Ignore,
        }
    }
}

fn context(msg: &[u8]) -> Option<Answer> {
    if !(9..=137).contains(&msg.len()) {
        return None;
    }
    let prefix = std::str::from_utf8(&msg[9..])
        .ok()
        .filter(|s| nboard::correction_prefix(s) == *s && s.chars().count() <= 32)
        .filter(|_| msg[8] & (FOUND | SECRET) == FOUND);
    Some(Answer {
        serial: u64::from_le_bytes(msg[..8].try_into().ok()?),
        secret: msg[8] & SECRET != 0,
        prefix: prefix.map(str::to_owned),
    })
}

fn serve(peer: &UnixDatagram, pid: Option<u32>) {
    let mut msg = [0u8; 9];
    // A browser needs the service to run before it describes its pages.
    let mut service = pid.and_then(|_| unsafe { Service::open() });
    while let Ok(9) = peer.recv(&mut msg) {
        // Only the latest request still counts.
        let _ = peer.set_nonblocking(true);
        while let Ok(9) = peer.recv(&mut msg) {}
        let _ = peer.set_nonblocking(false);
        if service.is_none() {
            service = unsafe { Service::open() };
        }
        let Some(known) = &mut service else {
            let _ = peer.send(&[GONE]);
            return;
        };
        let (secret, prefix) = known.look(if msg[8] == ANY { None } else { pid });
        let prefix = prefix.filter(|s| s.len() <= 128);
        let mut packet = msg[..8].to_vec();
        packet.push((u8::from(prefix.is_some()) * FOUND) | (u8::from(secret) * SECRET));
        packet.extend(prefix.unwrap_or_default().as_bytes());
        let _ = peer.send(&packet);
    }
}

type P = *mut c_void;
type Str = *const c_char;

/// Of GIO, which is there wherever the service is.
struct Gio {
    bus_get: unsafe extern "C" fn(c_int, P, P) -> P,
    stay: unsafe extern "C" fn(P, c_int),
    connect: unsafe extern "C" fn(Str, c_int, P, P, P) -> P,
    call: unsafe extern "C" fn(P, Str, Str, Str, Str, P, P, c_int, c_int, P, P) -> P,
    parse: unsafe extern "C" fn(P, Str, P, P, P) -> P,
    sink: unsafe extern "C" fn(P) -> P,
    unref: unsafe extern "C" fn(P),
    kind: unsafe extern "C" fn(P) -> Str,
    size: unsafe extern "C" fn(P) -> usize,
    child: unsafe extern "C" fn(P, usize) -> P,
    string: unsafe extern "C" fn(P, *mut usize) -> Str,
    int: unsafe extern "C" fn(P) -> i32,
    uint: unsafe extern "C" fn(P) -> u32,
    drop: unsafe extern "C" fn(P),
}

impl Gio {
    // The types are those of the fields.
    #[allow(clippy::missing_transmute_annotations)]
    unsafe fn load() -> Option<&'static Self> {
        #[link(name = "dl")]
        extern "C" {
            fn dlopen(file: Str, flags: c_int) -> P;
            fn dlsym(handle: P, symbol: Str) -> P;
        }
        let lib = dlopen(b"libgio-2.0.so.0\0".as_ptr().cast(), 2);
        if lib.is_null() {
            return None;
        }
        macro_rules! get {
            ($name:literal) => {{
                let found = dlsym(lib, concat!($name, "\0").as_ptr().cast());
                if found.is_null() {
                    return None;
                }
                std::mem::transmute(found)
            }};
        }
        Some(Box::leak(Box::new(Self {
            bus_get: get!("g_bus_get_sync"),
            stay: get!("g_dbus_connection_set_exit_on_close"),
            connect: get!("g_dbus_connection_new_for_address_sync"),
            call: get!("g_dbus_connection_call_sync"),
            parse: get!("g_variant_parse"),
            sink: get!("g_variant_ref_sink"),
            unref: get!("g_variant_unref"),
            kind: get!("g_variant_get_type_string"),
            size: get!("g_variant_n_children"),
            child: get!("g_variant_get_child_value"),
            string: get!("g_variant_get_string"),
            int: get!("g_variant_get_int32"),
            uint: get!("g_variant_get_uint32"),
            drop: get!("g_object_unref"),
        })))
    }
}

/// A value that a program sent. Its type is never taken for granted.
struct Value(P, &'static Gio);
impl Drop for Value {
    fn drop(&mut self) {
        unsafe { (self.1.unref)(self.0) }
    }
}
impl Value {
    fn is(&self, kind: &[u8]) -> bool {
        unsafe { CStr::from_ptr((self.1.kind)(self.0)).to_bytes() == kind }
    }
    /// A part of a tuple, an array or a variant.
    fn at(&self, i: usize) -> Option<Self> {
        let holds = matches!(
            unsafe { CStr::from_ptr((self.1.kind)(self.0)) }.to_bytes(),
            [b'(' | b'a' | b'v', ..]
        );
        (holds && i < unsafe { (self.1.size)(self.0) })
            .then(|| Self(unsafe { (self.1.child)(self.0, i) }, self.1))
    }
    fn parts(self) -> impl Iterator<Item = Self> {
        (0..).map_while(move |i| self.at(i))
    }
    fn text(&self) -> Option<String> {
        (self.is(b"s") || self.is(b"o")).then(|| {
            let text = unsafe { CStr::from_ptr((self.1.string)(self.0, null_mut())) };
            text.to_string_lossy().into_owned()
        })
    }
    fn int(&self) -> Option<i32> {
        self.is(b"i").then(|| unsafe { (self.1.int)(self.0) })
    }
    fn uint(&self) -> Option<u32> {
        self.is(b"u").then(|| unsafe { (self.1.uint)(self.0) })
    }
}

/// A connection to a bus. Every call has a limit, as a program may hang.
struct Bus(P, &'static Gio);
impl Drop for Bus {
    fn drop(&mut self) {
        unsafe { (self.1.drop)(self.0) }
    }
}
impl Bus {
    fn call(&self, to: &Object, method: &str, args: &str, ms: i32) -> Option<Value> {
        let (interface, member) = method.rsplit_once('.')?;
        let c = |s: &str| CString::new(s).ok();
        let (name, path, interface) = (c(&to.name)?, c(&to.path)?, c(interface)?);
        let (member, args, gio) = (c(member)?, c(args)?, self.1);
        unsafe {
            let none = null_mut;
            let args = (gio.parse)(none(), args.as_ptr(), none(), none(), none());
            if args.is_null() {
                return None;
            }
            // The arguments must not outlive a call that fails early.
            let args = Value((gio.sink)(args), gio);
            let found = (gio.call)(
                self.0,
                name.as_ptr(),
                path.as_ptr(),
                interface.as_ptr(),
                member.as_ptr(),
                args.0,
                none(),
                0,
                ms,
                none(),
                none(),
            );
            (!found.is_null()).then(|| Value(found, gio))
        }
    }
}

#[derive(Clone, PartialEq)]
struct Object {
    name: String,
    path: String,
}
impl Object {
    fn new(name: &str, path: &str) -> Self {
        Self {
            name: name.into(),
            path: path.into(),
        }
    }
    fn from(value: &Value) -> Option<Self> {
        Some(Self {
            name: value.at(0)?.text()?,
            path: value.at(1)?.text()?,
        })
    }
}

struct Service {
    bus: Bus,
    until: Instant,
}

const ACTIVE: u32 = 1 << 1;
const EDITABLE: u32 = 1 << 7;
const FOCUSED: u32 = 1 << 12;
const SHOWING: u32 = 1 << 25;
const SHOWN: u32 = 1 << 25 | 1 << 30;
/// The role of a password field.
const PASSWORD: u32 = 40;
const HOLE: char = '\u{fffc}';

impl Service {
    unsafe fn open() -> Option<Self> {
        let gio = Gio::load()?;
        let none = null_mut;
        let session = (gio.bus_get)(2, none(), none());
        if session.is_null() {
            return None;
        }
        (gio.stay)(session, 0);
        let session = Bus(session, gio);
        let launcher = Object::new("org.a11y.Bus", "/org/a11y/bus");
        let address = session
            .call(&launcher, "org.a11y.Bus.GetAddress", "()", 3000)?
            .at(0)?
            .text()?;
        let address = CString::new(address).ok()?;
        // An authenticated client of a message bus.
        let bus = (gio.connect)(address.as_ptr(), 1 | 8, none(), none(), none());
        if bus.is_null() {
            return None;
        }
        (gio.stay)(bus, 0);
        Some(Self {
            bus: Bus(bus, gio),
            until: Instant::now(),
        })
    }

    fn ask(&self, to: &Object, method: &str, args: &str) -> Option<Value> {
        let left = self.until.saturating_duration_since(Instant::now());
        let ms = left.as_millis().min(60) as i32;
        let method = format!("org.a11y.atspi.{method}");
        (ms > 0).then(|| self.bus.call(to, &method, args, ms))?
    }
    fn children(&self, of: &Object) -> impl Iterator<Item = Object> {
        let list = self.ask(of, "Accessible.GetChildren", "()");
        let list = list.and_then(|list| list.at(0)).into_iter();
        list.flat_map(Value::parts)
            .filter_map(|child| Object::from(&child))
    }
    fn pid(&self, of: &Object) -> Option<u32> {
        let bus = Object::new("org.freedesktop.DBus", "/org/freedesktop/DBus");
        let method = "org.freedesktop.DBus.GetConnectionUnixProcessID";
        let args = format!("('{}',)", of.name);
        self.bus.call(&bus, method, &args, 60)?.at(0)?.uint()
    }
    fn state(&self, window: &Object) -> u32 {
        let state = self.ask(window, "Accessible.GetState", "()");
        let state = state.and_then(|v| v.at(0)?.at(0)?.uint());
        state.unwrap_or_default()
    }
    fn secret(&self, field: &Object) -> bool {
        // The number, because GTK 4.6 has no name of its own for it.
        let role = self.ask(field, "Accessible.GetRole", "()");
        role.and_then(|v| v.at(0)?.uint()) == Some(PASSWORD)
    }
    /// GTK 4 cannot look for it. Its windows are small trees, so go there.
    fn walk(&self, of: &Object, secret: bool, left: &mut u32) -> Option<(Object, bool)> {
        for part in self.children(of) {
            *left = left.checked_sub(1)?;
            let state = self.state(&part);
            if state & SHOWN == 0 {
                continue;
            }
            // The part of an entry that has the focus can be inside it.
            let secret = secret || self.secret(&part);
            if state & FOCUSED != 0 && (secret || state & EDITABLE != 0) {
                return Some((part, secret));
            }
            if let Some(found) = self.walk(&part, secret, left) {
                return Some(found);
            }
        }
        None
    }
    /// The program looks for it, which is one call however large a page is.
    fn focused(&self, window: &Object) -> Option<(Object, bool)> {
        let states = EDITABLE | FOCUSED;
        let rule = format!(
            "(([{states}, 0], 1, @a{{ss}} {{}}, 1, @ai [], 1, @as [], 1, false), uint32 1, 1, true)"
        );
        let Some(found) = self.ask(window, "Collection.GetMatches", &rule) else {
            return self.walk(window, false, &mut 1000);
        };
        let field = Object::from(&found.at(0)?.at(0)?)?;
        let secret = self.secret(&field);
        Some((field, secret))
    }

    /// Whether the field in the active window is for a password, and else
    /// the word before its caret.
    fn look(&mut self, pid: Option<u32>) -> (bool, Option<String>) {
        self.until = Instant::now() + Duration::from_millis(400);
        let root = Object::new("org.a11y.atspi.Registry", "/org/a11y/atspi/accessible/root");
        let this = &*self;
        let mut windows: Vec<(u32, Object)> = this
            .children(&root)
            .filter(|app| pid.is_none() || this.pid(app) == pid)
            .flat_map(|app| this.children(&app))
            .map(|window| (this.state(&window), window))
            .collect();
        // Chromium does not know which window is active if that happened
        // before it began to describe itself. It is known to have the
        // keyboard, but a hidden page can claim the focus as well.
        let active = windows.iter().any(|(state, _)| state & ACTIVE != 0);
        let wanted = if active || pid.is_none() {
            ACTIVE
        } else {
            SHOWING
        };
        windows.retain(|(state, _)| state & wanted != 0);
        let fields = windows
            .iter()
            .filter_map(|(_, window)| this.focused(window));
        let fields: Vec<_> = fields.collect();
        if fields.iter().any(|(_, secret)| *secret) {
            return (true, None);
        }
        // Two windows that both claim the keyboard tell nothing.
        let [(field, _)] = fields.as_slice() else {
            return (false, None);
        };
        (false, this.word(field.clone()))
    }

    fn word(&self, mut field: Object) -> Option<String> {
        for _ in 0..12 {
            let args = "('org.a11y.atspi.Text', 'CaretOffset')";
            let method = "org.freedesktop.DBus.Properties.Get";
            let caret = self.bus.call(&field, method, args, 60)?;
            let caret = caret.at(0)?.at(0)?.int().filter(|n| *n >= 0)?;
            let count = self.ask(&field, "Text.GetNSelections", "()")?;
            if count.at(0)?.int()? > 0 {
                return Some(String::new());
            }
            let range = format!("({}, {caret})", (caret - 32).max(0));
            let text = self.ask(&field, "Text.GetText", &range)?.at(0)?.text()?;
            let range = format!("({caret}, {})", caret.saturating_add(8));
            let next = self.ask(&field, "Text.GetText", &range)?.at(0)?.text()?;
            if !text.ends_with(HOLE) && !next.starts_with(HOLE) {
                // A tone may belong there, and only the left can be changed.
                let rest = next.chars().take_while(|c| !c.is_whitespace());
                let marked = rest.into_iter().any(|c| !c.is_ascii());
                let word = nboard::correction_prefix(&text);
                return Some(if marked { "" } else { word }.to_owned());
            }
            // An editable host can have one such character for a paragraph.
            // The part with the caret has the actual offsets.
            let caret = |part: &Object| {
                let args = "('org.a11y.atspi.Text', 'CaretOffset')";
                let caret = self.bus.call(part, method, args, 60);
                caret
                    .and_then(|v| v.at(0)?.at(0)?.int())
                    .is_some_and(|n| n >= 0)
            };
            let Some(part) = self.children(&field).take(64).find(caret) else {
                return Some(String::new());
            };
            field = part;
        }
        Some(String::new())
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
    fn malformed_answers_tell_nothing() {
        let packet = |flags: u8, text: &[u8]| {
            let mut bytes = 42u64.to_le_bytes().to_vec();
            bytes.push(flags);
            bytes.extend(text);
            context(&bytes)
        };
        let answer = |secret, prefix: Option<&str>| {
            Some(Answer {
                serial: 42,
                secret,
                prefix: prefix.map(str::to_owned),
            })
        };
        assert_eq!(context(&42u64.to_le_bytes()), None);
        assert_eq!(
            packet(FOUND, "dầu ".as_bytes()),
            answer(false, Some("dầu "))
        );
        assert_eq!(packet(0, b""), answer(false, None));
        assert_eq!(packet(FOUND, "dầu xyz".as_bytes()), answer(false, None));
        assert_eq!(packet(FOUND, &[0xff]), answer(false, None));
        assert_eq!(packet(FOUND, &[b'a'; 33]), answer(false, None));
        // What a password is never gets anywhere.
        assert_eq!(packet(FOUND | SECRET, b"abc"), answer(true, None));
    }
}
