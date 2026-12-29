//! The input-method service of a GNOME session. GNOME Shell passes every key
//! of every Wayland application to the bus named in `~/.config/ibus/bus`, and
//! this process is that bus: no IBus daemon, engine or library takes part.
//!
//! Programs in a Flatpak sandbox cannot reach that bus. They ask the name
//! `org.freedesktop.portal.IBus` on the session bus, in every desktop. The same
//! service answers there, started by the bus itself (`--portal`) or as part of
//! the GNOME session.
//!
//! Mutter turns "delete n characters" into bytes with its own copy of the
//! field, so an edit must not start before the application has confirmed the
//! last one. Keys wait in a queue meanwhile, a few milliseconds each.
use super::*;
use editing::Editor;
use nboard::compose::{Composer, Step};
use nboard::patience::Patience;
use nboard::turn::{is_tab, tail, Turn};
use std::collections::{HashSet, VecDeque};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::MutexGuard;

#[allow(dead_code)]
#[path = "../../wayland/src/editing.rs"]
mod editing;

system_api! {
    g_dbus_server_new_sync: unsafe extern "C" fn(Str,i32,Str,P,P,P)->P,
    g_dbus_server_start: unsafe extern "C" fn(P),
    g_bus_get_sync: unsafe extern "C" fn(i32,P,P)->P,
    g_dbus_generate_guid: unsafe extern "C" fn()->Str,
    g_dbus_message_new_signal: unsafe extern "C" fn(Str,Str,Str)->P,
    g_dbus_message_new_method_error_literal: unsafe extern "C" fn(P,Str,Str)->P,
    g_dbus_message_set_sender: unsafe extern "C" fn(P,Str),
    g_dbus_message_set_destination: unsafe extern "C" fn(P,Str),
    g_dbus_connection_signal_subscribe: unsafe extern "C" fn(P,Str,Str,Str,Str,Str,i32,P,P,P)->u32,
    g_dbus_message_get_interface: unsafe extern "C" fn(P)->Str,
    g_signal_connect_data: unsafe extern "C" fn(P,Str,P,P,P,i32)->usize,
    g_object_ref: unsafe extern "C" fn(P)->P,
    g_variant_get_variant: unsafe extern "C" fn(P)->P,
    g_variant_parse: unsafe extern "C" fn(P,Str,P,P,P)->P,
    g_timeout_add: unsafe extern "C" fn(u32,unsafe extern "C" fn(P)->i32,P)->u32,
    g_main_loop_new: unsafe extern "C" fn(P,i32)->P,
    g_main_loop_run: unsafe extern "C" fn(P),
}
static GIO: std::sync::OnceLock<Api> = std::sync::OnceLock::new();
fn gio() -> &'static Api {
    GIO.get().expect("GIO initialized before dispatch")
}

/// How long an application may take to report the effect of a key that cannot
/// be predicted, such as Enter.
const SETTLE: Duration = Duration::from_millis(60);

/// Firefox reports the old text right after an edit and the new one only with
/// the next text it gets. When an edit waits, an empty text asks for it.
const ASK: Duration = Duration::from_millis(5);
/// The same for an application that has reported without being asked.
const TELLS: Duration = Duration::from_millis(40);

/// GTK 3 does not tell when a click or the program itself changes the text.
/// After such a pause the next letter asks first, for it may belong to a word
/// that was not typed just now. It does not wait for long.
const PAUSE: Duration = Duration::from_millis(250);
const REFRESH: Duration = Duration::from_millis(15);

/// How long the reports after Ctrl+A may belong to it.
const SELECT: Duration = Duration::from_millis(150);

/// An application that takes longer for a key is a slow one.
const SLOW: Duration = Duration::from_millis(30);
/// How long an edit that keeps the length may go without a new report. That
/// of an application whose speed is not known yet, and of any.
const EVEN: [Duration; 2] = [Duration::from_millis(200), Duration::from_millis(900)];

/// The screen is locked: all that is typed now is a password. GNOME Shell says
/// so of its field, but not again to an NBoard that was started since.
static LOCKED: AtomicBool = AtomicBool::new(false);

/// How long a text without the deletion has to stay the last word.
const MEND: Duration = Duration::from_millis(40);

/// So many edits in a row may go wrong before the words are composed.
const STRIKES: u8 = 2;

struct Press {
    msg: P,
    sym: u32,
    code: u32,
    state: u32,
}
struct Field {
    owner: u64,
    bus: P,
    /// The name of a client on the session bus, which others use as well.
    peer: Option<CString>,
    path: CString,
    /// GNOME Shell and GTK count characters, Qt counts UTF-16 units.
    utf16: bool,
    shell: bool,
    /// It waits for the answer to a key before it does anything else.
    prompt: bool,
    /// The bridge to X11 programs passes a key on before the text ahead of it.
    bridge: bool,
    editor: Editor,
    /// Typed while Vietnamese was off.
    typed: Session,
    composer: Composer,
    /// The key just handled ended a composed word.
    typed_out: bool,
    /// The field reports its text.
    surrounding: bool,
    text: Option<(String, u32, u32)>,
    /// A selected suggestion is treated as a caret for ordinary typing,
    /// but is never a valid range to the right of that caret.
    completion: bool,
    /// What the field before this one reported last. Mutter 46 says it again
    /// for a field that reports nothing itself, such as a terminal.
    left: Option<(String, u32, u32)>,
    protected: bool,
    /// It shows dots instead of its text.
    masked: bool,
    /// What kind of field it is, as the client says it.
    kind: (u32, u32),
    /// Keys after Tab belong to another field.
    turn: Turn,
    queue: VecDeque<Press>,
    deadline: Option<Instant>,
    /// The application has not reported the predicted text yet.
    pending: bool,
    /// Only since a composed word was handed over: it may not say so.
    handed: bool,
    /// The predicted text was reported, but it was the same some keys ago.
    early: bool,
    /// Everything was selected at that time. GTK 3 reports this as a caret at
    /// the start and then one at the end.
    selecting: Option<Instant>,
    /// When the last key was handled.
    last: Option<Instant>,
    /// It was asked for its text before the first letter after a pause, and how
    /// often in a row it did not answer then.
    fresh: bool,
    refreshing: bool,
    silent: u32,
    /// The text as it is if the application inserts and does not delete, and
    /// how many edits in a row went that way.
    ignored: Option<(String, u32)>,
    strikes: u8,
    /// How to make up for that: what to delete on both sides, and the text.
    mend: Option<(usize, usize, String)>,
    mending: bool,
    /// That was done, and is right once it is reported.
    mended: bool,
    /// Whether it reports plain keys, and edits, before it is asked.
    tells: [bool; 2],
    /// The last key was an edit.
    edit: bool,
    /// The last edit kept the length of the text. Firefox does not notice
    /// such an edit and goes on reporting the text before it.
    even: bool,
    /// It did so once. Such an application first tells the old text after any
    /// key as well, so there is no use in waiting for it to tell the new one.
    hazy: bool,
    /// Letters it has not reported yet, with no edit among them.
    flying: Option<String>,
    /// It was taken as done without a report: the old text means nothing.
    assumed: bool,
    /// How long it takes to report a key, and since when it is being asked.
    pace: Patience,
    asking: Option<Instant>,
    /// The next edit goes by the bytes of the text reported last.
    blind: bool,
    /// How often it was asked for its text, and whether it said anything.
    asked: u32,
    heard: bool,
    /// It reported its text when asked for it.
    answers: bool,
    /// It says nothing at all about such an edit, as Qt 6 does.
    shy: bool,
    /// It reported its text once and then never again.
    mute: bool,
    /// The last key did something unpredictable: any new report counts.
    settle: bool,
}
#[derive(Default)]
struct Service {
    next: u64,
    names: HashMap<String, u64>,
    /// The clients on the session bus.
    guests: HashMap<String, u64>,
    fields: HashMap<String, Field>,
    /// The guests that are Firefox or made from it. With this module of IBus
    /// it tells an old text and deletes by that, so words are composed there.
    gecko: HashSet<u64>,
    engine: String,
    off: bool,
}
// GIO objects may be used from any thread.
unsafe impl Send for Field {}
static SERVICE: Mutex<Option<Service>> = Mutex::new(None);
fn service() -> MutexGuard<'static, Option<Service>> {
    SERVICE.lock().unwrap_or_else(|e| e.into_inner())
}

unsafe fn send(bus: P, msg: P, sender: Str) {
    if !sender.is_null() {
        (gio().g_dbus_message_set_sender)(msg, sender);
    }
    (api().g_dbus_connection_send_message)(bus, msg, 0, nil(), nil());
    (api().g_object_unref)(msg);
}
unsafe fn reply(bus: P, msg: P, sender: Str, body: P) {
    let answer = (api().g_dbus_message_new_method_reply)(msg);
    if !body.is_null() {
        (api().g_dbus_message_set_body)(answer, body);
    }
    send(bus, answer, sender);
}
const OWN: &CStr = unsafe { CStr::from_bytes_with_nul_unchecked(b":1.0\0") };

unsafe fn ibus_text(text: &str) -> Option<P> {
    let text = CString::new(text).ok()?;
    let attrs = (api().g_variant_new)(c!("(sa{sv}av)"), c!("IBusAttrList"), nil(), nil());
    Some((api().g_variant_new)(
        c!("(sa{sv}sv)"),
        c!("IBusText"),
        nil(),
        text.as_ptr(),
        attrs,
    ))
}

/// A byte offset in `text` for a position the client counts its own way.
fn offset(text: &str, position: u32, utf16: bool) -> Option<u32> {
    let index = if utf16 {
        utf16_index(text, position)?
    } else {
        let mut ends = text.char_indices().map(|(i, _)| i).chain([text.len()]);
        ends.nth(position as usize)?
    };
    u32::try_from(index).ok()
}

/// Mutter still has the text `old` while `real` stands before the caret: how
/// many characters of `old` have as many bytes as the last `count` of `real`,
/// or as a few more, which are then typed again.
fn align(old: &str, real: &str, count: usize) -> Option<(usize, String)> {
    let mut ends = real.char_indices().rev().map(|(i, _)| i);
    let start = ends.clone().nth(count.checked_sub(1)?)?;
    let left = ends.find(|&left| {
        let cut = old.len().checked_sub(real.len() - left);
        left <= start && cut.is_some_and(|cut| old.is_char_boundary(cut))
    })?;
    let cut = old.len() - (real.len() - left);
    Some((old[cut..].chars().count(), real[left..start].to_owned()))
}

impl Field {
    unsafe fn signal(&self, name: Str, body: P) {
        let interface = c!("org.freedesktop.IBus.InputContext");
        let msg = (gio().g_dbus_message_new_signal)(self.path.as_ptr(), interface, name);
        if !body.is_null() {
            (api().g_dbus_message_set_body)(msg, body);
        }
        if let Some(peer) = &self.peer {
            (gio().g_dbus_message_set_destination)(msg, peer.as_ptr());
        }
        send(self.bus, msg, self.sender());
    }
    /// The session bus names the sender itself.
    fn sender(&self) -> Str {
        self.peer
            .as_ref()
            .map_or(OWN.as_ptr(), |_| std::ptr::null())
    }
    unsafe fn commit(&self, text: &str) {
        if let Some(value) = ibus_text(text).filter(|_| !text.is_empty()) {
            self.signal(c!("CommitText"), (api().g_variant_new)(c!("(v)"), value));
        }
    }
    unsafe fn delete(&self, count: usize, after: usize) {
        if count + after > 0 {
            let body = (api().g_variant_new)(c!("(iu)"), -(count as i32), (count + after) as u32);
            self.signal(c!("DeleteSurroundingText"), body);
        }
    }
    unsafe fn preedit(&self, text: &str) {
        let Some(value) = ibus_text(text) else { return };
        let (end, shown) = (text.chars().count() as u32, i32::from(!text.is_empty()));
        // The client commits what is left when the field loses the keyboard.
        let body = (api().g_variant_new)(c!("(vubu)"), value, end, shown, 1u32);
        self.signal(c!("UpdatePreeditTextWithMode"), body);
        if !self.shell {
            let Some(value) = ibus_text(text) else { return };
            let body = (api().g_variant_new)(c!("(vub)"), value, end, shown);
            self.signal(c!("UpdatePreeditText"), body);
        }
    }
    unsafe fn answer(&self, press: Press, taken: bool) {
        if press.msg.is_null() {
            return;
        }
        let body = (api().g_variant_new)(c!("(b)"), i32::from(taken));
        reply(self.bus, press.msg, self.sender(), body);
        (api().g_object_unref)(press.msg);
    }
    unsafe fn forward(&self, press: &Press) {
        let body = (api().g_variant_new)(c!("(uuu)"), press.sym, press.code, press.state);
        self.signal(c!("ForwardKeyEvent"), body);
    }
    /// Answer the keys that have to wait, for an application that would
    /// otherwise not tell what they wait for.
    unsafe fn hurry(&mut self) {
        for press in self.queue.iter_mut().filter(|p| !p.msg.is_null()) {
            let body = (api().g_variant_new)(c!("(b)"), 1i32);
            let sender = self
                .peer
                .as_ref()
                .map_or(OWN.as_ptr(), |_| std::ptr::null());
            reply(self.bus, press.msg, sender, body);
            (api().g_object_unref)(press.msg);
            press.msg = nil();
        }
    }
    fn forget(&mut self) {
        self.editor.reset();
        self.composer.forget();
        self.typed.clear();
        self.handed = false;
        self.deadline = None;
        self.selecting = None;
        self.pending = false;
        self.early = false;
        self.settle = false;
        self.asked = 0;
        self.heard = false;
        self.even = false;
        self.assumed = false;
        self.flying = Some(String::new());
        self.blind = false;
    }
    /// The time to wait for a report is over.
    unsafe fn expire(&mut self) {
        self.deadline = None;
        if std::mem::take(&mut self.mending) {
            if let Some((count, after, text)) = self.mend.take() {
                // The caret stands behind the text that was written.
                self.delete(count + text.chars().count(), after);
                self.commit(&text);
                self.last = Some(Instant::now());
                self.mended = true;
            }
            return;
        }
        if std::mem::take(&mut self.refreshing) {
            self.silent += 1;
            return;
        }
        if self.settle || !self.pending {
            return;
        }
        if self.handed && self.asked > 2 {
            // The page may have changed the text meanwhile. Leave it alone.
            self.text = None;
            self.handed = false;
            self.give_up();
        } else if self.early && self.asked > 3 {
            // Nothing else came: it skipped the texts in between.
            self.give_up();
        } else if self.heard {
            if self.even && self.asked > 2 {
                // What it still counts by has as many characters. But a slow
                // one that has yet to make the edit mixes it with the next.
                let mut wait = self.pace.limit(Duration::ZERO, EVEN[0]);
                if wait > SLOW {
                    // It then does report the edit, and that ends this.
                    wait = (wait * 3).min(EVEN[1]);
                }
                if self.last.map_or(true, |last| last.elapsed() >= wait) {
                    self.pending = false;
                    self.asked = 0;
                    self.heard = false;
                    self.assumed = true;
                    self.hazy = true;
                }
            } else if self.asked > 10 {
                self.give_up();
            }
        } else if self.asked > 12 {
            self.mute = true;
            self.surrounding = false;
            self.forget();
        } else {
            let patience = match (self.shy, self.even) {
                (true, true) => 0,
                (true, false) => 3,
                _ => 6,
            };
            // One that ever answered is only slow now. Qt 6 answers after
            // some edits that keep the length and not after others, and
            // such an edit leaves the characters before the caret as many
            // as Mutter counts, so the next one need not wait for it.
            self.blind = (!self.answers || self.even) && self.asked > patience;
        }
    }
    unsafe fn until(&mut self, limit: Duration) {
        self.deadline = Some(Instant::now() + limit);
        (gio().g_timeout_add)(limit.as_millis() as u32 + 1, tick, nil());
    }
    /// How long to wait for a report before asking for it. A question that
    /// arrives while Chromium has a report to send makes it drop the report,
    /// and it then ignores the next deletion. So let it finish.
    fn patience(&self) -> Duration {
        if self.asked == 1 && !self.hazy && self.tells[usize::from(self.edit)] {
            TELLS
        } else {
            ASK * (1 << self.asked.saturating_sub(1).min(5))
        }
    }
    /// An empty text makes most applications report theirs.
    unsafe fn poke(&self) {
        if let Some(value) = ibus_text("") {
            self.signal(c!("CommitText"), (api().g_variant_new)(c!("(v)"), value));
        }
    }
    /// An edit waits for the application to confirm the previous one.
    unsafe fn ask(&mut self) {
        if self.asked > 0 {
            self.poke();
        } else {
            self.asking = Some(Instant::now());
        }
        self.asked += 1;
        self.until(self.patience());
    }
    /// The field changed. Returns whether queued keys may go on.
    fn report(&mut self, text: String, cursor: u32, anchor: u32) -> bool {
        // An address bar completes the typed prefix and selects the rest.
        let completed = cursor != anchor
            && cursor.max(anchor) as usize == text.len()
            && cursor.min(anchor) > 0
            && self
                .editor
                .confirmed(&text, cursor.min(anchor), cursor.min(anchor));
        self.completion = completed;
        self.handed = false;
        let (cursor, anchor) = if completed {
            (cursor.min(anchor), cursor.min(anchor))
        } else {
            (cursor, anchor)
        };
        let mut known = self.editor.confirmed(&text, cursor, anchor);
        if std::mem::take(&mut self.refreshing) {
            self.silent = 0;
        }
        self.mending = false;
        if known && std::mem::take(&mut self.mended) {
            self.strikes = 0;
        }
        if self.edit && self.ignored.is_some() {
            if self
                .ignored
                .as_ref()
                .is_some_and(|(t, at)| *t == text && *at == cursor)
            {
                self.strikes += 1;
                self.ignored = None;
                if self.mend.is_some() && self.pending && cursor == anchor {
                    // Chromium forgets a deletion when it has just been told
                    // a new caret. Do it again, unless there is more to come.
                    self.text = Some((text, cursor, anchor));
                    self.mending = true;
                    unsafe { self.until(MEND) };
                    return false;
                }
            } else if known {
                self.strikes = 0;
                self.ignored = None;
            }
        }
        let at_end = cursor as usize == text.len();
        let report = Some((text.clone(), cursor, anchor));
        let new = self.text != report;
        let changed = self.text.as_ref().is_some_and(|old| old.0 != text);
        let done = cursor as usize == self.editor.left().len();
        let skewed = self.text.is_some() && cursor == anchor && (!changed || done);
        if self.pending && new && !known && skewed {
            // Firefox puts the caret of the new text into an old one.
            self.heard |= self.asked > 1;
            return self.deadline.is_none();
        }
        // Saying it twice does not make it later.
        self.early =
            known && self.pending && (self.early && !new || self.editor.early(&text, cursor));
        known &= !self.early;
        let late = self.editor.echoes(&text, cursor, anchor);
        if known && self.pending {
            // Firefox may have been ready long before it was asked.
            let since = if self.heard { self.last } else { self.asking };
            if let Some(since) = since.filter(|_| self.asked > 0) {
                self.pace.answered(since.elapsed());
            }
        }
        let stale = self.heard && self.pending;
        self.heard = self.asked > 1;
        if known && self.pending && !self.heard {
            self.tells[usize::from(self.edit)] = true;
        }
        self.answers |= self.heard && !self.shy;
        if new && self.pending {
            // It is catching up. Start counting again.
            self.asked = self.asked.min(1);
            if self.deadline.is_some() && !self.settle {
                let patience = self.patience();
                unsafe { self.until(patience) };
            }
        }
        if known {
            self.turn.answer(Instant::now());
        }
        self.turn.hear(&text, Instant::now());
        self.blind = false;
        self.shy &= !self.even;
        self.even &= !new;
        self.text = report;
        self.assumed &= !new;
        if self.assumed && !self.pending {
            return self.deadline.is_none();
        }
        if self.settle && !new {
            return self.deadline.is_none();
        }
        if self.selecting.is_some_and(|t| t.elapsed() < SELECT) && cursor == anchor && !changed {
            if at_end {
                self.deadline = None;
                self.settle = false;
            }
            return self.deadline.is_none();
        }
        self.selecting = None;
        if self.pending && !known && new && !late && !self.early && cursor == anchor {
            // An answer to what was asked before these letters.
            let mut limit = self.pace.limit(SLOW, SELECT * 3);
            if stale {
                // It said something old since then: it is behind.
                limit = limit.max(Duration::from_secs(2));
            }
            let recent = self.last.is_some_and(|last| last.elapsed() < limit);
            let flying = self.flying.as_ref().filter(|_| recent);
            if let (Some((text, at, _)), Some(flying)) = (&self.text, flying) {
                if self.editor.rebase(text, *at, flying) {
                    return self.deadline.is_none();
                }
            }
        }
        // Neither expected nor said before: something else changed the text.
        if known || !self.pending || (new && !late && !self.early) {
            self.give_up();
        }
        self.deadline.is_none()
    }
    /// What the application last said counts, predicted or not.
    fn give_up(&mut self) {
        self.deadline = None;
        self.mended = false;
        self.pending = false;
        self.early = false;
        self.settle = false;
        self.asked = 0;
        self.heard = false;
        self.even = false;
        self.assumed = false;
        self.blind = false;
        self.flying = Some(String::new());
        if let Some((text, cursor, anchor)) = &self.text {
            self.editor.press_plain();
            self.editor.sync(text, *cursor, *anchor);
        } else {
            self.editor.reset();
        }
    }
    /// Returns `false` if the application must report its text first.
    unsafe fn replace(&mut self, real: &str, count: usize, after: usize, text: &str) -> bool {
        // Mutter sends a key on only after the answer to it, so text can
        // overtake the key before.
        let overtakes = !self.edit && !text.is_empty();
        self.ignored = self.text.clone().and_then(|(mut old, at, end)| {
            old.get(..at as usize)?;
            old.insert_str(at as usize, text);
            (count + after > 0 && at == end).then_some((old, at + text.len() as u32))
        });
        self.mend = (count + after > 0 && !text.is_empty() && self.strikes == 0)
            .then(|| (count, after, text.to_owned()));
        if !self.pending || count + after == 0 && !overtakes {
            self.delete(count, after);
            self.commit(text);
            return true;
        }
        if self.blind {
            let old = self.text.as_ref();
            let old = old.and_then(|(text, caret, _)| text.get(..*caret as usize));
            if count == 0 {
                self.commit(text);
                self.blind = false;
                self.asked = 0;
                return true;
            }
            if let Some((count, again)) = old.and_then(|old| align(old, real, count)) {
                self.delete(count, 0);
                self.commit(&(again + text));
                self.shy = true;
                self.blind = false;
                self.asked = 0;
                return true;
            }
            // A caret that moves for a moment makes Qt report.
            self.preedit(" ");
            self.preedit("");
        }
        self.ask();
        false
    }
    /// Edits go wrong here: compose from the next word on, and no longer
    /// listen to the reports.
    fn downgrade(&mut self, key: Key) {
        let inside = |left: &str| left.ends_with(char::is_alphanumeric);
        let seen = self.text.as_ref();
        let seen = seen.and_then(|(text, at, _)| text.get(..*at as usize));
        if self.strikes >= STRIKES
            && self.surrounding
            && matches!(key, Key::Char(_))
            && !inside(self.editor.left())
            && !seen.map_or(true, inside)
        {
            self.mute = true;
            self.surrounding = false;
            self.forget();
        }
    }
    /// Returns whether the key was consumed, or `None` if it has to wait.
    unsafe fn press(&mut self, sym: u32, state: u32, off: &mut bool) -> Option<bool> {
        if state & 0x4000_0000 == 0 && !self.surrounding && Key::from_sym(sym, state) == Key::Select
        {
            // The first report after a change of the focus is still to come.
            self.selecting = Some(Instant::now());
        }
        let secret = self.protected || self.masked || LOCKED.load(Ordering::Relaxed);
        if state & 0x4000_0000 != 0 || (0xffe1..=0xffee).contains(&sym) || secret {
            return Some(false);
        }
        if nboard::is_toggle(sym, state) {
            *off = !*off;
            let step = self.composer.take();
            self.preedit("");
            self.commit(&step);
            let mut typed = std::mem::take(&mut self.typed);
            if !*off && self.surrounding {
                let (before, words) = (self.editor.clone(), typed.clone());
                if let Some(action) = self.editor.rescue(&mut typed) {
                    if !self.replace(before.left(), action.count, 0, &action.text) {
                        self.editor = before;
                        self.typed = words;
                        *off = true;
                        return None;
                    }
                    self.pending = true;
                }
            }
            nboard::settings::toggled("", !*off);
            return Some(true);
        }
        let key = Key::from_sym(sym, state);
        if self.turn.key(Instant::now()) {
            self.editor.reset();
            return Some(false);
        }
        if *off {
            self.typed.observe(key);
            self.editor.press_plain();
            return Some(false);
        }
        self.downgrade(key);
        if !self.surrounding {
            if self.composer.vim_command(key) {
                return Some(false);
            }
            let Step {
                commit,
                show,
                consumed,
            } = self.composer.key(key);
            if !commit.is_empty() {
                self.typed_out = true;
                self.preedit("");
                self.commit(&commit);
            }
            self.preedit(&show);
            return Some(consumed);
        }
        let typing = matches!(key, Key::Char(_) | Key::Backspace);
        if !typing && self.pending && !self.blind {
            self.ask();
            return None;
        }
        if self.selecting.take().is_some() {
            self.editor.reset();
            self.editor.press(Key::Select);
        }
        self.selecting = (key == Key::Select).then(Instant::now);
        if self.editor.vim_command(key) {
            self.settle = true;
            self.until(SETTLE);
            return Some(false);
        }
        // Chromium drops a report that says the same as the last but one, and
        // then ignores deletions. So let it report a letter before the letter
        // is erased again.
        let speaks = self.tells[usize::from(self.edit)];
        if key == Key::Backspace && self.pending && speaks && self.asked < 3 {
            self.ask();
            return None;
        }
        // Mutter deletes by its own copy of the text, so an edit has to know
        // that copy. Everything else need not wait.
        let before = self.editor.clone();
        let report = self.text.as_ref().filter(|_| {
            !self.pending
                && !self.completion
                && !self.assumed
                && !self.blind
                && !self.early
                && !self.refreshing
                && self.silent == 0
        });
        let (action, right) = self.editor.press_reported(key, report);
        let after = right.chars().count();
        let paused = self.last.map_or(true, |last| last.elapsed() >= PAUSE);
        let letter = matches!(key, Key::Char(_));
        if (letter || action.count > 0) && paused && !self.pending && !self.fresh && self.silent < 2
        {
            self.editor = before;
            self.fresh = true;
            self.refreshing = true;
            self.poke();
            self.until(REFRESH);
            return None;
        }
        if !self.replace(before.left(), action.count, after, &action.text) {
            self.editor = before;
            return None;
        }
        if is_tab((sym, state)) {
            self.turn.leave(Some(tail(before.left())), Instant::now());
        } else {
            self.turn.send(Instant::now());
        }
        match (key, &mut self.flying) {
            (Key::Char(c), Some(flying)) if action.forward && action.count == 0 => flying.push(c),
            _ if typing => self.flying = None,
            _ => self.flying = Some(String::new()),
        }
        if typing {
            self.pending = true;
            self.settle = false;
            self.edit = !action.forward;
            self.even = action.count > 0 && self.editor.length() == before.length();
        } else {
            self.settle = true;
            // The keys after Tab go out as they are. One that waits here while
            // the field changes would be overtaken by the next.
            if self.turn.tab.is_none() {
                self.until(SETTLE);
            }
        }
        Some(!action.forward)
    }
    unsafe fn drain(&mut self, off: &mut bool) {
        while self.deadline.is_none() {
            let Some(press) = self.queue.pop_front() else {
                return;
            };
            self.typed_out = false;
            let busy = self.pending || press.msg.is_null();
            let Some(mut taken) = self.press(press.sym, press.state, off) else {
                self.queue.push_front(press);
                return;
            };
            let modifier = (0xffe1..=0xffee).contains(&press.sym);
            if press.state & 0x4000_0000 == 0 && !modifier {
                self.last = Some(Instant::now());
                self.fresh = false;
            }
            if self.bridge && self.typed_out && !taken {
                self.forward(&press);
                taken = true;
            }
            let busy = busy || self.typed_out;
            taken |= self.prompt && self.relay(&press, taken, busy);
            self.answer(press, taken);
        }
    }
    /// An application that waits for the answer sees a key left to it before
    /// the texts that were sent ahead of it. So send the key like those.
    unsafe fn relay(&self, press: &Press, taken: bool, busy: bool) -> bool {
        match Key::from_sym(press.sym, press.state) {
            _ if taken => return true,
            Key::Char(c) => self.commit(c.encode_utf8(&mut [0; 4])),
            _ if busy => self.forward(press),
            _ => return false,
        }
        true
    }
    /// The keyboard leaves this field: let the queued keys go untouched.
    unsafe fn flush(&mut self) {
        while let Some(press) = self.queue.pop_front() {
            let taken = self.prompt && self.relay(&press, false, true);
            self.answer(press, taken);
        }
        self.forget();
        if let Some(text) = self.text.take() {
            self.left = Some(text);
        }
        self.surrounding = false;
        self.masked = false;
        self.turn = Turn::default();
        self.mute = false;
        self.shy = false;
        self.answers = false;
        self.tells = [false; 2];
        self.pace = Patience::default();
        self.ignored = None;
        self.strikes = 0;
        self.mend = None;
        self.mending = false;
        self.mended = false;
        self.hazy = false;
        self.last = None;
        self.fresh = false;
        self.refreshing = false;
        self.silent = 0;
    }
}

unsafe extern "C" fn tick(_: P) -> i32 {
    if let Some(all) = service().as_mut() {
        let now = Instant::now();
        for field in all.fields.values_mut() {
            if field.deadline.is_some_and(|d| d <= now) {
                field.expire();
                field.drain(&mut all.off);
            }
        }
    }
    0
}

unsafe fn string(value: P) -> String {
    CStr::from_ptr((api().g_variant_get_string)(value, nil()))
        .to_string_lossy()
        .into_owned()
}
/// The strings at the start of the arguments of a call.
unsafe fn strings(args: P) -> Vec<String> {
    let count = if args.is_null() {
        0
    } else {
        (api().g_variant_n_children)(args)
    };
    let mut all = Vec::new();
    for i in 0..count {
        let child = (api().g_variant_get_child_value)(args, i);
        let text = (api().g_variant_is_of_type)(child, c!("s")) != 0;
        if text {
            all.push(string(child));
        }
        (api().g_variant_unref)(child);
        if !text {
            break;
        }
    }
    all
}
unsafe fn parse(text: &str) -> P {
    CString::new(text).map_or(nil(), |t| {
        (gio().g_variant_parse)(nil(), t.as_ptr(), nil(), nil(), nil())
    })
}

/// What the message bus itself answers. `None` is an unknown name.
unsafe fn bus_call(all: &mut Service, id: u64, member: &str, args: P) -> Option<P> {
    let name = strings(args).into_iter().next().unwrap_or_default();
    let number = |n: u32| (api().g_variant_new)(c!("(u)"), n);
    let owner = |all: &Service| {
        if name == "org.freedesktop.IBus" {
            Some(":1.0".to_owned())
        } else if name == "org.freedesktop.DBus" || name.starts_with(':') {
            Some(name.clone())
        } else {
            all.names.get(&name).map(|id| format!(":1.{id}"))
        }
    };
    Some(match member {
        "Hello" => parse(&format!("(':1.{id}',)")),
        "RequestName" => {
            all.names.insert(name, id);
            number(1)
        }
        "ReleaseName" => {
            all.names.remove(&name);
            number(1)
        }
        "GetNameOwner" => parse(&format!("('{}',)", owner(all)?)),
        "NameHasOwner" => (api().g_variant_new)(c!("(b)"), i32::from(owner(all).is_some())),
        "StartServiceByName" => {
            owner(all)?;
            number(2)
        }
        "ListNames" => parse("(['org.freedesktop.DBus', 'org.freedesktop.IBus', ':1.0'],)"),
        "GetId" => parse("('0123456789abcdef0123456789abcdef',)"),
        "AddMatch" | "RemoveMatch" => nil(),
        _ => return None,
    })
}

fn engine(name: &str) -> String {
    let name: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || ":_-.".contains(*c))
        .collect();
    let layout = name.split(':').nth(1).unwrap_or("us");
    format!(
        "<('IBusEngineDesc', @a{{sv}} {{}}, '{name}', 'NBoard', 'NBoard', 'vi', 'MITNC', 'NBoard', \
         'input-keyboard', '{layout}', uint32 50, '', '', '', '', '', '', '', '')>"
    )
}
fn property(all: &Service, name: &str) -> Option<String> {
    let current = if all.engine.is_empty() {
        "xkb:us::eng"
    } else {
        &all.engine
    };
    Some(match name {
        "Engines" => format!("<[{}]>", engine("xkb:us::eng")),
        "ActiveEngines" => "<@av []>".into(),
        "GlobalEngine" => format!("<{}>", engine(current)),
        "EmbedPreeditText" => "<true>".into(),
        "PostProcessKeyEvent" => "<@a(yv) []>".into(),
        _ => return None,
    })
}

unsafe fn properties(all: &mut Service, id: u64, path: &str, member: &str, args: P) -> Option<P> {
    let names = strings(args);
    let context = path.contains("InputContext");
    match (member, names.get(1).map(String::as_str)) {
        ("Get", Some(name)) => Some(parse(&format!("({},)", property(all, name)?))),
        ("GetAll", _) => {
            let list: &[&str] = if context {
                &["PostProcessKeyEvent"]
            } else {
                &[
                    "Engines",
                    "ActiveEngines",
                    "GlobalEngine",
                    "EmbedPreeditText",
                ]
            };
            let mut text = String::new();
            for name in list {
                let _ = write!(text, "'{name}': {}, ", property(all, name)?);
            }
            Some(parse(&format!("({{{text}}},)")))
        }
        ("Set", Some(name)) => {
            let boxed = (api().g_variant_get_child_value)(args, 2);
            let value = (gio().g_variant_get_variant)(boxed);
            if name == "GlobalEngine" && (api().g_variant_is_of_type)(value, c!("s")) != 0 {
                all.engine = string(value);
            } else if name == "ContentType" && (api().g_variant_is_of_type)(value, c!("(uu)")) != 0
            {
                if let Some(field) = all.fields.get_mut(path).filter(|f| f.owner == id) {
                    let (mut purpose, mut hints) = (0u32, 0u32);
                    (api().g_variant_get)(value, c!("(uu)"), &mut purpose, &mut hints);
                    protect(field, purpose, hints);
                    field.drain(&mut all.off);
                }
            }
            (api().g_variant_unref)(value);
            (api().g_variant_unref)(boxed);
            Some(nil())
        }
        _ => None,
    }
}
fn protect(field: &mut Field, purpose: u32, hints: u32) {
    // Digits, numbers, telephone numbers, passwords and PINs; private text.
    let protected = matches!(purpose, 2..=4 | 8 | 9) || hints & 2048 != 0;
    if protected && !field.protected {
        field.forget();
        field.text = None;
    }
    field.protected = protected;
    if field.kind != (purpose, hints) {
        field.kind = (purpose, hints);
        field.turn.tab = None;
    }
}

unsafe fn surrounding(field: &mut Field, args: P, composed: bool) -> Option<bool> {
    let (mut value, mut cursor, mut anchor) = (nil(), 0u32, 0u32);
    (api().g_variant_get)(args, c!("(vuu)"), &mut value, &mut cursor, &mut anchor);
    let mut text = None;
    if (api().g_variant_is_container)(value) != 0 && (api().g_variant_n_children)(value) >= 3 {
        let child = (api().g_variant_get_child_value)(value, 2);
        if (api().g_variant_is_of_type)(child, c!("s")) != 0 {
            text = Some(string(child));
        }
        (api().g_variant_unref)(child);
    }
    (api().g_variant_unref)(value);
    let text = text.filter(|_| !field.protected && !field.mute)?;
    field.masked = nboard::masked(&text);
    if composed && !field.masked {
        return None;
    }
    if field.masked {
        field.surrounding = true;
        field.composer.forget();
        field.preedit("");
        field.forget();
        field.text = None;
        return Some(true);
    }
    // Editable web pages end a line with a no-break space.
    let text = text.replace('\u{a0}', " ");
    let cursor = offset(&text, cursor, field.utf16)?;
    let anchor = offset(&text, anchor, field.utf16)?;
    let mut rest = String::new();
    if !field.surrounding {
        let again =
            |(old, at, end): &(String, u32, u32)| *old == text && *at == cursor && *end == anchor;
        if field.left.as_ref().is_some_and(again) {
            return None;
        }
        field.left = None;
        field.surrounding = true;
        rest = field.composer.take();
        if !rest.is_empty() {
            field.preedit("");
            field.commit(&rest);
        }
    }
    if rest.is_empty() || cursor != anchor {
        return Some(field.report(text, cursor, anchor));
    }
    // The next key may belong to the word that was just written.
    let ready = field.report(text.clone(), cursor, anchor);
    field.editor.follow(&text, cursor, &rest);
    field.pending = true;
    field.handed = true;
    field.edit = false;
    field.flying = None;
    Some(ready)
}

/// `Err(())` keeps the call open: a queued key is answered later.
unsafe fn call(
    all: &mut Service,
    bus: P,
    id: u64,
    msg: P,
    path: &str,
    member: &str,
    peer: Option<CString>,
) -> Result<Option<P>, ()> {
    let args = (api().g_dbus_message_get_body)(msg);
    let has = |ty: Str| !args.is_null() && (api().g_variant_is_of_type)(args, ty) != 0;
    match member {
        "CreateInputContext" => {
            if let Some(name) = &peer {
                recognize(bus, name.clone(), id);
            }
            all.next += 1;
            let path = format!("/org/freedesktop/IBus/InputContext_{}", all.next);
            let client = strings(args).into_iter().next().unwrap_or_default();
            let field = Field {
                owner: id,
                bus,
                peer,
                path: CString::new(path.as_str()).unwrap_or_default(),
                utf16: client.starts_with('Q'),
                shell: client == "gnome-shell",
                prompt: PROMPT.load(Ordering::Relaxed),
                bridge: client == "xim",
                editor: Editor::default(),
                typed: Session::default(),
                composer: Composer::default(),
                typed_out: false,
                surrounding: false,
                text: None,
                completion: false,
                left: None,
                protected: false,
                masked: false,
                kind: (0, 0),
                turn: Turn::default(),
                queue: VecDeque::new(),
                deadline: None,
                pending: false,
                handed: false,
                early: false,
                selecting: None,
                last: None,
                fresh: false,
                refreshing: false,
                silent: 0,
                ignored: None,
                strikes: 0,
                mend: None,
                mending: false,
                mended: false,
                hazy: false,
                tells: [false; 2],
                edit: false,
                even: false,
                flying: Some(String::new()),
                assumed: false,
                pace: Patience::default(),
                asking: None,
                blind: false,
                asked: 0,
                heard: false,
                answers: false,
                shy: false,
                mute: false,
                settle: false,
            };
            let body = parse(&format!("(objectpath '{path}',)"));
            all.fields.insert(path, field);
            return Ok(Some(body));
        }
        "GetAddress" => return Ok(Some(parse("('',)"))),
        "GetGlobalEngine" => return Ok(Some(parse(&format!("({},)", engine(&all.engine))))),
        "SetGlobalEngine" => {
            all.engine = strings(args).into_iter().next().unwrap_or_default();
            return Ok(Some(nil()));
        }
        "ListEngines" | "ListActiveEngines" | "GetEnginesByNames" => {
            return Ok(Some(parse(&format!("([{}],)", engine("xkb:us::eng")))))
        }
        "GetUseSysLayout" | "GetUseGlobalEngine" | "IsGlobalEngineEnabled" => {
            return Ok(Some(parse("(true,)")))
        }
        "RegisterComponent" | "Exit" | "PreloadEngines" => return Ok(Some(nil())),
        _ => {}
    }
    if asks(member) {
        return Ok(None);
    }
    let off = &mut all.off;
    let Some(field) = all.fields.get_mut(path).filter(|f| f.owner == id) else {
        return Ok(None);
    };
    match member {
        "ProcessKeyEvent" if has(c!("(uuu)")) => {
            let (mut sym, mut code, mut state) = (0u32, 0u32, 0u32);
            (api().g_variant_get)(args, c!("(uuu)"), &mut sym, &mut code, &mut state);
            let silent = state & 0x4000_0000 != 0 || (0xffe1..=0xffee).contains(&sym);
            if field.prompt && silent {
                return Ok(Some((api().g_variant_new)(c!("(b)"), 0i32)));
            }
            field.queue.push_back(Press {
                msg: (gio().g_object_ref)(msg),
                sym,
                code,
                state,
            });
            field.drain(off);
            if field.prompt {
                field.hurry();
            }
            return Err(());
        }
        "SetSurroundingText" if has(c!("(vuu)")) => {
            let composed = all.gecko.contains(&id);
            if surrounding(field, args, composed) == Some(true) {
                field.drain(off);
            }
        }
        "SetContentType" if has(c!("(uu)")) => {
            let (mut purpose, mut hints) = (0u32, 0u32);
            (api().g_variant_get)(args, c!("(uu)"), &mut purpose, &mut hints);
            protect(field, purpose, hints);
            field.drain(off);
        }
        // Also after a daemon was replaced, when the focus does not change.
        "SetCapabilities" if !field.surrounding => {
            field.signal(c!("RequireSurroundingText"), nil());
        }
        "FocusIn" | "FocusInId" => {
            field.flush();
            field.editor.focus();
            field.signal(c!("RequireSurroundingText"), nil());
        }
        "FocusOut" => field.flush(),
        "Reset" if !field.surrounding => {
            // The client commits the preedit text itself.
            field.composer.forget();
        }
        "Destroy" => {
            field.flush();
            all.fields.remove(path);
        }
        _ => {}
    }
    Ok(Some(nil()))
}

/// The client and the signals of the session bus.
unsafe fn guest(all: &mut Service, msg: P) -> Option<(u64, CString)> {
    let sender = (api().g_dbus_message_get_sender)(msg);
    if sender.is_null() {
        return None;
    }
    let peer = CStr::from_ptr(sender).to_owned();
    let name = peer.to_string_lossy().into_owned();
    let next = &mut all.next;
    let id = *all.guests.entry(name).or_insert_with(|| {
        *next += 1;
        *next
    });
    Some((id, peer))
}
/// Find out whether a guest is Firefox. The filter must not wait for the bus.
fn recognize(bus: P, name: CString, id: u64) {
    let bus = bus as usize;
    std::thread::spawn(move || unsafe {
        let Some(pid) = process(bus as P, &name) else {
            return;
        };
        let maps = fs::read(format!("/proc/{pid}/maps")).unwrap_or_default();
        if maps.windows(10).any(|w| w == b"/libxul.so") {
            if let Some(all) = service().as_mut() {
                all.gecko.insert(id);
                for field in all.fields.values_mut().filter(|f| f.owner == id) {
                    if std::mem::take(&mut field.surrounding) {
                        field.forget();
                    }
                }
            }
        }
    });
}
unsafe fn leave(all: &mut Service, id: u64) {
    all.gecko.remove(&id);
    all.fields.retain(|_, f| {
        if f.owner == id {
            for press in f.queue.drain(..).filter(|p| !p.msg.is_null()) {
                (api().g_object_unref)(press.msg);
            }
        }
        f.owner != id
    });
}
/// GTK programs that use the service meant for Qt, as those in a Snap do.
static PROMPT: AtomicBool = AtomicBool::new(false);
pub fn serve_gtk() -> io::Result<()> {
    let _ = GIO.set(unsafe { Api::load()? });
    PROMPT.store(true, Ordering::Relaxed);
    *service() = Some(Service {
        off: !nboard::settings::starts_vietnamese(""),
        ..Service::default()
    });
    std::thread::spawn(|| unsafe {
        (gio().g_main_loop_run)((gio().g_main_loop_new)(nil(), 0));
    });
    Ok(())
}
/// What a program that asks for a field calls itself.
pub unsafe fn client(msg: P) -> String {
    let names = strings((api().g_dbus_message_get_body)(msg));
    names.into_iter().next().unwrap_or_default()
}
/// Whether this call comes from such a program.
pub unsafe fn takes(msg: P) -> bool {
    let sender = CStr::from_ptr((api().g_dbus_message_get_sender)(msg)).to_string_lossy();
    let member = CStr::from_ptr((api().g_dbus_message_get_member)(msg));
    let new = member.to_bytes() == b"CreateInputContext" && client(msg).starts_with("gtk");
    let guard = service();
    let known = |all: &Service| all.guests.contains_key(&*sender);
    new || guard.as_ref().is_some_and(known)
}
pub unsafe fn gone(name: &str) {
    if let Some(all) = service().as_mut() {
        if let Some(id) = all.guests.remove(name) {
            leave(all, id);
        }
    }
}
unsafe extern "C" fn renamed(_: P, _: Str, _: Str, _: Str, _: Str, args: P, _: P) {
    if let [name, _, new] = strings(args).as_slice() {
        if new.is_empty() {
            gone(name);
        }
    }
}

pub unsafe extern "C" fn filter(bus: P, msg: P, incoming: i32, data: P) -> P {
    if incoming == 0 || (api().g_dbus_message_get_message_type)(msg) != 1 {
        return msg;
    }
    let shared = data.is_null();
    let text = |p: Str| {
        if p.is_null() {
            String::new()
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    };
    let path = text((api().g_dbus_message_get_path)(msg));
    let interface = text((gio().g_dbus_message_get_interface)(msg));
    let member = text((api().g_dbus_message_get_member)(msg));
    if shared
        && !interface.starts_with("org.freedesktop.IBus")
        && !(interface == "org.freedesktop.DBus.Properties"
            && path.starts_with("/org/freedesktop/IBus/InputContext_"))
    {
        // GIO answers the rest.
        return msg;
    }
    let mut guard = service();
    let Some(all) = guard.as_mut() else {
        return msg;
    };
    let (id, peer) = if shared {
        let Some((id, peer)) = guest(all, msg) else {
            return msg;
        };
        (id, Some(peer))
    } else {
        (data as u64, None)
    };
    let args = (api().g_dbus_message_get_body)(msg);
    let own = if shared {
        std::ptr::null()
    } else {
        OWN.as_ptr()
    };
    let (sender, result) = if interface == "org.freedesktop.DBus" {
        (
            c!("org.freedesktop.DBus"),
            Ok(bus_call(all, id, &member, args)),
        )
    } else if interface == "org.freedesktop.DBus.Properties" {
        (own, Ok(properties(all, id, &path, &member, args)))
    } else {
        (own, call(all, bus, id, msg, &path, &member, peer))
    };
    match result {
        Ok(Some(body)) => reply(bus, msg, sender, body),
        Ok(None) => {
            let error = (gio().g_dbus_message_new_method_error_literal)(
                msg,
                c!("org.freedesktop.DBus.Error.NameHasNoOwner"),
                c!("Unknown"),
            );
            send(bus, error, sender);
        }
        Err(()) => {}
    }
    drop(guard);
    (api().g_object_unref)(msg);
    nil()
}
unsafe extern "C" fn nothing(_: P) {}

unsafe extern "C" fn closed(bus: P, _: i32, _: P, data: P) {
    let id = data as u64;
    if let Some(all) = service().as_mut() {
        leave(all, id);
        all.names.retain(|_, owner| *owner != id);
    }
    (api().g_object_unref)(bus);
}
unsafe extern "C" fn connected(_: P, bus: P, _: P) -> i32 {
    let Some(id) = service().as_mut().map(|all| {
        all.next += 1;
        all.next
    }) else {
        return 0;
    };
    (gio().g_object_ref)(bus);
    (api().g_dbus_connection_add_filter)(bus, filter, id as P, nothing);
    (gio().g_signal_connect_data)(bus, c!("closed"), closed as P, id as P, nil(), 0);
    1
}

/// Where clients of this session look for the address: one file for each
/// display, named as libibus names them.
fn address_files() -> Vec<PathBuf> {
    let absolute = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let Some(dir) = absolute("XDG_CONFIG_HOME")
        .or_else(|| absolute("HOME").map(|h| h.join(".config")))
        .map(|d| d.join("ibus/bus"))
    else {
        return Vec::new();
    };
    let ids = machines(&["/var/lib/dbus/machine-id", "/etc/machine-id"]);
    let wayland = env::var("WAYLAND_DISPLAY").ok();
    let x11 = env::var("DISPLAY").ok().and_then(|d| {
        let (_, number) = d.rsplit_once(':')?;
        Some(number.split('.').next()?.to_owned())
    });
    let mut displays: Vec<String> = [wayland, x11].into_iter().flatten().collect();
    if displays.is_empty() {
        displays = sockets(absolute("XDG_RUNTIME_DIR"));
    }
    displays
        .into_iter()
        .filter(|d| !d.is_empty() && !d.contains('/'))
        .flat_map(|d| {
            let file = |id: &String| dir.join(format!("{id}-unix-{d}"));
            ids.iter().map(file).collect::<Vec<_>>()
        })
        .collect()
}
/// The names of this computer. libibus takes the first, but on a system that
/// was upgraded or copied the two can differ, and other clients the second.
fn machines(files: &[&str]) -> Vec<String> {
    let mut ids = Vec::new();
    for file in files {
        let id = fs::read_to_string(file).unwrap_or_default();
        let id = id.trim();
        let new = !id.is_empty() && !id.contains('/') && !ids.iter().any(|old| old == id);
        ids.extend(new.then(|| id.to_owned()));
    }
    if ids.is_empty() {
        ids.push("machine-id".to_owned());
    }
    ids
}

/// The displays of this session, for a start without their names: a
/// service can come up before the desktop has told systemd about them.
fn sockets(runtime: Option<PathBuf>) -> Vec<String> {
    let Some(entries) = runtime.and_then(|dir| fs::read_dir(dir).ok()) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| {
            name.strip_prefix("wayland-")
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
        .collect();
    names.sort();
    names
}

/// Ask the daemon that served this session until now to leave, as
/// `ibus-daemon --replace` does. Only a process of that name is stopped.
fn replace_daemon(file: &std::path::Path) {
    let text = fs::read_to_string(file).unwrap_or_default();
    let pid = text
        .lines()
        .find_map(|l| l.strip_prefix("IBUS_DAEMON_PID="))
        .and_then(|pid| pid.trim().parse::<u32>().ok())
        .filter(|pid| *pid > 1);
    let Some(pid) = pid else { return };
    let name = fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
    if name.trim() == "ibus-daemon" {
        let _ = Command::new("kill").arg(pid.to_string()).status();
    }
}

/// Take a name on the session bus, also from whoever has it if `replace`, and
/// leave it to a newer copy of NBoard.
unsafe fn take_name(session: P, name: Str, replace: bool) -> bool {
    let flags = if replace { 7u32 } else { 5 };
    let answer = (api().g_dbus_connection_call_sync)(
        session,
        c!("org.freedesktop.DBus"),
        c!("/org/freedesktop/DBus"),
        c!("org.freedesktop.DBus"),
        c!("RequestName"),
        (api().g_variant_new)(c!("(su)"), name, flags),
        std::ptr::null(),
        0,
        5000,
        nil(),
        nil(),
    );
    if answer.is_null() {
        return false;
    }
    let mut code = 0u32;
    (api().g_variant_get)(answer, c!("(u)"), &mut code);
    (api().g_variant_unref)(answer);
    matches!(code, 1 | 4)
}
/// The screen was locked, or unlocked.
unsafe extern "C" fn locked(_: P, _: Str, _: Str, _: Str, _: Str, args: P, _: P) {
    if (api().g_variant_is_of_type)(args, c!("(b)")) != 0 {
        let mut active = 0i32;
        (api().g_variant_get)(args, c!("(b)"), &mut active);
        LOCKED.store(active != 0, Ordering::Relaxed);
        for field in service().iter_mut().flat_map(|all| all.fields.values_mut()) {
            field.forget();
            field.text = None;
        }
    }
}
unsafe fn watch_lock(session: P) {
    const PATH: &CStr = unsafe { CStr::from_bytes_with_nul_unchecked(b"/org/gnome/ScreenSaver\0") };
    const NAME: &CStr = unsafe { CStr::from_bytes_with_nul_unchecked(b"org.gnome.ScreenSaver\0") };
    (gio().g_dbus_connection_signal_subscribe)(
        session,
        std::ptr::null(),
        NAME.as_ptr(),
        c!("ActiveChanged"),
        PATH.as_ptr(),
        std::ptr::null(),
        0,
        locked as P,
        nil(),
        nil(),
    );
    // The shell may wait for this process meanwhile, so another thread asks.
    let session = session as usize;
    thread::spawn(move || {
        let answer = (api().g_dbus_connection_call_sync)(
            session as P,
            NAME.as_ptr(),
            PATH.as_ptr(),
            NAME.as_ptr(),
            c!("GetActive"),
            nil(),
            std::ptr::null(),
            2, // Do not start it.
            5000,
            nil(),
            nil(),
        );
        if !answer.is_null() {
            let none = std::ptr::null();
            locked(nil(), none, none, none, none, answer, nil());
            (api().g_variant_unref)(answer);
        }
    });
}
/// Another copy has the name now. As a service of its own this one is done.
unsafe extern "C" fn lost(_: P, _: Str, _: Str, _: Str, _: Str, args: P, _: P) {
    if strings(args)
        .first()
        .is_some_and(|name| name == PORTAL_NAME)
    {
        std::process::exit(0);
    }
}
const PORTAL_NAME: &str = "org.freedesktop.portal.IBus";
unsafe fn open_portal(session: P, replace: bool) -> bool {
    add_portal(session);
    (gio().g_dbus_connection_signal_subscribe)(
        session,
        c!("org.freedesktop.DBus"),
        c!("org.freedesktop.DBus"),
        c!("NameOwnerChanged"),
        c!("/org/freedesktop/DBus"),
        std::ptr::null(),
        0,
        renamed as P,
        nil(),
        nil(),
    );
    take_name(session, c!("org.freedesktop.portal.IBus"), replace)
}
/// Only the portal, for a desktop that has other ways for its own programs.
pub fn portal() -> io::Result<()> {
    unsafe {
        let _ = GIO.set(Api::load()?);
        nboard::settings::watch("");
        *service() = Some(Service {
            off: !nboard::settings::starts_vietnamese(""),
            ..Service::default()
        });
        let session = (gio().g_bus_get_sync)(2, nil(), nil());
        if session.is_null() {
            return Err(io::Error::other("No session bus"));
        }
        if !open_portal(session, false) {
            // The service of GNOME, or another input method, has it.
            return Ok(());
        }
        (gio().g_dbus_connection_signal_subscribe)(
            session,
            c!("org.freedesktop.DBus"),
            c!("org.freedesktop.DBus"),
            c!("NameLost"),
            c!("/org/freedesktop/DBus"),
            std::ptr::null(),
            0,
            lost as P,
            nil(),
            nil(),
        );
        // The process ends together with the bus.
        (gio().g_main_loop_run)((gio().g_main_loop_new)(nil(), 0));
    }
    Ok(())
}

pub fn run() -> io::Result<()> {
    unsafe {
        let _ = GIO.set(Api::load()?);
        let files = address_files();
        if files.is_empty() {
            return Err(io::Error::other("No display"));
        }
        nboard::settings::watch("");
        *service() = Some(Service {
            off: !nboard::settings::starts_vietnamese(""),
            ..Service::default()
        });
        let id = std::process::id();
        let nonce = instance();
        let dir = directory(id, nonce);
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
        let shared = shared(id, nonce).filter(prepare);
        let socket = (shared.as_ref()).map_or(dir.join("bus"), |(socket, _)| socket.clone());
        let _guard = Private {
            dir: dir.clone(),
            shared,
            bus: None,
        };
        let address = CString::new(format!("unix:path={}", socket.display()))
            .map_err(|_| io::Error::other("Invalid bus address"))?;
        let guid = (gio().g_dbus_generate_guid)();
        let server = (gio().g_dbus_server_new_sync)(address.as_ptr(), 0, guid, nil(), nil(), nil());
        if server.is_null() {
            return Err(io::Error::other("Cannot open the input bus"));
        }
        (gio().g_signal_connect_data)(
            server,
            c!("new-connection"),
            connected as P,
            nil(),
            nil(),
            0,
        );
        (gio().g_dbus_server_start)(server);
        let text = format!(
            "# NBoard serves the input method of this session.\nIBUS_ADDRESS={},guid={}\nIBUS_DAEMON_PID={id}\n",
            address.to_string_lossy(),
            CStr::from_ptr(guid).to_string_lossy()
        );
        for file in &files {
            replace_daemon(file);
            if let Some(dir) = file.parent() {
                fs::create_dir_all(dir)?;
            }
            let new = file.with_extension(format!("new{id}"));
            fs::write(&new, &text)?;
            fs::rename(new, file)?;
        }
        // The desktop waits for this name, and no other daemon starts while
        // it is taken: replace the owner, and let a newer NBoard replace this.
        let session = (gio().g_bus_get_sync)(2, nil(), nil());
        if !session.is_null() {
            watch_lock(session);
            open_portal(session, true);
            take_name(session, c!("org.freedesktop.IBus"), true);
        }
        (gio().g_main_loop_run)((gio().g_main_loop_new)(nil(), 0));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displays_are_found_without_their_names() {
        let dir = env::temp_dir().join(format!("nboard-sockets-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for name in [
            "wayland-1",
            "wayland-0",
            "wayland-0.lock",
            "wayland-x",
            "bus",
        ] {
            fs::write(dir.join(name), b"").unwrap();
        }
        assert_eq!(sockets(Some(dir.clone())), ["wayland-0", "wayland-1"]);
        fs::remove_dir_all(&dir).unwrap();
        assert!(sockets(Some(dir)).is_empty());
        assert!(sockets(None).is_empty());
    }

    #[test]
    fn every_name_of_the_computer_counts() {
        let dir = env::temp_dir().join(format!("nboard-machine-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a"), dir.join("b"));
        let files = [a.to_str().unwrap(), b.to_str().unwrap()];
        assert_eq!(machines(&files), ["machine-id"]);
        fs::write(&b, "new\n").unwrap();
        assert_eq!(machines(&files), ["new"]);
        fs::write(&a, "old\n").unwrap();
        assert_eq!(machines(&files), ["old", "new"]);
        fs::write(&a, "new").unwrap();
        assert_eq!(machines(&files), ["new"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_stale_copy_still_deletes_the_right_bytes() {
        assert_eq!(align("hin", "hinh", 3), Some((3, String::new())));
        assert_eq!(align("một da", "một dâ", 1), Some((2, String::new())));
        assert_eq!(align("aơ", "aưn", 1), Some((2, "ư".into())));
        assert_eq!(align("chữ tu", "chữ tư", 1), Some((2, String::new())));
        assert_eq!(align("u", "ư", 1), None);
        assert_eq!(align("dầu", "đầu", 2), Some((2, String::new())));
    }

    #[test]
    fn positions_are_counted_as_the_client_counts() {
        assert_eq!(offset("đầu", 2, false), Some("đầ".len() as u32));
        assert_eq!(offset("🙂a", 1, false), Some(4));
        assert_eq!(offset("🙂a", 2, true), Some(4));
        assert_eq!(offset("a", 1, false), Some(1));
        assert_eq!(offset("a", 2, false), None);
    }
}
