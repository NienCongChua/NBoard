//! The part of GIO that speaks D-Bus. It is loaded only once it is needed, and
//! is there wherever a program could be asked.
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::ptr::null_mut;

pub type P = *mut c_void;
pub type Str = *const c_char;

/// Of GIO, which is there wherever the service is.
pub struct Gio {
    address: unsafe extern "C" fn(c_int, P, P) -> *mut c_char,
    pub free: unsafe extern "C" fn(P),
    stay: unsafe extern "C" fn(P, c_int),
    connect: unsafe extern "C" fn(Str, c_int, P, P, P) -> P,
    call: unsafe extern "C" fn(P, Str, Str, Str, Str, P, P, c_int, c_int, P, P) -> P,
    parse: unsafe extern "C" fn(P, Str, P, P, P) -> P,
    pub sink: unsafe extern "C" fn(P) -> P,
    unref: unsafe extern "C" fn(P),
    kind: unsafe extern "C" fn(P) -> Str,
    size: unsafe extern "C" fn(P) -> usize,
    child: unsafe extern "C" fn(P, usize) -> P,
    string: unsafe extern "C" fn(P, *mut usize) -> Str,
    int: unsafe extern "C" fn(P) -> i32,
    uint: unsafe extern "C" fn(P) -> u32,
    pub drop: unsafe extern "C" fn(P),
    pub keep: unsafe extern "C" fn(P) -> P,
    pub filter: unsafe extern "C" fn(P, Filter, P, P) -> u32,
    pub closed: unsafe extern "C" fn(P) -> c_int,
    pub credentials: unsafe extern "C" fn(P) -> P,
    pub pid: unsafe extern "C" fn(P, P) -> i32,
    pub send: unsafe extern "C" fn(P, P, c_int, P, P) -> c_int,
    pub message_type: unsafe extern "C" fn(P) -> c_int,
    pub flags: unsafe extern "C" fn(P) -> c_int,
    pub member: unsafe extern "C" fn(P) -> Str,
    pub sender: unsafe extern "C" fn(P) -> Str,
    pub emit: unsafe extern "C" fn(P, Str, Str, Str, Str, P, P) -> c_int,
    pub body: unsafe extern "C" fn(P) -> P,
    pub reply: unsafe extern "C" fn(P) -> P,
    pub refuse: unsafe extern "C" fn(P, Str, Str) -> P,
    pub set_body: unsafe extern "C" fn(P, P),
    pub guid: unsafe extern "C" fn() -> *mut c_char,
    pub server: unsafe extern "C" fn(Str, c_int, Str, P, P, P) -> P,
    pub start: unsafe extern "C" fn(P),
    pub context: unsafe extern "C" fn() -> P,
    pub enter: unsafe extern "C" fn(P),
    pub iterate: unsafe extern "C" fn(P, c_int) -> c_int,
    pub signal: unsafe extern "C" fn(P, Str, P, P, P, c_int) -> std::ffi::c_ulong,
}
/// Sees every message before GIO does, in its own thread. A message that it
/// does not return is dealt with.
pub type Filter = unsafe extern "C" fn(P, P, c_int, P) -> P;

impl Gio {
    // The types are those of the fields.
    pub unsafe fn load() -> Option<&'static Self> {
        static GIO: std::sync::OnceLock<Option<&'static Gio>> = std::sync::OnceLock::new();
        *GIO.get_or_init(|| Self::resolve())
    }
    #[allow(clippy::missing_transmute_annotations)]
    unsafe fn resolve() -> Option<&'static Self> {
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
            address: get!("g_dbus_address_get_for_bus_sync"),
            free: get!("g_free"),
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
            keep: get!("g_object_ref"),
            filter: get!("g_dbus_connection_add_filter"),
            closed: get!("g_dbus_connection_is_closed"),
            credentials: get!("g_dbus_connection_get_peer_credentials"),
            pid: get!("g_credentials_get_unix_pid"),
            send: get!("g_dbus_connection_send_message"),
            message_type: get!("g_dbus_message_get_message_type"),
            flags: get!("g_dbus_message_get_flags"),
            member: get!("g_dbus_message_get_member"),
            sender: get!("g_dbus_message_get_sender"),
            emit: get!("g_dbus_connection_emit_signal"),
            body: get!("g_dbus_message_get_body"),
            reply: get!("g_dbus_message_new_method_reply"),
            refuse: get!("g_dbus_message_new_method_error_literal"),
            set_body: get!("g_dbus_message_set_body"),
            guid: get!("g_dbus_generate_guid"),
            server: get!("g_dbus_server_new_sync"),
            start: get!("g_dbus_server_start"),
            context: get!("g_main_context_new"),
            enter: get!("g_main_context_push_thread_default"),
            iterate: get!("g_main_context_iteration"),
            signal: get!("g_signal_connect_data"),
        })))
    }
}

/// A value that a program sent. Its type is never taken for granted.
pub struct Value(pub P, pub &'static Gio);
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
    pub fn at(&self, i: usize) -> Option<Self> {
        let holds = matches!(
            unsafe { CStr::from_ptr((self.1.kind)(self.0)) }.to_bytes(),
            [b'(' | b'a' | b'v', ..]
        );
        (holds && i < unsafe { (self.1.size)(self.0) })
            .then(|| Self(unsafe { (self.1.child)(self.0, i) }, self.1))
    }
    pub fn parts(self) -> impl Iterator<Item = Self> {
        (0..).map_while(move |i| self.at(i))
    }
    pub fn text(&self) -> Option<String> {
        (self.is(b"s") || self.is(b"o")).then(|| {
            let text = unsafe { CStr::from_ptr((self.1.string)(self.0, null_mut())) };
            text.to_string_lossy().into_owned()
        })
    }
    pub fn int(&self) -> Option<i32> {
        self.is(b"i").then(|| unsafe { (self.1.int)(self.0) })
    }
    pub fn uint(&self) -> Option<u32> {
        self.is(b"u").then(|| unsafe { (self.1.uint)(self.0) })
    }
}

impl Gio {
    /// Values are written the way GIO prints them. They never hold text of
    /// a program without a check.
    pub fn value(&'static self, text: &str) -> Option<Value> {
        let (text, none) = (CString::new(text).ok()?, null_mut);
        unsafe {
            let value = (self.parse)(none(), text.as_ptr(), none(), none(), none());
            // The arguments must not outlive a call that fails early.
            (!value.is_null()).then(|| Value((self.sink)(value), self))
        }
    }
}

/// A connection to a bus. Every call has a limit, as a program may hang.
pub struct Bus(P, &'static Gio);
// GIO allows a connection to be used in any thread.
unsafe impl Send for Bus {}
impl Drop for Bus {
    fn drop(&mut self) {
        unsafe { (self.1.drop)(self.0) }
    }
}
impl Bus {
    pub fn open(address: &str, gio: &'static Gio) -> Option<Self> {
        let (address, none) = (CString::new(address).ok()?, null_mut);
        unsafe {
            // An authenticated client of a message bus.
            let bus = (gio.connect)(address.as_ptr(), 1 | 8, none(), none(), none());
            if bus.is_null() {
                return None;
            }
            (gio.stay)(bus, 0);
            Some(Self(bus, gio))
        }
    }
    pub fn session(gio: &'static Gio) -> Option<Self> {
        unsafe {
            let address = (gio.address)(2, null_mut(), null_mut());
            if address.is_null() {
                return None;
            }
            let text = CStr::from_ptr(address).to_string_lossy().into_owned();
            (gio.free)(address.cast());
            Self::open(&text, gio)
        }
    }
    /// One that a program opened itself. It is kept as long as this.
    pub unsafe fn keep(connection: P, gio: &'static Gio) -> Self {
        Self((gio.keep)(connection), gio)
    }
    pub fn raw(&self) -> P {
        self.0
    }
    /// Tell one program that a property has changed.
    pub fn changed(&self, to: &CStr, path: &CStr, args: &str) {
        let interface = b"org.freedesktop.DBus.Properties\0".as_ptr().cast();
        let signal = b"PropertiesChanged\0".as_ptr().cast();
        let (to, path) = (to.as_ptr(), path.as_ptr());
        if let Some(args) = self.1.value(args) {
            unsafe { (self.1.emit)(self.0, to, path, interface, signal, args.0, null_mut()) };
        }
    }
    pub fn again(&self) -> Self {
        unsafe { Self::keep(self.0, self.1) }
    }
    pub fn closed(&self) -> bool {
        unsafe { (self.1.closed)(self.0) != 0 }
    }
    /// The process at the other end.
    pub fn peer(&self) -> Option<u32> {
        unsafe {
            let known = (self.1.credentials)(self.0);
            let pid = (!known.is_null()).then(|| (self.1.pid)(known, null_mut()))?;
            u32::try_from(pid).ok()
        }
    }
    /// Without a name the program at the other end is meant.
    pub fn call(&self, to: &Object, method: &str, args: &str, ms: i32) -> Option<Value> {
        let (interface, member) = method.rsplit_once('.')?;
        let c = |s: &str| CString::new(s).ok();
        let (name, path, interface) = (c(&to.name)?, c(&to.path)?, c(interface)?);
        let (member, gio, none) = (c(member)?, self.1, null_mut);
        let args = gio.value(args)?;
        let name = if to.name.is_empty() {
            std::ptr::null()
        } else {
            name.as_ptr()
        };
        unsafe {
            let found = (gio.call)(
                self.0,
                name,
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
pub struct Object {
    pub name: String,
    pub path: String,
}
impl Object {
    pub fn new(name: &str, path: &str) -> Self {
        Self {
            name: name.into(),
            path: path.into(),
        }
    }
    pub fn from(value: &Value) -> Option<Self> {
        Some(Self {
            name: value.at(0)?.text()?,
            path: value.at(1)?.text()?,
        })
    }
}
