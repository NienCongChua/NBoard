//! input-method-v2 for text-input-v3 clients. Only a focused, enabled
//! text field can own a grab. Return unhandled events through the same
//! seat's virtual keyboard, never to another display or through uinput.
use super::sway::Version;
use super::*;
use crate::browser::{Answer, Reader, Reply};
use nboard::compose::{Composer, Step};
use nboard::patience::Patience;
use std::collections::VecDeque;
use std::os::fd::AsRawFd;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener};
use std::time::{Duration, Instant};

extern "C" {
    static wl_seat_interface: Interface;
    static wl_callback_interface: Interface;
}

macro_rules! interface {
    ($name:literal, [$($req:expr),* $(,)?], [$($evt:expr),* $(,)?]) => {{
        static METHODS: &[Message] = &[$($req),*];
        static EVENTS: &[Message] = &[$($evt),*];
        Interface {
            name: name!($name), version: 1,
            requests: METHODS.len() as i32, methods: METHODS.as_ptr(),
            count: EVENTS.len() as i32, events: EVENTS.as_ptr(),
        }
    }};
}

static GRAB: Interface = interface!(
    "zwp_input_method_keyboard_grab_v2",
    [msg!("release", "")],
    [
        msg!("keymap", "uhu"),
        msg!("key", "uuuu"),
        msg!("modifiers", "uuuuu"),
        msg!("repeat_info", "ii")
    ]
);
static GRAB_ID: [Option<&Interface>; 1] = [Some(&GRAB)];
static IM: Interface = interface!(
    "zwp_input_method_v2",
    [
        msg!("commit_string", "s"),
        msg!("set_preedit_string", "sii"),
        msg!("delete_surrounding_text", "uu"),
        msg!("commit", "u"),
        msg!("get_input_popup_surface", "no"),
        msg!("grab_keyboard", "n", GRAB_ID),
        msg!("destroy", "")
    ],
    [
        msg!("activate", ""),
        msg!("deactivate", ""),
        msg!("surrounding_text", "suu"),
        msg!("text_change_cause", "u"),
        msg!("content_type", "uu"),
        msg!("done", ""),
        msg!("unavailable", "")
    ]
);
static VK: Interface = interface!(
    "zwp_virtual_keyboard_v1",
    [
        msg!("keymap", "uhu"),
        msg!("key", "uuu"),
        msg!("modifiers", "uuuu"),
        msg!("destroy", "")
    ],
    []
);
static SEAT_IM: [Option<&Interface>; 2] = [Some(unsafe { &wl_seat_interface }), Some(&IM)];
static SEAT_VK: [Option<&Interface>; 2] = [Some(unsafe { &wl_seat_interface }), Some(&VK)];
static IM_MANAGER: Interface = interface!(
    "zwp_input_method_manager_v2",
    [msg!("get_input_method", "on", SEAT_IM), msg!("destroy", "")],
    []
);
static VK_MANAGER: Interface = interface!(
    "zwp_virtual_keyboard_manager_v1",
    [msg!("create_virtual_keyboard", "on", SEAT_VK)],
    []
);

// Changes are a transaction. In particular, a surrounding_text event may
// precede content_type in the same group. Do not feed it to the composer
// until done confirms the focus and privacy flags for this group.
#[derive(Default)]
struct Update {
    terminal: bool,
    activation: Option<bool>,
    /// The field before was left in the same group.
    left: bool,
    allowed: Option<bool>,
    text: Option<(String, u32, u32)>,
    external: bool,
}

#[derive(Default)]
struct Field {
    active: bool,
    terminal: bool,
    pace: Pace,
    allowed: bool,
    surrounding: bool,
    selecting: bool,
    activated: Option<Instant>,
    last_key: Option<Instant>,
    refreshing: bool,
    skip_refresh: bool,
    /// The field that had the focus was announced once more. niri does so for
    /// Firefox, which asks for the focus again without telling, until the
    /// next thing it says. Then the keys that wait are for this field.
    again: bool,
    /// Until when text waits after a key like Left. Firefox reports the new
    /// place some time before it deletes there.
    moved: Option<Instant>,
    /// The end of what was written while composing, with the Returns in it.
    wrote: String,
    /// A key like Left went out and nothing was reported since.
    stale: bool,
    /// That was not Return, and no letter was typed since: the word before
    /// the caret is another one.
    strayed: bool,
    disabled: bool,
    /// This compositor says nothing about a text that is empty.
    keeps_quiet: bool,
    /// It is for a password, as the accessibility service or its hidden text
    /// told, and which question about this field was the latest.
    secret: bool,
    looked: Option<u64>,
    /// Whether it hides its text shows only once there is some, and once it
    /// did not.
    unsure: bool,
    sure: bool,
    /// Explicit permission for this activation only, never for known secrets.
    opted_in: bool,
    /// Nobody describes the field, so its own report on the first letter
    /// has to tell. Firefox sends one when asked, even for a password.
    telling: bool,
    /// It did not answer, so keys are passed on as they are.
    silent: bool,
    /// What the application last reported, and what it did before this
    /// field: that can still be on its way.
    told: String,
    past: String,
    /// Its report showed that the text is hidden.
    veiled: bool,
    /// The space that only moves the caret is there.
    space: bool,
    /// The GTK of the application, once looked up.
    gtk: Option<Option<Version>>,
    /// Which program this is.
    pid: Option<u32>,
    first: Option<First>,
    /// The service also told what is behind the caret.
    behind: bool,
    serial: u32,
    waiting: Option<Instant>,
    probe: Option<u64>,
    editor: Editor,
    /// The text of the latest report.
    seen: Option<(String, u32, u32)>,
    /// The next time to ask what the text is, how often that was done, and
    /// how many characters should then stand before the caret. Firefox does
    /// not report an edit by itself, and not at all if the length is the same.
    ask: Option<Instant>,
    asked: u32,
    /// This application reports its text only when asked. Chromium does so
    /// after some starts.
    prompted: bool,
    /// When the last key went out, and how soon such keys are reported.
    typed: Option<Instant>,
    patience: Patience,
    /// It was asked once whether it reports its text at all.
    probed: u8,
    /// It confirmed the last keys, so silence means that it is busy.
    steady: bool,
    /// It fell silent and caught up later, and was not quick since.
    late: bool,
    /// The text between the deletion and the insertion of an edit. Firefox
    /// can report it as if the user had changed something.
    halfway: Option<(String, u32, u32)>,
    length: usize,
    /// The whole text after the edit and the caret in it. Firefox can report
    /// the one with a caret that does not know of the deletion yet.
    whole: Option<(String, u32)>,
    /// When an edit went out, and the time until it is surely done: Firefox
    /// lets the page handle the deletion and the insertion like two keys.
    edited: Option<Instant>,
    slow: Duration,
    /// The text before that edit. A report that still shows it says nothing.
    old: Option<(String, u32, u32)>,
    /// The report is outdated, but as long as the text really is.
    outdated: bool,
    /// The compositor may have dropped the edit. The old text then is news.
    doubt: bool,
    lost: Option<Lost>,
    /// The text before the caret when Enter or Tab went out. A word does not
    /// go on after that, even if a slow application still shows it.
    ended: Option<String>,
    /// Letters typed since the last confirmed text, with no edit among them.
    flying: Option<String>,
    /// The word before the caret when the last key arrived.
    before: String,
    aside: Aside,
    /// Convert what was typed while off from memory at this time.
    blind: Option<Instant>,
    /// Keys went out before the one ahead of them was confirmed.
    outrun: bool,
    /// The text was another one, and letters seem to be missing in it. Or the
    /// page took them away: then it stays as it is.
    missing: bool,
    /// When the text was last another one than before.
    moving: Option<Instant>,
    /// The text as it is if the application inserts and does not delete.
    ignored: Option<(String, u32, u32)>,
    /// How many edits in a row were never confirmed, and how the words are
    /// written after too many of them: as preedit text.
    strikes: u8,
    composer: Option<Composer>,
    /// Konsole handles text before the keys that came first. So all letters
    /// and Backspace go there as text.
    direct: bool,
    /// Such a key while it is held down, and when it counts again.
    repeat: Option<(u32, char, Instant)>,
    pending: Update,
}
/// The application fell silent. Keys go to it as they are, while the editor
/// goes on with the text as it should be. An edit now would hit other letters.
struct Lost {
    /// The text it will have once it has caught up.
    have: String,
    /// The text of the old field, if Tab was pressed.
    tab: Option<String>,
    /// The last report shows `have`.
    found: bool,
    /// The text last changed then.
    news: Instant,
}
impl Lost {
    fn new(have: &str, tab: Option<String>) -> Self {
        let (have, news) = (have.to_owned(), Instant::now());
        Self {
            have,
            tab,
            found: false,
            news,
        }
    }
    /// Whether an application with this text before the caret has caught up.
    fn matches(&self, left: &str) -> bool {
        // Web pages keep a space at the end as U+00A0.
        let plain = |text: &str| text.replace('\u{a0}', " ");
        let (left, have) = (plain(left), plain(&self.have));
        let start = have.char_indices().rev().nth(23).map_or(0, |(i, _)| i);
        let end = &have[start..];
        match &self.tab {
            None => left.ends_with(end) && (!end.is_empty() || left.is_empty()),
            Some(old) => {
                let old = plain(old);
                let common = common(&old, &left);
                let same = !old.is_empty() && common * 2 >= old.len();
                !end.is_empty() && left.ends_with(end) && !same
                    || left.ends_with(&format!("\t{end}"))
            }
        }
    }
}
/// How many bytes both begin with.
fn common(a: &str, b: &str) -> usize {
    let same = a.chars().zip(b.chars()).take_while(|(a, b)| a == b);
    same.map(|(a, _)| a.len_utf8()).sum()
}

/// Toolkits show one of these for each letter that is not to be seen.
fn masked(text: &str) -> bool {
    ['●', '•'].iter().any(|c| text.chars().all(|x| x == *c))
}
impl Field {
    /// The application has caught up: what turns its text into the right one?
    fn heal(&mut self) -> Option<Action> {
        let have = self.lost.take()?.have;
        self.late = true;
        let want = self.editor.left();
        let start = common(&have, want);
        let (old, new) = (&have[start..], &want[start..]);
        let count = old.chars().count();
        if have == want || start == 0 && count > 32 || want.is_empty() {
            return None;
        }
        let mut action = Action {
            bytes: old.len(),
            count,
            text: new.to_owned(),
            forward: false,
        };
        self.before.clear();
        action.bytes = self.bytes(&action);
        Some(action)
    }
    /// The text was another one than known, for instance because the page has
    /// just emptied the field, and the letters typed since then come after it.
    /// Returns whether some of them are still on their way.
    fn follow(&mut self, text: &str, cursor: u32) -> bool {
        let Some(typed) = self.flying.as_ref().filter(|typed| !typed.is_empty()) else {
            return false;
        };
        let Some(lost) = &mut self.lost else {
            return self.editor.rebase(text, cursor, typed);
        };
        if lost.tab.is_some() {
            return false;
        }
        let left = text.get(..cursor as usize).unwrap_or_default();
        let mut starts = typed.char_indices().map(|(i, _)| i);
        let expected = starts.any(|i| {
            let have = lost.have.strip_suffix(&typed[i..]);
            have.is_some_and(|have| Lost::new(have, None).matches(left))
        });
        if expected {
            return true;
        }
        if emptied(left, typed) {
            lost.have = left.to_owned();
            self.editor.reset();
            self.editor.sync(left, cursor, cursor);
            return false;
        }
        let mut ends = typed.char_indices().map(|(i, _)| i).chain([typed.len()]);
        let done = ends.rfind(|&i| left.ends_with(&typed[..i])).unwrap_or(0);
        let base = &left[..left.len() - done];
        lost.have = base.to_owned() + typed;
        self.editor.reset();
        self.editor.sync(base, base.len() as u32, base.len() as u32);
        for c in typed.chars() {
            self.editor.press(Key::Char(c));
        }
        true
    }
    /// Follow an edit until the application confirms it.
    fn expect(&mut self, count: usize, bytes: usize, text: &str) {
        self.expect_range(count, bytes, 0, text);
    }
    fn expect_range(&mut self, count: usize, bytes: usize, after: usize, text: &str) {
        self.halfway = self.seen.clone().and_then(|(mut s, at, anchor)| {
            let start = (at as usize).checked_sub(bytes)?;
            let end = (at as usize).checked_add(after)?;
            s.get(start..end)?;
            s.replace_range(start..end, "");
            (at == anchor).then_some((s, start as u32, start as u32))
        });
        self.whole = self.halfway.clone().map(|(mut s, at, _)| {
            s.insert_str(at as usize, text);
            (s, at + text.len() as u32)
        });
        self.ignored = self.seen.clone().and_then(|(mut s, at, anchor)| {
            s.get(..at as usize)?;
            s.insert_str(at as usize, text);
            let end = at + text.len() as u32;
            (at == anchor).then_some((s, end, end))
        });
        let left = self
            .seen
            .as_ref()
            .and_then(|(s, at, _)| s.get(..*at as usize));
        let before = left.map_or(0, |s| s.chars().count());
        self.length = (before + text.chars().count()).saturating_sub(count);
        self.asked = 0;
        let now = Instant::now();
        self.edited = Some(now);
        self.flying = None;
        self.old = self.seen.clone();
        self.doubt = false;
        self.slow = self.patience.usual().unwrap_or_default() * 5 / 2;
        if self.late || self.slow > SLOWEST / 2 {
            self.slow = SLOWEST / 2;
        }
        self.ask = Some(now + Duration::from_millis(12));
        self.waiting = Some(now + self.slow + Duration::from_millis(300));
    }
    /// Whether to ask for the text before this key: at the start, and again
    /// when there is some, as nothing is told about an empty field.
    fn ask_text(&mut self) -> bool {
        let first = self.probed == 0;
        let ask = first || self.probed == 1 && !self.editor.left().is_empty();
        self.probed += u8::from(ask);
        ask
    }
    /// Whether the key after the last word took effect, or the page did
    /// something else with it. A report from before then ends earlier.
    fn gone_on(&self, text: &Option<(String, u32, u32)>) -> bool {
        text.clone().map(plain).is_some_and(|(text, at, _)| {
            let left = text.get(..at as usize).unwrap_or_default();
            // Firefox may tell no more than the line.
            let shows = |end: &str| left.ends_with(end) || !left.is_empty() && end.ends_with(left);
            let mut ends = self.wrote.char_indices().skip(1).map(|(i, _)| i);
            shows(&self.wrote) || !ends.any(|i| shows(&self.wrote[..i]))
        })
    }
    fn write(&mut self, text: &str) {
        self.wrote.push_str(text);
        if let Some((i, _)) = self.wrote.char_indices().rev().nth(47) {
            self.wrote.drain(..i);
        }
    }
    /// No report confirmed the last key in time.
    fn missed(&mut self) {
        if self.length != usize::MAX {
            let ignored = self.ignored.is_some() && self.seen == self.ignored;
            self.strikes = if ignored { STRIKES } else { self.strikes + 1 };
        }
        self.steady = false;
        self.outrun = false;
        self.missing = false;
        self.doubt = false;
        if self.strikes >= STRIKES {
            self.lost = None;
        } else if self.lost.is_none() && !self.editor.left().is_empty() {
            self.lost = Some(Lost::new(self.editor.left(), None));
        }
        if self.lost.is_none() {
            self.editor.reset();
        }
    }
    /// Edits go wrong here. Compose from the next word on.
    fn downgrade(&mut self, key: Key) {
        let left = self.seen.as_ref();
        let left = left.and_then(|(s, at, _)| s.get(..*at as usize));
        let inside = left.map_or(true, |s| s.ends_with(char::is_alphanumeric));
        if self.strikes >= STRIKES
            && self.composer.is_none()
            && self.surrounding
            && !inside
            && matches!(key, Key::Char(_))
        {
            self.composer = Some(Composer::default());
        }
    }
    fn gtk(&mut self) -> Option<Version> {
        *self.gtk.get_or_insert_with(super::sway::gtk)
    }
    /// GTK before 3.24.36 and 4.10 takes the bytes to delete for characters,
    /// and would delete more than that.
    fn units(&mut self, bytes: u32, after: u32) -> (u32, u32) {
        let Some((text, at, _)) = &self.seen else {
            return (bytes, after);
        };
        let at = *at as usize;
        let left = at.checked_sub(bytes as usize).and_then(|i| text.get(i..at));
        let right = text.get(at..).and_then(|s| s.get(..after as usize));
        let (Some(left), Some(right)) = (left, right) else {
            return (bytes, after);
        };
        let chars = (left.chars().count() as u32, right.chars().count() as u32);
        let old = |v| v < (3, 24, 36) || ((4, 0, 0)..(4, 9, 0)).contains(&v);
        if chars != (bytes, after) && self.gtk().is_some_and(old) {
            return chars;
        }
        (bytes, after)
    }
    /// Applications count the bytes to delete in the text they reported.
    fn bytes(&self, action: &Action) -> usize {
        let Some((text, at, anchor)) = &self.seen else {
            return action.bytes;
        };
        let left = text.get(..*at as usize).unwrap_or_default();
        let (plain, end, _) = plain((text.clone(), *at, *anchor));
        let known = self.outdated || plain[..end as usize].ends_with(&self.before);
        let mut last = left.char_indices().rev();
        match action.count.checked_sub(1).and_then(|n| last.nth(n)) {
            Some((start, _)) if known => left.len() - start,
            _ => action.bytes,
        }
    }
    /// The report is not the expected text but as long as it, repeatedly.
    fn even(&self) -> bool {
        self.asked >= 3
            && !self.doubt
            && self.edited.map_or(true, |t| t.elapsed() >= self.slow)
            && self.seen.as_ref().is_some_and(|(s, at, anchor)| {
                at == anchor
                    && s.get(..*at as usize)
                        .is_some_and(|left| left.chars().count() == self.length)
            })
    }
    /// The text of a field that otherwise says nothing. It comes late and not
    /// always, but tells whether the field hides what is typed.
    fn overhear(&mut self, text: String, at: u32) {
        if text.is_empty() {
            if let Some(first) = &mut self.first {
                first.heard = true;
            }
            return;
        }
        if text == self.past {
            return;
        }
        if masked(&text) {
            self.secret = true;
            self.veiled = true;
            self.telling = false;
            self.first = None;
        } else if self.veiled {
            self.secret = false;
            self.veiled = false;
        }
        if let Some(first) = self.first.as_mut().filter(|_| self.telling) {
            first.heard = true;
            if std::mem::take(&mut first.due) {
                first.check = Instant::now();
            }
            let left = text.get(..at as usize).unwrap_or_default();
            if let Some(left) = left.strip_suffix(first.typed) {
                let left = nboard::correction_prefix(left);
                let right = text.get(at as usize..).unwrap_or_default();
                let right = nboard::correction_suffix(right);
                let alone = left.is_empty() && right.is_empty();
                let around = (!alone && !left.ends_with([' ', '\u{a0}']))
                    .then(|| (left.to_owned(), right.to_owned()));
                // The text from before the letter may look the same. The
                // next answer, or none for a while, settles it.
                let again = first.questions > first.told_at;
                first.shown = around.is_none() || again && first.around == around;
                if !first.shown && first.around != around {
                    first.told_at = first.questions;
                    let soon = Instant::now() + PAUSE + AGAIN;
                    first.until = first.until.min(soon);
                    first.around = around;
                }
            } else {
                first.around = None;
            }
            if first.shown {
                self.settle();
            }
        }
        self.told = text;
    }
    /// It is an ordinary field.
    fn settle(&mut self) {
        self.sure = true;
        self.unsure = false;
        self.telling = false;
    }
    // Without either a purpose or a positive answer, even a completely
    // ordinary looking sequence of keys may be a password.
    fn unidentified(&self) -> bool {
        self.pace.chatty
            && !self.terminal
            && !self.direct
            && !self.sure
            && !self.unsure
            && !self.opted_in
    }

    /// What the accessibility service said. An answer to an earlier question
    /// must never reach a new field.
    fn learn(&mut self, answer: Answer) {
        // That it is a password still counts when it comes late.
        if answer.secret && self.looked == Some(answer.serial) {
            self.secret = true;
            self.first = None;
            self.editor.reset();
        }
        if self.probe != Some(answer.serial) {
            return;
        }
        self.probe = None;
        self.waiting = None;
        self.last_key = Some(Instant::now());
        if self.telling && !answer.secret && answer.word.is_none() {
            // The application itself can still tell.
            if let Some(first) = &mut self.first {
                first.unlisted = true;
            }
            return;
        }
        self.telling = false;
        self.unsure = answer.unsure && !self.sure;
        let Some((left, right)) = answer.word else {
            self.first = None;
            return;
        };
        self.sure |= !answer.unsure;
        if let Some(first) = &mut self.first {
            if self.unsure {
                first.check = Instant::now() + AGAIN / 4;
                return;
            }
            if right.is_empty() && left.chars().eq([first.typed]) {
                first.shown = true;
                return;
            }
            self.first = None;
        }
        self.behind = true;
        self.editor.refresh_word(&left, &right);
    }
    fn done(&mut self) -> bool {
        self.serial = self.serial.wrapping_add(1);
        let mut change = std::mem::take(&mut self.pending);
        if let Some(active) = change.activation {
            // GTK 3.24.34 and 4.6.2, and 3.24.33 on Ubuntu 22.04, keep the
            // kind of a field and nearly always its text to themselves.
            let told = change.text.as_ref().is_some_and(|(s, ..)| !s.is_empty());
            // A click announces the same field once more.
            let same = self.pace.chatty && self.active;
            self.again = active && self.active && !change.left;
            let mute = active && (same || change.allowed.is_none() && !told);
            self.active = active;
            // An application that does not say has an ordinary field.
            self.allowed = active;
            self.terminal = false;
            self.surrounding = false;
            self.selecting = false;
            self.last_key = None;
            self.activated = active.then(Instant::now);
            self.refreshing = false;
            self.skip_refresh = false;
            self.waiting = None;
            self.probe = None;
            self.secret = false;
            self.looked = None;
            self.unsure = false;
            self.sure = false;
            self.opted_in = false;
            self.telling = false;
            self.silent = false;
            self.veiled = false;
            self.space = false;
            self.gtk = None;
            self.past = std::mem::take(&mut self.told);
            self.first = None;
            self.behind = false;
            self.editor.focus();
            self.aside.clear();
            self.blind = None;
            self.seen = None;
            self.pace = Pace {
                chatty: mute,
                replies: mute,
                ..Pace::default()
            };
            self.prompted = false;
            self.typed = None;
            self.patience = Patience::default();
            // Nothing would come of asking a mute field.
            self.probed = if mute { 2 } else { 0 };
            self.ignored = None;
            self.strikes = 0;
            if self.composer.take().is_some() {
                self.wrote.clear();
                self.moved = None;
            }
            self.late = false;
            self.stale = false;
            self.strayed = false;
            self.steady = false;
            self.direct = false;
            self.repeat = None;
            self.outrun = false;
            self.missing = false;
            self.doubt = false;
            self.lost = None;
            self.flying = Some(String::new());
            self.ended = None;
            if self.again && change.text.is_some() {
                // This answers any question about the text.
                self.last_key = Some(Instant::now());
            }
        }
        if let Some(allowed) = change.allowed {
            self.allowed = allowed;
            self.terminal = change.terminal;
            self.pace.frames = change.terminal;
        }
        if self.pace.chatty {
            if let Some((text, at, _)) = change.text.take() {
                self.overhear(text, at);
            } else if let Some(first) = &mut self.first {
                if std::mem::take(&mut first.due) {
                    first.bare = first.bare.saturating_add(1);
                    first.check = Instant::now();
                }
            }
        }
        if let Some((text, ..)) = change.text.as_ref().filter(|(s, ..)| !s.is_empty()) {
            self.secret = masked(text);
        }
        let asked = self.refreshing || self.waiting.is_some() && self.asked > 0;
        if asked
            && self.keeps_quiet
            && self.surrounding
            && change.activation.is_none()
            && change.text.is_none()
        {
            // Chromium leaves out a text that is empty. wlroots repeats the
            // one before then, but Smithay passes that on as it is.
            change.text = Some(<_>::default());
        }
        self.pace.reply(Instant::now());
        let edited = self.waiting.is_some() && self.length != usize::MAX && self.asked >= 2;
        if let (Some((text, at)), Some(told)) = (&self.whole, &mut change.text) {
            if edited && told.0 == *text && told.1 == told.2 {
                (told.1, told.2) = (*at, *at);
            }
        }
        let halfway =
            self.waiting.is_some() && change.text.is_some() && change.text == self.halfway;
        let listen = self.active && self.allowed;
        let news = change.text.is_some() && change.text != self.seen;
        // It is slow, but works through the keys that went ahead.
        let behind = self.outrun
            && change
                .text
                .as_ref()
                .is_some_and(|(text, at, anchor)| self.editor.echoes(text, *at, *anchor));
        if change.text.is_some() {
            if self.steady && news && !behind {
                // Not busy, whatever the text is.
                let soon = Instant::now() + Duration::from_millis(100);
                self.waiting = self.waiting.map(|t| t.min(soon));
            }
            if news {
                self.moving = Some(Instant::now());
            }
            if news && self.composer.is_some() && self.gone_on(&change.text) {
                self.moved = None;
            }
            self.seen.clone_from(&change.text);
            self.stale = false;
            self.strayed = false;
        }
        if !listen || self.disabled || self.secret {
            self.editor.reset();
            self.refreshing = false;
            self.waiting = None;
            self.probe = None;
            if !listen || self.secret {
                self.aside.clear();
            } else if let Some((text, cursor, anchor)) = change.text.map(plain) {
                self.surrounding = true;
                self.aside.hear(&text, cursor, anchor);
            }
        } else if !self.surrounding && change.text.is_none() {
            // Chromium may acknowledge a commit with only content_type
            // and done. Use that new serial for the next conversion.
            if self.probe.is_none() {
                self.waiting = None;
                self.refreshing = false;
            }
        } else if let Some((text, cursor, anchor)) = change.text.map(plain) {
            if self.probe.take().is_some() {
                self.waiting = None;
            }
            self.surrounding = true;
            if let Some(lost) = &mut self.lost {
                if news {
                    lost.news = Instant::now();
                }
                let single = cursor == anchor;
                if news && single {
                    self.follow(&text, cursor);
                }
                let Some(lost) = &mut self.lost else {
                    return listen;
                };
                let left = text.get(..cursor as usize).unwrap_or_default();
                lost.found = single && lost.matches(left);
                // Or it did something else with the keys, and is done.
                let idle = lost.news.elapsed() >= SLOWEST;
                if !lost.found && !idle {
                    return listen;
                }
                self.length = usize::MAX;
                self.waiting = None;
                self.refreshing = false;
                self.outdated = false;
                self.last_key = Some(Instant::now());
                if !lost.found {
                    self.lost = None;
                    self.flying = Some(String::new());
                    self.editor.reset();
                    self.editor.sync(&text, cursor, anchor);
                }
                return listen;
            }
            let left = text.get(..cursor as usize).unwrap_or_default();
            let ended = self.ended.as_ref().is_some_and(|old| {
                !left.is_empty() && (old.starts_with(left) || left.ends_with(old.as_str()))
            });
            if ended && self.refreshing {
                self.last_key = Some(Instant::now());
                self.refreshing = false;
                self.waiting = None;
                self.editor.reset();
                return listen;
            }
            if self.outdated && self.seen == self.old {
                if self.refreshing {
                    self.last_key = Some(Instant::now());
                    self.refreshing = false;
                    self.waiting = None;
                } else if self.length != usize::MAX && self.even() {
                    self.waiting = None;
                }
                return listen;
            }
            let typed = self.flying.as_deref().filter(|_| cursor == anchor);
            // An old text can end like that by chance.
            let emptied = news && typed.is_some_and(|typed| emptied(left, typed));
            if self.waiting.is_some() && emptied {
                // Whoever caused that, the last letter is there.
                self.typed = None;
                self.waiting = None;
                self.editor.reset();
            }
            if self.missing && !news && self.asked >= 2 {
                // A slow page may only be behind, and shows one after another.
                let quiet = self.patience.limit(ASK_MOST, SLOWEST / 2) * 2;
                let last = self.typed.max(self.moving);
                if self.typed.is_some() && last.is_some_and(|t| t.elapsed() >= quiet) {
                    self.typed = None;
                    self.waiting = None;
                    self.editor.reset();
                }
            }
            let confirmed = self.waiting.is_some() && self.editor.confirmed(&text, cursor, anchor);
            if self.waiting.is_some()
                && !self.refreshing
                && (halfway || !change.external || behind)
                && !confirmed
            {
                // Replacement may echo the deletion before the insertion.
                if self.even() {
                    self.waiting = None;
                    self.outdated = true;
                    self.flying = Some(String::new());
                } else if news && behind {
                    let soon = Instant::now() + EXTRA * 3;
                    self.waiting = self.waiting.map(|t| t.max(soon));
                }
                return listen;
            }
            let recent = |t: Instant| Instant::now() < t + SLOWEST / 2;
            if self.waiting.is_some_and(recent)
                && !self.refreshing
                && news
                && cursor == anchor
                && !confirmed
                && self.follow(&text, cursor)
            {
                let soon = Instant::now() + EXTRA * 3;
                self.waiting = self.waiting.map(|t| t.max(soon));
                self.outrun = true;
                self.missing = true;
                self.outdated = false;
                return listen;
            }
            // An edit is reported by applications that say nothing about a
            // key. Only a key tells whether this one has to be asked.
            let plain_key = self.length == usize::MAX && !self.refreshing;
            let sent = if plain_key { self.typed } else { self.edited };
            if self.waiting.is_some() && sent.is_some_and(|t| t.elapsed() < EXTRA) {
                self.late = false;
            }
            if let Some(typed) = self.typed.take().filter(|_| plain_key) {
                // Firefox marks what it reports by itself.
                self.prompted = self.asked > 0 && !change.external;
                // A page that empties its field later does not answer the key.
                if !self.prompted && confirmed {
                    self.patience.answered(typed.elapsed());
                }
            }
            self.steady |= self.waiting.is_some() && !self.refreshing;
            if self.waiting.is_some() && self.length != usize::MAX {
                self.strikes = 0;
            }
            if self.asked > 0 {
                // It does answer, even if it was too busy at first.
                self.skip_refresh = false;
            }
            self.waiting = None;
            // Time spent waiting for a confirmed edit is not a typing
            // pause. A fresh matching report already answers the caret
            // query that the next queued key would otherwise send.
            if self.refreshing || (news && confirmed) {
                self.last_key = Some(Instant::now());
                self.refreshing = false;
            }
            self.outdated = false;
            self.outrun = false;
            self.missing = false;
            self.flying = Some(String::new());
            if self.blind.is_some() {
                self.aside.hear(&text, cursor, anchor);
            }
            self.editor.sync(&text, cursor, anchor);
        }
        listen
    }
}

/// The first letter in a field that may hide its text. It is passed on as it
/// is, and the keys after it wait until the service has seen it.
struct First {
    typed: char,
    /// What it becomes if the field is an ordinary one.
    text: String,
    shown: bool,
    /// The application answered, whatever it said.
    heard: bool,
    /// The word it was put into, as told by the application.
    around: Option<(String, String)>,
    /// To press it once more.
    key: (u32, u32),
    /// The accessibility service does not know the field.
    unlisted: bool,
    /// How often it was asked, and how often before it told that word.
    questions: u32,
    told_at: u32,
    /// The answer to the latest question is still due.
    due: bool,
    /// How many were answered without its text, which wlroots withholds if
    /// the application was late with it.
    bare: u8,
    check: Instant,
    until: Instant,
}

enum Event {
    Key(u32, u32, u32),
    Modifiers(u32, u32, u32, u32),
}

const TERMINAL: u32 = 13;
const BACKSPACE: u32 = 14;
const LEFT: u32 = 105;
const DELETE: u32 = 111;
/// So many edits in a row may stay unconfirmed.
const STRIKES: u8 = 3;
/// A terminal has drawn a picture after that, if the computer is not slow.
const FRAME: Duration = Duration::from_millis(25);
/// GTK that answers one key several times is done with it after that.
const QUIET: Duration = Duration::from_millis(20);
const REPLY_LIMIT: Duration = Duration::from_millis(600);
/// After this long the caret may have moved without a report.
const PAUSE: Duration = Duration::from_millis(120);
/// An application that takes this long may still be busy with older keys.
const SLOW: Duration = Duration::from_millis(30);
/// Several times there and back with the caret, as some of the answers may
/// be to what was typed before.
const BARE: u8 = 6;
/// Nobody types on for so long without an answer.
const SLOWEST: Duration = Duration::from_millis(1000);
const HOLD: Duration = Duration::from_millis(600);
const AGAIN: Duration = Duration::from_millis(40);
/// A compositor that takes longer to answer was busy, perhaps with a picture.
const BUSY: Duration = Duration::from_millis(20);
/// What an application gets to answer after that, and how often.
const EXTRA: Duration = Duration::from_millis(100);
const EXTRAS: u8 = 6;
/// How long the next field after Tab may take to announce itself. One for a
/// password does not in some applications, and then the keys are passed on.
const CROSSING: Duration = Duration::from_millis(80);
/// Nobody is in the middle of a word after that.
const CALM: Duration = Duration::from_millis(150);
/// When to ask for the text after a key, if another one waits for it.
const ASK_LEAST: Duration = Duration::from_millis(3);
const ASK_MOST: Duration = Duration::from_millis(25);

/// Editable web pages use no-break spaces at the ends of the text.
fn plain((text, cursor, anchor): (String, u32, u32)) -> (String, u32, u32) {
    let at = |i: u32| {
        let left = text.get(..i as usize).unwrap_or_default();
        i - left.matches('\u{a0}').count() as u32
    };
    let (cursor, anchor) = (at(cursor), at(anchor));
    (text.replace('\u{a0}', " "), cursor, anchor)
}

/// Keys and committed text reach an application through two queues, and many
/// handle the text first. Where the application does not report its text,
/// its replies still tell when it has caught up with the keys.
#[derive(Default)]
struct Pace {
    owed: u32,
    /// The compositor has passed on the last key.
    arrived: bool,
    /// Committed texts, which are answered too.
    texts: u32,
    sent: Option<Instant>,
    heard: Option<Instant>,
    /// The last reply to a text. It may cover the keys sent meanwhile.
    shared: Option<Instant>,
    replies: bool,
    /// It answers one key several times, so counting tells nothing.
    chatty: bool,
    /// The first key since its last answer, and how long one took lately.
    first: Option<Instant>,
    slowest: Duration,
    /// A terminal answers once per frame, and foot drops text that crosses
    /// its answer on the way. So wait for more than one frame.
    frames: bool,
    /// About the longest that such an answer took lately.
    lag: Duration,
    /// How long the compositor lately stood still at a time.
    stall: Duration,
}
impl Pace {
    /// The compositor has passed on the last key by now.
    fn arrive(&mut self, now: Instant) {
        self.arrived = true;
        let heard = self.heard.max(self.shared);
        // Unless there was an answer since then, that was only now.
        let known = |sent| now - sent < BUSY || self.frames && heard > Some(sent);
        self.sent = self.sent.map(|t| if known(t) { t } else { now });
    }
    /// The compositor took so long to read something.
    fn stalled(&mut self, time: Duration) {
        self.stall = if time < BUSY {
            self.stall / 2
        } else {
            time.max(self.stall * 3 / 4).min(REPLY_LIMIT)
        };
    }
    fn send(&mut self) {
        self.owed += 1;
        self.arrived = false;
        let now = Instant::now();
        self.sent = Some(now);
        self.first.get_or_insert(now);
    }
    fn reply(&mut self, now: Instant) {
        if let Some(sent) = self.sent.filter(|_| self.owed > 0) {
            let lag = now.saturating_duration_since(sent);
            self.lag = lag.max(self.lag * 3 / 4).min(FRAME * 10);
        }
        if self.chatty {
            let lag = self.first.take().map_or(Duration::ZERO, |t| now - t);
            self.slowest = lag.max(self.slowest * 7 / 8).min(REPLY_LIMIT / 2);
            self.heard = Some(now);
            return;
        }
        if self.texts > 0 {
            self.texts -= 1;
            self.shared = Some(now);
            return;
        }
        self.replies |= self.owed > 0;
        self.owed = self.owed.saturating_sub(1);
        self.heard = Some(now);
    }
    /// Until when text has to wait, unless there is a reply before.
    fn until(&self) -> Option<Instant> {
        if self.chatty {
            let sent = self.sent?;
            let silent = if self.replies { REPLY_LIMIT } else { BUSY };
            let heard = self.heard.filter(|t| *t > sent);
            // That may have been for an earlier key, if it is slow.
            let quiet = QUIET + self.slowest * 3 / 2;
            return Some(heard.map_or(sent + silent, |t| t + quiet));
        }
        // A frame from before a compositor stall can cross the last
        // forwarded key. Even when the reply counter reaches zero, wait
        // for the terminal to catch up before sending a replacement.
        let sent = self
            .sent
            .filter(|_| self.owed > 0 || self.frames && self.stall >= BUSY)?;
        // A terminal can acknowledge the preceding commit and several
        // keys in one frame. Allow the first frame to arrive too, even
        // before we have learned that the application sends replies.
        if self.frames {
            let frame = self.heard.max(self.shared).filter(|t| *t > sent);
            return Some(match frame {
                // It passes on the last key, and then what the terminal
                // says to it, each only after it stood still.
                Some(t) => t + self.lag.max(FRAME).max(self.stall * 2),
                // A frozen compositor can take several cycles to
                // forward the key and return the terminal's first frame.
                // A commit crossing that frame is silently discarded by
                // foot. Keep a bounded grace period only during a stall.
                None if self.stall >= BUSY => sent + Duration::from_secs(4),
                None => sent + REPLY_LIMIT,
            });
        }
        Some(match self.heard.filter(|heard| *heard > sent) {
            // One reply for several keys: this was probably the last.
            Some(heard) => heard + Duration::from_millis(15),
            None if self.replies && self.shared.is_some_and(|t| t > sent) => {
                sent + Duration::from_millis(60)
            }
            None if self.replies => sent + REPLY_LIMIT,
            // It says nothing at all, like Chromium.
            None => sent + Duration::from_millis(20),
        })
    }
    /// The same, but giving up on the replies after that.
    fn busy(&mut self, now: Instant) -> Option<Instant> {
        let (sent, until) = (self.sent?, self.until()?);
        if now < until {
            return Some(until);
        }
        let answered = self.heard.max(self.shared).is_some_and(|t| t > sent);
        self.replies &= answered;
        // A silent terminal should not pay the full timeout on every edit.
        // The next content_type report restores frame pacing.
        self.frames &= answered;
        self.owed = 0;
        self.sent = None;
        self.texts = 0;
        None
    }
}

/// An edit that the compositor may not have taken. wlroots drops a commit
/// made for an older state, which happens when the application reports
/// anything (often just where its caret is drawn) at the same moment.
struct Flight {
    bytes: u32,
    after: u32,
    text: CString,
    /// The word being composed, once the field is written that way.
    preedit: Option<CString>,
    before: Option<(String, u32, u32)>,
    /// Not sent before the application has handled earlier keys.
    held: bool,
    /// Pending until the compositor has read the commit.
    sync: Obj,
    sent: Instant,
    /// The state changed before that.
    raced: bool,
    /// The application told its text after that.
    heard: bool,
    /// How often it was asked to.
    asked: u8,
    tries: u8,
    /// A key for the application, to follow the edit.
    key: Option<(u32, u32)>,
    /// The key that became this text, if nothing else was changed.
    source: Option<(u32, u32)>,
}

struct Client {
    flight: Option<Flight>,
    /// Pending until the compositor has read everything up to here. The
    /// silence of an application means nothing before that.
    pulse: Obj,
    pulsed: Instant,
    /// When the compositor was last asked and answered at once.
    awake: Option<Instant>,
    /// How often the current key was given more time.
    extras: u8,
    /// When Tab was passed on. The keys after it belong to the next field.
    tabbed: Option<Instant>,
    /// The old field is gone after Tab, and until then the next one may
    /// still announce itself. The keys wait for it with the grab held.
    crossing: Option<Instant>,
    /// The keys go on as they are until then, unless more of them come. The
    /// field has nothing for NBoard, but a grab that ends between two quick
    /// keys can swap them.
    ending: Option<Instant>,
    /// Whether this compositor drops outdated commits, once known. wlroots
    /// does. Hyprland ignores the serial, and Smithay leaves the decision to
    /// the application, which should take the text.
    strict: Option<bool>,
    reader: Option<Reader>,
    seat_name: Option<u32>,
    seat: Obj,
    display: Obj,
    manager: Obj,
    vk_manager: Obj,
    method: Obj,
    grab: Obj,
    /// The grab given back last, until the compositor has read that. It may
    /// have sent more keys by then, which nobody else gets.
    past_grab: Obj,
    parting: Obj,
    virtual_kb: Obj,
    layout: Layout,
    field: Field,
    queue: VecDeque<Event>,
    eaten: std::collections::HashSet<u32>,
    held: std::collections::HashSet<u32>,
    error: Option<&'static str>,
}

unsafe fn bind(reg: Obj, id: u32, kind: &'static Interface) -> Obj {
    wl_proxy_marshal_constructor_versioned(
        reg,
        0,
        kind,
        1,
        id,
        kind.name,
        1u32,
        null_mut::<c_void>(),
    )
}
unsafe extern "C" fn seat_event(_: Obj, _: Obj, _: u32, _: *const Message, _: *const Arg) -> i32 {
    0
}
unsafe extern "C" fn registry(
    data: Obj,
    reg: Obj,
    event: u32,
    _: *const Message,
    a: *const Arg,
) -> i32 {
    let c = &mut *data.cast::<Client>();
    let id = (*a).u;
    if event != 0 {
        if c.seat_name == Some(id) {
            c.error = Some("Wayland seat removed");
        }
        return 0;
    }
    let name = CStr::from_ptr((*a.add(1)).text);
    if name == CStr::from_ptr(IM_MANAGER.name) && c.manager.is_null() {
        c.manager = bind(reg, id, &IM_MANAGER);
    } else if name == CStr::from_ptr(VK_MANAGER.name) && c.vk_manager.is_null() {
        c.vk_manager = bind(reg, id, &VK_MANAGER);
    } else if name == CStr::from_ptr(wl_seat_interface.name) && c.seat.is_null() {
        c.seat_name = Some(id);
        c.seat = bind(reg, id, &wl_seat_interface);
        return listen(c.seat, data, seat_event);
    }
    0
}

fn strict(var: impl Fn(&str) -> String) -> Option<bool> {
    let set = |names: &[&str]| names.iter().any(|name| !var(name).is_empty());
    if set(&["SWAYSOCK", "LABWC_PID"]) {
        return Some(true);
    }
    let desktop = var("XDG_CURRENT_DESKTOP");
    let known = set(&["HYPRLAND_INSTANCE_SIGNATURE", "NIRI_SOCKET"]);
    (known || desktop.split(':').any(|name| name == "COSMIC")).then_some(false)
}

impl Client {
    fn new() -> Self {
        Self {
            flight: None,
            pulse: null_mut(),
            pulsed: Instant::now(),
            tabbed: None,
            crossing: None,
            ending: None,
            awake: None,
            extras: 0,
            // Without reported text there is no way to find out later.
            strict: strict(|name| std::env::var(name).unwrap_or_default()),
            reader: None,
            seat_name: None,
            seat: null_mut(),
            display: null_mut(),
            manager: null_mut(),
            vk_manager: null_mut(),
            method: null_mut(),
            grab: null_mut(),
            past_grab: null_mut(),
            parting: null_mut(),
            virtual_kb: null_mut(),
            layout: Layout::default(),
            field: Field {
                disabled: !nboard::settings::starts_vietnamese(""),
                keeps_quiet: strict(|name| std::env::var(name).unwrap_or_default()) == Some(false),
                ..Field::default()
            },
            queue: VecDeque::new(),
            eaten: Default::default(),
            held: Default::default(),
            error: None,
        }
    }
    unsafe fn edit(&mut self, bytes: u32, text: CString) {
        self.start(bytes, 0, text, None);
    }
    unsafe fn start(&mut self, bytes: u32, after: u32, text: CString, preedit: Option<CString>) {
        self.land();
        self.flight = Some(Flight {
            bytes,
            after,
            text,
            preedit,
            before: self.field.seen.clone(),
            held: true,
            sync: null_mut(),
            sent: Instant::now(),
            raced: false,
            heard: false,
            asked: 0,
            tries: 0,
            key: None,
            source: None,
        });
        self.try_launch();
    }
    /// Show the word being composed, and write what is finished.
    unsafe fn compose(&mut self, step: Step) {
        let text = CString::new(step.commit).unwrap_or_default();
        self.field.waiting = None;
        self.field.ask = None;
        self.start(0, 0, text, CString::new(step.show).ok());
    }
    unsafe fn try_launch(&mut self) {
        let now = Instant::now();
        let over = self.field.pace.until().is_some_and(|t| now >= t);
        if !self.field.surrounding && !self.field.pace.arrived {
            // Ask at once: an answer after the wait would start it anew.
            if self.pulse.is_null() {
                self.ping();
            }
            if over {
                return;
            }
        }
        if over && self.field.pace.frames && !self.pulse.is_null() {
            // Whether the compositor stands still is not known yet.
            return;
        }
        if self.field.surrounding || self.field.pace.busy(now).is_none() {
            self.launch();
        }
    }
    unsafe fn launch(&mut self) {
        let data = std::ptr::addr_of_mut!(*self).cast();
        let Some(f) = &mut self.flight else { return };
        if f.bytes != 0 || f.after != 0 {
            let (bytes, after) = self.field.units(f.bytes, f.after);
            wl_proxy_marshal(self.method, 2, bytes, after);
        }
        if !f.text.as_bytes().is_empty() {
            wl_proxy_marshal(self.method, 0, f.text.as_ptr());
        }
        if let Some(word) = &f.preedit {
            let end = word.as_bytes().len() as i32;
            wl_proxy_marshal(self.method, 1, word.as_ptr(), end, end);
        }
        wl_proxy_marshal(self.method, 3, self.field.serial);
        f.held = false;
        f.raced = false;
        f.heard = false;
        f.asked = 0;
        f.tries += 1;
        f.sent = Instant::now();
        f.sync = wl_proxy_marshal_constructor_versioned(
            self.display,
            0,
            &wl_callback_interface,
            1,
            null_mut::<c_void>(),
        );
        if listen(f.sync, data, synced) < 0 {
            self.flight = None;
        }
    }
    /// Stop following the edit.
    unsafe fn land(&mut self) {
        if let Some(f) = self.flight.take() {
            if !f.sync.is_null() {
                wl_proxy_destroy(f.sync);
            }
        }
    }
    /// The field is gone before a letter got there, like the "ư" of a "w" that
    /// was typed right after Tab. The next field gets the key.
    unsafe fn take_back(&mut self) {
        let waiting = self.flight.as_ref().filter(|f| f.held);
        let Some((time, code)) = waiting.and_then(|f| f.source) else {
            return;
        };
        if !self.eaten.remove(&code) {
            self.queue.push_front(Event::Key(time, code, 0));
        }
        self.queue.push_front(Event::Key(time, code, 1));
    }
    /// The edit is settled, one way or the other.
    unsafe fn settle(&mut self) {
        let key = self.flight.as_mut().and_then(|f| f.key.take());
        self.land();
        if let Some((time, code)) = key {
            self.forward(time, code, 1);
        }
    }
    /// The compositor has read the edit.
    unsafe fn arrived(&mut self) {
        let Some(f) = &mut self.flight else { return };
        wl_proxy_destroy(f.sync);
        f.sync = null_mut();
        let sent = f.sent;
        self.answered(sent);
        let Some(f) = &mut self.flight else { return };
        match (f.raced, self.strict) {
            (true, Some(true)) if f.after != 0 && f.before != self.field.seen => {
                // The serial and the target changed. A retry could now
                // erase a different vowel or a new selection.
                self.land();
                self.field.editor.reset();
                self.field.waiting = None;
                self.field.ask = None;
                if let Some((text, cursor, anchor)) = self.field.seen.clone().map(plain) {
                    self.field.editor.sync(&text, cursor, anchor);
                }
            }
            (true, Some(true)) if f.tries < 50 => {
                self.launch();
                if self.field.surrounding {
                    self.field.waiting = Some(Instant::now() + Duration::from_millis(300));
                    self.field.ask = Some(Instant::now() + Duration::from_millis(12));
                }
            }
            (true, None) if f.before.is_some() && self.field.waiting.is_some() => {
                // Find out once: does the text change or not?
                self.field.doubt = true;
                self.field.waiting = Some(Instant::now() + Duration::from_millis(300));
            }
            _ => {
                self.field.pace.texts += 1;
                self.settle();
            }
        }
    }
    unsafe fn ping(&mut self) {
        let data = std::ptr::addr_of_mut!(*self).cast();
        self.pulsed = Instant::now();
        self.pulse = wl_proxy_marshal_constructor_versioned(
            self.display,
            0,
            &wl_callback_interface,
            1,
            null_mut::<c_void>(),
        );
        if listen(self.pulse, data, pulsed) < 0 {
            self.error = Some("Cannot follow the Wayland compositor");
        }
    }
    /// The compositor has read what was sent at that time. If it was busy
    /// until now, the application could not answer.
    fn answered(&mut self, sent: Instant) {
        let now = Instant::now();
        let pace = &mut self.field.pace;
        pace.stalled(now - sent);
        if !pace.arrived && pace.sent.is_some_and(|t| t <= sent) {
            pace.arrive(now);
        }
        if now - sent < BUSY {
            self.awake = Some(sent);
        } else if self.extras < EXTRAS {
            self.extras += 1;
            if let Some(until) = &mut self.field.waiting {
                *until = (*until).max(now + EXTRA);
            }
        }
    }
    /// Only committed text has to wait for the keys before it. A key that is
    /// passed on stays behind them anyway.
    fn ahead(&self) -> bool {
        let f = &self.field;
        let Some(&Event::Key(_, code, down)) = self.queue.front() else {
            return false;
        };
        let Some((sym, flags)) = self.layout.key(code) else {
            return false;
        };
        let key = Key::from_sym(sym, flags);
        if down == 0
            || (0xffe1..=0xffee).contains(&sym)
            || !matches!(key, Key::Char(_))
            || f.length != usize::MAX
            || !f.surrounding
            || f.disabled
            || f.refreshing
            || f.selecting
            || f.stale
            || f.lost.is_some()
            || f.composer.is_some()
            || f.probe.is_some()
            || f.last_key.map_or(true, |t| t.elapsed() >= PAUSE / 2)
        {
            return false;
        }
        let mut editor = f.editor.clone();
        if editor.vim_command(key) {
            return false;
        }
        let action = editor.press(key);
        action.forward && action.count == 0 && action.text.is_empty()
    }
    /// Another field has the focus. The keys that still wait were meant for
    /// the old one, unless they followed Tab. Then they are for the next one,
    /// which often announces itself a moment after the old one is gone.
    unsafe fn leave(&mut self, listening: bool) {
        let now = Instant::now();
        let tabbed = self.tabbed.take().filter(|t| now - *t < SLOWEST);
        let followed = tabbed.is_some();
        if listening && !self.queue.is_empty() {
            // It can still turn out to be a field for a password: Chromium
            // announces it as an ordinary one first.
            self.tabbed = tabbed;
        }
        if self.field.again && listening {
            self.crossing = None;
        } else if !(followed || self.crossing.is_some()) || self.virtual_kb.is_null() {
            self.crossing = None;
            self.queue.clear();
        } else if listening {
            self.crossing = None;
        } else if self.field.active {
            // The next field is one for a password: all of it goes there.
            self.arrive();
        } else if self.crossing.is_none() {
            self.crossing = Some(now + CROSSING);
        }
    }
    /// No other field announced itself: pass the keys on as they are, as they
    /// would be without NBoard. A password misses none that way.
    unsafe fn arrive(&mut self) {
        self.crossing = None;
        self.pass();
        self.tabbed = None;
        self.ending = Some(Instant::now() + CALM);
    }
    unsafe fn pass(&mut self) {
        while let Some(event) = self.queue.pop_front() {
            match event {
                Event::Key(time, code, 0) if self.held.contains(&code) => {
                    self.forward(time, code, 0);
                }
                Event::Key(_, _, 0) => {}
                Event::Key(time, code, down) => {
                    self.forward(time, code, down);
                    if self.ending.is_some() {
                        self.ending = Some(Instant::now() + CALM);
                    }
                }
                Event::Modifiers(d, l, k, g) => {
                    self.layout.modifiers(d, l, k, g);
                    wl_proxy_marshal(self.virtual_kb, 2, d, l, k, g);
                }
            }
        }
    }
    /// Pass on that keys came up. An application repeats a key by itself if
    /// it only hears of that after the wait for something else.
    unsafe fn let_go(&mut self) {
        let mut i = 0;
        while let Some(event) = self.queue.get(i) {
            if let Event::Key(time, code, 0) = *event {
                let key = self.layout.key(code);
                let plain = key.is_some_and(|(sym, _)| !(0xffe1..=0xffee).contains(&sym));
                if plain && self.held.contains(&code) {
                    self.queue.remove(i);
                    self.forward(time, code, 0);
                    continue;
                }
            }
            i += 1;
        }
    }
    /// The time for an answer is over. Does that count?
    unsafe fn late(&mut self) -> bool {
        if self.awake.is_some_and(|t| t.elapsed() < BUSY) || self.extras >= EXTRAS {
            return true;
        }
        if self.pulse.is_null() {
            self.ping();
        }
        false
    }
    /// A key waits for the last edit: ask for the text, less and less often.
    unsafe fn inquire(&mut self) {
        let now = Instant::now();
        if self.pulse.is_null()
            && self.field.surrounding
            && self.field.ask.is_some_and(|t| now >= t)
        {
            self.field.asked += 1;
            self.field.ask = Some(now + Duration::from_millis(6 << self.field.asked.min(5)));
            // It has its text ready, but sends it with a move of the caret.
            let late = self.field.asked > 1 && self.field.surrounding;
            let space = late && self.field.gtk() == Some((3, 24, 33));
            self.nudge(space);
            self.ping();
        }
    }
    /// Until when the next key, if it is text, waits for the caret.
    fn held_back(&self) -> Option<Instant> {
        let now = Instant::now();
        let until = if self.field.unidentified() && self.field.looked.is_none() {
            // Wait for an initial Ctrl+A or cursor move before reading the field.
            self.field.pace.until()
        } else {
            self.field.moved.filter(|_| self.field.surrounding)
        }
        .filter(|t| now < *t)?;
        let Some(Event::Key(_, code, 1)) = self.queue.front() else {
            return None;
        };
        let (sym, flags) = self.layout.key(*code)?;
        let text =
            !(0xffe1..=0xffee).contains(&sym) && matches!(Key::from_sym(sym, flags), Key::Char(_));
        (text && !self.field.disabled).then_some(until)
    }
    /// Whether the next event is a key that has to wait for `convert`.
    /// A shortcut must not: Ctrl would never come up behind it.
    fn early(&self) -> bool {
        let Some(Event::Key(_, code, 1)) = self.queue.front() else {
            return false;
        };
        let key = self.layout.key(*code);
        self.field.blind.is_some()
            && key.is_some_and(|(sym, flags)| flags & !1 == 0 && !(0xffe1..=0xffee).contains(&sym))
    }
    /// How long the next key may have to wait.
    fn deadline(&mut self) -> Option<Instant> {
        if self.crossing.is_some() || self.ending.is_some() {
            return self.crossing.or(self.ending);
        }
        let next = self.next_step();
        let held = self.field.repeat.filter(|_| self.flight.is_none());
        let next = match (next, held.map(|(.., at)| at)) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let first = self.field.first.as_ref().map(|f| f.check);
        let blind = match (first, self.field.blind) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        match (next, blind.filter(|_| self.flight.is_none())) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
    fn next_step(&mut self) -> Option<Instant> {
        if self.flight.is_none() && self.field.waiting.is_none() {
            if let Some(until) = self.held_back() {
                let asks = self.field.composer.is_some() && self.pulse.is_null();
                let ask = self.field.ask.filter(|_| asks);
                return Some(ask.map_or(until, |t| t.min(until)));
            }
        }
        if self.flight.as_ref().is_some_and(|f| f.held) {
            let now = Instant::now();
            let until = self.field.pace.until().unwrap_or(now);
            return (now < until || self.pulse.is_null()).then_some(until);
        }
        let reading = self.flight.as_ref().is_some_and(|f| !f.sync.is_null());
        let waiting = self.field.waiting.filter(|_| !reading)?;
        if self.queue.is_empty() && self.flight.is_none() || !self.pulse.is_null() {
            return None;
        }
        // Only a field that reports its text is asked. For another one, a time
        // left from the field before would keep this loop spinning.
        let asks = self.flight.is_none() && self.field.surrounding;
        let ask = self.field.ask.filter(|_| asks);
        Some(ask.map_or(waiting, |t| t.min(waiting)))
    }
    unsafe fn release(&mut self) {
        self.ending = None;
        self.land();
        if !self.grab.is_null() {
            self.part();
            wl_proxy_marshal(self.grab, 0);
            self.past_grab = std::mem::replace(&mut self.grab, null_mut());
            let data = std::ptr::addr_of_mut!(*self).cast();
            self.parting = wl_proxy_marshal_constructor_versioned(
                self.display,
                0,
                &wl_callback_interface,
                1,
                null_mut::<c_void>(),
            );
            if listen(self.parting, data, parted) < 0 {
                self.part();
            }
        }
        self.eaten.clear();
        self.queue.clear();
        // Removing and recreating the virtual device can trigger a new
        // wl_keyboard.leave/enter pair on Sway, making Chromium reactivate
        // its text input in a loop. Keep the idle output device only.
        // A pressed key must not remain down while another widget has focus.
        // Removing the device can also take a key back that it just sent.
        if !self.virtual_kb.is_null() {
            for code in std::mem::take(&mut self.held) {
                wl_proxy_marshal(self.virtual_kb, 1, 0u32, code, 0u32);
            }
        }
        self.layout.modifiers(0, 0, 0, 0);
    }
    /// Nothing more comes from the grab before.
    unsafe fn part(&mut self) {
        for proxy in [&mut self.past_grab, &mut self.parting] {
            let proxy = std::mem::replace(proxy, null_mut());
            if !proxy.is_null() {
                wl_proxy_destroy(proxy);
            }
        }
    }
    /// The compositor sent this key before it knew that the grab was over. It
    /// hears of the end itself, so do not leave the key down.
    unsafe fn belated(&mut self, time: u32, code: u32, down: u32) {
        if !self.grab.is_null() {
            self.queue.push_back(Event::Key(time, code, down));
        } else if down != 0 && !self.virtual_kb.is_null() {
            wl_proxy_marshal(self.virtual_kb, 1, time, code, 1u32);
            wl_proxy_marshal(self.virtual_kb, 1, time, code, 0u32);
        }
    }
    unsafe fn drop_keyboard(&mut self) {
        self.held.clear();
        if !self.virtual_kb.is_null() {
            wl_proxy_marshal(self.virtual_kb, 3);
            wl_proxy_destroy(self.virtual_kb);
            self.virtual_kb = null_mut();
        }
    }

    unsafe fn forward(&mut self, time: u32, code: u32, down: u32) {
        if down == 0 {
            self.held.remove(&code);
        } else {
            self.held.insert(code);
            let key = self.layout.key(code);
            if key.is_some_and(is_tab) {
                self.tabbed = Some(Instant::now());
            }
            // Nothing answers Shift alone.
            let modifier = key.is_some_and(|(sym, _)| (0xffe1..=0xffee).contains(&sym));
            if !self.field.surrounding && !modifier {
                self.field.pace.send();
            }
        }
        wl_proxy_marshal(self.virtual_kb, 1, time, code, down);
    }

    /// Convert the words typed while Vietnamese was off, from memory. Ctrl
    /// must be up again, or Backspace would delete whole words.
    unsafe fn convert(&mut self) {
        let now = Instant::now();
        if self.flight.is_some() || self.field.blind.is_none() {
            return;
        }
        if self.field.aside.news() {
            if let Some(action) = self.field.aside.finish(&mut self.field.editor) {
                self.field.blind = None;
                self.field.before.clear();
                let bytes = self.field.bytes(&action);
                match CString::new(action.text) {
                    Ok(text) => {
                        self.field.waiting = Some(now + Duration::from_millis(100));
                        self.edit(bytes as u32, text);
                    }
                    Err(_) => self.field.editor.reset(),
                }
                return;
            }
        }
        if !self.field.blind.is_some_and(|t| now >= t) {
            return;
        }
        if self
            .layout
            .key(57)
            .is_some_and(|(_, flags)| flags & !1 != 0)
        {
            self.field.blind = Some(now + Duration::from_millis(10));
            return;
        }
        self.field.blind = None;
        let action = self.field.aside.trust(&mut self.field.editor);
        self.field.editor.reset();
        let Some(action) = action else { return };
        let erase = if self.field.terminal {
            "\x7f".repeat(action.count)
        } else {
            for i in 0..action.count * 2 {
                let down = u32::from(i % 2 == 0);
                wl_proxy_marshal(self.virtual_kb, 1, 0u32, 14u32, down);
                if down == 1 {
                    self.field.pace.send();
                }
            }
            String::new()
        };
        if let Ok(text) = CString::new(erase + &action.text) {
            self.edit(0, text);
        }
    }
    /// A held key that was sent as text does not repeat by itself.
    unsafe fn hold(&mut self) {
        let now = Instant::now();
        let Some((code, c, at)) = self.field.repeat.filter(|_| self.flight.is_none()) else {
            return;
        };
        if now < at || !self.queue.is_empty() {
            return;
        }
        self.field.repeat = Some((code, c, now + AGAIN));
        if c == '\x7f' {
            self.field.editor.press(Key::Backspace);
        } else {
            // Not a word any more.
            self.field.editor.reset();
        }
        if let Ok(text) = CString::new(c.to_string()) {
            self.edit(0, text);
        }
    }
    unsafe fn drain(&mut self) {
        if let Some(until) = self.crossing {
            if Instant::now() >= until || self.queue.len() >= 512 {
                self.arrive();
            }
            return;
        }
        if let Some(until) = self.ending {
            self.pass();
            let now = Instant::now();
            if now >= until && self.held.is_empty() {
                self.release();
            } else if now >= until {
                self.ending = Some(now + CALM);
            }
            return;
        }
        self.let_go();
        self.convert();
        self.hold();
        if self.flight.as_ref().is_some_and(|f| f.held) {
            self.try_launch();
        }
        if let Some(f) = &self.flight {
            if f.held || !f.sync.is_null() {
                return;
            }
            // Still finding out whether the edit was dropped.
            let before = f.before.clone().filter(|_| f.heard);
            if let Some(until) = self.field.waiting {
                if Instant::now() < until || !self.late() {
                    return;
                }
            }
            // Never twice on a mere suspicion: that would delete other text.
            if before.is_some() && self.field.seen == before && self.field.waiting.is_some() {
                self.strict = Some(true);
                self.field.doubt = false;
                self.launch();
                self.field.ask = Some(Instant::now() + Duration::from_millis(12));
                self.field.waiting = Some(Instant::now() + Duration::from_millis(100));
                return;
            }
            // No word from the application yet. An edit given up here is lost.
            if let Some(f) = &mut self.flight {
                let unsure = f.raced && f.before.is_some() && !f.heard;
                if unsure && f.asked < 4 && self.field.waiting.is_some() {
                    f.asked += 1;
                    self.field.ask = Some(Instant::now());
                    self.field.waiting = Some(Instant::now() + Duration::from_millis(100));
                    self.inquire();
                    return;
                }
            }
            self.field.doubt = false;
            self.settle();
        }
        let found = self.field.lost.as_ref().is_some_and(|lost| lost.found);
        if found && self.field.waiting.is_none() {
            if let Some(action) = self.field.heal() {
                if let Ok(text) = CString::new(action.text.as_str()) {
                    let field = &mut self.field;
                    field.expect(action.count, action.bytes, &action.text);
                    self.edit(action.bytes as u32, text);
                    return;
                }
            }
            if let Some((text, cursor, anchor)) = self.field.seen.clone().map(plain) {
                self.field.editor.sync(&text, cursor, anchor);
                self.field.flying = Some(String::new());
            }
        }
        if self.finding_out() {
            return;
        }
        while !self.queue.is_empty() && self.error.is_none() {
            let ahead = self.field.waiting.is_some() && self.ahead();
            self.field.outrun |= ahead;
            if let Some(deadline) = self.field.waiting.filter(|_| !ahead) {
                if self.queue.len() < 512 {
                    if Instant::now() < deadline {
                        self.inquire();
                        return;
                    }
                    if !self.late() {
                        return;
                    }
                }
                let silent = self.field.surrounding && self.field.asked == 0;
                if silent && !self.field.refreshing && !self.field.selecting {
                    // Chromium reports a key only with the text after it.
                    self.field.prompted = true;
                    let now = Instant::now();
                    self.field.ask = Some(now);
                    let ms = if self.field.steady { 600 } else { 100 };
                    self.field.waiting = Some(now + Duration::from_millis(ms));
                    self.inquire();
                    return;
                }
                // Do not replace text relative to an unconfirmed caret.
                if self.field.probe.take().is_some() {
                    // Resume this key once even if its entire wait exceeded
                    // the pause threshold. Never retry it in a loop.
                    self.field.last_key = Some(Instant::now());
                }
                if self.field.refreshing {
                    self.field.skip_refresh = self.field.surrounding;
                    self.field.refreshing = false;
                } else if self.field.surrounding {
                    self.field.missed();
                }
                self.field.waiting = None;
            }
            if self.held_back().is_some() {
                if self.field.composer.is_some() {
                    self.inquire();
                }
                return;
            }
            if self.early() || self.finding_out() {
                return;
            }
            match self.queue.pop_front() {
                Some(Event::Key(time, code, down)) => {
                    self.extras = 0;
                    self.dispatch_key(time, code, down);
                    self.let_go();
                    if self.flight.is_some() {
                        return;
                    }
                }
                Some(Event::Modifiers(d, l, k, g)) => {
                    self.layout.modifiers(d, l, k, g);
                    if !self.virtual_kb.is_null() {
                        wl_proxy_marshal(self.virtual_kb, 2, d, l, k, g);
                    }
                }
                None => return,
            }
        }
    }

    fn chromium(&self) -> bool {
        self.reader.as_ref().is_some_and(|r| r.chromium)
    }
    /// Ask the accessibility service about a field that says nothing itself.
    fn look(&mut self) -> Option<u64> {
        let f = &mut self.field;
        let mute = f.pace.chatty && !f.terminal && !f.direct;
        // What is on its way there would be missing in the answer.
        if mute && f.pace.busy(Instant::now()).is_some() {
            return None;
        }
        self.reader
            .as_mut()
            .filter(|r| mute || r.chromium)?
            .request(mute)
    }

    /// Ask the application for its text. Firefox answers when nothing is
    /// written. GTK keeps its answer until the caret moves, so a space that is
    /// not part of the text moves it for a moment.
    unsafe fn nudge(&mut self, space: bool) {
        self.field.space = space;
        if space {
            wl_proxy_marshal(self.method, 1, name!(" "), 1i32, 1i32);
        } else {
            wl_proxy_marshal(self.method, 0, name!(""));
        }
        wl_proxy_marshal(self.method, 3, self.field.serial);
    }
    /// Whether the keys have to wait for what the first letter tells.
    unsafe fn finding_out(&mut self) -> bool {
        let now = Instant::now();
        let telling = self.field.telling;
        let alone = self.reader.is_none();
        if let Some(first) = self.field.first.as_mut().filter(|_| telling) {
            // Its text would have come with the last of these.
            if first.bare >= BARE && !first.heard && (alone || first.unlisted) {
                first.until = now;
                if let Some(pid) = self.field.pid {
                    super::sway::redirect(pid);
                }
            }
        }
        let first = self.field.first.as_ref();
        if self.field.space && !first.is_some_and(|f| !f.shown && now < f.until) {
            self.nudge(false);
        }
        let Some(first) = &self.field.first else {
            return false;
        };
        if first.shown {
            let Some(first) = self.field.first.take() else {
                return false;
            };
            if let Some((left, right)) = first.around {
                self.field.behind = true;
                self.field.editor.refresh_word(&left, &right);
                let key = Key::Char(first.typed);
                let (action, after) = self.field.editor.press_delete_client(key);
                let plain = action.forward && action.bytes == 0 && action.text.is_empty();
                if !(plain && after == 0) && self.erases(BACKSPACE) {
                    // It belongs to that word. Take it back and start over.
                    self.field.editor.refresh_word(&left, &right);
                    let (time, code) = first.key;
                    self.forward(time, code, 0);
                    self.erase(time, BACKSPACE, 1);
                    self.queue.push_front(Event::Key(time, code, 1));
                }
                return false;
            }
            let text = CString::new(first.text).unwrap_or_default();
            if !text.as_bytes().is_empty() && self.erases(BACKSPACE) {
                self.erase(0, BACKSPACE, 1);
                self.start(0, 0, text, None);
            }
            return self.flight.is_some();
        }
        if now >= first.until {
            // A password would have been hidden in the answer by now. Some
            // pages empty their field as soon as they have the letter.
            if self.field.telling && first.heard {
                self.field.settle();
                if let Some(first) = &mut self.field.first {
                    first.shown = true;
                }
                return self.finding_out();
            }
            self.field.silent = self.field.telling;
            self.field.telling = false;
            self.field.first = None;
            self.field.unsure = false;
            self.field.editor.reset();
            return false;
        }
        if now >= first.check {
            // Enough. The service is not asked while an answer is due.
            let nudge = self.field.telling && first.bare < BARE;
            if nudge {
                self.nudge(!self.field.space);
            }
            // A new question also replaces one without an answer.
            let id = self.look();
            self.field.probe = id;
            if id.is_some() {
                self.field.looked = id;
            }
            // Its reply to the letter ends the wait sooner than known here.
            let wait = if id.is_some() { PAUSE / 2 } else { AGAIN / 8 };
            // The next question is due with the answer, or if there is none.
            let wait = if nudge { AGAIN } else { wait };
            if let Some(first) = &mut self.field.first {
                first.due = nudge;
                first.questions += u32::from(nudge);
                first.check = now + wait;
            }
        }
        true
    }
    /// A client that omits surrounding_text may ignore deletions in bytes.
    /// Only use the physical keys if this layout really has them there.
    fn erases(&self, code: u32) -> bool {
        let sym = if code == DELETE { 0xffff } else { 0xff08 };
        self.layout
            .key(code)
            .is_some_and(|(found, flags)| found == sym && flags <= 1)
    }
    unsafe fn erase(&mut self, time: u32, code: u32, count: usize) {
        for _ in 0..count {
            wl_proxy_marshal(self.virtual_kb, 1, time, code, 1u32);
            wl_proxy_marshal(self.virtual_kb, 1, time, code, 0u32);
            self.field.pace.send();
        }
    }

    unsafe fn dispatch_key(&mut self, time: u32, code: u32, down: u32) {
        let vk = self.virtual_kb;
        if vk.is_null() {
            self.error = Some("No active Wayland keyboard map");
            return;
        }
        if self
            .field
            .repeat
            .is_some_and(|(held, ..)| down != 0 || held == code)
        {
            self.field.repeat = None;
        }
        if down == 0 {
            if !self.eaten.remove(&code) {
                self.forward(time, code, down);
            }
            return;
        }
        if let Some((sym, flags)) = self.layout.key(code) {
            if sym == 32 && flags == 5 && !self.field.secret && self.field.unidentified() {
                self.field.opted_in = true;
                self.field.editor.reset();
                self.eaten.insert(code);
                return;
            }
            if nboard::is_toggle(sym, flags) {
                self.field.disabled = !self.field.disabled;
                self.eaten.insert(code);
                if let Some(composer) = self.field.composer.as_mut().filter(|c| !c.idle()) {
                    let step = Step {
                        commit: composer.take(),
                        show: String::new(),
                        consumed: true,
                    };
                    self.field.editor.reset();
                    self.compose(step);
                    return;
                }
                let field = &mut self.field;
                field.editor.reset();
                field.blind = None;
                if field.disabled {
                    field.aside.clear();
                } else if let Some(action) = field.aside.finish(&mut field.editor) {
                    field.before.clear();
                    let bytes = field.bytes(&action);
                    if let Ok(text) = CString::new(action.text) {
                        field.waiting = Some(Instant::now() + Duration::from_millis(100));
                        self.edit(bytes as u32, text);
                    } else {
                        field.editor.reset();
                    }
                } else if field.aside.asks() {
                    // Chromium does not report its text while NBoard is off.
                    field.blind = Some(Instant::now() + field.aside.patience(true));
                    if field.surrounding {
                        wl_proxy_marshal(self.method, 0, name!(""));
                        wl_proxy_marshal(self.method, 3, self.field.serial);
                    }
                }
                return;
            }
            if self.field.secret {
                self.forward(time, code, down);
                return;
            }
            if self.field.disabled
                && !self.field.unidentified()
                && !(0xffe1..=0xffee).contains(&sym)
            {
                self.field.aside.key(Key::from_sym(sym, flags));
            }
            if !self.field.disabled && !(0xffe1..=0xffee).contains(&sym) {
                self.field.blind = None;
                let key = Key::from_sym(sym, flags);
                if self.field.editor.vim_command(key) {
                    self.forward(time, code, down);
                    return;
                }
                self.field.downgrade(key);
                if let Some(composer) = &mut self.field.composer {
                    let idle = composer.idle();
                    let step = composer.key(key);
                    self.field.write(&step.commit);
                    if !step.consumed {
                        // Firefox drops Return if the next word begins before
                        // the page has seen that key.
                        let usual = self.field.patience.usual().unwrap_or_default();
                        let now = Instant::now();
                        let limit = if key == Key::Break {
                            self.field.write("\n");
                            (usual * 4).clamp(EXTRA, SLOWEST / 2)
                        } else {
                            EXTRA / 2
                        };
                        self.field.moved = Some(now + limit);
                        self.field.asked = 0;
                        self.field.ask = Some(now + SLOW);
                    }
                    if step.consumed {
                        self.eaten.insert(code);
                    } else if idle {
                        self.forward(time, code, down);
                        return;
                    }
                    let key = (!step.consumed).then_some((time, code));
                    self.compose(step);
                    if let Some(f) = &mut self.flight {
                        f.key = key;
                    }
                    return;
                }
                // Chromium reports its text on some starts and keeps quiet on
                // others until it is asked. Without a report every correction
                // would take physical Backspaces, which are slow and flicker.
                if !self.field.surrounding
                    && !self.field.terminal
                    && !self.field.direct
                    && !self.chromium()
                    && matches!(key, Key::Char(_))
                    && self.field.ask_text()
                {
                    self.queue.push_front(Event::Key(time, code, down));
                    self.field.refreshing = true;
                    self.field.waiting = Some(Instant::now() + Duration::from_millis(35));
                    // What it answers does not tell that it answers keys.
                    self.field.pace.texts += 1;
                    wl_proxy_marshal(self.method, 0, name!(""));
                    wl_proxy_marshal(self.method, 3, self.field.serial);
                    return;
                }
                let initial_delete = key == Key::Backspace && self.field.last_key.is_none();
                // A new browser activation can precede the corresponding ATK
                // caret by several frames. Query after those updates, not while
                // an older prefix could cause us to delete the wrong letters.
                if initial_delete && self.chromium() && !self.field.surrounding {
                    if let Some(at) = self.field.activated.take() {
                        let until = at + Duration::from_millis(75);
                        if Instant::now() < until {
                            self.queue.push_front(Event::Key(time, code, down));
                            self.field.waiting = Some(until);
                            return;
                        }
                    }
                }
                let last = self.field.last_key.replace(Instant::now());
                let paused = last.map_or(true, |t| t.elapsed() >= PAUSE);
                let rested = last.map_or(true, |t| t.elapsed() >= SLOWEST);
                if rested {
                    // It had the time to catch up.
                    self.field.late = false;
                    if self.field.lost.take().is_some() {
                        self.field.editor.reset();
                    }
                }
                if (paused || self.field.unidentified() && self.field.looked.is_none())
                    && !self.field.surrounding
                    && (!self.field.selecting || self.field.unidentified())
                    && matches!(key, Key::Char(_) | Key::Backspace)
                {
                    if let Some(id) = self.look() {
                        self.queue.push_front(Event::Key(time, code, down));
                        self.field.probe = Some(id);
                        let first = self.field.looked.replace(id).is_none();
                        // The answer usually takes a few milliseconds. The first
                        // one can come late while a browser starts, and what
                        // could be a password is worth a longer wait.
                        let ms = match (first, self.field.pace.chatty) {
                            (true, true) => 300,
                            (true, false) => 150,
                            _ => 60,
                        };
                        self.field.waiting = Some(Instant::now() + Duration::from_millis(ms));
                        return;
                    }
                }
                let letter = matches!(key, Key::Char(_));
                if self.field.unidentified() && letter && !self.field.silent {
                    let (pid, gtk) = super::sway::program();
                    self.field.pid = pid;
                    if gtk {
                        self.field.unsure = true;
                        self.field.telling = true;
                    } else {
                        // It is none of those that keep it to themselves.
                        self.field.settle();
                    }
                }
                if self.field.unidentified() {
                    self.field.editor.reset();
                    self.forward(time, code, down);
                    return;
                }
                if (paused || self.field.stale)
                    && self.field.surrounding
                    && !self.field.selecting
                    && !self.field.skip_refresh
                    && matches!(key, Key::Char(_))
                {
                    // Some GTK clients publish a cursor after key events
                    // but not after clicks. An empty commit asks for fresh
                    // context. Even a plain consonant may move a tone
                    // or complete a horn pair in the old word.
                    self.queue.push_front(Event::Key(time, code, down));
                    self.field.refreshing = true;
                    self.field.waiting = Some(Instant::now() + Duration::from_millis(35));
                    wl_proxy_marshal(self.method, 0, name!(""));
                    wl_proxy_marshal(self.method, 3, self.field.serial);
                    return;
                }
                if self.field.surrounding
                    && matches!(key, Key::Char(_))
                    && std::mem::take(&mut self.field.strayed)
                {
                    // It does not tell where the caret went.
                    self.field.editor.reset();
                }
                // GTK 3 can announce both ends of a selection as two
                // collapsed cursors. Preserve the intent of Ctrl+A and
                // Shift+navigation until the next non-modifier key.
                if self.field.selecting {
                    self.field.editor.press(Key::Select);
                }
                self.field.selecting = key == Key::Select;
                let moves = !matches!(key, Key::Char(_) | Key::Backspace);
                self.field.stale |= moves;
                self.field.strayed |= moves && key != Key::Break;
                let left = self.field.editor.left();
                self.field.ended = (key == Key::Break).then(|| left.to_owned());
                self.field.moved = moves.then(|| Instant::now() + Duration::from_millis(50));
                let usual = self.field.patience.usual().unwrap_or_default();
                let slow = self.field.lost.is_some() || usual >= SLOW;
                if is_tab((sym, flags)) && slow && self.field.surrounding {
                    let old = self.field.seen.as_ref();
                    let old = old.and_then(|(s, at, _)| s.get(..*at as usize));
                    let old = old.unwrap_or_default().to_owned();
                    self.field.lost = Some(Lost::new("", Some(old)));
                    self.field.editor.reset();
                    self.forward(time, code, down);
                    return;
                }
                match (key, &mut self.field.flying) {
                    (Key::Char(c), Some(flying)) => flying.push(c),
                    (Key::Char(_) | Key::Backspace, _) => self.field.flying = None,
                    _ => self.field.flying = Some(String::new()),
                }
                match (&mut self.field.lost, key) {
                    (Some(lost), Key::Char(c)) => lost.have.push(c),
                    (Some(lost), Key::Backspace) => drop(lost.have.pop()),
                    (lost, _) => {
                        if lost.take().is_some() {
                            self.field.editor.reset();
                        }
                    }
                }
                if let Some(lost) = &mut self.field.lost {
                    lost.found = false;
                    let now = Instant::now();
                    // Ever longer, or a report always lacks the latest key.
                    let typed = lost.have.chars().count().min(5) as u32;
                    let least = Duration::from_millis(100) * typed.max(1);
                    self.field.editor.press(key);
                    self.field.length = usize::MAX;
                    self.field.asked = 0;
                    self.field.ask = Some(now + ASK_LEAST);
                    let wait = (usual * 3).max(least).min(SLOWEST / 2);
                    self.field.waiting = Some(now + wait);
                    self.forward(time, code, down);
                    return;
                }
                let left = self.field.editor.left();
                let from = left.char_indices().rev().nth(31).map_or(0, |(i, _)| i);
                self.field.before = left[from..].to_owned();
                let deletes = self.erases(BACKSPACE) && self.erases(DELETE);
                let field = &mut self.field;
                let report = field.seen.as_ref().filter(|_| {
                    field.surrounding
                        && !field.terminal
                        && !field.stale
                        && !field.outdated
                        && !field.outrun
                        && field.waiting.is_none()
                });
                // Bytes after the caret, or characters for the Delete key.
                let (mut action, mut after) = if field.surrounding {
                    let (action, right) = field.editor.press_reported(key, report);
                    (action, right.len())
                } else if field.behind && deletes {
                    field.editor.press_delete_client(key)
                } else {
                    (field.editor.press_backspace_client(key), 0)
                };
                let plain =
                    action.forward && action.bytes == 0 && after == 0 && action.text.is_empty();
                if let (true, Key::Char(typed)) = (field.unsure, key) {
                    let now = Instant::now();
                    field.first = Some(First {
                        typed,
                        text: action.text,
                        shown: false,
                        heard: false,
                        around: None,
                        key: (time, code),
                        unlisted: false,
                        questions: 0,
                        told_at: 0,
                        due: false,
                        bare: 0,
                        check: now,
                        until: now + REPLY_LIMIT,
                    });
                    self.forward(time, code, down);
                    return;
                }
                if self.field.direct && plain {
                    let letter = match key {
                        Key::Char(c) => Some(c),
                        Key::Backspace => Some('\x7f'),
                        _ => None,
                    };
                    if let Some(c) = letter {
                        action.text.push(c);
                        action.forward = false;
                        self.field.repeat = Some((code, c, Instant::now() + HOLD));
                    }
                }
                if self.field.surrounding && action.bytes != 0 {
                    action.bytes = self.field.bytes(&action);
                }
                // GTK can process input-method commits before physical
                // key events. Serialize both streams against its echoes.
                self.field.ask = None;
                self.field.asked = 0;
                self.field.length = usize::MAX;
                self.field.halfway = None;
                self.field.whole = None;
                if self.field.surrounding && matches!(key, Key::Char(_) | Key::Backspace) {
                    let now = Instant::now();
                    // Once it has to be asked, the time does not start anew.
                    let slow = self.field.steady && self.field.prompted;
                    let ms = Duration::from_millis(if slow { 600 } else { 100 });
                    let usual = self.field.patience.usual().unwrap_or_default();
                    self.field.waiting = Some(now + ms.max((usual * 3).min(SLOWEST)));
                    self.field.typed = Some(now);
                    let ask = if self.field.prompted {
                        ASK_LEAST
                    } else {
                        self.field.patience.limit(ASK_LEAST * 2, ASK_MOST)
                    };
                    self.field.ask = Some(now + ask);
                    if action.bytes != 0 || after != 0 {
                        self.field
                            .expect_range(action.count, action.bytes, after, &action.text);
                    }
                }
                if action.bytes != 0 || after != 0 || !action.text.is_empty() {
                    let Ok(mut text) = CString::new(action.text) else {
                        self.field.editor.reset();
                        self.forward(time, code, down);
                        return;
                    };
                    let mut bytes = action.bytes as u32;
                    if self.field.terminal && !self.field.surrounding {
                        // A terminal hands the text to its program as it is.
                        let erase = "\x7f".repeat(action.count).into_bytes();
                        let all = [erase.as_slice(), text.as_bytes()].concat();
                        text = CString::new(all).unwrap_or_default();
                        bytes = 0;
                    } else if !self.field.surrounding {
                        bytes = 0;
                        if action.count != 0 && !self.erases(BACKSPACE) {
                            self.field.editor.reset();
                            self.forward(time, code, down);
                            return;
                        }
                        // Backspace may peel off just one mark. Move to the
                        // start and Delete whole clusters in that case.
                        let steps = self
                            .field
                            .before
                            .len()
                            .checked_sub(action.bytes)
                            .and_then(|start| self.field.before.get(start..))
                            .and_then(nboard::vietnamese_steps);
                        if self.field.behind && steps != Some(action.count) {
                            let Some(steps) = steps
                                .filter(|_| deletes && self.layout.key(LEFT) == Some((0xff51, 0)))
                            else {
                                self.field.editor.reset();
                                self.forward(time, code, down);
                                return;
                            };
                            self.erase(time, LEFT, steps);
                            after += steps;
                        } else {
                            self.erase(time, BACKSPACE, action.count);
                        }
                        self.erase(time, DELETE, after);
                        after = 0;
                    }
                    self.start(bytes, after as u32, text, None);
                    if let Some(f) = self.flight.as_mut().filter(|f| f.held) {
                        let alone = action.count == 0 && f.after == 0 && !action.forward;
                        f.source = alone.then_some((time, code));
                    }
                    if action.forward {
                        if let Some(f) = &mut self.flight {
                            f.key = Some((time, code));
                            return;
                        }
                    }
                    if !self.field.surrounding && !action.forward && !self.field.direct {
                        self.field.waiting = Some(Instant::now() + Duration::from_millis(35));
                    }
                }
                if !action.forward {
                    self.eaten.insert(code);
                    return;
                }
            }
        }
        self.forward(time, code, down);
    }
}

unsafe extern "C" fn synced(data: Obj, sync: Obj, _: u32, _: *const Message, _: *const Arg) -> i32 {
    let c = &mut *data.cast::<Client>();
    if c.flight.as_ref().is_some_and(|f| f.sync == sync) {
        c.arrived();
        c.drain();
    }
    0
}

unsafe extern "C" fn pulsed(data: Obj, sync: Obj, _: u32, _: *const Message, _: *const Arg) -> i32 {
    let c = &mut *data.cast::<Client>();
    wl_proxy_destroy(sync);
    c.pulse = null_mut();
    c.answered(c.pulsed);
    c.drain();
    0
}

unsafe extern "C" fn parted(data: Obj, _: Obj, _: u32, _: *const Message, _: *const Arg) -> i32 {
    (*data.cast::<Client>()).part();
    0
}

unsafe extern "C" fn method(
    data: Obj,
    im: Obj,
    event: u32,
    _: *const Message,
    a: *const Arg,
) -> i32 {
    let c = &mut *data.cast::<Client>();
    let next = &mut c.field.pending;
    match event {
        0 | 1 => {
            *next = Update {
                activation: Some(event == 0),
                left: event == 1 || next.left,
                ..Update::default()
            }
        }
        2 => {
            let bytes = CStr::from_ptr((*a).text).to_bytes();
            if bytes.len() <= 4000 && next.allowed != Some(false) {
                next.text = std::str::from_utf8(bytes)
                    .ok()
                    .map(|s| (s.to_owned(), (*a.add(1)).u, (*a.add(2)).u));
            }
        }
        3 => next.external = (*a).u != 0,
        4 => {
            next.terminal = (*a.add(1)).u == TERMINAL;
            let purpose = if next.terminal { 0 } else { (*a.add(1)).u };
            next.allowed = Some(allowed((*a).u, purpose));
        }
        5 => {
            let refocused = next.activation.is_some();
            if refocused && c.field.active && !c.field.pending.left {
                // It is the same field.
                c.settle();
            } else if refocused {
                c.take_back();
                c.land();
            }
            if let Some(f) = &mut c.flight {
                f.raced |= !f.sync.is_null();
                f.heard |= f.sync.is_null() && c.field.pending.text.is_some();
            }
            let listening = c.field.done();
            let held = c.flight.as_ref().is_some_and(|f| f.held);
            if held && c.field.pace.frames && c.field.pace.owed > 0 && c.pulse.is_null() {
                c.ping();
            }
            if refocused {
                c.leave(listening);
            }
            if listening {
                c.ending = None;
            }
            if refocused && listening && !c.field.terminal && super::sway::in_terminal() {
                c.field.terminal = true;
                c.field.pace.frames = true;
                c.field.direct = true;
            }
            let seen = &c.field.seen;
            let sent = |f: &Flight| !f.held && f.sync.is_null() && f.before != *seen;
            if c.field.waiting.is_none() && c.flight.as_ref().is_some_and(sent) {
                // Applied although the state had changed.
                c.strict = Some(false);
                c.settle();
            }
            if !listening {
                if c.crossing.is_none() && c.ending.is_none() {
                    c.release();
                }
            } else if c.grab.is_null() {
                if c.field.pace.chatty && c.reader.is_none() {
                    c.reader = Reader::open(None).ok();
                }
                c.grab =
                    wl_proxy_marshal_constructor_versioned(im, 5, &GRAB, 1, null_mut::<c_void>());
                return listen(c.grab, data, keyboard);
            }
        }
        6 => {
            c.release();
            c.error = Some("Wayland input method unavailable on this seat");
        }
        _ => {}
    }
    0
}

unsafe extern "C" fn keyboard(
    data: Obj,
    kb: Obj,
    event: u32,
    _: *const Message,
    a: *const Arg,
) -> i32 {
    let c = &mut *data.cast::<Client>();
    let u = |i| (*a.add(i)).u;
    if event == 0 {
        let fd = (*a.add(1)).fd;
        if fd < 0 {
            return -1;
        }
        let file = File::from_raw_fd(fd);
        if kb != c.grab {
            return 0;
        }
        let Some(changed) = c.layout.load(&file, u(0), u(2)) else {
            c.error = Some("Unsupported Wayland keyboard map");
            return 0;
        };
        let fresh = c.virtual_kb.is_null();
        if fresh {
            c.virtual_kb = wl_proxy_marshal_constructor_versioned(
                c.vk_manager,
                0,
                &VK,
                1,
                c.seat,
                null_mut::<c_void>(),
            );
            if c.virtual_kb.is_null() {
                return -1;
            }
        }
        if fresh || changed {
            wl_proxy_marshal(c.virtual_kb, 0, u(0), file.as_raw_fd(), u(2));
        }
    } else if kb == c.past_grab && c.error.is_none() {
        if event == 1 {
            c.belated(u(1), u(2), u(3));
        } else if event == 2 && c.grab.is_null() && !c.virtual_kb.is_null() {
            wl_proxy_marshal(c.virtual_kb, 2, u(1), u(2), u(3), u(4));
        }
    } else if kb == c.grab && c.error.is_none() {
        match event {
            1 => c.queue.push_back(Event::Key(u(1), u(2), u(3))),
            2 => c.queue.push_back(Event::Modifiers(u(1), u(2), u(3), u(4))),
            _ => {}
        }
        c.drain();
    }
    0
}

/// Held as long as this process serves the display. niri takes the keyboard
/// from the first input method when a second one, which it refused, leaves.
fn sole(runtime: &str, display: &str) -> io::Result<UnixListener> {
    let name = format!("nboard-wayland {runtime} {display}");
    let address = SocketAddr::from_abstract_name(name)?;
    let end = Instant::now() + Duration::from_millis(500);
    loop {
        match UnixListener::bind_addr(&address) {
            // The one before may still be on its way out.
            Err(e) if e.kind() == io::ErrorKind::AddrInUse && Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) if e.kind() == io::ErrorKind::AddrInUse => {
                return Err(io::Error::other(
                    "Wayland input method unavailable: NBoard serves this display already",
                ));
            }
            result => return result,
        }
    }
}

pub(super) unsafe fn run(display: Obj, app: Option<Vec<std::ffi::OsString>>) -> io::Result<()> {
    let var = |name| std::env::var(name).unwrap_or_default();
    let _sole = sole(&var("XDG_RUNTIME_DIR"), &var("WAYLAND_DISPLAY"))?;
    crate::service::start();
    let mut client = Client::new();
    client.display = display;
    // Keep the allocation stable and do not hold Rust references into
    // the state while dispatching callbacks through libwayland.
    let c = std::ptr::addr_of_mut!(client);
    let data = c.cast();
    let reg = wl_proxy_marshal_constructor_versioned(
        display,
        1,
        &wl_registry_interface,
        1,
        null_mut::<c_void>(),
    );
    let result = (|| {
        if listen(reg, data, registry) < 0 || wl_display_roundtrip(display) < 0 {
            return Err(io::Error::other("Cannot query Wayland globals"));
        }
        if (*c).manager.is_null() || (*c).seat.is_null() || (*c).vk_manager.is_null() {
            return Err(io::Error::other(
                "Need input-method-v2, virtual-keyboard-v1 and wl_seat",
            ));
        }
        (*c).method = wl_proxy_marshal_constructor_versioned(
            (*c).manager,
            0,
            &IM,
            1,
            (*c).seat,
            null_mut::<c_void>(),
        );
        if listen((*c).method, data, method) < 0 {
            return Err(io::Error::other("Cannot create Wayland input method"));
        }
        if let Some(args) = app {
            // Check for a conflicting method before launching any application.
            if wl_display_roundtrip(display) < 0 || (*c).error.is_some() {
                return Err(io::Error::other(
                    "Wayland input method unavailable on this seat",
                ));
            }
            (*c).reader = Some(Reader::open(Some(args))?);
        }
        while (*c).error.is_none() {
            (*c).drain();
            let deadline = (*c).deadline();
            let reader = (*c).reader.as_ref().map(Reader::fd);
            if deadline.is_some() || reader.is_some() {
                match readable(display, deadline, reader)? {
                    Ready::Compositor => {}
                    Ready::Timeout => continue,
                    Ready::Browser => {
                        let Some(reader) = (*c).reader.as_mut() else {
                            continue;
                        };
                        match reader.reply() {
                            Reply::Ignore => {}
                            Reply::Closed => break,
                            Reply::Context(answer) => (*c).field.learn(answer),
                        }
                        continue;
                    }
                }
            }
            if wl_display_dispatch(display) < 0 {
                break;
            }
        }
        (*c).error.map_or(Ok(()), |s| Err(io::Error::other(s)))
    })();
    let c = &mut client;
    c.release();
    c.part();
    c.drop_keyboard();
    for proxy in [c.pulse, c.method, c.manager, c.vk_manager, c.seat, reg] {
        if !proxy.is_null() {
            wl_proxy_destroy(proxy);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn activation(text: &str, permitted: bool) -> Update {
        let end = text.len() as u32;
        Update {
            activation: Some(true),
            allowed: Some(permitted),
            text: Some((text.to_owned(), end, end)),
            ..Update::default()
        }
    }

    #[test]
    fn one_display_is_served_once() {
        let runtime = format!("/test/{}", std::process::id());
        let first = sole(&runtime, "wayland-1").unwrap();
        let second = sole(&runtime, "wayland-1").unwrap_err();
        assert!(second.to_string().contains("unavailable"));
        assert!(sole(&runtime, "wayland-2").is_ok());
        drop(first);
        assert!(sole(&runtime, "wayland-1").is_ok());
    }
    #[test]
    fn only_wlroots_drops_outdated_commits() {
        let with = |set: &'static str, value: &'static str| {
            strict(move |name| if name == set { value } else { "" }.into())
        };
        assert_eq!(with("SWAYSOCK", "/run/sway"), Some(true));
        assert_eq!(with("LABWC_PID", "5"), Some(true));
        assert_eq!(with("NIRI_SOCKET", "/run/niri"), Some(false));
        assert_eq!(with("XDG_CURRENT_DESKTOP", "COSMIC"), Some(false));
        assert_eq!(with("XDG_CURRENT_DESKTOP", "river"), None);
    }
    #[test]
    fn privacy_is_applied_before_surrounding_text() {
        let mut field = Field {
            pending: activation("dầu", false),
            ..Field::default()
        };
        assert!(!field.done());
        assert!(field.editor.press(Key::Char('d')).forward);
        field.pending = activation("dầu", true);
        assert!(field.done());
        assert_eq!(field.editor.press(Key::Char('d')).text, "đầu");
        field.waiting = Some(Instant::now());
        field.pending.activation = Some(false);
        assert!(!field.done());
        assert!(field.waiting.is_none());
        field.pending.activation = Some(true);
        // No purpose means an ordinary field, about which nothing is known.
        assert!(field.done());
        assert_eq!(field.serial, 4);
        assert!(field.editor.press(Key::Char('s')).forward);
        // What the next field says counts again.
        field.pending = activation("dầu", false);
        assert!(!field.done());
    }

    #[test]
    fn text_waits_for_the_keys_before_it() {
        let ms = Duration::from_millis;
        let mut pace = Pace::default();
        assert!(pace.busy(Instant::now()).is_none());
        pace.send();
        pace.send();
        let sent = pace.sent.unwrap();
        assert_eq!(pace.busy(sent), Some(sent + ms(20)));
        // One of the two keys is answered.
        pace.reply(sent + ms(5));
        assert_eq!(pace.busy(sent + ms(6)), Some(sent + ms(20)));
        pace.reply(sent + ms(7));
        assert!(pace.busy(sent + ms(7)).is_none());
        // An application that answers may take long to do so.
        pace.send();
        let sent = pace.sent.unwrap();
        pace.heard = None;
        assert_eq!(pace.busy(sent), Some(sent + ms(600)));
        assert!(pace.busy(sent + ms(600)).is_none());
        assert!(!pace.replies);
        // One reply for a text and the key after it.
        pace.replies = true;
        pace.texts = 1;
        pace.send();
        let sent = pace.sent.unwrap();
        pace.reply(sent + ms(1));
        assert_eq!(pace.busy(sent + ms(2)), Some(sent + ms(60)));
        assert!(pace.busy(sent + ms(60)).is_none());
        assert!(pace.replies);
        // One that never answers keys only answers the text.
        pace.replies = false;
        pace.texts = 1;
        pace.send();
        let sent = pace.sent.unwrap();
        pace.reply(sent + ms(1));
        assert_eq!(pace.busy(sent + ms(2)), Some(sent + ms(20)));
    }

    #[test]
    fn a_terminal_frame_can_cover_both_a_commit_and_later_keys() {
        let mut pace = Pace {
            frames: true,
            ..Pace::default()
        };
        pace.send();
        let sent = pace.sent.unwrap();
        let late = sent + Duration::from_millis(400);
        assert_eq!(pace.busy(late), Some(sent + REPLY_LIMIT));
        pace.reply(late);
        assert!(pace.busy(late).is_none());

        let mut pace = Pace {
            frames: true,
            texts: 1,
            ..Pace::default()
        };
        pace.send();
        pace.send();
        let sent = pace.sent.unwrap();
        pace.reply(sent + FRAME);
        assert_eq!(pace.busy(sent + FRAME), Some(sent + FRAME * 2));
        assert!(pace.busy(sent + FRAME * 2).is_none());
    }

    #[test]
    fn text_waits_for_a_terminal_behind_a_compositor_that_stands_still() {
        let ms = Duration::from_millis;
        let mut pace = Pace {
            frames: true,
            texts: 1,
            ..Pace::default()
        };
        pace.send();
        let sent = pace.sent.unwrap();
        pace.reply(sent + ms(2));
        pace.stalled(ms(150));
        assert_eq!(pace.busy(sent + ms(100)), Some(sent + ms(302)));
        pace.stalled(ms(1));
        pace.stalled(ms(1));
        assert_eq!(pace.stall, ms(150) / 4);
    }

    #[test]
    fn a_stalled_terminal_can_answer_after_the_usual_timeout() {
        let ms = Duration::from_millis;
        let mut pace = Pace {
            frames: true,
            ..Pace::default()
        };
        pace.send();
        let sent = pace.sent.unwrap();
        pace.stalled(ms(150));
        pace.arrive(sent + ms(150));
        assert!(pace.busy(sent + ms(1200)).is_some());
        assert!(pace.frames);
        pace.reply(sent + ms(1300));
        assert!(pace.busy(sent + ms(1300)).is_some());
        assert!(pace.busy(sent + ms(1600)).is_none());
    }

    #[test]
    fn a_single_old_frame_does_not_release_a_stalled_terminal_edit() {
        let ms = Duration::from_millis;
        let mut pace = Pace {
            frames: true,
            ..Pace::default()
        };
        pace.send();
        let sent = pace.sent.unwrap();
        pace.reply(sent + ms(1));
        assert_eq!(pace.owed, 0);
        pace.stalled(ms(150));
        pace.arrive(sent + ms(150));
        assert_eq!(pace.busy(sent + ms(150)), Some(sent + ms(301)));
        assert!(pace.busy(sent + ms(301)).is_none());
        assert!(pace.until().is_none());
    }

    #[test]
    fn an_answer_counts_before_it_is_known_that_the_key_arrived() {
        let ms = Duration::from_millis;
        let mut pace = Pace {
            frames: true,
            ..Pace::default()
        };
        pace.send();
        pace.send();
        let sent = pace.sent.unwrap();
        pace.reply(sent + ms(150));
        pace.arrive(sent + ms(151));
        assert_eq!(pace.busy(sent + ms(151)), Some(sent + ms(300)));
        assert!(pace.busy(sent + ms(300)).is_none());
        assert!(pace.frames && pace.replies);
        // Without one the time starts when the key arrived.
        pace.send();
        let sent = pace.sent.unwrap();
        (pace.heard, pace.shared) = (None, None);
        pace.arrive(sent + ms(150));
        assert_eq!(pace.busy(sent), Some(sent + ms(150) + REPLY_LIMIT));
    }

    #[test]
    fn a_silent_terminal_only_pays_for_one_missing_frame() {
        let mut pace = Pace {
            frames: true,
            ..Pace::default()
        };
        pace.send();
        let sent = pace.sent.unwrap();
        assert!(pace.busy(sent + REPLY_LIMIT).is_none());
        pace.send();
        let sent = pace.sent.unwrap();
        assert_eq!(pace.busy(sent), Some(sent + Duration::from_millis(20)));
    }

    #[test]
    fn only_a_confirmed_reply_renews_the_caret_after_a_stall() {
        let mut field = Field {
            pending: activation("d", true),
            ..Field::default()
        };
        assert!(field.done());
        let sent = Instant::now() - PAUSE;
        field.last_key = Some(sent);
        let edit = field.editor.press(Key::Char('d'));
        field.expect(edit.count, edit.bytes, &edit.text);
        field.pending.text = Some(("d".into(), 1, 1));
        assert!(field.done());
        assert_eq!(field.last_key, Some(sent));
        field.pending.text = Some(("đ".into(), 2, 2));
        assert!(field.done());
        let confirmed = field.last_key.unwrap();
        assert!(confirmed > sent);
        field.pending.text = Some(("đ".into(), 0, 0));
        assert!(field.done());
        assert_eq!(field.last_key, Some(confirmed));
    }

    #[test]
    fn half_an_edit_does_not_count_as_a_change() {
        let mut field = Field {
            pending: activation("90 đo", true),
            ..Field::default()
        };
        assert!(field.done());
        let action = field.editor.press(Key::Char('o'));
        assert_eq!((action.bytes, action.text.as_str()), (1, "ô"));
        field.expect(action.count, action.bytes, &action.text);
        let mut report = |text: &str| {
            field.pending = Update {
                text: Some((text.into(), text.len() as u32, text.len() as u32)),
                external: true,
                ..Update::default()
            };
            field.done();
            field.waiting.is_some()
        };
        assert!(report("90 đ"));
        assert!(!report("90 đô"));
        assert_eq!(field.editor.press(Key::Char('j')).text, "ộ");
    }

    #[test]
    fn a_field_of_unknown_kind_answers_each_key_several_times() {
        let mut field = Field {
            pending: Update {
                activation: Some(true),
                ..Update::default()
            },
            ..Field::default()
        };
        assert!(field.done());
        assert!(field.pace.chatty && !field.ask_text());
        let ms = Duration::from_millis;
        let sent = Instant::now() + ms(1);
        let pace = &mut field.pace;
        pace.send();
        (pace.sent, pace.first) = (Some(sent), Some(sent));
        assert_eq!(pace.until(), Some(sent + REPLY_LIMIT));
        // Each answer starts the wait anew, longer where the first was late.
        pace.reply(sent + ms(2));
        assert_eq!(pace.until(), Some(sent + ms(2) + QUIET + ms(3)));
        pace.reply(sent + ms(8));
        assert!(pace.until() > Some(sent + ms(8) + QUIET));
        pace.first = Some(sent);
        pace.reply(sent + ms(40));
        assert_eq!(pace.until(), Some(sent + ms(100) + QUIET));
        // It stays that way when a click announces the field again.
        field.pending = activation("", true);
        assert!(field.done() && field.pace.chatty && !field.surrounding);
        // Others say what kind of field it is.
        field.pending.activation = Some(false);
        assert!(!field.done());
        field.pending = activation("", true);
        assert!(field.done() && !field.pace.chatty && field.surrounding);
    }

    #[test]
    fn hidden_text_is_a_password() {
        let mut field = Field {
            pending: activation("", true),
            ..Field::default()
        };
        assert!(field.done() && !field.secret);
        for (text, secret) in [("●", true), ("●●", true), ("• d", false), ("dầu", false)]
        {
            let end = text.len() as u32;
            field.pending.text = Some((text.into(), end, end));
            assert!(field.done());
            assert_eq!(field.secret, secret, "{text}");
        }
    }

    #[test]
    fn a_time_to_ask_the_last_field_does_not_count_for_the_next() {
        let mut client = Client::new();
        let now = Instant::now();
        let until = now + Duration::from_secs(9);
        client.queue.push_back(Event::Key(0, 30, 1));
        (client.field.waiting, client.field.ask) = (Some(until), Some(now));
        client.field.surrounding = true;
        assert_eq!(client.deadline(), Some(now));
        client.field.surrounding = false;
        assert_eq!(client.deadline(), Some(until));
    }

    #[test]
    fn a_report_on_the_first_letter_tells_as_well() {
        let begin = || {
            let mut field = Field::default();
            let mute = || Update {
                activation: Some(true),
                ..Update::default()
            };
            // The name typed in the field before can still be reported.
            field.pending = mute();
            assert!(field.done());
            field.overhear("ad".into(), 2);
            field.pending = mute();
            assert!(field.done() && field.unidentified());
            (field.unsure, field.telling) = (true, true);
            assert_eq!(field.editor.press(Key::Char('d')).text, "");
            let now = Instant::now();
            field.first = Some(First {
                typed: 'd',
                text: String::new(),
                shown: false,
                heard: false,
                around: None,
                key: (0, 0),
                unlisted: false,
                questions: 0,
                told_at: 0,
                due: false,
                bare: 0,
                check: now,
                until: now,
            });
            let mut hear = move |text: &str| {
                field.pending.text = Some((text.into(), text.len() as u32, text.len() as u32));
                assert!(field.done() && !field.surrounding);
                let first = field.first.as_ref().map(|f| (f.shown, f.heard));
                (first, field.sure, field.secret)
            };
            assert_eq!(hear("ad"), (Some((false, false)), false, false));
            hear
        };
        let mut hear = begin();
        assert_eq!(hear(""), (Some((false, true)), false, false));
        assert_eq!(hear("d"), (Some((true, true)), true, false));
        let mut hear = begin();
        assert_eq!(hear("●"), (None, false, true));
        assert_eq!(hear("●●"), (None, false, true));
        assert_eq!(hear("x"), (None, false, false));
    }

    #[test]
    fn the_first_letter_joins_the_word_around_it() {
        let around = |text: &str, at: u32| {
            let now = Instant::now();
            let mut field = Field {
                telling: true,
                first: Some(First {
                    typed: 'a',
                    text: String::new(),
                    shown: false,
                    heard: false,
                    around: None,
                    key: (0, 0),
                    unlisted: false,
                    questions: 0,
                    told_at: 0,
                    due: false,
                    bare: 0,
                    check: now,
                    until: now,
                }),
                ..Field::default()
            };
            field.overhear(text.into(), at);
            // The same answer once more tells nothing new.
            field.overhear(text.into(), at);
            let sure = field.sure;
            if let Some(first) = &mut field.first {
                first.questions = 1;
            }
            field.overhear(text.into(), at);
            assert!(field.sure);
            field.first.and_then(|f| f.around).filter(|_| !sure)
        };
        let word = |left: &str, right: &str| Some((left.to_owned(), right.to_owned()));
        assert_eq!(around("x daau y", 5), word("da", "u"));
        assert_eq!(around("au", 1), word("", "u"));
        assert_eq!(around("a", 1), None);
        assert_eq!(around("x a y", 3), None);
        assert_eq!(around("daua", 4), word("dau", ""));
    }

    #[test]
    fn silent_fields_need_positive_identification() {
        let mut field = Field::default();
        field.pending.activation = Some(true);
        assert!(field.done() && field.unidentified());
        field.probe = Some(1);
        field.learn(Answer {
            serial: 1,
            ..Answer::default()
        });
        assert!(field.unidentified());
        field.probe = Some(2);
        field.learn(Answer {
            serial: 2,
            word: Some(Default::default()),
            ..Answer::default()
        });
        assert!(!field.unidentified());
        field.opted_in = true;
        field.pending.activation = Some(true);
        assert!(field.done() && field.unidentified());
    }

    #[test]
    fn only_the_latest_question_about_a_field_counts() {
        let answer = |serial, secret, prefix: Option<&str>| Answer {
            serial,
            secret,
            unsure: false,
            word: prefix.map(|left| (left.to_owned(), String::new())),
        };
        let mut field = Field {
            pending: activation("", true),
            ..Field::default()
        };
        assert!(field.done());
        (field.probe, field.looked) = (Some(7), Some(7));
        field.learn(answer(6, true, Some("dầu")));
        assert!(!field.secret && field.probe == Some(7));
        field.learn(answer(7, false, Some("dầu")));
        assert!(field.probe.is_none());
        assert_eq!(field.editor.press(Key::Char('d')).text, "đầu");
        // Late, but about this field.
        field.learn(answer(7, true, None));
        assert!(field.secret);
        field.pending = activation("", true);
        assert!(field.done() && !field.secret);
        field.learn(answer(7, true, None));
        assert!(!field.secret);
    }

    #[test]
    fn the_first_letter_tells_whether_a_field_hides_its_text() {
        let begin = || {
            let mut field = Field {
                pending: activation("", true),
                ..Field::default()
            };
            assert!(field.done());
            (field.probe, field.looked) = (Some(1), Some(1));
            field.learn(empty(1));
            assert!(field.unsure);
            let now = Instant::now();
            assert_eq!(field.editor.press(Key::Char('w')).text, "ư");
            field.first = Some(First {
                typed: 'w',
                text: "ư".into(),
                shown: false,
                heard: false,
                around: None,
                key: (0, 0),
                unlisted: false,
                questions: 0,
                told_at: 0,
                due: false,
                bare: 0,
                check: now,
                until: now,
            });
            (field.probe, field.looked) = (Some(2), Some(2));
            field
        };
        fn empty(serial: u64) -> Answer {
            Answer {
                serial,
                unsure: true,
                word: Some(Default::default()),
                ..Answer::default()
            }
        }
        let word = |left: &str| Answer {
            serial: 2,
            word: Some((left.into(), String::new())),
            ..Answer::default()
        };
        // The letter is not there yet, and then it can be seen.
        let mut field = begin();
        field.learn(empty(2));
        assert!(field.unsure && !field.first.as_ref().unwrap().shown);
        field.probe = Some(2);
        field.learn(word("w"));
        assert!(!field.unsure && field.first.as_ref().unwrap().shown);
        assert_eq!(field.editor.left(), "ư");
        // Emptied later, it is known to show its text.
        field.first = None;
        field.probe = Some(2);
        field.learn(empty(2));
        assert!(!field.unsure);
        // The program made something else of it.
        let mut field = begin();
        field.learn(word("web"));
        assert!(field.first.is_none() && field.editor.left() == "web");
        // It is hidden: what is there stays.
        let mut field = begin();
        field.learn(Answer {
            serial: 2,
            secret: true,
            ..Answer::default()
        });
        assert!(field.secret && field.first.is_none());
    }

    #[test]
    fn old_gtk_counts_characters() {
        for (version, expected) in [
            (None, (3, 2)),
            (Some((3, 24, 35)), (2, 1)),
            (Some((3, 24, 36)), (3, 2)),
            (Some((4, 6, 9)), (2, 1)),
            (Some((4, 10, 0)), (3, 2)),
        ] {
            let mut field = Field {
                seen: Some(("đâuô".into(), 5, 5)),
                gtk: Some(version),
                ..Field::default()
            };
            assert_eq!(field.units(3, 2), expected);
            // Not at a letter of what was reported.
            assert_eq!(field.units(4, 1), (4, 1));
            field.seen = None;
            assert_eq!(field.units(3, 2), (3, 2));
        }
    }

    #[test]
    fn bytes_are_counted_in_the_reported_text() {
        let mut field = Field {
            pending: activation("công ty\u{a0}", true),
            ..Field::default()
        };
        assert!(field.done());
        assert_eq!(field.editor.left(), "công ty ");
        let action = Action {
            bytes: 4,
            count: 4,
            text: String::new(),
            forward: false,
        };
        field.before = " ty ".into();
        assert_eq!(field.bytes(&action), 5);
        // Firefox still shows the letter from before the edit.
        field.seen = Some(("tu".into(), 2, 2));
        field.before = "tư".into();
        let action = Action {
            bytes: 2,
            count: 1,
            text: "ừ".into(),
            forward: false,
        };
        assert_eq!(field.bytes(&action), 2);
        field.outdated = true;
        assert_eq!(field.bytes(&action), 1);
    }

    #[test]
    fn deletion_echo_is_not_the_replacement() {
        let mut field = Field {
            pending: activation("🙂 dầu", true),
            ..Field::default()
        };
        assert!(field.done());
        let edit = field.editor.press(Key::Char('d'));
        assert_eq!((edit.bytes, edit.text.as_str()), (5, "đầu"));
        field.waiting = Some(Instant::now() + Duration::from_millis(100));
        field.pending.text = Some(("🙂 ".into(), 5, 5));
        assert!(field.done());
        assert!(field.waiting.is_some());
        field.pending.text = Some(("🙂 đầu".into(), 11, 11));
        assert!(field.done());
        assert!(field.waiting.is_none());
        assert_eq!(field.editor.press(Key::Char('s')).text, "ấu");
    }

    #[test]
    fn a_silent_application_is_put_right_once_it_has_caught_up() {
        let report = |field: &mut Field, text: &str| {
            field.pending.text = Some((text.into(), text.len() as u32, text.len() as u32));
            assert!(field.done());
            field.lost.as_ref().is_some_and(|lost| lost.found)
        };
        let mut field = Field {
            pending: activation("nói đuo", true),
            ..Field::default()
        };
        assert!(field.done());
        assert_eq!(field.editor.press(Key::Char('w')).text, "ơ");
        field.missed();
        for c in "cj".chars() {
            field.editor.press(Key::Char(c));
            field.lost.as_mut().unwrap().have.push(c);
        }
        // From before the last keys: an edit would hit other letters.
        assert!(!report(&mut field, "nói đuo"));
        assert!(!report(&mut field, "nói đuơc"));
        assert!(report(&mut field, "nói đuơcj"));
        let action = field.heal().unwrap();
        assert_eq!(
            (action.count, action.bytes, action.text.as_str()),
            (4, 5, "ược")
        );
        // The next edit takes long as well: "ơ" is as long as the "o" that
        // the application still shows, and that does not mean it is done.
        field.editor.press(Key::Char(' '));
        report(&mut field, "nói được o");
        assert_eq!(field.editor.press(Key::Char('w')).text, "ơ");
        field.expect(1, 1, "ơ");
        field.asked = 3;
        field.edited = Some(Instant::now() - Duration::from_millis(250));
        report(&mut field, "nói được o");
        assert!(field.waiting.is_some());
        report(&mut field, "nói được ơ");
        assert!(field.waiting.is_none());
    }

    #[test]
    fn a_text_from_before_the_letters_does_not_undo_them() {
        let report = |field: &mut Field, text: &str| {
            field.pending.text = Some((text.into(), text.len() as u32, text.len() as u32));
            assert!(field.done());
        };
        let typed = |field: &mut Field, c| {
            field.editor.press(Key::Char(c));
            field.flying.as_mut().unwrap().push(c);
            field.length = usize::MAX;
            field.waiting = Some(Instant::now() + Duration::from_millis(100));
        };
        let mut field = Field {
            pending: activation("chào", true),
            ..Field::default()
        };
        assert!(field.done());
        // Enter sends it, but the page is slow and still shows it.
        field.ended = Some("chào".into());
        field.refreshing = true;
        field.waiting = Some(Instant::now());
        report(&mut field, "chào");
        assert!(field.waiting.is_none() && field.editor.left().is_empty());
        for c in "cha".chars() {
            typed(&mut field, c);
        }
        field.pending.external = true;
        report(&mut field, "");
        assert_eq!(field.editor.left(), "cha");
        field.pending.external = true;
        report(&mut field, "ch");
        assert_eq!(field.editor.left(), "cha");
        assert!(field.waiting.is_some());
        report(&mut field, "cha");
        assert!(field.waiting.is_none());
        // The same once it was given up to be answered in time.
        for c in " nha".chars() {
            typed(&mut field, c);
        }
        field.missed();
        report(&mut field, "Anh ");
        assert_eq!(field.lost.as_ref().unwrap().have, "Anh nha");
        assert_eq!(field.editor.left(), "Anh nha");
    }

    #[test]
    fn after_tab_the_old_field_does_not_count() {
        let mut lost = Lost::new("m", Some("một năm".into()));
        assert!(!lost.matches("một năm"));
        assert!(lost.matches("m"));
        assert!(lost.matches("một năm\tm"));
        lost.have.clear();
        assert!(!lost.matches("một năm"));
        assert!(!lost.matches(""));
    }

    #[test]
    fn done_without_text_advances_the_serial() {
        let mut field = Field {
            serial: u32::MAX,
            ..Field::default()
        };
        field.pending.activation = Some(true);
        field.pending.allowed = Some(true);
        assert!(field.done());
        assert_eq!(field.serial, 0);
        field.waiting = Some(Instant::now());
        assert!(field.done());
        assert_eq!(field.serial, 1);
        assert!(field.waiting.is_none());
    }

    #[test]
    fn the_same_field_can_be_announced_again() {
        let mut field = Field {
            pending: activation("la", true),
            ..Field::default()
        };
        assert!(field.done() && !field.again);
        // niri does so for Firefox. No field was left.
        field.pending = activation("la", true);
        assert!(field.done() && field.again);
        field.pending = Update {
            left: true,
            ..activation("", true)
        };
        assert!(field.done() && !field.again);
    }

    #[test]
    fn a_question_without_an_answer_means_an_empty_field() {
        for (keeps_quiet, left) in [(true, ""), (false, "tin")] {
            let mut field = Field {
                pending: activation("tin", true),
                surrounding: true,
                keeps_quiet,
                ..Field::default()
            };
            assert!(field.done());
            field.surrounding = true;
            field.refreshing = true;
            field.waiting = Some(Instant::now() + Duration::from_millis(100));
            assert!(field.done());
            assert_eq!(field.editor.left(), left);
        }
    }

    #[test]
    fn a_slow_page_is_not_one_that_emptied_its_field() {
        let mut field = Field {
            pending: activation("a", true),
            ..Field::default()
        };
        assert!(field.done());
        field.surrounding = true;
        field.editor.reset();
        field.flying = Some(String::new());
        for c in "xin cha".chars() {
            field.editor.press(Key::Char(c));
            field.flying.as_mut().unwrap().push(c);
        }
        field.typed = Some(Instant::now());
        field.waiting = Some(Instant::now() + SLOWEST);
        field.length = usize::MAX;
        // The text from before Return, which ends like the new one.
        field.pending.text = Some(("a".into(), 1, 1));
        field.done();
        assert!(field.waiting.is_some());
        assert_eq!(field.editor.left(), "xin cha");
        // The page shows one letter after another, and is asked meanwhile.
        for (text, asked) in [("", 0), ("xin", 1), ("xin", 3)] {
            field.asked = asked;
            let at = text.len() as u32;
            field.pending.text = Some((text.into(), at, at));
            field.done();
            assert!(field.waiting.is_some(), "{text}");
        }
    }

    #[test]
    fn a_word_waits_until_return_took_effect() {
        let mut field = Field {
            pending: activation("xin", true),
            ..Field::default()
        };
        assert!(field.done());
        field.composer = Some(Composer::default());
        field.write("chào ");
        field.write("\n");
        // From before the space, before Return, and with both.
        for (text, done) in [
            ("xin chào", false),
            ("xin chào ", false),
            ("xin chào \n", true),
        ] {
            field.moved = Some(Instant::now() + SLOWEST);
            let at = text.len() as u32;
            field.pending.text = Some((text.into(), at, at));
            field.done();
            assert_eq!(field.moved.is_none(), done, "{text:?}");
        }
        // Firefox only tells the line the caret is in.
        field.write("em \n");
        for (text, done) in [("em ", false), ("em \n", true)] {
            field.moved = Some(Instant::now() + SLOWEST);
            let at = text.len() as u32;
            field.pending.text = Some((text.into(), at, at));
            field.done();
            assert_eq!(field.moved.is_none(), done, "{text:?}");
        }
        // A chat sends the text and empties its field.
        field.write("em \n");
        field.moved = Some(Instant::now() + SLOWEST);
        field.pending.text = Some((String::new(), 0, 0));
        field.done();
        assert!(field.moved.is_none());
    }
}
