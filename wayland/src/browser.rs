//! The word around the caret, and whether a field is for a password, from
//! the accessibility service. It is asked about fields that do not say so
//! themselves: Chromium on wlroots, and some versions of GTK. Nothing is
//! registered there, so it never sends anything about other programs.
use super::gio::{Bus, Gio, Object, Value};
use super::service::{self, Programs};
use std::ffi::OsString;
use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::UnixDatagram;
use std::process::Command;
use std::time::{Duration, Instant};

pub struct Reader {
    socket: UnixDatagram,

    serial: u64,
    /// It belongs to a Chromium that was started here.
    pub chromium: bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct Answer {
    pub serial: u64,
    pub secret: bool,
    /// Whether the field hides its text shows only once there is some.
    pub unsure: bool,
    /// The word before the caret, and its rest behind it.
    pub word: Option<(String, String)>,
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
const UNSURE: u8 = 4;

/// Up to 32 characters on either side of the caret.
const LONGEST: usize = 9 + 128 + 1 + 128;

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

            serial: 0,
            chromium,
        })
    }

    /// Never wait for the service on the input method's own thread.
    pub fn request(&mut self, any: bool) -> Option<u64> {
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
        let mut msg = [0u8; LONGEST + 1];
        match self.socket.recv(&mut msg) {
            Ok(0) => Reply::Closed,
            Ok(n) => context(&msg[..n]).map_or(Reply::Ignore, Reply::Context),
            Err(_) => Reply::Ignore,
        }
    }
}

fn context(msg: &[u8]) -> Option<Answer> {
    if !(9..=LONGEST).contains(&msg.len()) {
        return None;
    }
    let whole = |part: &str, word: &str| part == word && part.chars().count() <= 32;
    let word = std::str::from_utf8(&msg[9..])
        .ok()
        .and_then(|text| text.split_once('\0'))
        .filter(|(left, right)| {
            whole(left, nboard::correction_prefix(left))
                && whole(right, nboard::correction_suffix(right))
        })
        .filter(|_| msg[8] & (FOUND | SECRET) == FOUND);
    Some(Answer {
        serial: u64::from_le_bytes(msg[..8].try_into().ok()?),
        secret: msg[8] & SECRET != 0,
        unsure: msg[8] & (UNSURE | SECRET) == UNSURE,
        word: word.map(|(left, right)| (left.to_owned(), right.to_owned())),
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
        if service.as_ref().is_some_and(|s| match &s.source {
            Source::Registry(bus) | Source::Helper(bus) => bus.closed(),
            Source::Here(_) => false,
        }) {
            service = None;
        }
        if service.is_none() {
            service = unsafe { Service::open() };
        }
        let Some(known) = &mut service else {
            msg[8] = 0;
            let _ = peer.send(&msg);
            continue;
        };
        let found = known.look(if msg[8] == ANY { None } else { pid });
        let mut packet = msg[..8].to_vec();
        match found {
            Found::Nothing => packet.push(0),
            Found::Secret => packet.push(SECRET),
            Found::Word(word) => {
                packet.push(FOUND | if word.unsure { UNSURE } else { 0 });
                packet.extend(word.left.as_bytes());
                packet.push(0);
                packet.extend(word.right.as_bytes());
            }
        }
        let _ = peer.send(&packet);
    }
}

#[derive(Default)]
struct Word {
    left: String,
    right: String,
    unsure: bool,
}
impl Word {
    fn new(left: &str, right: &str) -> Self {
        Self {
            left: nboard::correction_prefix(left).to_owned(),
            right: nboard::correction_suffix(right).to_owned(),
            unsure: false,
        }
    }
}
enum Found {
    Nothing,
    Secret,
    Word(Word),
}
/// A field that has the focus.
struct Focus {
    field: Object,
    secret: bool,
    /// GTK 4, which can hide text without a word about it.
    walked: bool,
}

/// Where programs describe themselves.
enum Source {
    Registry(Bus),
    Helper(Bus),
    /// Without such a service on the computer they are connected to NBoard.
    Here(&'static Programs),
}

struct Service {
    source: Source,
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

pub fn local_word(programs: &'static Programs, pid: Option<u32>) -> (u8, String, String) {
    let mut service = Service {
        source: Source::Here(programs),
        until: Instant::now(),
    };
    match service.look(pid) {
        Found::Nothing => (0, String::new(), String::new()),
        Found::Secret => (SECRET, String::new(), String::new()),
        Found::Word(word) => (
            FOUND | if word.unsure { UNSURE } else { 0 },
            word.left,
            word.right,
        ),
    }
}

impl Service {
    unsafe fn open() -> Option<Self> {
        let source = match service::programs() {
            Some(programs) => Source::Here(programs),
            None => {
                let gio = Gio::load()?;
                let launcher = Object::new("org.a11y.Bus", "/org/a11y/bus");
                let method = "org.a11y.Bus.GetAddress";
                let address = Bus::session(gio)?.call(&launcher, method, "()", 3000)?;
                let address = address.at(0)?.text()?;
                let bus = Bus::open(&address, gio)?;
                if address.contains("/nboard-accessibility-") {
                    Source::Helper(bus)
                } else {
                    Source::Registry(bus)
                }
            }
        };
        Some(Self {
            source,
            until: Instant::now(),
        })
    }

    fn call(&self, to: &Object, method: &str, args: &str, ms: i32) -> Option<Value> {
        match &self.source {
            Source::Helper(_) => None,
            Source::Registry(bus) => bus.call(to, method, args, ms),
            Source::Here(programs) => programs.call(to, method, args, ms),
        }
    }
    fn ask(&self, to: &Object, method: &str, args: &str) -> Option<Value> {
        let left = self.until.saturating_duration_since(Instant::now());
        let ms = left.as_millis().min(60) as i32;
        let method = format!("org.a11y.atspi.{method}");
        (ms > 0).then(|| self.call(to, &method, args, ms))?
    }
    fn programs(&self) -> Vec<Object> {
        match &self.source {
            Source::Helper(_) => Vec::new(),
            Source::Registry(_) => {
                let root = "/org/a11y/atspi/accessible/root";
                let root = Object::new("org.a11y.atspi.Registry", root);
                self.children(&root).collect()
            }
            Source::Here(programs) => programs.roots(),
        }
    }
    fn children(&self, of: &Object) -> impl Iterator<Item = Object> {
        let list = self.ask(of, "Accessible.GetChildren", "()");
        let list = list.and_then(|list| list.at(0)).into_iter();
        list.flat_map(Value::parts)
            .filter_map(|child| Object::from(&child))
    }
    fn pid(&self, of: &Object) -> Option<u32> {
        let Source::Registry(bus) = &self.source else {
            return service::programs()?.pid(&of.name);
        };
        let method = "org.freedesktop.DBus.GetConnectionUnixProcessID";
        let args = format!("('{}',)", of.name);
        let to = Object::new("org.freedesktop.DBus", "/org/freedesktop/DBus");
        bus.call(&to, method, &args, 60)?.at(0)?.uint()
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
    fn walk(&self, of: &Object, secret: bool, left: &mut u32) -> Option<Focus> {
        for part in self.children(of) {
            *left = left.checked_sub(1)?;
            let state = self.state(&part);
            if state & SHOWN == 0 {
                continue;
            }
            // The part of an entry that has the focus can be inside it.
            let secret = secret || self.secret(&part);
            if state & FOCUSED != 0 && (secret || state & EDITABLE != 0) {
                return Some(Focus {
                    field: part,
                    secret,
                    walked: true,
                });
            }
            if let Some(found) = self.walk(&part, secret, left) {
                return Some(found);
            }
        }
        None
    }
    /// The program looks for it, which is one call however large a page is.
    fn focused(&self, window: &Object) -> Option<Focus> {
        let states = EDITABLE | FOCUSED;
        let rule = format!(
            "(([{states}, 0], 1, @a{{ss}} {{}}, 1, @ai [], 1, @as [], 1, false), uint32 1, 1, true)"
        );
        let Some(found) = self.ask(window, "Collection.GetMatches", &rule) else {
            return self.walk(window, false, &mut 1000);
        };
        let field = Object::from(&found.at(0)?.at(0)?)?;
        let secret = self.secret(&field);
        Some(Focus {
            field,
            secret,
            walked: false,
        })
    }

    /// Whether the field in the active window is for a password, and else
    /// the word at its caret.
    fn look(&mut self, pid: Option<u32>) -> Found {
        if let Source::Helper(bus) = &self.source {
            let dest = Object::new("org.a11y.atspi.Registry", "/org/a11y/atspi/accessible/root");
            let args = format!("(uint32 {},)", pid.unwrap_or_default());
            let Some(reply) = bus.call(&dest, "org.a11y.atspi.Registry.NBoardWord", &args, 450)
            else {
                return Found::Nothing;
            };
            let flags = reply.at(0).and_then(|v| v.uint()).unwrap_or_default() as u8;
            if flags & SECRET != 0 {
                return Found::Secret;
            }
            if flags & FOUND == 0 {
                return Found::Nothing;
            }
            let text = |i| reply.at(i).and_then(|v| v.text()).unwrap_or_default();
            return Found::Word(Word {
                left: text(1),
                right: text(2),
                unsure: flags & UNSURE != 0,
            });
        }
        self.until = Instant::now() + Duration::from_millis(400);
        let this = &*self;
        let programs = this.programs().into_iter();
        let mut windows: Vec<(u32, Object)> = programs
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
        if fields.iter().any(|f| f.secret) {
            return Found::Secret;
        }
        // Two windows that both claim the keyboard tell nothing.
        let [focus] = fields.as_slice() else {
            return Found::Nothing;
        };
        this.word(focus.field.clone(), focus.walked)
            .unwrap_or(Found::Nothing)
    }

    /// GTK 4.6 gives out the text of a field that hides it, but also what is
    /// drawn in its place.
    fn hides(&self, field: &Object, at: i32, real: char) -> bool {
        let drawn = self.ask(field, "Text.GetTextAtOffset", &format!("({at}, uint32 0)"));
        let drawn = drawn.and_then(|v| v.at(0)?.text()).unwrap_or_default();
        let mut drawn = drawn.chars();
        matches!((drawn.next(), drawn.next()), (Some(c), None)
            if c != real && !c.is_alphanumeric() && !c.is_whitespace())
    }

    fn word(&self, mut field: Object, walked: bool) -> Option<Found> {
        for _ in 0..12 {
            let args = "('org.a11y.atspi.Text', 'CaretOffset')";
            let method = "org.freedesktop.DBus.Properties.Get";
            let caret = self.call(&field, method, args, 60)?;
            let caret = caret.at(0)?.at(0)?.int().filter(|n| *n >= 0)?;
            let count = self.ask(&field, "Text.GetNSelections", "()")?;
            let selected = count.at(0)?.int()? > 0;
            let range = format!("({}, {caret})", (caret - 32).max(0));
            let text = self.ask(&field, "Text.GetText", &range)?.at(0)?.text()?;
            let range = format!("({caret}, {})", caret.saturating_add(32));
            let next = self.ask(&field, "Text.GetText", &range)?.at(0)?.text()?;
            if selected || !text.ends_with(HOLE) && !next.starts_with(HOLE) {
                let mut word = Word::new(&text, &next);
                if walked {
                    let before = text.chars().next_back().map(|c| (caret - 1, c));
                    match before.or_else(|| Some((caret, next.chars().next()?))) {
                        Some((at, c)) if self.hides(&field, at, c) => return Some(Found::Secret),
                        Some(_) => {}
                        None => word.unsure = true,
                    }
                }
                return Some(Found::Word(if selected { Word::default() } else { word }));
            }
            // An editable host can have one such character for a paragraph.
            // The part with the caret has the actual offsets.
            let caret = |part: &Object| {
                let args = "('org.a11y.atspi.Text', 'CaretOffset')";
                let caret = self.call(part, method, args, 60);
                caret
                    .and_then(|v| v.at(0)?.at(0)?.int())
                    .is_some_and(|n| n >= 0)
            };
            let Some(part) = self.children(&field).take(64).find(caret) else {
                return Some(Found::Word(Word::default()));
            };
            field = part;
        }
        Some(Found::Word(Word::default()))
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
        let answer = |word: Option<(&str, &str)>| Answer {
            serial: 42,
            word: word.map(|(left, right)| (left.to_owned(), right.to_owned())),
            ..Answer::default()
        };
        assert_eq!(context(&42u64.to_le_bytes()), None);
        for (text, word) in [
            ("dầu \0", Some(("dầu ", ""))),
            ("ti\0ếng", Some(("ti", "ếng"))),
            ("\0", Some(("", ""))),
            ("dầu", None),
            ("dầu xyz\0", None),
            ("ti\0ếng cuối", None),
            ("ti\0ế\0", None),
        ] {
            assert_eq!(packet(FOUND, text.as_bytes()), Some(answer(word)), "{text}");
        }
        assert_eq!(packet(0, b""), Some(answer(None)));
        assert_eq!(packet(FOUND, &[0xff, 0]), Some(answer(None)));
        let long = "a".repeat(33);
        assert_eq!(
            packet(FOUND, format!("{long}\0").as_bytes()),
            Some(answer(None))
        );
        assert_eq!(
            packet(FOUND, format!("\0{long}").as_bytes()),
            Some(answer(None))
        );
        let longest = "\u{1ebf}".repeat(32);
        let both = format!("{longest}\0{longest}");
        let word = Some((&*longest, &*longest));
        assert_eq!(packet(FOUND, both.as_bytes()), Some(answer(word)));
        let unsure = packet(FOUND | UNSURE, b"\0").unwrap();
        assert!(unsure.unsure && unsure.word.is_some());
        // What a password is never gets anywhere.
        let secret = Answer {
            secret: true,
            ..answer(None)
        };
        assert_eq!(packet(FOUND | SECRET | UNSURE, b"abc\0"), Some(secret));
    }
}
