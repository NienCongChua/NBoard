//! `nboard direct PROGRAM`: Telex for one X11 program without an input method.
//!
//! Such a program takes nothing but keys. While one of its windows has the
//! focus and Vietnamese is on, the keyboards of the user are grabbed as
//! devices. What they type goes on through XTEST, a keyboard of its own that
//! is not grabbed: other keys as they are, and a word once it is finished.
//! Letters that no key has get one of the unused keycodes.
//!
//! The program tells nothing about its text. So a word waits in a window of
//! NBoard until it ends, and NBoard never sends Backspace to correct one.
//!
//! Nor does it tell which field is for a password. So Vietnamese starts off,
//! and goes off again when Tab or a click may lead to another field. Terminals
//! are exempt, as they show when they hide what is typed. So are programs that
//! the user started with --keep.
use super::*;
use nboard::{compose::Composer, is_toggle, Key};
use std::{
    collections::HashSet,
    fs,
    io::{Read, Write},
    os::unix::process::CommandExt,
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    process::{Child, Stdio},
    sync::Mutex,
    time::Instant,
};

const FOCUS: isize = 1 << 21;
/// FOCUS, and the end of a window. A window manager puts it in one of its own,
/// and then the root window tells nothing about it.
const WATCH: isize = FOCUS | 1 << 17;
/// A grab without a sign of life for that long belongs to a stuck process.
const STUCK: Duration = Duration::from_millis(1500);
const ALIVE: Duration = Duration::from_millis(300);
/// So long without a key, and a keyboard changes hands between two of them.
const QUIET: Duration = Duration::from_millis(40);
/// So long another NBoard may need to give the keyboards back. Anyone else is
/// asked less often.
const PATIENCE: Duration = Duration::from_millis(600);
const NOTICE: Duration = Duration::from_millis(900);
/// The most frequent letters first, for a map with few unused keycodes.
const LETTERS: &str = "đảàáạôưếộấơêườâốớóểựìíòủầúậềăờợọồùãắễứữừởịỏổẻẹéèỉụđẫặằệẽẩửỡĩõỗũỳýỷỹỵẳẵẻẽỔ";

#[repr(C)]
struct Info {
    id: i32,
    name: Str,
    using: i32,
    attached: i32,
    enabled: i32,
    n: i32,
    classes: P,
}
#[repr(C)]
struct Device {
    kind: i32,
    serial: Id,
    sent: i32,
    display: P,
    extension: i32,
    event: i32,
    time: Id,
    device: i32,
    source: i32,
    code: i32,
}
#[repr(C)]
struct Focus {
    kind: i32,
    serial: Id,
    sent: i32,
    display: P,
    window: Id,
    mode: i32,
}
#[repr(C)]
#[derive(Default)]
struct State {
    group: u8,
    other: [u8; 5],
    mods: u8,
    base: u8,
    latched: u8,
    locked: u8,
    rest: [u8; 12],
}
#[repr(C)]
struct Modifiers {
    most: i32,
    codes: *mut u8,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Color {
    pixel: Id,
    rgba: [u16; 4],
}
#[repr(C)]
#[derive(Default)]
struct Extent {
    width: u16,
    height: u16,
    x: i16,
    y: i16,
    right: i16,
    down: i16,
}
#[repr(C)]
struct Look {
    background_pixmap: Id,
    background: Id,
    border_pixmap: Id,
    border: Id,
    gravity: [i32; 2],
    backing: i32,
    planes: Id,
    pixel: Id,
    save_under: i32,
    events: isize,
    dont: isize,
    redirect: i32,
    colormap: Id,
    cursor: Id,
}

extern "C" {
    fn dlopen(name: Str, mode: i32) -> P;
    fn dlsym(module: P, name: Str) -> P;
}
#[link(name = "libX11.so.6", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn XSync(d: P, discard: i32) -> i32;
    fn XNextRequest(d: P) -> Id;
    fn XGrabServer(d: P) -> i32;
    fn XCheckMaskEvent(d: P, mask: isize, event: P) -> i32;
    fn XCheckTypedEvent(d: P, kind: i32, event: P) -> i32;
    fn XUngrabServer(d: P) -> i32;
    fn XGetInputFocus(d: P, w: *mut Id, revert: *mut i32) -> i32;
    fn XQueryKeymap(d: P, keys: *mut u8) -> i32;
    fn XGetKeyboardMapping(d: P, first: u8, n: i32, per: *mut i32) -> *mut Id;
    fn XChangeKeyboardMapping(d: P, first: i32, per: i32, syms: *const Id, n: i32) -> i32;
    fn XGetModifierMapping(d: P) -> *mut Modifiers;
    fn XFreeModifiermap(map: *mut Modifiers) -> i32;
    fn XRefreshKeyboardMapping(event: P) -> i32;
    fn XDisplayKeycodes(d: P, least: *mut i32, most: *mut i32) -> i32;
    fn XkbGetState(d: P, device: u32, state: *mut State) -> i32;
    fn XkbGetMap(d: P, which: u32, device: u32) -> P;
    fn XkbSetMap(d: P, which: u32, map: P) -> i32;
    fn XkbFreeKeyboard(map: P, which: u32, all: i32);
    fn XkbLookupKeySym(d: P, code: u8, state: u32, used: *mut u32, sym: *mut Id) -> i32;
    fn XGrabKey(d: P, code: i32, mods: u32, w: Id, owner: i32, pointer: i32, keys: i32) -> i32;
    fn XUngrabKey(d: P, code: i32, mods: u32, w: Id) -> i32;
    #[allow(clippy::too_many_arguments)]
    fn XGrabButton(
        d: P,
        button: u32,
        mods: u32,
        w: Id,
        owner: i32,
        mask: u32,
        pointer: i32,
        keys: i32,
        confine: Id,
        cursor: Id,
    ) -> i32;
    fn XUngrabButton(d: P, button: u32, mods: u32, w: Id) -> i32;
    fn XAllowEvents(d: P, mode: i32, time: Id) -> i32;
    fn XGetEventData(d: P, c: P) -> i32;
    fn XFreeEventData(d: P, c: P);
    fn XQueryExtension(d: P, name: Str, code: *mut i32, e: *mut i32, r: *mut i32) -> i32;
    fn XDefaultScreen(d: P) -> i32;
    fn XDefaultVisual(d: P, screen: i32) -> P;
    fn XDefaultColormap(d: P, screen: i32) -> Id;
    fn XChangeWindowAttributes(d: P, w: Id, mask: Id, look: *const Look) -> i32;
    fn XMoveResizeWindow(d: P, w: Id, x: i32, y: i32, width: u32, height: u32) -> i32;
    fn XMapRaised(d: P, w: Id) -> i32;
    fn XUnmapWindow(d: P, w: Id) -> i32;
    fn XClearWindow(d: P, w: Id) -> i32;
    #[allow(clippy::too_many_arguments)]
    fn XTranslateCoordinates(
        d: P,
        from: Id,
        to: Id,
        x: i32,
        y: i32,
        at_x: *mut i32,
        at_y: *mut i32,
        child: *mut Id,
    ) -> i32;
}

macro_rules! api {
    ($($module:literal { $($name:ident: $ty:ty),* $(,)? })*) => {
        #[allow(non_snake_case)]
        pub struct Api { $($($name: $ty),*),* }
        impl Api {
            unsafe fn open() -> io::Result<Self> {
                $(
                    let module = dlopen(concat!($module, "\0").as_ptr().cast(), 1);
                    if module.is_null() {
                        return Err(io::Error::other(concat!("Cần thư viện ", $module)));
                    }
                    $(
                        let $name = dlsym(module, concat!(stringify!($name), "\0").as_ptr().cast());
                        if $name.is_null() {
                            return Err(io::Error::other(concat!($module, ": ", stringify!($name))));
                        }
                        #[allow(non_snake_case)]
                        let $name: $ty = std::mem::transmute($name);
                    )*
                )*
                Ok(Self { $($($name),*),* })
            }
        }
    };
}
type Fence =
    unsafe extern "C" fn(P, i32, i32, Id, i32, i32, i32, *mut XiMask, i32, *mut [i32; 2]) -> i32;
type Extents = unsafe extern "C" fn(P, P, *const u8, i32, *mut Extent);
#[allow(clippy::type_complexity)]
#[allow(non_snake_case)] // The names of the C libraries.
mod libraries {
    use super::*;
    api! {
        "libXi.so.6" {
            XIQueryVersion: unsafe extern "C" fn(P, *mut i32, *mut i32) -> i32,
            XIQueryDevice: unsafe extern "C" fn(P, i32, *mut i32) -> *mut Info,
            XIFreeDeviceInfo: unsafe extern "C" fn(*mut Info),
            XISelectEvents: unsafe extern "C" fn(P, Id, *mut XiMask, i32) -> i32,
            XIGrabDevice: unsafe extern "C" fn(P, i32, Id, Id, Id, i32, i32, i32, *mut XiMask) -> i32,
            XIUngrabDevice: unsafe extern "C" fn(P, i32, Id) -> i32,
            XIGrabKeycode: Fence,
            XIUngrabKeycode: unsafe extern "C" fn(P, i32, i32, Id, i32, *mut [i32; 2]) -> i32,
        }
        "libXtst.so.6" {
            XTestFakeKeyEvent: unsafe extern "C" fn(P, u32, i32, Id) -> i32,
        }
        "libXft.so.2" {
            XftFontOpenName: unsafe extern "C" fn(P, i32, Str) -> P,
            XftDrawCreate: unsafe extern "C" fn(P, Id, P, Id) -> P,
            XftColorAllocName: unsafe extern "C" fn(P, P, Id, Str, *mut Color) -> i32,
            XftDrawStringUtf8: unsafe extern "C" fn(P, *const Color, P, i32, i32, *const u8, i32),
            XftTextExtentsUtf8: Extents,
        }
    }
    pub(super) fn open() -> io::Result<Api> {
        unsafe { Api::open() }
    }
    impl Api {
        pub(super) unsafe fn key(&self, d: P, code: u8, down: bool) {
            (self.XTestFakeKeyEvent)(d, code.into(), down.into(), 0);
        }
        pub(super) unsafe fn keyboards(&self, d: P) -> Vec<i32> {
            let mut n = 0;
            let list = (self.XIQueryDevice)(d, 0, &mut n);
            if list.is_null() {
                return vec![];
            }
            let all = std::slice::from_raw_parts(list, n as usize);
            // Keyboards that belong to the ordinary one. XTEST is where our
            // own keys come from, and those of programs that remote control
            // this computer. They stay as they are.
            let ours = all.iter().filter(|i| {
                i.using == 4
                    && i.enabled != 0
                    && !std::ffi::CStr::from_ptr(i.name)
                        .to_string_lossy()
                        .contains("XTEST")
            });
            let ids = ours.map(|i| i.id).collect();
            (self.XIFreeDeviceInfo)(list);
            ids
        }
        /// The keyboard is only the picture of one that a compositor has.
        pub(super) unsafe fn nested(&self, d: P) -> bool {
            let mut n = 0;
            let list = (self.XIQueryDevice)(d, 0, &mut n);
            if list.is_null() {
                return false;
            }
            let all = std::slice::from_raw_parts(list, n as usize);
            let found = all.iter().any(|i| {
                let name = std::ffi::CStr::from_ptr(i.name).to_string_lossy();
                name.starts_with("xwayland-keyboard")
            });
            (self.XIFreeDeviceInfo)(list);
            found
        }
        pub(super) unsafe fn select(&self, d: P, root: Id) {
            // XI_HierarchyChanged: a keyboard came or went. XI_RawButtonPress.
            let mut bits = [0u8, 1 << 3 | 1 << 7];
            let mut mask = XiMask {
                device: 0,
                len: 2,
                bits: bits.as_mut_ptr(),
            };
            (self.XISelectEvents)(d, root, &mut mask, 1);
        }
        pub(super) unsafe fn grab(&self, d: P, id: i32, w: Id) -> bool {
            let mut bits = [1u8 << 2 | 1 << 3];
            let mut mask = XiMask {
                device: id,
                len: 1,
                bits: bits.as_mut_ptr(),
            };
            (self.XIGrabDevice)(d, id, w, 0, 0, 1, 1, 0, &mut mask) == 0
        }
        pub(super) unsafe fn ungrab(&self, d: P, id: i32) {
            (self.XIUngrabDevice)(d, id, 0);
        }
        /// Keep every key from this window, or no longer.
        pub(super) unsafe fn fence(&self, d: P, w: Id, on: bool) {
            // XIAllMasterDevices, XIAnyKeycode, XIAnyModifier
            let mut any = [i32::MIN, 0];
            if on {
                let mut bits = [1u8 << 2];
                let mut mask = XiMask {
                    device: 1,
                    len: 1,
                    bits: bits.as_mut_ptr(),
                };
                (self.XIGrabKeycode)(d, 1, 0, w, 1, 1, 0, &mut mask, 1, &mut any);
            } else {
                (self.XIUngrabKeycode)(d, 1, 0, w, 1, &mut any);
            }
        }
        pub(super) unsafe fn version(&self, d: P) -> bool {
            let (mut major, mut minor) = (2, 0);
            (self.XIQueryVersion)(d, &mut major, &mut minor) == 0 && major >= 2
        }
        pub(super) unsafe fn paint(&self, d: P, w: Id) -> Option<Paint> {
            let screen = XDefaultScreen(d);
            let (visual, colors) = (XDefaultVisual(d, screen), XDefaultColormap(d, screen));
            let font = (self.XftFontOpenName)(d, screen, b"sans-15\0".as_ptr().cast());
            let draw = (self.XftDrawCreate)(d, w, visual, colors);
            let mut color = Color::default();
            let name = b"#ffffff\0".as_ptr().cast();
            let ok = (self.XftColorAllocName)(d, visual, colors, name, &mut color) != 0;
            (ok && !font.is_null() && !draw.is_null()).then_some(Paint { font, draw, color })
        }
        pub(super) unsafe fn width(&self, d: P, paint: &Paint, text: &str) -> i32 {
            let mut size = Extent::default();
            let n = text.len() as i32;
            (self.XftTextExtentsUtf8)(d, paint.font, text.as_ptr(), n, &mut size);
            size.right.into()
        }
        pub(super) unsafe fn write(&self, paint: &Paint, text: &str) {
            let n = text.len() as i32;
            (self.XftDrawStringUtf8)(
                paint.draw,
                &paint.color,
                paint.font,
                10,
                24,
                text.as_ptr(),
                n,
            );
        }
    }
}
struct Paint {
    font: P,
    draw: P,
    color: Color,
}

#[repr(C)]
struct Refusal {
    kind: i32,
    display: P,
    resource: Id,
    serial: Id,
}
/// The requests that failed while `fence` looks at that.
static REFUSED: Mutex<Option<Vec<Id>>> = Mutex::new(None);
unsafe extern "C" fn failed(_: P, e: P) -> i32 {
    if let Ok(mut all) = REFUSED.lock() {
        if let Some(all) = all.as_mut() {
            all.push((*e.cast::<Refusal>()).serial);
        }
    }
    0
}

/// The X11 name of a letter. Programs know some of these only by their old
/// name, and not as "Unicode character U+0103".
fn keysym(c: char) -> Id {
    match c {
        'ă' => 0x1e3,
        'Ă' => 0x1c3,
        'đ' => 0x1f0,
        'Đ' => 0x1d0,
        'ĩ' => 0x3b5,
        'Ĩ' => 0x3a5,
        'ũ' => 0x3fd,
        'Ũ' => 0x3dd,
        ' '..='~' | '\u{a0}'..='ÿ' => c as Id,
        c => 0x0100_0000 | c as Id,
    }
}
fn pair(c: char) -> (char, char) {
    let one = |mut s: std::char::ToLowercase| s.next().filter(|_| s.next().is_none());
    let low = one(c.to_lowercase()).unwrap_or(c);
    let mut up = low.to_uppercase();
    let first = up.next().filter(|_| up.next().is_none());
    (low, first.unwrap_or(low))
}

/// The unused keycodes that NBoard gave a letter. The list is also kept at
/// the root window: whoever finds it later can clean up.
struct Pool {
    spare: Vec<u8>,
    given: Vec<(u8, char, Option<Instant>)>,
    /// Every letter that ever was in the map. A keyboard may bring it back.
    written: HashSet<(u8, Id)>,
    modifiers: Vec<u8>,
    checked: bool,
    /// The map may differ from the one of the keyboards that are taken.
    changed: bool,
}
/// While a keyboard is taken, the server leaves it out when the map changes,
/// and uses its old map again later. Give it the present one.
unsafe fn share(d: P) {
    let map = XkbGetMap(d, 0xff, 0x100);
    if !map.is_null() {
        XkbSetMap(d, 0xff, map);
        XkbFreeKeyboard(map, 0, 1);
    }
    XSync(d, 0);
}
unsafe fn symbols(d: P) -> (u8, usize, Vec<Id>) {
    let (mut least, mut most, mut per) = (0, 0, 0);
    XDisplayKeycodes(d, &mut least, &mut most);
    let list = XGetKeyboardMapping(d, least as u8, most - least + 1, &mut per);
    if list.is_null() {
        return (least as u8, 1, vec![]);
    }
    let all = std::slice::from_raw_parts(list, (most - least + 1) as usize * per as usize).to_vec();
    XFree(list.cast());
    (least as u8, per as usize, all)
}
const LIST: &str = "_NBOARD_DIRECT";
unsafe fn note(d: P) -> Id {
    let name = CString::new(LIST).unwrap();
    XInternAtom(d, name.as_ptr(), 0)
}
/// The list. It can be taken away in the same step: XWayland ignores
/// XGrabServer.
unsafe fn list(d: P, take: bool) -> Vec<[Id; 3]> {
    let (mut actual, mut format, mut n, mut left, mut data) = (0, 0, 0, 0, null_mut());
    let root = XDefaultRootWindow(d);
    XGetWindowProperty(
        d,
        root,
        note(d),
        0,
        65536,
        take.into(),
        6,
        &mut actual,
        &mut format,
        &mut n,
        &mut left,
        &mut data,
    );
    let mut all = vec![];
    if !data.is_null() {
        if format == 32 {
            let ids = std::slice::from_raw_parts(data.cast::<Id>(), n);
            all = ids.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        }
        XFree(data.cast());
    }
    all
}
/// Add to the list. Another NBoard may do the same at this moment.
unsafe fn add(d: P, w: Id, all: &[[Id; 3]]) {
    if all.is_empty() {
        return;
    }
    let n = all.len() as i32 * 3;
    // PropModeAppend
    XChangeProperty(d, w, note(d), 6, 32, 2, all.as_ptr().cast(), n);
}
/// Whether this is still the window of an NBoard, and not another one that
/// got the same number after that was gone.
unsafe fn lives(d: P, w: Id) -> bool {
    let (mut kind, mut format, mut n, mut left, mut data) = (0, 0, 0, 0, null_mut());
    XGetWindowProperty(
        d,
        w,
        note(d),
        0,
        0,
        0,
        0,
        &mut kind,
        &mut format,
        &mut n,
        &mut left,
        &mut data,
    );
    if !data.is_null() {
        XFree(data.cast());
    }
    kind == 6
}
/// Take back the letters of a process whose window is gone.
unsafe fn tidy(d: P) {
    XGrabServer(d);
    let all = list(d, true);
    let (least, per, now) = symbols(d);
    let (stay, gone): (Vec<_>, Vec<_>) = all.into_iter().partition(|e| lives(d, e[0]));
    add(d, XDefaultRootWindow(d), &stay);
    for [_, code, sym] in &gone {
        let at = code.wrapping_sub(least.into()) * per;
        if now.get(at) == Some(sym) {
            XChangeKeyboardMapping(d, *code as i32, 1, &0, 1);
        }
    }
    XUngrabServer(d);
    XSync(d, 0);
}
impl Pool {
    unsafe fn new(d: P, owner: Id) -> Self {
        let (least, per, all) = symbols(d);
        let map = XGetModifierMapping(d);
        let mut modifiers = vec![];
        if !map.is_null() {
            let n = (*map).most as usize * 8;
            modifiers = std::slice::from_raw_parts((*map).codes, n).to_vec();
            XFreeModifiermap(map);
        }
        let mut pool = Self {
            spare: vec![],
            given: vec![],
            written: HashSet::new(),
            modifiers,
            checked: true,
            changed: false,
        };
        pool.collect(least, per, &all);
        pool.join(d, owner, least, per, &all);
        for c in LETTERS.chars() {
            if pool.spare.is_empty() {
                break;
            }
            pool.find(d, owner, c);
        }
        for given in &mut pool.given {
            given.2 = None;
        }
        pool
    }
    /// The keycodes that nothing uses.
    fn collect(&mut self, least: u8, per: usize, all: &[Id]) {
        let free = all.chunks_exact(per).enumerate();
        let free = free.filter(|(_, syms)| syms.iter().all(|&s| s == 0));
        let free = free.map(|(i, _)| least + i as u8);
        let taken = |c: &u8| self.modifiers.contains(c) || self.given.iter().any(|g| g.0 == *c);
        self.spare = free.filter(|c| !taken(c)).collect();
    }
    /// Whether the letters of any word fit.
    fn room(&self) -> bool {
        self.spare.len() + self.given.len() >= 4
    }
    /// A keycode for this letter and its capital.
    unsafe fn find(&mut self, d: P, owner: Id, c: char) -> Option<u8> {
        let (low, up) = pair(c);
        let now = Instant::now();
        if let Some(given) = self.given.iter_mut().find(|g| g.1 == low) {
            given.2 = Some(now);
            return Some(given.0);
        }
        let code = self.spare.pop().or_else(|| {
            // The one that was not needed for the longest time.
            let old = self.given.iter().enumerate();
            let (i, _) = old.min_by_key(|(_, g)| g.2)?;
            Some(self.given.remove(i).0)
        })?;
        self.given.push((code, low, Some(now)));
        self.set(d, owner, code, low, up);
        Some(code)
    }
    unsafe fn set(&mut self, d: P, owner: Id, code: u8, low: char, up: char) {
        let syms = [keysym(low), keysym(up)];
        self.changed = true;
        if self.written.insert((code, syms[0])) {
            // First the note, so that nothing is ever left without one.
            add(d, XDefaultRootWindow(d), &[[owner, code.into(), syms[0]]]);
        }
        XChangeKeyboardMapping(d, code.into(), 2, syms.as_ptr(), 1);
        XSync(d, 0);
    }
    /// Another layout may have replaced the whole map.
    unsafe fn check(&mut self, d: P, owner: Id) {
        if std::mem::replace(&mut self.checked, true) {
            return;
        }
        let (least, per, all) = symbols(d);
        for (code, low, _) in std::mem::take(&mut self.given) {
            let at = usize::from(code - least) * per;
            let syms = all.get(at..at + per).unwrap_or_default();
            if syms.first() == Some(&keysym(low)) {
                self.given.push((code, low, None));
            } else if syms
                .iter()
                .all(|&s| s == 0 || self.written.contains(&(code, syms[0])))
            {
                self.set(d, owner, code, low, pair(low).1);
                self.given.push((code, low, None));
            }
            // Otherwise the new layout needs this key itself.
        }
        self.collect(least, per, &all);
        self.join(d, owner, least, per, &all);
    }
    /// Use the keycodes of the other programs with NBoard as well. Only one
    /// has the focus, and each looks again before it types.
    unsafe fn join(&mut self, d: P, owner: Id, least: u8, per: usize, all: &[Id]) {
        for [_, code, sym] in list(d, false) {
            let now = all.get(code.wrapping_sub(least.into()).wrapping_mul(per));
            let code = code as u8;
            if now != Some(&sym) || self.given.iter().any(|g| g.0 == code) {
                continue;
            }
            let known = |c: &char| keysym(*c) == sym && self.given.iter().all(|g| g.1 != *c);
            let letter = LETTERS.chars().map(|c| pair(c).0).find(known);
            if let Some(c) = letter {
                if self.written.insert((code, sym)) {
                    add(d, XDefaultRootWindow(d), &[[owner, code.into(), sym]]);
                }
                self.given.push((code, c, None));
            } else if !self.spare.contains(&code) {
                self.spare.push(code);
            }
        }
    }
}

struct Worker {
    x: libraries::Api,
    d: P,
    root: Id,
    owner: Id,
    pid: u32,
    session: Option<i32>,
    opcode: i32,
    pid_atom: Id,
    served: Id,
    pool: Pool,
    /// The windows where Vietnamese was turned on.
    on: HashSet<Id>,
    /// The windows with the shortcut for that.
    known: HashSet<Id>,
    /// The window with the focus, and its top window if it is one of ours.
    focus: Id,
    target: Option<Id>,
    grabbed: Vec<i32>,
    /// Keys that are down for the program, and those it never heard of.
    held: Vec<u8>,
    eaten: HashSet<u8>,
    word: Composer,
    /// The keys of the word as they came.
    typed: String,
    /// Where the word began.
    place: Id,
    waiting: bool,
    /// Since when another program does not let go of the keyboards.
    refused: Option<Instant>,
    /// When a key last came or went.
    last: Instant,
    guarded: bool,
    paint: Paint,
    notice: Option<Instant>,
    status: Option<fs::File>,
    /// Stay on when the user moves to another field.
    keep: bool,
    /// The server is XWayland, which ignores XGrabServer.
    nested: bool,
    /// Another program holds the whole keyboard: a screen lock, a password
    /// prompt, a menu.
    taken: bool,
}

fn stat(pid: u32) -> Option<(u32, i32)> {
    let text = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let mut rest = text.rsplit_once(')')?.1.split_whitespace().skip(1);
    let parent = rest.next()?.parse().ok()?;
    Some((parent, rest.nth(1)?.parse().ok()?))
}

/// The terminals that a process drives: their numbers in /dev/pts.
fn terminals(pid: u32) -> impl Iterator<Item = String> {
    let all = fs::read_dir(format!("/proc/{pid}/fdinfo"));
    all.into_iter().flatten().flatten().filter_map(|entry| {
        let text = fs::read_to_string(entry.path()).ok()?;
        let index = text.lines().find_map(|l| l.strip_prefix("tty-index:"))?;
        Some(index.trim().to_owned())
    })
}

/// Whether a terminal of this process hides what is typed at the moment.
fn asks_for_secret(pid: u32) -> bool {
    extern "C" {
        fn tcgetattr(fd: i32, to: *mut u32) -> i32;
    }
    terminals(pid).any(|index| {
        // O_NOCTTY | O_NONBLOCK
        let tty = fs::OpenOptions::new()
            .read(true)
            .custom_flags(0o400 | 0o4000)
            .open(format!("/dev/pts/{index}"));
        let mut all = [0u32; 32];
        // ICANON without ECHO.
        tty.is_ok_and(|t| unsafe { tcgetattr(t.as_raw_fd(), all.as_mut_ptr()) } == 0)
            && all[3] & 0o12 == 0o2
    })
}

/// Another input method in this program would convert the same keys.
fn served_by(pid: u32) -> Option<&'static str> {
    let maps = fs::read_to_string(format!("/proc/{pid}/maps")).unwrap_or_default();
    [
        "libnboard_gtk",
        "libim-ibus",
        "libim-fcitx",
        "im-ibus.so",
        "im-fcitx",
        "ibusplatforminputcontext",
        "fcitxplatforminputcontext",
        "fcitx5platforminputcontext",
    ]
    .into_iter()
    .find(|name| maps.contains(name))
}

impl Worker {
    unsafe fn new(pid: u32, keep: bool) -> io::Result<Self> {
        let x = libraries::open()?;
        let d = XOpenDisplay(null());
        if d.is_null() {
            return Err(io::Error::other("No X11 display"));
        }
        XSetErrorHandler(failed);
        tidy(d);
        let root = XDefaultRootWindow(d);
        let (mut opcode, mut e, mut r) = (0, 0, 0);
        let name = b"XInputExtension\0".as_ptr().cast();
        if XQueryExtension(d, name, &mut opcode, &mut e, &mut r) == 0 || !x.version(d) {
            return Err(io::Error::other("Màn hình X này không có XInput 2"));
        }
        let owner = XCreateSimpleWindow(d, root, 0, 0, 1, 1, 0, 0, 0x26_32_38);
        let mut look: Look = std::mem::zeroed();
        look.redirect = 1;
        XChangeWindowAttributes(d, owner, 1 << 9, &look);
        add(d, owner, &[[owner, 0, 0]]);
        let paint = x.paint(d, owner);
        let paint = paint.ok_or_else(|| io::Error::other("Không vẽ được từ đang gõ"))?;
        let atom = |s: &str| {
            let s = CString::new(s).unwrap();
            XInternAtom(d, s.as_ptr(), 0)
        };
        // Else Sway gives it the focus and takes it back again whenever it
        // comes and goes, and a word that ends in between would be dropped.
        let kind = atom("_NET_WM_WINDOW_TYPE_TOOLTIP");
        let data = (&kind as *const Id).cast();
        XChangeProperty(d, owner, atom("_NET_WM_WINDOW_TYPE"), 4, 32, 0, data, 1);
        let mut worker = Self {
            pool: Pool::new(d, owner),
            pid_atom: atom("_NET_WM_PID"),
            served: atom("_NBOARD_XIM"),
            session: stat(pid).map(|s| s.1),
            d,
            root,
            owner,
            pid,
            opcode,
            on: HashSet::new(),
            known: HashSet::new(),
            focus: 0,
            target: None,
            grabbed: vec![],
            held: vec![],
            eaten: HashSet::new(),
            word: Composer::default(),
            typed: String::new(),
            place: 0,
            waiting: false,
            refused: None,
            last: Instant::now(),
            guarded: false,
            paint,
            notice: None,
            status: status_file(pid),
            keep,
            nested: wayland(d, &x),
            taken: false,
            x,
        };
        worker.x.select(d, root);
        // SubstructureNotify: new windows appear below the root.
        XSelectInput(d, root, 1 << 19);
        XSync(d, 0);
        for w in worker.children(root) {
            worker.watch(w);
            for w in worker.children(w) {
                worker.watch(w);
            }
        }
        worker.look();
        Ok(worker)
    }
    unsafe fn children(&self, w: Id) -> Vec<Id> {
        let (mut root, mut parent, mut list, mut n) = (0, 0, null_mut(), 0);
        let ok = XQueryTree(self.d, w, &mut root, &mut parent, &mut list, &mut n);
        if ok == 0 || list.is_null() {
            return vec![];
        }
        let all = std::slice::from_raw_parts(list, n as usize).to_vec();
        XFree(list.cast());
        all
    }
    unsafe fn cardinal(&self, w: Id, atom: Id) -> Option<u32> {
        let (mut actual, mut format, mut n, mut left, mut data) = (0, 0, 0, 0, null_mut());
        XGetWindowProperty(
            self.d,
            w,
            atom,
            0,
            1,
            0,
            6,
            &mut actual,
            &mut format,
            &mut n,
            &mut left,
            &mut data,
        );
        if data.is_null() {
            return None;
        }
        let value = (format == 32 && n == 1).then(|| *data.cast::<Id>() as u32);
        XFree(data.cast());
        value
    }
    /// Whether a window belongs to the program. What is started from a shell
    /// inside a terminal does not: it has a session of its own.
    unsafe fn ours(&self, w: Id) -> Option<u32> {
        let pid = self.cardinal(w, self.pid_atom)?;
        let mut at = pid;
        for _ in 0..16 {
            if at == self.pid {
                return (pid == at || stat(pid).map(|s| s.1) == self.session).then_some(pid);
            }
            at = stat(at)?.0;
        }
        None
    }
    unsafe fn watch(&self, w: Id) {
        if w != self.owner && self.ours(w).is_some() {
            XSelectInput(self.d, w, WATCH);
        }
    }
    unsafe fn tell(&mut self, text: &str) {
        if let Some(file) = &mut self.status {
            use std::io::Seek;
            let _ = file.set_len(0);
            let _ = file.rewind();
            let _ = writeln!(file, "{text}");
        }
    }
    unsafe fn code(&self, sym: Id) -> u8 {
        XKeysymToKeycode(self.d, sym)
    }
    /// See which window has the focus now.
    unsafe fn look(&mut self) {
        let (mut focus, mut revert) = (0, 0);
        XGetInputFocus(self.d, &mut focus, &mut revert);
        self.focus = focus;
        let mut target = None;
        let mut at = focus;
        for _ in 0..8 {
            if at <= 1 || at == self.root {
                break;
            }
            if let Some(pid) = self.ours(at) {
                target = Some((at, pid));
                break;
            }
            let (mut root, mut parent, mut list, mut n) = (0, 0, null_mut(), 0);
            if XQueryTree(self.d, at, &mut root, &mut parent, &mut list, &mut n) == 0 {
                break;
            }
            if !list.is_null() {
                XFree(list.cast());
            }
            at = parent;
        }
        if let Some((w, pid)) = target {
            XSelectInput(self.d, w, WATCH);
            let served = served_by(pid).or_else(|| {
                let input = self.cardinal(w, self.served);
                (input == Some(1)).then_some("XIM của NBoard")
            });
            if let Some(name) = served {
                self.tell(&format!("nhường: chương trình đã có bộ gõ ({name})"));
                self.on.remove(&w);
                self.shortcut(w, false);
                target = None;
            } else {
                self.shortcut(w, true);
            }
        }
        self.target = target.map(|t| t.0);
        if self.focus != self.place && !self.word.idle() {
            // The word was for another window. It must not go to this one.
            self.drop_word();
        }
        self.update();
    }
    /// Ctrl+Space in the window, which is all that is taken while it is off.
    unsafe fn shortcut(&mut self, w: Id, on: bool) {
        if on == self.known.contains(&w) {
            return;
        }
        let space = self.code(32).into();
        for locks in [0, 2, 16, 18] {
            if on {
                XGrabKey(self.d, space, 4 | locks, w, 0, 1, 1);
            } else {
                XUngrabKey(self.d, space, 4 | locks, w);
            }
        }
        if on {
            self.known.insert(w);
        } else {
            self.known.remove(&w);
        }
    }
    fn active(&self) -> bool {
        !self.taken && self.target.is_some_and(|w| self.on.contains(&w))
    }
    /// Take the keyboards or give them back, once no key is down.
    unsafe fn update(&mut self) {
        self.waiting = false;
        if !self.active() {
            self.refused = None;
        }
        if self.active() == !self.grabbed.is_empty() {
            return;
        }
        if self.active() {
            let mut keys = [0u8; 32];
            XQueryKeymap(self.d, keys.as_mut_ptr());
            if keys != [0; 32] {
                self.waiting = true;
                return;
            }
            let all = self.x.keyboards(self.d);
            for &id in &all {
                if self.x.grab(self.d, id, self.root) {
                    self.grabbed.push(id);
                }
            }
            if self.grabbed.len() < all.len() || all.is_empty() {
                // The NBoard of the last window gives them back soon, but no
                // key may come from two of them.
                for id in std::mem::take(&mut self.grabbed) {
                    self.x.ungrab(self.d, id);
                }
                if self.refused.is_none() {
                    self.refused = Some(Instant::now());
                    self.tell("bật, chờ chương trình khác trả bàn phím");
                }
                self.waiting = true;
                return;
            }
            self.refused = None;
            self.guard(true);
            self.pool.changed = false;
            self.tell("bật");
            alive(b"g");
        } else if self.held.is_empty() && self.eaten.is_empty() && self.last.elapsed() >= QUIET {
            self.let_go();
        } else {
            // Until then every key goes on as it is.
            self.waiting = true;
        }
    }
    unsafe fn let_go(&mut self) {
        self.drop_word();
        self.guard(false);
        for code in std::mem::take(&mut self.held) {
            self.x.key(self.d, code, false);
        }
        for id in std::mem::take(&mut self.grabbed) {
            self.x.ungrab(self.d, id);
        }
        self.eaten.clear();
        XSync(self.d, 0);
        if std::mem::take(&mut self.pool.changed) {
            share(self.d);
        }
        // A key that came just before that is still ours to pass on. Its
        // release may already have gone to the program itself.
        let mut event = [0usize; 24];
        let p = event.as_mut_ptr().cast::<c_void>();
        while XCheckTypedEvent(self.d, 35, p) != 0 {
            match self.device(p) {
                Some((2, _, code)) => {
                    self.x.key(self.d, code, true);
                    self.x.key(self.d, code, false);
                }
                Some((15, ..)) => self.leave(),
                _ => {}
            }
        }
        XFlush(self.d);
        alive(b"r");
        self.tell("tắt");
    }
    unsafe fn toggle(&mut self) {
        let Some(w) = self.target else { return };
        if !self.on.remove(&w) {
            self.on.insert(w);
            self.word = Composer::default();
            self.show("NBoard: tiếng Việt");
        } else {
            self.show("NBoard: tắt");
        }
        self.notice = Some(Instant::now() + NOTICE);
        self.update();
    }
    /// The next field may be for a password, and nothing would tell us.
    unsafe fn leave(&mut self) {
        let Some(w) = self.target.filter(|w| !self.keep && self.on.contains(w)) else {
            return;
        };
        if self
            .ours(w)
            .is_some_and(|pid| terminals(pid).next().is_some())
        {
            return;
        }
        self.on.remove(&w);
        self.show("NBoard: tắt khi sang ô khác");
        self.notice = Some(Instant::now() + NOTICE);
        self.update();
    }
    unsafe fn forward(&mut self, code: u8, down: bool) {
        self.held.retain(|&c| c != code);
        if down {
            self.held.push(code);
        }
        self.x.key(self.d, code, down);
    }
    /// What the key means, and whether AltGr took part in that.
    unsafe fn symbol(&self, code: u8, state: &State) -> (u32, bool) {
        let (mut used, mut sym) = (0, 0);
        let bits = u32::from(state.mods) | u32::from(state.group & 3) << 13;
        XkbLookupKeySym(self.d, code, bits, &mut used, &mut sym);
        let letter = matches!(sym, 65..=90 | 97..=122);
        let turned = state.mods & 2 != 0 && letter && used & 2 == 0;
        let sym = if turned { sym ^ 32 } else { sym };
        (sym as u32, used & 128 != 0)
    }
    unsafe fn key(&mut self, code: u8, down: bool) {
        if !down {
            if !self.eaten.remove(&code) {
                self.forward(code, false);
            }
            if self.held.is_empty() && !self.active() {
                self.update();
            }
            return;
        }
        let mut state = State::default();
        XkbGetState(self.d, 0x100, &mut state);
        let (sym, third) = self.symbol(code, &state);
        let mods = u32::from(state.mods);
        if is_toggle(sym, mods) && self.target.is_some() {
            self.eaten.insert(code);
            self.finish();
            self.toggle();
            return;
        }
        if !self.active() {
            self.forward(code, true);
            return;
        }
        // Shift, Caps Lock, AltGr and the like change only what a key means.
        if matches!(
            sym,
            0xffe1 | 0xffe2 | 0xffe5 | 0xffe6 | 0xff7e | 0xff7f | 0xfe02..=0xfe05 | 0xfe11..=0xfe13
        ) {
            self.forward(code, true);
            return;
        }
        let key = match sym {
            0xffe3..=0xffee | 0xfe01..=0xfe13 => Key::Cancel,
            // The sign on the third level of a key is no shortcut.
            _ => Key::from_sym(sym, if third { mods & !128 } else { mods }),
        };
        let letter = match key {
            Key::Char(c) => Some(c),
            Key::Backspace if !self.word.idle() => None,
            _ => {
                let step = self.word.key(key);
                self.emit(&step.commit);
                self.hide();
                self.forward(code, true);
                if matches!(sym, 0xff09 | 0xfe20) {
                    self.leave();
                }
                return;
            }
        };
        if self.word.idle() && !self.begin() {
            self.forward(code, true);
            return;
        }
        if letter == Some(' ') {
            self.finish();
        } else if let Some(c) = letter {
            self.typed.push(c);
        } else {
            self.typed.pop();
        }
        let step = self.word.key(key);
        if !step.show.is_empty() || letter.is_none() {
            self.eaten.insert(code);
            self.emit(&step.commit);
            if step.show.is_empty() {
                self.hide();
            } else {
                self.show(&step.show);
                self.notice = None;
            }
            return;
        }
        // The sign that ended the word is a key of its own.
        let end = letter.map_or(0, char::len_utf8);
        let text = &step.commit[..step.commit.len().saturating_sub(end)];
        self.emit(text);
        self.hide();
        self.forward(code, true);
    }
    /// Whether a word may begin here.
    unsafe fn begin(&mut self) -> bool {
        self.place = self.focus;
        self.typed.clear();
        self.pool.check(self.d, self.owner);
        let pid = self.target.and_then(|w| self.ours(w));
        if !self.pool.room() {
            self.tell("bật, nhưng bố cục này không còn mã phím trống");
            return false;
        }
        !pid.is_some_and(asks_for_secret)
    }
    unsafe fn finish(&mut self) {
        let text = self.word.take();
        self.emit(&text);
        self.hide();
    }
    unsafe fn drop_word(&mut self) {
        self.word = Composer::default();
        self.hide();
    }
    /// A click can lead to another field. It waits until all keys before it
    /// are there, also those that were not looked at yet when it came.
    unsafe fn guard(&mut self, on: bool) {
        if on == self.guarded {
            return;
        }
        self.guarded = on;
        for button in 1..=3 {
            // Shift, Caps Lock, Ctrl, Num Lock and AltGr. The other ones
            // belong to the window manager, and end a word by themselves.
            for mods in (0..=0x97).filter(|m| m & !0x97 == 0) {
                if on {
                    XGrabButton(self.d, button, mods, self.root, 0, 1 << 2, 0, 1, 0, 0);
                } else {
                    XUngrabButton(self.d, button, mods, self.root);
                }
            }
        }
    }
    /// The key for a character, and whether it is a letter with a capital.
    unsafe fn find(&mut self, c: char, group: u8) -> Option<(u8, bool, bool)> {
        let (low, up) = pair(c);
        if c.is_ascii() {
            for (sym, shift) in [(low, false), (c, false), (c, true)] {
                let code = self.code(sym as Id);
                let there = XkbKeycodeToKeysym(self.d, code, group.into(), shift.into());
                if code != 0 && there == keysym(sym) {
                    let letter = low != up;
                    return Some((code, letter, if letter { c == up } else { shift }));
                }
            }
        }
        let code = self.pool.find(self.d, self.owner, c)?;
        Some((code, low != up, c == up && low != up))
    }
    /// Type a text, unless the focus went elsewhere in the meantime.
    unsafe fn emit(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        // The layout may have changed since the word began. Nobody else can
        // change it now, nor move the focus between the look and the keys.
        // XWayland ignores this, see `others`.
        XGrabServer(self.d);
        XSync(self.d, 0);
        let mut event = [0usize; 24];
        let p = event.as_mut_ptr().cast::<c_void>();
        while XCheckTypedEvent(self.d, 34, p) != 0 {
            XRefreshKeyboardMapping(p);
            self.pool.checked = false;
            self.pool.changed = true;
        }
        self.pool.check(self.d, self.owner);
        let mut state = State::default();
        XkbGetState(self.d, 0x100, &mut state);
        let mut keys = vec![];
        for c in text.chars() {
            match self.find(c, state.group & 3) {
                Some(key) => keys.push(key),
                None => {
                    // The layout that just came uses every key.
                    keys.clear();
                    for c in self.typed.clone().chars() {
                        keys.extend(self.find(c, state.group & 3));
                    }
                    break;
                }
            }
        }
        let shift = self.code(0xffe1);
        let modifier = |&code: &u8| {
            let down = State {
                group: state.group,
                ..State::default()
            };
            matches!(self.symbol(code, &down).0, 0xffe1..=0xffee | 0xfe01..=0xfe13)
        };
        let down: Vec<u8> = self.held.iter().copied().filter(modifier).collect();
        let others = self.others();
        let strict = self.fence(&others);
        let (mut focus, mut revert) = (0, 0);
        XGetInputFocus(self.d, &mut focus, &mut revert);
        // The answer comes after all that happened before. A program may have
        // taken the keyboard without taking the focus.
        let mut moved = false;
        while XCheckMaskEvent(self.d, FOCUS, p) != 0 {
            self.taking(p);
            moved = true;
        }
        while XCheckTypedEvent(self.d, 17, p) != 0 {
            moved |= self.gone(p);
        }
        if focus == self.place && !self.taken && !moved {
            for &code in &down {
                self.x.key(self.d, code, false);
            }
            let caps = state.locked & 2 != 0;
            for (code, letter, upper) in keys {
                let shifted = upper != (caps && letter);
                if shifted {
                    self.x.key(self.d, shift, true);
                }
                self.x.key(self.d, code, true);
                self.x.key(self.d, code, false);
                if shifted {
                    self.x.key(self.d, shift, false);
                }
            }
            for &code in &down {
                self.x.key(self.d, code, true);
            }
        }
        for w in others {
            if strict.contains(&w) {
                self.x.fence(self.d, w, false);
            } else {
                XUngrabKey(self.d, 0, 1 << 15, w);
            }
        }
        XUngrabServer(self.d);
        XFlush(self.d);
        if moved {
            self.look();
        }
    }
    /// The windows that must not get the word if the focus goes there after
    /// all. While it is typed, their keys come to NBoard, which ignores them.
    unsafe fn others(&self) -> Vec<Id> {
        let mut all = vec![];
        let mut at = self.place;
        for _ in 0..8 {
            if !self.nested || at <= 1 || at == self.root {
                break;
            }
            let (mut root, mut parent, mut list, mut n) = (0, 0, null_mut(), 0);
            if XQueryTree(self.d, at, &mut root, &mut parent, &mut list, &mut n) == 0 {
                break;
            }
            if !list.is_null() {
                XFree(list.cast());
            }
            let near = self.children(parent).into_iter();
            all.extend(near.filter(|&w| w != at && w != self.owner));
            at = parent;
        }
        all
    }
    /// Keep all keys from these windows. Where someone has a shortcut, only
    /// XInput can do that, but it waits for an answer about each window.
    unsafe fn fence(&self, all: &[Id]) -> HashSet<Id> {
        if all.is_empty() {
            return HashSet::new();
        }
        let set = |to| {
            let mut now = REFUSED.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::replace(&mut *now, to)
        };
        set(Some(vec![]));
        let mut asked = vec![];
        for &w in all.iter().filter(|w| !self.known.contains(w)) {
            asked.push((XNextRequest(self.d), w));
            // AnyKey, AnyModifier
            XGrabKey(self.d, 0, 1 << 15, w, 0, 1, 1);
        }
        XSync(self.d, 0);
        let refused = set(None).unwrap_or_default();
        let refused = asked.iter().filter(|a| refused.contains(&a.0));
        let own = all.iter().filter(|w| self.known.contains(w));
        let strict: HashSet<Id> = refused.map(|a| a.1).chain(own.copied()).collect();
        for &w in &strict {
            self.x.fence(self.d, w, true);
        }
        strict
    }
    unsafe fn show(&mut self, text: &str) {
        let (mut x, mut y, mut child) = (0, 0, 0);
        let (mut root, mut a, mut b) = (0, 0, 0);
        let (mut width, mut height, mut border, mut depth) = (0, 0, 0, 0);
        let w = self.target.unwrap_or(self.root);
        XGetGeometry(
            self.d,
            w,
            &mut root,
            &mut a,
            &mut b,
            &mut width,
            &mut height,
            &mut border,
            &mut depth,
        );
        XTranslateCoordinates(self.d, w, self.root, 0, 0, &mut x, &mut y, &mut child);
        let wide = self.x.width(self.d, &self.paint, text).max(1) as u32 + 20;
        let y = (y + height as i32 - 44).max(0);
        XMoveResizeWindow(self.d, self.owner, x + 8, y, wide, 34);
        XMapRaised(self.d, self.owner);
        XClearWindow(self.d, self.owner);
        self.x.write(&self.paint, text);
        XFlush(self.d);
    }
    unsafe fn hide(&mut self) {
        if self.notice.is_none() {
            XUnmapWindow(self.d, self.owner);
        }
        XFlush(self.d);
    }
    /// See from a focus event whether another program holds the keyboard.
    unsafe fn taking(&mut self, p: P) {
        // NotifyGrab, or NotifyWhileGrabbed: as before.
        let mode = (*p.cast::<Focus>()).mode;
        self.taken = mode == 1 || mode == 3 && self.taken;
    }
    /// A window is gone. The server may give its number to the next one, which
    /// has to start like any other. Tells whether the word was for this one.
    unsafe fn gone(&mut self, p: P) -> bool {
        let w = (*p.cast::<Destroy>()).window;
        self.on.remove(&w);
        self.known.remove(&w);
        let last = self.target == Some(w) || self.place == w;
        if last {
            self.target = None;
            self.drop_word();
        }
        last
    }
    /// What an XInput event tells: its kind, the device and the key.
    unsafe fn device(&self, p: P) -> Option<(i32, i32, u8)> {
        let c = p.cast::<Cookie>();
        if (*c).extension != self.opcode || XGetEventData(self.d, p) == 0 {
            return None;
        }
        let kind = (*c).event;
        let e = (*c).data.cast::<Device>();
        let (id, code) = if matches!(kind, 2 | 3) {
            ((*e).device, (*e).code as u8)
        } else {
            (0, 0)
        };
        XFreeEventData(self.d, p);
        Some((kind, id, code))
    }
    unsafe fn event(&mut self, p: P) {
        match *p.cast::<i32>() {
            // Else a part of a word that `fence` kept from another window.
            2 if self.target == Some((*p.cast::<Destroy>()).event) => self.toggle(),
            4 => {
                self.finish();
                XSync(self.d, 0);
                // The same click again, now for the program.
                XAllowEvents(self.d, 2, 0);
                self.leave();
            }
            9 | 10 => {
                self.taking(p);
                if self.taken {
                    self.drop_word();
                }
                self.look();
            }
            16 | 19 | 21 => {
                self.watch((*p.cast::<Destroy>()).window);
                if *p.cast::<i32>() != 16 {
                    self.look();
                }
            }
            17 => {
                self.gone(p);
                self.update();
            }
            34 => {
                XRefreshKeyboardMapping(p);
                self.pool.checked = false;
                self.pool.changed = true;
            }
            35 => {
                let Some((kind, id, code)) = self.device(p) else {
                    return;
                };
                if kind == 11 {
                    self.keyboards();
                } else if kind == 15 {
                    let mut state = State::default();
                    XkbGetState(self.d, 0x100, &mut state);
                    if !self.guarded || u32::from(state.mods) & !0x97 != 0 {
                        self.leave();
                    }
                } else if self.grabbed.contains(&id) {
                    self.last = Instant::now();
                    self.key(code, kind == 2);
                }
            }
            _ => {}
        }
    }
    /// A keyboard came or went.
    unsafe fn keyboards(&mut self) {
        let now = self.x.keyboards(self.d);
        if self.grabbed.is_empty() {
            // The only one is back.
            if self.active() && !now.is_empty() {
                self.update();
            }
            return;
        }
        let all = self.grabbed.len();
        self.grabbed.retain(|id| now.contains(id));
        if self.grabbed.len() < all {
            // The word would wait for a key that cannot come.
            self.finish();
            // Its keys will never come up by themselves.
            for code in std::mem::take(&mut self.held) {
                self.x.key(self.d, code, false);
            }
            self.eaten.clear();
        }
        for id in now {
            if !self.grabbed.contains(&id) && self.x.grab(self.d, id, self.root) {
                self.grabbed.push(id);
            }
        }
        if self.grabbed.is_empty() {
            self.let_go();
        }
    }
    unsafe fn run(&mut self) {
        loop {
            while XPending(self.d) > 0 {
                let mut event = [0usize; 24];
                let p = event.as_mut_ptr().cast::<c_void>();
                XNextEvent(self.d, p);
                self.event(p);
            }
            if self.notice.is_some_and(|t| Instant::now() >= t) {
                self.notice = None;
                if self.word.idle() {
                    XUnmapWindow(self.d, self.owner);
                }
            }
            if self.waiting {
                self.update();
            }
            XFlush(self.d);
            if XPending(self.d) > 0 {
                continue;
            }
            let mut fds = [XConnectionNumber(self.d), 0].map(|fd| Poll {
                fd,
                events: 1,
                revents: 0,
            });
            let left = self.notice.map(|t| t - Instant::now());
            let least = [
                self.waiting.then(|| {
                    let long = self.refused.is_some_and(|t| t.elapsed() > PATIENCE);
                    Duration::from_millis(if long { 100 } else { 8 })
                }),
                (!self.grabbed.is_empty()).then_some(ALIVE),
                left,
            ];
            let wait = least.into_iter().flatten().min();
            let wait = wait.map_or(-1, |t| t.as_millis() as i32 + 1);
            poll(fds.as_mut_ptr(), 2, wait);
            if !self.grabbed.is_empty() {
                alive(b"g");
            }
            if fds[1].revents != 0 {
                // The program ended, or the process that watches over us.
                break;
            }
        }
        if !self.grabbed.is_empty() {
            self.let_go();
        }
    }
}

/// Tell the parent process whether the keyboards are ours: then it wants to
/// hear from us regularly.
fn alive(what: &[u8]) {
    let mut out = io::stdout();
    let _ = out.write_all(what).and_then(|()| out.flush());
}

/// Where `nboard doctor` finds what became of each program.
pub fn status_path(pid: u32) -> Option<std::path::PathBuf> {
    let dir = env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from)?;
    Some(dir.join(format!("nboard-direct-{pid}")))
}
fn status_file(pid: u32) -> Option<fs::File> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(status_path(pid)?)
        .ok()?;
    let _ = writeln!(file, "tắt");
    Some(file)
}

pub fn work(pid: u32, keep: bool) -> io::Result<()> {
    unsafe {
        let mut worker = Worker::new(pid, keep)?;
        nboard::settings::watch("");
        worker.run();
        // The parent process does this too, if it still can.
        XCloseDisplay(worker.d);
        restore();
        if let Some(path) = status_path(pid) {
            let _ = fs::remove_file(path);
        }
    }
    Ok(())
}

/// After the worker is gone, however that happened: no key stays down that it
/// held, and no letter stays in the map.
unsafe fn restore() {
    let Ok(x) = libraries::open() else {
        return;
    };
    let d = XOpenDisplay(null());
    if d.is_null() {
        return;
    }
    XSetErrorHandler(failed);
    share(d);
    tidy(d);
    let mut keys = [0u8; 32];
    XQueryKeymap(d, keys.as_mut_ptr());
    for code in 8..=255u8 {
        if keys[usize::from(code / 8)] & 1 << (code % 8) != 0 {
            x.key(d, code, false);
        }
    }
    XSync(d, 0);
    XCloseDisplay(d);
}

fn supervise(worker: &mut Child) -> bool {
    let Some(mut out) = worker.stdout.take() else {
        return false;
    };
    let mut holds = false;
    let mut heard = [0u8; 64];
    loop {
        let mut wait = Poll {
            fd: out.as_raw_fd(),
            events: 1,
            revents: 0,
        };
        let limit = if holds { STUCK.as_millis() as i32 } else { -1 };
        if unsafe { poll(&mut wait, 1, limit) } == 0 {
            // The whole keyboard waits for it.
            let _ = worker.kill();
            return false;
        }
        match out.read(&mut heard) {
            Ok(n) if n > 0 => holds = heard[n - 1] == b'g',
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            _ => return worker.wait().is_ok_and(|s| s.success()),
        }
    }
}

/// A window property with text.
unsafe fn text(d: P, w: Id, name: &str, kind: &str) -> Vec<u8> {
    let atom = |s: &str| {
        let s = CString::new(s).unwrap();
        XInternAtom(d, s.as_ptr(), 0)
    };
    let (mut actual, mut format, mut n, mut left, mut data) = (0, 0, 0, 0, null_mut());
    XGetWindowProperty(
        d,
        w,
        atom(name),
        0,
        64,
        0,
        atom(kind),
        &mut actual,
        &mut format,
        &mut n,
        &mut left,
        &mut data,
    );
    if data.is_null() {
        return vec![];
    }
    // A long for each item of 32 bits.
    let n = if format == 32 {
        n * std::mem::size_of::<Id>()
    } else {
        n
    };
    let all = std::slice::from_raw_parts(data.cast::<u8>(), n).to_vec();
    XFree(data.cast());
    all
}
unsafe fn wayland(d: P, x: &libraries::Api) -> bool {
    let (mut a, mut b, mut c) = (0, 0, 0);
    let extension = CString::new("XWAYLAND").unwrap();
    XQueryExtension(d, extension.as_ptr(), &mut a, &mut b, &mut c) != 0 || x.nested(d)
}
/// On XWayland the keyboard belongs to the compositor. KWin sends no more keys
/// once a program takes it, and a portal may get the keys of XTEST instead of
/// the program. Only where both are known to work is it safe to take it.
unsafe fn unsuited(d: P, x: &libraries::Api) -> Option<String> {
    if !wayland(d, x) {
        return None;
    }
    let root = XDefaultRootWindow(d);
    let check = text(d, root, "_NET_SUPPORTING_WM_CHECK", "WINDOW");
    let name = check.try_into().ok().map(|id| {
        let name = text(d, Id::from_ne_bytes(id), "_NET_WM_NAME", "UTF8_STRING");
        String::from_utf8_lossy(&name).into_owned()
    });
    let name = name.unwrap_or_default();
    if !["wlroots wm", "GNOME Shell"].contains(&name.as_str()) {
        return Some(format!(
            "NBoard chưa hỗ trợ XWayland của {}.",
            if name.is_empty() {
                "trình quản lý cửa sổ này"
            } else {
                &name
            }
        ));
    }
    let portal = fs::read_dir("/proc").ok()?.flatten().any(|p| {
        let line = fs::read(p.path().join("cmdline")).unwrap_or_default();
        let mut args = line.split(|&b| b == 0);
        args.next().is_some_and(|p| p.ends_with(b"Xwayland"))
            && args.any(|a| a == b"-enable-ei-portal")
    });
    portal.then(|| "XWayland này chuyển phím giả lập qua cổng cấp quyền của desktop.".into())
}

pub fn run(mut args: impl Iterator<Item = std::ffi::OsString>) -> io::Result<i32> {
    let mut program = args.next();
    let keep = program.as_ref().is_some_and(|p| p == "--keep");
    if keep {
        program = args.next();
    }
    let program =
        program.ok_or_else(|| io::Error::other("nboard direct [--keep] PROGRAM [ARGS]"))?;
    if let Some(other) = env::var("XMODIFIERS").ok().and_then(|v| {
        let name = v.strip_prefix("@im=")?.to_owned();
        (!name.is_empty() && name != "none" && !name.starts_with("nboard")).then_some(name)
    }) {
        return Err(io::Error::other(format!(
            "Bộ gõ {other} đang được chọn. Hai bộ gõ không thể cùng xử lý phím."
        )));
    }
    // Fail before the program starts, not while someone types.
    unsafe {
        let d = XOpenDisplay(null());
        if d.is_null() {
            return Err(io::Error::other("Cần X11 hoặc XWayland (biến DISPLAY)"));
        }
        let reason = unsuited(d, &libraries::open()?);
        XCloseDisplay(d);
        if let Some(reason) = reason {
            return Err(io::Error::other(reason));
        }
    }
    let mut app = Command::new(program).args(args).spawn()?;
    let mut worker = Command::new(env::current_exe()?)
        .arg("--direct-worker")
        .arg(app.id().to_string())
        .args(keep.then_some("--keep"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        // Ctrl+C in the terminal ends the rest. It sees that and cleans up.
        .process_group(0)
        .spawn()?;
    let quit = worker.stdin.take();
    let watch = std::thread::spawn(move || {
        let well = supervise(&mut worker);
        let _ = worker.wait();
        unsafe { restore() };
        if !well {
            eprintln!("nboard direct: bộ phận gõ đã dừng. Chương trình vẫn nhận phím như thường.");
        }
    });
    let status = app.wait()?;
    drop(quit);
    let _ = watch.join();
    if let Some(path) = status_path(app.id()) {
        let _ = fs::remove_file(path);
    }
    Ok(status.code().unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_has_a_symbol_and_a_capital() {
        let mut seen = HashSet::new();
        for c in LETTERS.chars() {
            let (low, up) = pair(c);
            assert!(low != up && keysym(low) != keysym(up), "{c}");
            seen.insert(low);
        }
        let all = "àáảãạăằắẳẵặâầấẩẫậèéẻẽẹêềếểễệìíỉĩịòóỏõọôồốổỗộơờớởỡợùúủũụưừứửữựỳýỷỹỵđ";
        assert_eq!(all.chars().count(), 67);
        for c in all.chars() {
            assert!(seen.contains(&c), "{c}");
        }
        assert_eq!(pair('5'), ('5', '5'));
        assert_eq!(keysym('ế'), 0x0100_1ebf);
        assert_eq!(keysym('ê'), 0xea);
    }

    #[test]
    fn only_a_hidden_line_is_a_secret() {
        // This process has no terminal of its own.
        assert!(!asks_for_secret(std::process::id()));
        assert_eq!(stat(std::process::id()).unwrap().0, unsafe {
            extern "C" {
                fn getppid() -> u32;
            }
            getppid()
        });
    }
}
