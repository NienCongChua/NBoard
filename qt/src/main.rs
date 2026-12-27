//! A private per-application or per-login Qt input endpoint.
//! The app keeps its normal session bus. No desktop-wide name is claimed.
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr, CString};
use std::io::{BufRead, BufReader};
use std::os::unix::{
    fs::{DirBuilderExt, MetadataExt},
    process::CommandExt,
};
use std::thread;
use std::time::{Duration, Instant};
extern "C" {
    fn prctl(option: i32, arg2: usize, arg3: usize, arg4: usize, arg5: usize) -> i32;
    fn getppid() -> i32;
    fn getuid() -> u32;
}
use std::path::PathBuf;
use std::ptr::null;
use std::{
    env, fs, io,
    process::{Child, Command, Stdio},
};
fn nil() -> P {
    std::ptr::null_mut()
}
use nboard::{Edit, Key, Session};
use std::sync::{Mutex, MutexGuard};
type P = *mut c_void;
type Str = *const c_char;
macro_rules! c {
    ($s:literal) => {
        concat!($s, "\0").as_ptr().cast::<c_char>()
    };
}

// Load the installed GIO ABI at runtime, so a cross-build needs only
// the target C runtime. The handle remains live until process exit.
#[cfg_attr(target_env = "gnu", link(name = "dl"))]
extern "C" {
    fn dlopen(name: Str, flags: i32) -> P;
    fn dlsym(handle: P, name: Str) -> P;
}
macro_rules! system_api {
    ($($name:ident: $ty:ty),* $(,)?) => {
        struct Api { $($name: $ty),* }
        impl Api {
            unsafe fn load()->io::Result<Self>{
                let handle=dlopen(c!("libgio-2.0.so.0"),2);
                if handle.is_null(){return Err(io::Error::other("Missing libgio-2.0.so.0"));}
                Ok(Self { $($name:{
                    let sym=dlsym(handle,concat!(stringify!($name),"\0").as_ptr().cast());
                    if sym.is_null(){return Err(io::Error::other(stringify!($name)));}
                    std::mem::transmute::<P,$ty>(sym)
                }),* })
            }
        }
    }
}
static API: std::sync::OnceLock<Api> = std::sync::OnceLock::new();
fn api() -> &'static Api {
    API.get().expect("GIO initialized before dispatch")
}
system_api! {
    g_dbus_connection_new_for_address_sync: unsafe extern "C" fn(Str,i32,P,P,P)->P,
    g_dbus_connection_call_sync: unsafe extern "C" fn(P,Str,Str,Str,Str,P,Str,i32,i32,P,P)->P,
    g_dbus_connection_add_filter: unsafe extern "C" fn(P,unsafe extern "C" fn(P,P,i32,P)->P,P,unsafe extern "C" fn(P))->u32,
    g_dbus_connection_emit_signal: unsafe extern "C" fn(P,Str,Str,Str,Str,P,P)->i32,
    g_dbus_connection_send_message: unsafe extern "C" fn(P,P,i32,P,P)->i32,
    g_dbus_message_get_message_type: unsafe extern "C" fn(P)->i32,
    g_dbus_message_get_member: unsafe extern "C" fn(P)->Str,
    g_dbus_message_get_path: unsafe extern "C" fn(P)->Str,
    g_dbus_message_get_sender: unsafe extern "C" fn(P)->Str,
    g_dbus_message_get_body: unsafe extern "C" fn(P)->P,
    g_dbus_message_new_method_reply: unsafe extern "C" fn(P)->P,
    g_dbus_message_set_body: unsafe extern "C" fn(P,P),
    g_object_unref: unsafe extern "C" fn(P),
    g_variant_new: unsafe extern "C" fn(Str,...)->P,
    g_variant_get: unsafe extern "C" fn(P,Str,...),
    g_variant_is_of_type: unsafe extern "C" fn(P,Str)->i32,
    g_variant_unref: unsafe extern "C" fn(P),
    g_variant_get_child_value: unsafe extern "C" fn(P,usize)->P,
    g_variant_n_children: unsafe extern "C" fn(P)->usize,
    g_variant_is_container: unsafe extern "C" fn(P)->i32,
    g_variant_get_string: unsafe extern "C" fn(P,P)->Str,
}

// A native key returned directly to Qt can overtake queued D-Bus signals.
// Use the same connection until the widget reports its new position.
#[derive(Default, PartialEq, Eq)]
enum Queue {
    #[default]
    Idle,
    Writing,
    Tab,
}

#[derive(Default)]
struct Context {
    owner: String,
    session: Session,
    off: bool,
    // Known shortly after the first message of a connection.
    app: Option<String>,
    disabled: bool,
    protected: bool,
    snapshot: Option<(String, String, bool)>,
    // In plain mode keep only the expected caret and the fact that the
    // latest report agrees. Do not copy the rest of the field into history.
    plain_caret: Option<u32>,
    confirmed_plain: bool,
    queue: Queue,
    /// Only for a program that may not wait for the answer to a key.
    ahead: Option<ahead::Ahead>,
}
// The program behind each connection, by its unique bus name.
static APPS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
/// The process behind a name on the bus. Not for the thread of a filter.
unsafe fn process(bus: P, name: &CStr) -> Option<u32> {
    let answer = (api().g_dbus_connection_call_sync)(
        bus,
        c!("org.freedesktop.DBus"),
        c!("/org/freedesktop/DBus"),
        c!("org.freedesktop.DBus"),
        c!("GetConnectionUnixProcessID"),
        (api().g_variant_new)(c!("(s)"), name.as_ptr()),
        c!("(u)"),
        0,
        2000,
        nil(),
        nil(),
    );
    if answer.is_null() {
        return None;
    }
    let mut pid = 0u32;
    (api().g_variant_get)(answer, c!("(u)"), &mut pid);
    (api().g_variant_unref)(answer);
    Some(pid)
}
/// Ask the bus who `owner` is. Filters run on GIO's own thread, where a
/// synchronous call would never see its answer.
unsafe fn ask_app(bus: P, owner: &str) {
    if let Ok(mut apps) = APPS.lock() {
        let apps = apps.get_or_insert_with(HashMap::new);
        if apps.contains_key(owner) {
            return;
        }
        apps.insert(owner.to_owned(), String::new());
    }
    let (bus, owner) = (bus as usize, owner.to_owned());
    thread::spawn(move || {
        let Ok(name) = CString::new(owner.as_str()) else {
            return;
        };
        let Some(pid) = process(bus as P, &name) else {
            return;
        };
        let app = fs::read_link(format!("/proc/{pid}/exe"))
            .ok()
            .and_then(|p| Some(p.file_name()?.to_str()?.to_owned()));
        if let (Some(app), Ok(mut apps)) = (app, APPS.lock()) {
            apps.get_or_insert_with(HashMap::new).insert(owner, app);
        }
    });
}
impl Context {
    unsafe fn protect(&mut self, content: P) {
        let (mut purpose, mut hints) = (0u32, 0u32);
        (api().g_variant_get)(content, c!("(uu)"), &mut purpose, &mut hints);
        self.protected = matches!(purpose, 2..=4 | 8 | 9) || hints & 2048 != 0;
        if self.protected {
            self.reset();
        }
    }
    fn identify(&mut self) {
        if self.app.is_some() {
            return;
        }
        let app = APPS.lock().ok().and_then(|apps| {
            let app = apps.as_ref()?.get(&self.owner)?;
            (!app.is_empty()).then(|| app.clone())
        });
        if let Some(app) = app {
            self.session.set_app(&app);
            self.off = !nboard::settings::starts_vietnamese(&app);
            self.app = Some(app);
        }
    }
    fn reset(&mut self) {
        self.session.clear();
        self.snapshot = None;
        self.plain_caret = None;
        self.confirmed_plain = false;
        self.ahead = self.ahead.take().map(|_| ahead::Ahead::default());
        self.queue = Queue::Idle;
    }

    fn plain_key(&mut self, key: Key) {
        self.confirmed_plain = false;
        self.session.observe(key);
        self.plain_caret = match key {
            Key::Char(c) => self
                .plain_caret
                .and_then(|n| n.checked_add(c.len_utf16() as u32)),
            Key::Backspace => self.plain_caret.and_then(|n| n.checked_sub(1)),
            _ => None,
        };
    }

    fn plain_report(&mut self, left: &str, caret: u32, anchor: u32) {
        let typed = self.session.prefix();
        let same = caret == anchor
            && self.plain_caret.map_or(true, |pos| pos == caret)
            && left.strip_suffix(typed).is_some_and(|before| {
                !(before.ends_with(char::is_alphanumeric)
                    && typed.starts_with(char::is_alphanumeric))
            });
        // The first report establishes the location. Only a subsequent
        // matching report can authorize deletion there.
        self.confirmed_plain = same && self.plain_caret.is_some() && !typed.is_empty();
        if !same {
            // Even an identical suffix elsewhere is not our original edit.
            self.session.clear();
        }
        self.plain_caret = (caret == anchor).then_some(caret);
    }

    fn press(&mut self, sym: u32, state: u32) -> (Edit, usize) {
        let fresh = self.snapshot.is_some();
        if let Some((a, b, selected)) = self.snapshot.take() {
            // A selection belongs to one snapshot, not to the whole burst.
            self.session.sync(&a, &b, selected);
            self.queue = Queue::Idle;
        }
        // A queued Tab can move to a protected widget. Until Qt reports
        // the new context, relay the original events without composing them.
        if self.queue == Queue::Tab {
            return (Edit::PASS, 0);
        }
        let key = Key::from_sym(sym, state);
        if self.session.vim_command(key) {
            return (Edit::PASS, 0);
        }
        // Even after the space is acknowledged, Qt may dispatch native
        // Backspace after the next CommitText. Keep the single ASCII space
        // deletion ordered with the correction. Leave selections, emoji
        // and other graphemes to the widget.
        let undo_space = key == Key::Backspace && self.session.prefix().ends_with(' ');
        let (mut edit, after) = if fresh {
            self.session.press_range(key)
        } else {
            (self.session.press(key), 0)
        };
        if undo_space && edit == Edit::PASS {
            edit.remove = 1;
            edit.forward = false;
        }
        if edit.forward {
            if let Key::Char(c) = key {
                edit.text.push(c);
                edit.forward = false;
            }
        }
        if edit.remove != 0 || !edit.text.is_empty() {
            self.queue = Queue::Writing;
        }
        if matches!(key, Key::Cancel | Key::Escape) {
            // Leave application shortcuts and unrecognized keysyms native.
            self.queue = Queue::Idle;
        } else if self.queue == Queue::Writing && nboard::turn::is_tab((sym, state)) {
            self.queue = Queue::Tab;
        }
        (edit, after)
    }
}
#[derive(Default)]
struct Server {
    next: u64,
    portal: bool,
    fields: HashMap<String, Context>,
}
struct Request {
    bus: P,
    from: Str,
    path: Str,
    args: P,
}

impl Request {
    unsafe fn signal(&self, name: Str, data: P) {
        (api().g_dbus_connection_emit_signal)(
            self.bus,
            self.from,
            self.path,
            c!("org.freedesktop.IBus.InputContext"),
            name,
            data,
            nil(),
        );
    }
    unsafe fn commit(&self, text: &str) {
        if let Ok(s) = CString::new(text) {
            let attrs = (api().g_variant_new)(c!("(sa{sv}av)"), c!("IBusAttrList"), nil(), nil());
            let value =
                (api().g_variant_new)(c!("(sa{sv}sv)"), c!("IBusText"), nil(), s.as_ptr(), attrs);
            self.signal(c!("CommitText"), (api().g_variant_new)(c!("(v)"), value));
        }
    }
    unsafe fn apply(&self, edit: &Edit, after: usize) {
        if edit.remove + after > 0 {
            self.signal(
                c!("DeleteSurroundingText"),
                (api().g_variant_new)(
                    c!("(iu)"),
                    -(edit.remove as i32),
                    (edit.remove + after) as u32,
                ),
            );
        }
        if !edit.text.is_empty() {
            self.commit(&edit.text);
        }
    }
    unsafe fn keys(&self, field: &mut Context) -> bool {
        let (mut sym, mut code, mut state) = (0u32, 0u32, 0u32);
        (api().g_variant_get)(self.args, c!("(uuu)"), &mut sym, &mut code, &mut state);
        if state & 0x4000_0000 != 0 || (0xffe1..=0xffee).contains(&sym) {
            return false;
        }
        if field.disabled || field.protected {
            return false;
        }
        field.identify();
        if nboard::is_toggle(sym, state) {
            field.off = !field.off;
            nboard::settings::toggled(field.app.as_deref().unwrap_or(""), !field.off);
            let confirmed = field.confirmed_plain;
            let mut typed = std::mem::take(&mut field.session);
            field.reset();
            if let Some(app) = &field.app {
                typed.set_app(app);
                field.session.set_app(app);
            }
            self.signal(c!("RequireSurroundingText"), nil());
            if !field.off {
                // This request is asynchronous. Never delete on the strength
                // of a request that has not even reached the client yet.
                if !confirmed {
                    return true;
                }
                let edit = typed.rescue();
                if edit.remove > 0 {
                    field.session = typed;
                    field.queue = Queue::Writing;
                    self.apply(&edit, 0);
                }
            }
            return true;
        }
        if field.off {
            field.plain_key(Key::from_sym(sym, state));
            if let Some(ahead) = &mut field.ahead {
                *ahead = ahead::Ahead::default();
            }
            return false;
        }
        let (edit, after) = field.press(sym, state);
        if let Some(ahead) = &mut field.ahead {
            let now = Instant::now();
            match Key::from_sym(sym, state) {
                Key::Backspace if edit.forward => ahead.edit(1, "", now),
                _ if edit.forward => ahead.unknown(now),
                _ => ahead.edit(edit.remove, &edit.text, now),
            }
        }
        self.apply(&edit, after);
        if edit.forward && field.queue != Queue::Idle {
            // Keep Backspace, navigation, selection and Enter after any
            // delete/commit above. Qt still performs the native operation.
            self.signal(
                c!("ForwardKeyEvent"),
                (api().g_variant_new)(c!("(uuu)"), sym, code, state),
            );
            return true;
        }
        !edit.forward
    }
    unsafe fn surrounding(&self, field: &mut Context) {
        // An invalid or partial report cannot authorize a previous edit.
        field.confirmed_plain = false;
        let (mut value, mut caret, mut anchor) = (nil(), 0u32, 0u32);
        (api().g_variant_get)(self.args, c!("(vuu)"), &mut value, &mut caret, &mut anchor);
        if !field.protected
            && !field.disabled
            && (api().g_variant_is_container)(value) != 0
            && (api().g_variant_n_children)(value) >= 3
        {
            let string = (api().g_variant_get_child_value)(value, 2);
            let data = if (api().g_variant_is_of_type)(string, c!("s")) != 0 {
                (api().g_variant_get_string)(string, nil())
            } else {
                null()
            };
            if !data.is_null() {
                if let Ok(text) = CStr::from_ptr(data).to_str() {
                    if let Some(index) = utf16_index(text, caret) {
                        let (a, b) = text.split_at(index);
                        if field.off {
                            field.plain_report(a, caret, anchor);
                            (api().g_variant_unref)(string);
                            (api().g_variant_unref)(value);
                            return;
                        }
                        // A replacement yields intermediate delete and insert snapshots.
                        // Only the last one belongs to the next physical key.
                        // Pass more than a session keeps, so that it can see that
                        // the text was cut and does not take it for the whole line.
                        let start = a.char_indices().rev().nth(REPORT).map_or(0, |(i, _)| i);
                        let first = utf16_index(text, caret.min(anchor)).unwrap_or(index);
                        let now = Instant::now();
                        let old = |ahead: &mut ahead::Ahead| !ahead.hear(&text[..first], now);
                        if field.ahead.as_mut().is_some_and(old) {
                            (api().g_variant_unref)(string);
                            (api().g_variant_unref)(value);
                            return;
                        }
                        field.snapshot = Some((
                            a[start..].to_string(),
                            b.chars().take(REPORT).collect(),
                            caret != anchor,
                        ));
                    }
                }
            }
            (api().g_variant_unref)(string);
        }
        (api().g_variant_unref)(value);
    }
}

const REPORT: usize = 640;

fn utf16_index(text: &str, mut offset: u32) -> Option<usize> {
    for (i, c) in text.char_indices() {
        if offset == 0 {
            return Some(i);
        }
        offset = offset.checked_sub(c.len_utf16() as u32)?;
    }
    (offset == 0).then_some(text.len())
}

/// A question. An answer without the value it asks for ends programs that use
/// a recent libibus.
fn asks(member: &str) -> bool {
    let kinds = ["Get", "List", "Is", "Introspect", "Current"];
    kinds.iter().any(|kind| member.starts_with(kind))
}

/// GTK asks after each key whether the service has events for it. An error
/// would do, but libibus prints a warning for each.
unsafe fn polls(msg: P) -> bool {
    let args = (api().g_dbus_message_get_body)(msg);
    if args.is_null() || (api().g_variant_is_of_type)(args, c!("(ss)")) == 0 {
        return false;
    }
    let name = (api().g_variant_get_child_value)(args, 1);
    let text = (api().g_variant_get_string)(name, nil());
    let same = CStr::from_ptr(text).to_bytes() == b"PostProcessKeyEvent";
    (api().g_variant_unref)(name);
    same
}

unsafe fn handle(req: &Request, service: &mut Server, member: &str) -> P {
    let path = CStr::from_ptr(req.path).to_string_lossy();
    let owner = CStr::from_ptr(req.from).to_string_lossy();
    let has = |ty: Str| !req.args.is_null() && (api().g_variant_is_of_type)(req.args, ty) != 0;
    if member == "Get" {
        // Only what `polls` lets through: no events.
        let none = (api().g_variant_new)(c!("a(yv)"), nil());
        return (api().g_variant_new)(c!("(v)"), none);
    }
    if member == "CreateInputContext" {
        ask_app(req.bus, &owner);
        service.next += 1;
        let id = format!("/org/freedesktop/IBus/InputContext_{}", service.next);
        let path = CString::new(id.as_str()).unwrap();
        let value = (api().g_variant_new)(c!("(o)"), path.as_ptr());
        service.fields.insert(
            id,
            Context {
                owner: owner.into_owned(),
                ahead: service.portal.then(ahead::Ahead::default),
                ..Context::default()
            },
        );
        return value;
    }
    let Some(field) = service
        .fields
        .get_mut(path.as_ref())
        .filter(|f| f.owner == owner)
    else {
        return if member == "ProcessKeyEvent" {
            (api().g_variant_new)(c!("(b)"), 0i32)
        } else {
            nil()
        };
    };
    if member == "Destroy" {
        service.fields.remove(path.as_ref());
        return nil();
    }
    match member {
        "ProcessKeyEvent" if has(c!("(uuu)")) => {
            return (api().g_variant_new)(c!("(b)"), i32::from(req.keys(field)))
        }
        "FocusIn" | "SetCapabilities" => req.signal(c!("RequireSurroundingText"), nil()),
        "Enable" => {
            field.disabled = false;
            req.signal(c!("RequireSurroundingText"), nil());
        }
        "FocusOut" | "Disable" | "Reset" => {
            if member == "Disable" {
                field.disabled = true;
            }
            field.reset();
        }
        "SetSurroundingText" if has(c!("(vuu)")) => req.surrounding(field),
        "SetContentType" if has(c!("(uu)")) => {
            field.protect(req.args);
        }
        // The same as a property, which is what libibus sends.
        "Set" if has(c!("(ssv)")) => {
            let boxed = (api().g_variant_get_child_value)(req.args, 2);
            let value = (api().g_variant_get_child_value)(boxed, 0);
            if (api().g_variant_is_of_type)(value, c!("(uu)")) != 0 {
                field.protect(value);
            }
            (api().g_variant_unref)(value);
            (api().g_variant_unref)(boxed);
        }
        _ => {}
    }
    nil()
}

// GIO runs filters on a worker thread. Never access GUI objects from it.
// A filter owns the incoming reference only when it consumes the message.
unsafe extern "C" fn filter(bus: P, msg: P, incoming: i32, data: P) -> P {
    if incoming == 0 {
        return msg;
    }
    let kind = (api().g_dbus_message_get_message_type)(msg);
    let path = (api().g_dbus_message_get_path)(msg);
    let name = (api().g_dbus_message_get_member)(msg);
    let from = (api().g_dbus_message_get_sender)(msg);
    if kind == 4
        && !name.is_null()
        && !from.is_null()
        && CStr::from_ptr(from).to_bytes() == b"org.freedesktop.DBus"
        && CStr::from_ptr(name).to_bytes() == b"NameOwnerChanged"
    {
        let args = (api().g_dbus_message_get_body)(msg);
        if !args.is_null() && (api().g_variant_is_of_type)(args, c!("(sss)")) != 0 {
            let (mut id, mut old, mut new): (Str, Str, Str) = (null(), null(), null());
            (api().g_variant_get)(args, c!("(&s&s&s)"), &mut id, &mut old, &mut new);
            if *new == 0 && CStr::from_ptr(id).to_bytes().starts_with(b":") {
                if let Ok(mut server) = (&*data.cast::<Mutex<Server>>()).lock() {
                    server
                        .fields
                        .retain(|_, f| f.owner.as_bytes() != CStr::from_ptr(id).to_bytes());
                    gnome::gone(&CStr::from_ptr(id).to_string_lossy());
                    if let Ok(mut apps) = APPS.lock() {
                        if let Some(apps) = apps.as_mut() {
                            apps.remove(&*CStr::from_ptr(id).to_string_lossy());
                        }
                    }
                }
            }
        }
        return msg;
    }
    let portal = (*data.cast::<Mutex<Server>>())
        .lock()
        .is_ok_and(|s| s.portal);
    if kind == 1 && !portal && !name.is_null() && !from.is_null() && gnome::takes(msg) {
        return gnome::filter(bus, msg, incoming, nil());
    }
    if kind != 1
        || path.is_null()
        || name.is_null()
        || from.is_null()
        || !CStr::from_ptr(path)
            .to_bytes()
            .starts_with(b"/org/freedesktop/IBus")
        || CStr::from_ptr(name).to_str().map_or(true, asks) && !polls(msg)
    {
        // GIO answers with an error.
        return msg;
    }
    let service = &*data.cast::<Mutex<Server>>();
    let Ok(mut server) = service.lock() else {
        return msg;
    };
    let req = Request {
        bus,
        from,
        path,
        args: (api().g_dbus_message_get_body)(msg),
    };
    let result = handle(
        &req,
        &mut server,
        CStr::from_ptr(name).to_str().unwrap_or(""),
    );
    let reply = (api().g_dbus_message_new_method_reply)(msg);
    if !result.is_null() {
        (api().g_dbus_message_set_body)(reply, result);
    }
    (api().g_dbus_connection_send_message)(bus, reply, 0, nil(), nil());
    (api().g_object_unref)(reply);
    (api().g_object_unref)(msg);
    nil()
}
/// The same on the session bus, where Flatpak and Snap ask for IBus. Fields of
/// Qt are served here: it makes each edit in the text it has then, so nothing
/// has to wait for its reports.
unsafe extern "C" fn portal_filter(bus: P, msg: P, incoming: i32, data: P) -> P {
    if incoming == 0 {
        return msg;
    }
    let kind = (api().g_dbus_message_get_message_type)(msg);
    let name = (api().g_dbus_message_get_member)(msg);
    let from = (api().g_dbus_message_get_sender)(msg);
    let path = (api().g_dbus_message_get_path)(msg);
    if name.is_null() || from.is_null() || path.is_null() {
        return msg;
    }
    let ours = kind == 4
        || kind == 1 && {
            let from = CStr::from_ptr(from).to_string_lossy();
            let path = CStr::from_ptr(path).to_string_lossy();
            let known =
                |s: MutexGuard<Server>| s.fields.get(&*path).is_some_and(|f| f.owner == from);
            let new = CStr::from_ptr(name).to_bytes() == b"CreateInputContext";
            let server = (*data.cast::<Mutex<Server>>()).lock();
            new && path == "/org/freedesktop/IBus" && gnome::client(msg).starts_with('Q')
                || server.is_ok_and(known)
        };
    if ours {
        filter(bus, msg, incoming, data)
    } else {
        gnome::filter(bus, msg, incoming, nil())
    }
}
unsafe fn add_portal(bus: P) {
    // Other numbers than those of the fields that are not of Qt.
    let next = 1_000_000;
    let server = Server {
        next,
        portal: true,
        ..Server::default()
    };
    let data = Box::into_raw(Box::new(Mutex::new(server)));
    (api().g_dbus_connection_add_filter)(bus, portal_filter, data.cast(), destroy);
}
unsafe extern "C" fn destroy(data: P) {
    drop(Box::from_raw(data.cast::<Mutex<Server>>()));
}
unsafe fn serve(address: &str) -> io::Result<P> {
    let addr = CString::new(address).map_err(|_| io::Error::other("Invalid bus address"))?;
    let bus = (api().g_dbus_connection_new_for_address_sync)(addr.as_ptr(), 9, nil(), nil(), nil());
    if bus.is_null() {
        return Err(io::Error::other("Cannot open private D-Bus"));
    }
    let result = (api().g_dbus_connection_call_sync)(
        bus,
        c!("org.freedesktop.DBus"),
        c!("/org/freedesktop/DBus"),
        c!("org.freedesktop.DBus"),
        c!("RequestName"),
        (api().g_variant_new)(c!("(su)"), c!("org.freedesktop.IBus"), 4u32),
        c!("(u)"),
        0,
        2000,
        nil(),
        nil(),
    );
    if result.is_null() {
        return Err(io::Error::other("Cannot register Qt endpoint"));
    }
    (api().g_variant_unref)(result);
    let subscribed = (api().g_dbus_connection_call_sync)(
        bus,
        c!("org.freedesktop.DBus"),
        c!("/org/freedesktop/DBus"),
        c!("org.freedesktop.DBus"),
        c!("AddMatch"),
        (api().g_variant_new)(
            c!("(s)"),
            c!("type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg2=''"),
        ),
        c!("()"),
        0,
        2000,
        nil(),
        nil(),
    );
    if subscribed.is_null() {
        return Err(io::Error::other("Cannot monitor Qt disconnects"));
    }
    (api().g_variant_unref)(subscribed);
    let data = Box::into_raw(Box::new(Mutex::new(Server::default())));
    (api().g_dbus_connection_add_filter)(bus, filter, data.cast(), destroy);
    Ok(bus)
}

/// Be known on the session bus as well: the module for GTK 3 and 4 in newer
/// versions of IBus gives no key to a service without its name there. Only a
/// bus that runs already; another service that asks for the name gets it.
unsafe fn announce() -> P {
    let address = env::var("DBUS_SESSION_BUS_ADDRESS").ok().or_else(|| {
        let path = format!("/run/user/{}/bus", getuid());
        let found = fs::metadata(&path).is_ok();
        found.then(|| format!("unix:path={path}"))
    });
    let Some(address) = address.and_then(|s| CString::new(s).ok()) else {
        return nil();
    };
    let new = api().g_dbus_connection_new_for_address_sync;
    let bus = new(address.as_ptr(), 9, nil(), nil(), nil());
    if bus.is_null() {
        return nil();
    }
    let answer = (api().g_dbus_connection_call_sync)(
        bus,
        c!("org.freedesktop.DBus"),
        c!("/org/freedesktop/DBus"),
        c!("org.freedesktop.DBus"),
        c!("RequestName"),
        (api().g_variant_new)(c!("(su)"), c!("org.freedesktop.IBus"), 1u32),
        c!("(u)"),
        0,
        2000,
        nil(),
        nil(),
    );
    if !answer.is_null() {
        (api().g_variant_unref)(answer);
    }
    bus
}

struct Private {
    dir: PathBuf,
    /// The socket and the address, where a Snap may reach them too.
    shared: Option<(PathBuf, PathBuf)>,
    bus: Option<Child>,
}
impl Drop for Private {
    fn drop(&mut self) {
        if let Some(child) = &mut self.bus {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some((socket, address)) = &self.shared {
            let _ = fs::remove_file(address);
            let _ = fs::remove_file(socket);
        }
        for name in ["address", "pending", "bus.conf"] {
            let _ = fs::remove_file(self.dir.join(name));
        }
        let _ = fs::remove_file(self.dir.join("bus"));
        let _ = fs::remove_dir(&self.dir);
    }
}
// Keep the bus private to this user. An input endpoint must never start
// unrelated services or enable message monitoring by other applications.
const BUS: &str = r#"<busconfig>
<type>session</type>
<auth>EXTERNAL</auth>
<listen>unix:tmpdir=/tmp</listen>
<!-- Qt can queue several surrounding-text updates per keystroke during
     a burst. Bound outstanding replies on this private connection only. -->
<limit name="max_replies_per_connection">4096</limit>
<!-- snapd lets its programs reach the socket of an input method, but has no
     rule for the messages on it: the bus of IBus itself does not ask AppArmor.
     Programs still cannot listen to each other here. -->
<apparmor mode="disabled"/>
<policy context="default">
  <allow send_destination="*"/>
  <allow receive_sender="*"/>
  <allow own="org.freedesktop.IBus"/>
  <deny send_interface="org.freedesktop.DBus.Monitoring"/>
</policy>
</busconfig>"#;

fn instance() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64
}

fn directory(id: u32, nonce: u64) -> PathBuf {
    let root = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|d| {
            d.is_absolute()
                && d.as_os_str().len() < 55
                && d.to_str().is_some_and(|s| {
                    s.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"/_-.".contains(&c))
                })
                && d.symlink_metadata().is_ok_and(|m| {
                    m.is_dir() && m.uid() == unsafe { getuid() } && m.mode() & 0o077 == 0
                })
        })
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    root.join(format!("nboard-qt-{id}-{nonce:x}"))
}
/// Where snapd lets programs reach an input method: its socket has to be at
/// ~/.cache/ibus/dbus-* and its address in ~/.config/ibus/bus.
fn shared(id: u32, nonce: u64) -> Option<(PathBuf, PathBuf)> {
    let home = PathBuf::from(env::var_os("HOME")?);
    let plain = |s: &str| {
        let good = |c: u8| c.is_ascii_alphanumeric() || b"/_-.".contains(&c);
        s.len() < 50 && s.bytes().all(good)
    };
    if !home.is_absolute() || !home.to_str().is_some_and(plain) {
        return None;
    }
    Some((
        home.join(format!(".cache/ibus/dbus-nboard-{id}-{nonce:x}")),
        home.join(format!(".config/ibus/bus/nboard-{id}-{nonce:x}")),
    ))
}
/// Make the folders for them, and remove what a killed process left there.
fn prepare(shared: &(PathBuf, PathBuf)) -> bool {
    [&shared.0, &shared.1].into_iter().all(|path| {
        let dir = path.parent().unwrap();
        let made = fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir);
        let own = dir.metadata().is_ok_and(|m| m.uid() == unsafe { getuid() });
        for old in fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = old.file_name();
            let name = name.to_str().unwrap_or_default();
            let rest = name.strip_prefix("dbus-").unwrap_or(name);
            let id = rest
                .strip_prefix("nboard-")
                .and_then(|s| s.split('-').next());
            if id.is_some_and(|id| !PathBuf::from("/proc").join(id).exists()) {
                let _ = fs::remove_file(old.path());
            }
        }
        made.is_ok() && own
    })
}
fn login(pid: u32) -> io::Result<()> {
    let nonce = instance();
    let mut worker = Command::new(env::current_exe()?)
        .arg("--session")
        .arg(pid.to_string())
        .arg(nonce.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let dir = directory(worker.id(), nonce);
    let path = dir.join("address");
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if worker.try_wait()?.is_some() {
            return Err(io::Error::other("Qt login endpoint unavailable"));
        }
        if path.is_file()
            && dir.symlink_metadata().is_ok_and(|m| {
                m.is_dir() && m.uid() == unsafe { getuid() } && m.mode() & 0o077 == 0
            })
        {
            let shared = shared(worker.id(), nonce).map(|(_, address)| address);
            let path = shared.filter(|p| p.is_file()).unwrap_or(path);
            println!("{}", path.display());
            return Ok(());
        }
        thread::sleep(Duration::from_millis(10));
    }
    let _ = worker.kill();
    let _ = worker.wait();
    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "Qt login startup timed out",
    ))
}
mod ahead;
mod gnome;

fn main() -> io::Result<()> {
    // This compatibility name identifies our protocol service to Qt.
    // Do not interpret commands intended for a different daemon as apps.
    if env::args_os()
        .next()
        .is_some_and(|arg| PathBuf::from(arg).ends_with("ibus-daemon"))
    {
        println!(
            "NBoard {} — Qt input protocol provider (nboard-qt)",
            env!("CARGO_PKG_VERSION")
        );
        return Ok(());
    }
    let mut args = env::args_os().skip(1);
    let program = args
        .next()
        .ok_or_else(|| io::Error::other("nboard qt PROGRAM [ARGS]"))?;
    if program == "--gnome" {
        let _ = API.set(unsafe { Api::load()? });
        return gnome::run();
    }
    if program == "--portal" {
        let _ = API.set(unsafe { Api::load()? });
        return gnome::portal();
    }
    let session = if program == "--login" || program == "--session" {
        let pid = args
            .next()
            .and_then(|s| s.to_str()?.parse::<u32>().ok())
            .filter(|p| *p > 1)
            .ok_or_else(|| io::Error::other("Missing desktop session PID"))?;
        if program == "--login" {
            return login(pid);
        }
        let path = PathBuf::from(format!("/proc/{pid}"));
        let inode = path.metadata()?.ino();
        Some((path, inode))
    } else {
        None
    };
    let _ = API.set(unsafe { Api::load()? });
    nboard::settings::watch("");
    let id = std::process::id();
    let nonce = if session.is_some() {
        args.next()
            .and_then(|s| s.to_str()?.parse().ok())
            .unwrap_or_else(instance)
    } else {
        instance()
    };
    let dir = directory(id, nonce);
    fs::DirBuilder::new().mode(0o700).create(&dir)?;
    let shared = shared(id, nonce).filter(prepare);
    let socket = (shared.as_ref()).map_or(dir.join("bus"), |(socket, _)| socket.clone());
    let mut guard = Private {
        dir,
        shared,
        bus: None,
    };
    fs::write(guard.dir.join("bus.conf"), BUS)?;
    let mut daemon = Command::new("dbus-daemon");
    daemon
        .arg(format!("--config-file={}/bus.conf", guard.dir.display()))
        .arg("--nofork")
        .arg("--print-address=1")
        .arg(format!("--address=unix:path={}", socket.display()))
        .stdout(Stdio::piped());
    // Linux PR_SET_PDEATHSIG protects against an orphaned private bus when
    // the session is terminated abruptly. Only async-signal-safe calls here.
    unsafe {
        daemon.pre_exec(move || {
            if prctl(1, 15, 0, 0, 0) != 0 {
                return Err(io::Error::last_os_error());
            }
            if getppid() != id as i32 {
                return Err(io::Error::from_raw_os_error(3));
            }
            Ok(())
        });
    }
    let child = daemon.spawn()?;
    guard.bus = Some(child);
    let mut address = String::new();
    BufReader::new(guard.bus.as_mut().unwrap().stdout.take().unwrap()).read_line(&mut address)?;
    let address = address.trim();
    gnome::serve_gtk()?;
    let connection = unsafe { serve(address)? };
    let mut file = guard.dir.join("address");
    let text = format!("IBUS_ADDRESS={address}\nIBUS_DAEMON_PID={id}\n");
    if let Some((_, address)) = &guard.shared {
        fs::write(address, &text)?;
    }
    fs::write(guard.dir.join("pending"), &text)?;
    fs::rename(guard.dir.join("pending"), &file)?;
    if let Some((_, address)) = &guard.shared {
        file.clone_from(address);
    }
    if let Some((path, inode)) = session {
        // LightDM execs the desktop in its session shell's PID. Stop on
        // logout or PID reuse, whatever becomes of the session bus.
        let name = unsafe { announce() };
        while path.metadata().is_ok_and(|m| m.ino() == inode)
            && guard.bus.as_mut().unwrap().try_wait()?.is_none()
        {
            thread::sleep(Duration::from_secs(1));
        }
        unsafe {
            if !name.is_null() {
                (api().g_object_unref)(name);
            }
            (api().g_object_unref)(connection);
        }
        return Ok(());
    }
    let exit = Command::new(program)
        .args(args)
        .env("QT_IM_MODULE", "ibus")
        .env("QT_IM_MODULES", "ibus")
        .env("IBUS_ADDRESS_FILE", file)
        .env_remove("IBUS_USE_PORTAL")
        .env("IBUS_ENABLE_SYNC_MODE", "1")
        .status()?;
    unsafe {
        (api().g_object_unref)(connection);
    }
    drop(guard);
    std::process::exit(exit.code().unwrap_or(1));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rescue_requires_the_latest_text_at_the_original_caret() {
        let mut field = Context::default();
        for c in "tieengs".chars() {
            field.plain_key(Key::Char(c));
        }
        assert!(!field.confirmed_plain);
        field.plain_report("tieengs tieengs", 15, 15);
        assert!(!field.confirmed_plain);
        field.reset();
        field.plain_report("tieengs ", 8, 8);
        for c in "tieengs".chars() {
            field.plain_key(Key::Char(c));
        }
        field.plain_report("tieengs tieengs", 15, 15);
        assert!(field.confirmed_plain);
        field.plain_report("tieengs", 7, 7);
        assert!(!field.confirmed_plain);
        assert!(field.session.prefix().is_empty());
        for (left, caret, anchor) in [("tieengs", 7, 4), ("1234567", 7, 7), ("atieengs", 8, 8)] {
            field.reset();
            field.plain_report("", 0, 0);
            for c in "tieengs".chars() {
                field.plain_key(Key::Char(c));
            }
            field.plain_report(left, caret, anchor);
            assert!(!field.confirmed_plain);
        }
    }

    fn type_text(field: &mut Context, keys: &str) {
        for c in keys.chars() {
            assert!(!field.press(c as u32, 0).0.forward);
        }
    }

    #[test]
    fn burst_keeps_backspace_and_corrections_ordered() {
        let mut field = Context::default();
        type_text(&mut field, "daauf ");
        assert_eq!(field.session.prefix(), "dầu ");
        let erase = field.press(0xff08, 0).0;
        assert_eq!((erase.forward, erase.remove), (false, 1));
        assert!(field.queue == Queue::Writing);
        type_text(&mut field, "d");
        assert_eq!(field.session.prefix(), "đầu");
        type_text(&mut field, "s");
        assert_eq!(field.session.prefix(), "đấu");
        field.snapshot = Some(("🙂 dầu".into(), " cuối".into(), false));
        type_text(&mut field, "d");
        assert_eq!(field.session.prefix(), "🙂 đầu");
    }

    #[test]
    fn confirmed_space_cannot_be_erased_after_the_correction() {
        let mut field = Context::default();
        type_text(&mut field, "daauf ");
        field.snapshot = Some(("dầu ".into(), String::new(), false));
        assert_eq!(field.press(0xff08, 0).0.remove, 1);
        assert_eq!(field.press('d' as u32, 0).0.text, "đầu");
        field.reset();
        type_text(&mut field, "ddaauf ");
        assert_eq!(field.press(0xff08, 0).0.remove, 1);
        assert_eq!(field.press('s' as u32, 0).0.text, "ấu");
        assert!(field.press(0xff08, 0).0.forward);
        for (left, selected) in [("dầu ", true), ("🙂", false), ("a\u{301}", false)] {
            field.snapshot = Some((left.into(), String::new(), selected));
            assert!(field.press(0xff08, 0).0.forward);
        }
    }

    #[test]
    fn restore_word_before_tab_and_do_not_compose_across_fields() {
        for (sym, flags) in [(0xff09, 0), (0xff09, 16), (0xfe20, 17), (0xff89, 16)] {
            let mut field = Context::default();
            type_text(&mut field, "vieet");
            let edit = field.press(sym, flags).0;
            assert!(edit.forward);
            assert_eq!((edit.remove, edit.text.as_str()), (2, "eet"));
            for c in "daauf".chars() {
                assert_eq!(field.press(c as u32, 0).0, Edit::PASS);
                assert!(field.queue == Queue::Tab);
                assert!(field.session.prefix().is_empty());
            }
            // A text editor can also insert a tab without changing focus.
            field.snapshot = Some(("vieet\t".into(), String::new(), false));
            type_text(&mut field, "daauf");
            assert_eq!(field.session.prefix(), "vieet\tdầu");
            field.reset();
            assert!(field.queue == Queue::Idle);
        }
    }

    #[test]
    fn replay_navigation_only_while_waiting_for_the_widget() {
        for (sym, state) in [
            (0xff08, 0),
            (0xffff, 0),
            (0xff51, 0),
            (0xff53, 0),
            (0xff50, 0),
            (0xff57, 0),
            (0xff0d, 0),
            (97, 4),
        ] {
            let mut field = Context::default();
            type_text(&mut field, "abc");
            assert!(field.press(sym, state).0.forward);
            assert!(field.queue == Queue::Writing);
            field.snapshot = Some(("abc".into(), String::new(), false));
            assert!(field.press(sym, state).0.forward);
            assert!(field.queue == Queue::Idle);
        }
        let mut field = Context::default();
        type_text(&mut field, "abc");
        assert!(field.press('c' as u32, 4).0.forward);
        assert!(field.queue == Queue::Idle);
    }
}
