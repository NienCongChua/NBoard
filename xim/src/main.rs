//! Process- or session-scoped XIM endpoint for legacy X11 applications.
//! Xlib handles X11 transport and COMPOUND_TEXT conversion only.
mod context;
mod direct;
mod probe;
mod protocol;
use protocol::Client;
use std::{
    collections::HashMap,
    env,
    ffi::{c_char, c_void, CString},
    io,
    process::Command,
    ptr::{null, null_mut},
    time::Duration,
};

type Id = usize;
type P = *mut c_void;
type Str = *const c_char;
#[repr(C)]
struct TextProperty {
    data: *mut u8,
    encoding: Id,
    format: i32,
    n: usize,
}
#[repr(C)]
struct Message {
    kind: i32,
    serial: Id,
    sent: i32,
    display: P,
    window: Id,
    atom: Id,
    format: i32,
    data: [Id; 5],
}
#[repr(C)]
struct Request {
    kind: i32,
    serial: Id,
    sent: i32,
    display: P,
    owner: Id,
    window: Id,
    selection: Id,
    target: Id,
    property: Id,
    time: Id,
}
#[repr(C)]
struct Answer {
    kind: i32,
    serial: Id,
    sent: i32,
    display: P,
    window: Id,
    selection: Id,
    target: Id,
    property: Id,
    time: Id,
}
#[repr(C)]
struct Destroy {
    kind: i32,
    serial: Id,
    sent: i32,
    display: P,
    event: Id,
    window: Id,
}
#[repr(C)]
struct Poll {
    fd: i32,
    events: i16,
    revents: i16,
}
extern "C" {
    fn setlocale(category: i32, lang: Str) -> Str;
    fn poll(fds: *mut Poll, n: usize, timeout: i32) -> i32;
}
#[link(name = "libX11.so.6", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn XOpenDisplay(name: Str) -> P;
    fn XCloseDisplay(d: P) -> i32;
    fn XConnectionNumber(d: P) -> i32;
    fn XPending(d: P) -> i32;
    fn XNextEvent(d: P, event: P) -> i32;
    fn XFlush(d: P) -> i32;
    fn XDefaultRootWindow(d: P) -> Id;
    fn XCreateSimpleWindow(
        d: P,
        w: Id,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        border: u32,
        color: Id,
        background: Id,
    ) -> Id;
    fn XDestroyWindow(d: P, w: Id) -> i32;
    fn XGetGeometry(
        d: P,
        w: Id,
        root: *mut Id,
        x: *mut i32,
        y: *mut i32,
        width: *mut u32,
        height: *mut u32,
        border: *mut u32,
        depth: *mut u32,
    ) -> i32;
    fn XSelectInput(d: P, w: Id, mask: isize) -> i32;
    fn XInternAtom(d: P, name: Str, only: i32) -> Id;
    fn XSetSelectionOwner(d: P, atom: Id, owner: Id, time: Id) -> i32;
    fn XGetSelectionOwner(d: P, atom: Id) -> Id;
    fn XSendEvent(d: P, w: Id, propagate: i32, mask: isize, event: P) -> i32;
    fn XChangeProperty(
        d: P,
        w: Id,
        prop: Id,
        ty: Id,
        format: i32,
        mode: i32,
        data: *const u8,
        len: i32,
    ) -> i32;
    fn XGetWindowProperty(
        d: P,
        w: Id,
        prop: Id,
        offset: isize,
        len: isize,
        delete: i32,
        ty: Id,
        actual: *mut Id,
        format: *mut i32,
        n: *mut Id,
        left: *mut Id,
        data: *mut *mut u8,
    ) -> i32;
    fn XFree(data: P) -> i32;
    fn XQueryTree(
        d: P,
        w: Id,
        root: *mut Id,
        parent: *mut Id,
        children: *mut *mut Id,
        n: *mut u32,
    ) -> i32;
    fn XKeysymToKeycode(d: P, sym: Id) -> u8;
    fn XkbKeycodeToKeysym(d: P, key: u8, group: i32, level: i32) -> Id;
    fn Xutf8TextListToTextProperty(
        d: P,
        text: *const Str,
        count: i32,
        style: i32,
        out: *mut TextProperty,
    ) -> i32;
    fn XConvertSelection(d: P, selection: Id, target: Id, property: Id, w: Id, time: Id) -> i32;
    fn XSetErrorHandler(handler: unsafe extern "C" fn(P, P) -> i32) -> P;
}
unsafe extern "C" fn gone(_: P, _: P) -> i32 {
    0
}

struct Display {
    context: Option<context::Channel>,
    raw: P,
    buttons: Option<Buttons>,
    root: Id,
    owner: Id,
    selection: Id,
    servers: Id,
    locales: Id,
    transport: Id,
    protocol: Id,
    connect: Id,
    more: Id,
    pid: Id,
    serving: Id,
    backspace: u8,
    right: u8,
    chord: u8,
    utf8: Id,
    word: Id,
    // First event code of XFixes, if selections can be observed.
    fixes: Option<i32>,
    props: Vec<Id>,
    name: String,
    locale: String,
}
impl Display {
    // Selecting button presses on an intermediate drawing window can
    // prevent them from propagating to the toolkit. Only add InputOnly
    // targets (e.g. a GTK entry's text area) alongside the actual key
    // window. The X server reports depth zero for InputOnly windows.
    fn watch_input(&self, w: Id) {
        if w <= 1 || w == self.root || w == self.owner {
            return;
        }
        let (mut root, mut x, mut y, mut width, mut height, mut border, mut depth) =
            (0, 0, 0, 0, 0, 0, 0);
        let ok = unsafe {
            XGetGeometry(
                self.raw,
                w,
                &mut root,
                &mut x,
                &mut y,
                &mut width,
                &mut height,
                &mut border,
                &mut depth,
            )
        };
        if ok != 0 && depth == 0 {
            self.watch(w);
        }
    }

    /// Leave a mark, so that `nboard direct` keeps its hands off this window.
    fn serves(&self, w: Id) {
        if w > 1 && w != self.root {
            unsafe {
                XChangeProperty(
                    self.raw,
                    w,
                    self.serving,
                    6,
                    32,
                    0,
                    (&1usize as *const Id).cast(),
                    1,
                );
            }
        }
    }
    fn watch(&self, w: Id) {
        if w > 1 && w != self.root && w != self.owner {
            unsafe {
                if let Some(buttons) = &self.buttons {
                    let mut bits = 1u8 << 4;
                    let mut mask = XiMask {
                        device: 1,
                        len: 1,
                        bits: &mut bits,
                    };
                    (buttons.select)(self.raw, w, &mut mask, 1);
                } else {
                    XSelectInput(self.raw, w, 1 << 3);
                }
            }
        }
    }
    unsafe fn start() -> io::Result<Self> {
        setlocale(0, b"\0".as_ptr().cast());
        let raw = XOpenDisplay(null());
        if raw.is_null() {
            return Err(io::Error::other("No X11 display"));
        }
        XSetErrorHandler(gone);
        let root = XDefaultRootWindow(raw);
        let atom = |s: &str| {
            let name = CString::new(s).unwrap();
            XInternAtom(raw, name.as_ptr(), 0)
        };
        let name = format!("nboard_{}", std::process::id());
        let selection = atom(&format!("@server={name}"));
        if XGetSelectionOwner(raw, selection) != 0 {
            return Err(io::Error::other("XIM name in use"));
        }
        let owner = XCreateSimpleWindow(raw, root, 0, 0, 1, 1, 0, 0, 0);
        let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
            .iter()
            .find_map(|v| env::var(v).ok().filter(|s| !s.is_empty()))
            .unwrap_or_else(|| "C.UTF-8".into());
        let d = Self {
            context: None,
            raw,
            buttons: Buttons::open(raw),
            root,
            owner,
            selection,
            name,
            servers: atom("XIM_SERVERS"),
            locales: atom("LOCALES"),
            transport: atom("TRANSPORT"),
            protocol: atom("_XIM_PROTOCOL"),
            connect: atom("_XIM_XCONNECT"),
            more: atom("_XIM_MOREDATA"),
            pid: atom("_NET_WM_PID"),
            serving: atom("_NBOARD_XIM"),
            backspace: XKeysymToKeycode(raw, 0xff08),
            right: XKeysymToKeycode(raw, 0xff53),
            chord: XKeysymToKeycode(raw, probe::CHORD_SYM),
            utf8: atom("UTF8_STRING"),
            word: atom("_NBOARD_XIM_WORD"),
            fixes: watch_selection(raw, owner),
            props: (0..16).map(|n| atom(&format!("_NBOARD_XIM_{n}"))).collect(),
            locale,
        };
        XSetSelectionOwner(raw, selection, owner, 0);
        if XGetSelectionOwner(raw, selection) != owner {
            return Err(io::Error::other("Cannot own XIM selection"));
        }
        XChangeProperty(
            raw,
            root,
            d.servers,
            4,
            32,
            2,
            (&selection as *const Id).cast(),
            1,
        );
        XFlush(raw);
        Ok(d)
    }
    fn symbol(&self, key: u8, state: u32) -> u32 {
        unsafe {
            let group = ((state >> 13) & 3) as i32;
            let mut sym = XkbKeycodeToKeysym(self.raw, key, group, (state & 1) as i32) as u32;
            if sym == 0 {
                sym = XkbKeycodeToKeysym(self.raw, key, group, 0) as u32;
            }
            if state & 2 != 0 && matches!(sym,65..=90|97..=122) {
                sym ^= 32;
            }
            sym
        }
    }
    fn can_probe(&self, window: Id) -> bool {
        self.fixes.is_some()
            && self.chord != 0
            && self.right != 0
            && unsafe { self.property(window, 67, 31, false) }
                .split(|&b| b == 0)
                .any(|name| name.starts_with(b"dev.zed.Zed"))
            && probe::bound()
    }
    /// The program that owns a window or one of its parents.
    fn program(&self, window: Id) -> Option<String> {
        let mut window = window;
        for _ in 0..8 {
            if window <= 1 || window == self.root {
                return None;
            }
            let pid = unsafe { self.property(window, self.pid, 6, false) };
            if let Some(pid) = pid.get(..4) {
                let pid = u32::from_ne_bytes(pid.try_into().ok()?);
                let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
                return Some(exe.file_name()?.to_str()?.to_owned());
            }
            let (mut root, mut parent, mut children, mut n) = (0, 0, null_mut(), 0);
            unsafe {
                let ok = XQueryTree(
                    self.raw,
                    window,
                    &mut root,
                    &mut parent,
                    &mut children,
                    &mut n,
                );
                if !children.is_null() {
                    XFree(children.cast());
                }
                if ok == 0 {
                    return None;
                }
            }
            window = parent;
        }
        None
    }
    fn read_selection(&self) {
        unsafe {
            XConvertSelection(self.raw, 1, self.utf8, self.word, self.owner, 0);
        }
    }
    fn compound(&self, text: &str) -> Option<Vec<u8>> {
        let s = CString::new(text).ok()?;
        let mut prop = TextProperty {
            data: null_mut(),
            encoding: 0,
            format: 0,
            n: 0,
        };
        unsafe {
            if Xutf8TextListToTextProperty(self.raw, &s.as_ptr(), 1, 1, &mut prop) < 0
                || prop.data.is_null()
            {
                return None;
            }
            let v = std::slice::from_raw_parts(prop.data, prop.n).to_vec();
            XFree(prop.data.cast());
            Some(v)
        }
    }
    unsafe fn send<T>(&self, w: Id, msg: &T) {
        let mut data = [0usize; 24];
        std::ptr::copy_nonoverlapping(
            (msg as *const T).cast::<u8>(),
            data.as_mut_ptr().cast(),
            std::mem::size_of::<T>(),
        );
        XSendEvent(self.raw, w, 0, 0, data.as_mut_ptr().cast());
    }
    unsafe fn selection_request(&self, r: &Request) {
        if r.selection != self.selection {
            return;
        }
        let mut property = if r.property == 0 {
            r.target
        } else {
            r.property
        };
        let value = if r.target == self.transport {
            "@transport=X/".to_owned()
        } else if r.target == self.locales {
            format!("@locale={},C,C.UTF-8,en_US.UTF-8,vi_VN.UTF-8", self.locale)
        } else {
            property = 0;
            String::new()
        };
        if property != 0 {
            XChangeProperty(
                self.raw,
                r.window,
                property,
                r.target,
                8,
                0,
                value.as_ptr(),
                value.len() as i32,
            );
        }
        let answer = Answer {
            kind: 31,
            serial: 0,
            sent: 1,
            display: self.raw,
            window: r.window,
            selection: r.selection,
            target: r.target,
            property,
            time: r.time,
        };
        self.send(r.window, &answer);
    }
    unsafe fn packet(&self, c: &mut Client, bytes: &[u8]) {
        let mut msg = Message {
            kind: 33,
            serial: 0,
            sent: 1,
            display: self.raw,
            window: c.window,
            atom: self.protocol,
            format: 8,
            data: [0; 5],
        };
        if bytes.len() <= 20 {
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                msg.data.as_mut_ptr().cast(),
                bytes.len(),
            );
        } else {
            let prop = self.props[c.property % self.props.len()];
            c.property = c.property.wrapping_add(1);
            XChangeProperty(
                self.raw,
                c.window,
                prop,
                31,
                8,
                2,
                bytes.as_ptr(),
                bytes.len() as i32,
            );
            msg.format = 32;
            msg.data[0] = bytes.len();
            msg.data[1] = prop;
        }
        self.send(c.window, &msg);
    }
    unsafe fn property(&self, w: Id, atom: Id, ty: Id, delete: bool) -> Vec<u8> {
        let (mut actual, mut format, mut n, mut left, mut data) = (0, 0, 0, 0, null_mut());
        let ok = XGetWindowProperty(
            self.raw,
            w,
            atom,
            0,
            65536,
            delete as i32,
            ty,
            &mut actual,
            &mut format,
            &mut n,
            &mut left,
            &mut data,
        );
        if data.is_null() {
            return vec![];
        }
        let width = if format == 32 {
            std::mem::size_of::<Id>()
        } else {
            1
        };
        let result = if ok == 0 && actual == ty && left == 0 && matches!(format, 8 | 32) {
            std::slice::from_raw_parts(data, n * width).to_vec()
        } else {
            vec![]
        };
        XFree(data.cast());
        result
    }
    unsafe fn message(&self, clients: &mut HashMap<Id, Client>, m: &Message) {
        if m.window == self.owner && m.atom == self.connect && m.format == 32 && clients.len() < 256
        {
            let w = m.data[0];
            let channel = XCreateSimpleWindow(self.raw, self.root, 0, 0, 1, 1, 0, 0, 0);
            XSelectInput(self.raw, w, 1 << 17);
            clients.insert(channel, Client::new(w));
            let reply = Message {
                kind: 33,
                serial: 0,
                sent: 1,
                display: self.raw,
                window: w,
                atom: self.connect,
                format: 32,
                data: [channel, 0, 0, 20, 0],
            };
            self.send(w, &reply);
            return;
        }
        let Some(c) = clients.get_mut(&m.window) else {
            return;
        };
        if m.atom != self.protocol && m.atom != self.more {
            return;
        }
        let packets = if m.format == 8 && m.atom == self.protocol && c.incoming.is_empty() {
            // A single ClientMessage already holds the entire sync reply.
            let bytes = std::slice::from_raw_parts(m.data.as_ptr().cast(), 20);
            c.receive(self, bytes)
        } else if m.format == 8 {
            if c.incoming.len() > 262144 {
                c.incoming.clear();
                return;
            }
            c.incoming
                .extend_from_slice(std::slice::from_raw_parts(m.data.as_ptr().cast(), 20));
            if m.atom == self.more {
                return;
            }
            let bytes = std::mem::take(&mut c.incoming);
            c.receive(self, &bytes)
        } else if m.format == 32 {
            let mut bytes = self.property(m.window, m.data[1], 31, true);
            bytes.truncate(m.data[0]);
            c.receive(self, &bytes)
        } else {
            return;
        };
        if !packets.is_empty() {
            for packet in packets {
                self.packet(c, &packet);
            }
            // XPending need not flush while events are queued. Let the
            // client acknowledge this edit while we process the next ones.
            XFlush(self.raw);
        }
    }
    fn run(
        &self,
        mut exited: impl FnMut() -> io::Result<Option<i32>>,
        idle_ms: i32,
    ) -> io::Result<i32> {
        let mut clients: HashMap<Id, Client> = HashMap::new();
        unsafe {
            let mut wait = Poll {
                fd: XConnectionNumber(self.raw),
                events: 1,
                revents: 0,
            };
            loop {
                for _ in 0..256 {
                    if XPending(self.raw) == 0 {
                        break;
                    }
                    let mut event = [0usize; 24];
                    let p = event.as_mut_ptr().cast::<c_void>();
                    XNextEvent(self.raw, p);
                    match *p.cast::<i32>() {
                        kind if self.fixes == Some(kind) => {
                            for client in clients.values_mut() {
                                client.selection_changed(self);
                            }
                        }
                        31 => {
                            let a = &*p.cast::<Answer>();
                            if a.window == self.owner && a.selection == 1 {
                                let text = (a.property == self.word)
                                    .then(|| self.property(self.owner, self.word, self.utf8, true))
                                    .and_then(|bytes| String::from_utf8(bytes).ok());
                                for client in clients.values_mut() {
                                    for packet in client.selection_text(self, text.clone()) {
                                        self.packet(client, &packet);
                                    }
                                }
                            }
                        }
                        35 => {
                            if let Some(w) =
                                self.buttons.as_ref().and_then(|b| b.click(self.raw, p))
                            {
                                for client in clients.values_mut() {
                                    client.clicked(w);
                                }
                            }
                        }
                        5 => {
                            let w = (*p.cast::<Message>()).window;

                            for client in clients.values_mut() {
                                client.clicked(w);
                            }
                        }
                        30 => self.selection_request(&*p.cast::<Request>()),
                        33 => self.message(&mut clients, &*p.cast::<Message>()),
                        17 => {
                            let w = (*p.cast::<Destroy>()).window;
                            clients.retain(|&channel, c| {
                                if c.window == w {
                                    XDestroyWindow(self.raw, channel);
                                    false
                                } else {
                                    true
                                }
                            });
                        }
                        _ => {}
                    }
                }
                let mut wait_ms = idle_ms;
                for client in clients.values_mut() {
                    for packet in client.tick(self) {
                        self.packet(client, &packet);
                    }
                    if client.probing() {
                        wait_ms = 10;
                    }
                }
                XFlush(self.raw);
                if let Some(status) = exited()? {
                    return Ok(status);
                }
                if XPending(self.raw) == 0 {
                    poll(&mut wait, 1, wait_ms);
                }
            }
        }
    }
}
impl Drop for Display {
    fn drop(&mut self) {
        unsafe {
            let list = self.property(self.root, self.servers, 4, false);
            let ids: Vec<Id> = list
                .chunks_exact(std::mem::size_of::<Id>())
                .map(|v| Id::from_ne_bytes(v.try_into().unwrap()))
                .filter(|id| *id != self.selection)
                .collect();
            if ids.len() * std::mem::size_of::<Id>() != list.len() {
                XChangeProperty(
                    self.raw,
                    self.root,
                    self.servers,
                    4,
                    32,
                    0,
                    ids.as_ptr().cast(),
                    ids.len() as i32,
                );
            }
            XCloseDisplay(self.raw);
        }
    }
}
fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let program = args
        .next()
        .ok_or_else(|| io::Error::other("nboard xim PROGRAM [ARGS]"))?;
    if program == "--direct-worker" {
        let pid = args.next().and_then(|s| s.to_str()?.parse().ok());
        return direct::work(pid.ok_or_else(|| io::Error::other("Missing PID"))?);
    }
    if program == "--direct" {
        let program = args
            .next()
            .ok_or_else(|| io::Error::other("nboard direct PROGRAM [ARGS]"))?;
        std::process::exit(direct::run(program, args)?);
    }
    let mut d = unsafe { Display::start()? };
    nboard::settings::watch("");
    if program == "--session" {
        use std::os::unix::fs::MetadataExt;
        let pid = args
            .next()
            .and_then(|s| s.to_str()?.parse::<u32>().ok())
            .filter(|p| *p > 1)
            .ok_or_else(|| io::Error::other("Missing desktop session PID"))?;
        let path = std::path::PathBuf::from(format!("/proc/{pid}"));
        let inode = path.metadata()?.ino();
        let mut last = std::time::Instant::now();
        d.run(
            || {
                if last.elapsed() >= Duration::from_secs(1) {
                    if !path.metadata().is_ok_and(|m| m.ino() == inode) {
                        return Ok(Some(0));
                    }
                    last = std::time::Instant::now();
                }
                Ok(None)
            },
            1000,
        )?;
        return Ok(());
    }
    let mut cmd = Command::new(program);
    cmd.args(args)
        .env("XMODIFIERS", format!("@im={}", d.name))
        .env("GTK_IM_MODULE", "xim")
        .env_remove("GTK_IM_MODULE_FILE")
        .env_remove("NBOARD_XIM_FD");
    let peer = context::connect(&mut cmd, &mut d.context);
    let mut app = cmd.spawn()?;
    drop(peer);
    let status = d.run(|| Ok(app.try_wait()?.map(|e| e.code().unwrap_or(1))), 100)?;
    drop(d);
    std::process::exit(status);
}

// Ask for changes of the owner of the primary selection, not its text.
unsafe fn watch_selection(d: P, window: Id) -> Option<i32> {
    extern "C" {
        fn dlopen(name: Str, mode: i32) -> P;
        fn dlsym(module: P, name: Str) -> P;
    }
    let module = dlopen(b"libXfixes.so.3\0".as_ptr().cast(), 1);
    if module.is_null() {
        return None;
    }
    let query = dlsym(module, b"XFixesQueryExtension\0".as_ptr().cast());
    let version = dlsym(module, b"XFixesQueryVersion\0".as_ptr().cast());
    let select = dlsym(module, b"XFixesSelectSelectionInput\0".as_ptr().cast());
    if query.is_null() || version.is_null() || select.is_null() {
        return None;
    }
    type Query = unsafe extern "C" fn(P, *mut i32, *mut i32) -> i32;
    let query: Query = std::mem::transmute(query);
    let version: Query = std::mem::transmute(version);
    let select: unsafe extern "C" fn(P, Id, Id, usize) = std::mem::transmute(select);
    let (mut base, mut error, mut major, mut minor) = (0, 0, 5, 0);
    if query(d, &mut base, &mut error) == 0 || version(d, &mut major, &mut minor) == 0 {
        return None;
    }
    select(d, window, 1, 1);
    Some(base)
}

// GTK 3 uses XInput2. Listen only for button presses delivered to a
// participating XIM client's own windows. Older X servers can use core X11.
#[repr(C)]
struct XiMask {
    device: i32,
    len: i32,
    bits: *mut u8,
}
#[repr(C)]
struct Cookie {
    kind: i32,
    serial: Id,
    sent: i32,
    display: P,
    extension: i32,
    event: i32,
    id: u32,
    data: P,
}
#[repr(C)]
struct XiButton {
    kind: i32,
    serial: Id,
    sent: i32,
    display: P,
    extension: i32,
    event: i32,
    time: Id,
    device: i32,
    source: i32,
    button: i32,
    root: Id,
    window: Id,
}
type Select = unsafe extern "C" fn(P, Id, *mut XiMask, i32) -> i32;
struct Buttons {
    select: Select,
    opcode: i32,
}
impl Buttons {
    unsafe fn open(d: P) -> Option<Self> {
        extern "C" {
            fn XQueryExtension(d: P, name: Str, code: *mut i32, e: *mut i32, r: *mut i32) -> i32;
            fn dlopen(name: Str, mode: i32) -> P;
            fn dlsym(module: P, name: Str) -> P;
        }
        let (mut opcode, mut e, mut r) = (0, 0, 0);
        if XQueryExtension(
            d,
            b"XInputExtension\0".as_ptr().cast(),
            &mut opcode,
            &mut e,
            &mut r,
        ) == 0
        {
            return None;
        }
        let module = dlopen(b"libXi.so.6\0".as_ptr().cast(), 1);
        if module.is_null() {
            return None;
        }
        let select = dlsym(module, b"XISelectEvents\0".as_ptr().cast());
        let version = dlsym(module, b"XIQueryVersion\0".as_ptr().cast());
        if select.is_null() || version.is_null() {
            return None;
        }
        let query: unsafe extern "C" fn(P, *mut i32, *mut i32) -> i32 =
            std::mem::transmute(version);
        let (mut major, mut minor) = (2, 0);
        if query(d, &mut major, &mut minor) != 0 || major < 2 {
            return None;
        }
        Some(Self {
            select: std::mem::transmute::<P, Select>(select),
            opcode,
        })
    }
    unsafe fn click(&self, d: P, event: P) -> Option<Id> {
        extern "C" {
            fn XGetEventData(d: P, c: P) -> i32;
            fn XFreeEventData(d: P, c: P);
        }
        let c = event.cast::<Cookie>();
        if (*c).extension != self.opcode || (*c).event != 4 || XGetEventData(d, event) == 0 {
            return None;
        }
        let w = (*c).data.cast::<XiButton>().as_ref().map(|b| b.window);
        XFreeEventData(d, event);
        w
    }
}
