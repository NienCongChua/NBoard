//! KWin translates text-input-v2/v3 to input-method-v1. Forwarded key
//! events and text edits travel through different queues in the client.
use super::*;
use crate::editing::emptied;
use std::collections::VecDeque;
use std::time::Duration;

// A client that echoed an edit can stall for several frames before the
// next one. Keep that edit in order, but do not impose the longer timeout
// on clients that never report surrounding text.
const FIRST_REPLY: Duration = Duration::from_millis(100);
const EDIT_REPLY: Duration = Duration::from_millis(600);
const REFRESH: Duration = Duration::from_millis(35);
const ASK: Duration = Duration::from_millis(20);
/// Firefox answers at once, but with the text from before.
const SOON: Duration = Duration::from_millis(2);
const ROUND: Duration = Duration::from_millis(15);
const STABLE: Duration = Duration::from_millis(40);
const PAUSE: Duration = Duration::from_millis(120);
const ERASED: Duration = Duration::from_millis(300);

// A client can accept commit_string while ignoring the preceding
// delete_surrounding_text. Only repair an exact insertion at the original
// caret. A suffix match alone could erase unrelated text after a click.
struct Insertion {
    text: String,
    start: usize,
    cursor: usize,
    end: usize,
    /// Bytes behind the caret that belong to the edit as well.
    after: usize,
    reports: u8,
    /// When it was reported first. KWin 6 repeats every report at once, also
    /// those of the moment between the insertion and the deletion.
    since: Option<Instant>,
    /// Only the text from before the edit was reported since then. Chromium
    /// may say so and have inserted the text all the same.
    same: Option<Instant>,
    asked: bool,
    can_retry: bool,
}

impl Insertion {
    fn observe(&mut self, text: &str, cursor: u32, anchor: u32) -> bool {
        if cursor == anchor && cursor as usize == self.end && text == self.text {
            self.reports = self.reports.saturating_add(1);
            self.since.get_or_insert_with(Instant::now);
            true
        } else {
            // KWin can repeat the original snapshot while a request is in
            // flight. Any other edit, cursor move or selection disarms the
            // retry, even if the old text later happens to reappear.
            self.can_retry &= self.reports == 0
                && cursor == anchor
                && cursor as usize == self.cursor
                && text.strip_prefix(&self.text[..self.cursor]) == Some(&self.text[self.end..]);
            if self.can_retry && !self.asked {
                self.same.get_or_insert_with(Instant::now);
            }
            self.reports = 0;
            self.since = None;
            false
        }
    }
}

/// KWin passes a deletion and the text after it on as two steps, and
/// Chromium forgets the first when the second follows at once. So the text
/// waits here until the application shows that the old letters are gone.
struct Erasure {
    text: String,
    left: String,
    cursor: usize,
    /// The text and caret from before.
    original: (String, usize),
    bytes: usize,
    after: usize,
    done: bool,
    /// How often the application was asked. It may have deleted the letters
    /// and say nothing, or like Firefox still report the old text. So never
    /// delete again unless both the old and the new word are reported.
    asked: u32,
    until: Instant,
}

/// The caret may be elsewhere, after a key like Left or a click. Firefox first
/// answers with the old place, and Chromium with every place in between.
#[derive(Default)]
struct Search {
    /// The report from before the key. It must have changed.
    before: Option<(String, u32)>,
    /// The report at the last question. It must stay the same.
    heard: Option<(String, u32)>,
    rounds: u32,
}

fn held(event: Event) -> [u32; 4] {
    match event {
        Event::Modifiers(_, down, latched, locked, group) => [down, latched, locked, group],
        _ => [0; 4],
    }
}

#[derive(Default)]
pub(super) struct Queue {
    /// The last report, whether it was believed or not.
    last: Option<(String, u32)>,
    search: Option<Search>,
    /// Text that follows Backspace keys.
    after: Option<(Instant, String)>,
    /// A letter that is composed after Backspace took it out of the field.
    letter: Option<(Instant, char)>,
    /// Ask the application again.
    again: bool,
    /// The report from before a shortcut. Chromium does not tell that Ctrl+L
    /// selects the address, and says the caret is at its end.
    shortcut: Option<(String, u32)>,
    /// The first letter is on its way into an empty field.
    pub(super) probing: bool,
    /// The last key was a letter.
    wrote: bool,
    /// Ask at this time what became of a letter, and how often that was done.
    /// Firefox first reports the old text with the new caret, and the new text
    /// only to the next question.
    ask: Option<(Instant, u32)>,
    /// Its reports were wrong or late before.
    careful: bool,
    erasure: Option<Erasure>,
    events: VecDeque<Event>,
    text: Option<(String, u32, u32)>,
    confirmed: Option<(String, usize)>,
    insertion: Option<Insertion>,
    empty_since: Option<Instant>,
    deadline: Option<Instant>,
    refreshing: bool,
    /// The application reports every change by itself, as Qt does, and says
    /// nothing when asked. A known caret needs no question then.
    pub(super) prompt: bool,
    silent: bool,
    /// A refresh got no answer for the next key.
    refreshed: bool,
    /// The deadline is for a character rather than for Backspace.
    typing: bool,
    echoes_edits: bool,
    held_backspace: Option<u32>,
    last_key: Option<Instant>,
    selecting: bool,
    /// The mask of the next key in the queue.
    mask: Option<Event>,
    /// The mask of the keyboard, ahead of the queue.
    real: Option<Event>,
    /// The mask that KWin was told last.
    sent: [u32; 4],
    /// A terminal is still busy with a key that is not text.
    settle: Option<Instant>,
    /// The text before the caret when Enter or Tab went out. A word does not
    /// go on after that, even if a slow application still shows it.
    ended: Option<String>,
    /// Backspace went out right after a composed word. The next key belongs to
    /// that word, so wait until this is reported before the caret.
    erased: Option<(String, Instant)>,
}

impl Queue {
    pub(super) fn waiting_keys(&self) -> impl Iterator<Item = Event> + '_ {
        self.events.iter().copied()
    }

    pub(super) fn push(&mut self, event: Event) {
        if let Event::Modifiers(..) = event {
            self.real = Some(event);
        }
        self.events.push_back(event);
    }

    // Backspace goes to the client as a physical key. Its release must
    // reach the client before a slow edit can trigger key repeat. Only
    // release a press that was actually sent in this input context.
    fn take_backspace_release(&mut self) -> Option<Event> {
        let held = self.held_backspace?;
        let index = self
            .events
            .iter()
            .position(|event| matches!(event, Event::Key(_, _, code, 0) if *code == held))?;
        self.held_backspace = None;
        self.events.remove(index)
    }

    // KWin takes every forwarded mask as the state of the real keyboard. A
    // stale Shift can hide the next physical press, and a stale Ctrl turns
    // all the letters that follow into shortcuts. So a mask is only sent
    // around a raw key that needs it, and undone at once.

    /// A mask came up in the queue. True if nobody has to be told now.
    pub(super) fn defer_mask(&mut self, event: Event) -> bool {
        self.mask = Some(event);
        let new = held(event);
        let same = new == self.sent;
        if new[0] == 0 && !same {
            self.sent = new;
        }
        new[0] != 0 || same
    }

    /// The mask to send before this key.
    pub(super) fn before_forward(&mut self, key: Option<(u32, u32)>) -> Option<Event> {
        if key.is_some_and(|(sym, _)| (0xffe1..=0xffee).contains(&sym)) {
            return None;
        }
        let mask = self.mask?;
        let real = self.real.map_or(held(mask), held);
        if held(mask) == self.sent && held(mask) == real {
            return None;
        }
        self.sent = held(mask);
        Some(mask)
    }

    /// The mask to send after a key: that of the keyboard as it is by now.
    pub(super) fn after_forward(&mut self) -> Option<Event> {
        let real = self.real.filter(|real| held(*real) != self.sent)?;
        // A mask that was never sent does not have to be taken back.
        if self.sent[0] == 0 && self.mask.map(held) != Some(self.sent) {
            return None;
        }
        self.sent = held(real);
        Some(real)
    }

    /// A modifier was released while keys are still waiting here.
    pub(super) fn released(&mut self) -> Option<Event> {
        let real = self.real?;
        if self.sent[0] & !held(real)[0] == 0 {
            return None;
        }
        self.sent = held(real);
        Some(real)
    }

    pub(super) fn reset(&mut self) {
        self.text = None;
        self.silent = false;
        self.last = None;
        self.search = None;
        self.after = None;
        self.letter = None;
        self.erased = None;
        self.again = false;
        self.probing = false;
        self.ask = None;
        self.erasure = None;
        self.confirmed = None;
        self.insertion = None;
        self.empty_since = None;
        self.deadline = None;
        self.refreshing = false;
        self.echoes_edits = false;
        self.last_key = None;
        self.selecting = false;
    }

    pub(super) fn update(&mut self, s: &str, cursor: u32, anchor: u32) {
        let left = s.get(..cursor as usize).unwrap_or_default();
        if self.erased.as_ref().is_some_and(|(t, _)| left.ends_with(t)) {
            self.erased = None;
        }
        self.text = (s.len() <= 4000).then(|| (s.to_owned(), cursor, anchor));
        if self.text.is_none() {
            self.confirmed = None;
            self.insertion = None;
            self.empty_since = None;
        }
    }

    pub(super) fn compose_later(&mut self, c: char, now: Instant) -> Duration {
        const WAIT: Duration = Duration::from_millis(12);
        self.letter = Some((now + WAIT, c));
        WAIT
    }

    /// Take over an edit whose deletion can be observed.
    pub(super) fn erase(&mut self, action: &Action, after: usize) -> bool {
        if action.bytes + after == 0 || action.text.is_empty() || action.forward {
            return false;
        }
        let Some(original) = self.confirmed.take() else {
            return false;
        };
        let (mut left, cursor) = original.clone();
        let Some(start) = cursor.checked_sub(action.bytes) else {
            return false;
        };
        let end = cursor + after;
        if left.get(start..cursor).is_none() || left.get(cursor..end).is_none() {
            return false;
        }
        left.replace_range(start..end, "");
        self.erasure = Some(Erasure {
            text: action.text.clone(),
            left,
            cursor: start,
            original,
            bytes: action.bytes,
            after,
            done: false,
            asked: 0,
            until: Instant::now() + ASK,
        });
        true
    }

    /// Whether the application did not report this text the last time.
    pub(super) fn news(&self, text: &str) -> bool {
        self.last.as_ref().is_some_and(|(old, _)| old != text)
    }

    /// What stands before the caret and behind it, if that is certain.
    pub(super) fn report(&self) -> Option<(String, u32, u32)> {
        let (text, cursor) = self.confirmed.as_ref()?;
        Some((text.clone(), *cursor as u32, *cursor as u32))
    }

    pub(super) fn replacing(&mut self, bytes: usize, after: usize, text: &str) {
        let Some((mut original, cursor)) = self.confirmed.take() else {
            return;
        };
        if text.is_empty()
            || bytes + after == 0
            || bytes > cursor
            || original.len() + text.len() > 4000
            || !original.is_char_boundary(cursor - bytes)
        {
            return;
        }
        original.insert_str(cursor, text);
        self.insertion = Some(Insertion {
            text: original,
            start: cursor - bytes,
            cursor,
            end: cursor + text.len(),
            after,
            reports: 0,
            since: None,
            same: None,
            asked: false,
            can_retry: true,
        });
    }

    /// Whether to ask the application again what its text is.
    fn doubtful(&mut self, now: Instant) -> bool {
        let Some(edit) = self.insertion.as_mut().filter(|i| i.can_retry) else {
            return false;
        };
        if edit.reports > 0 || !edit.same.is_some_and(|t| now >= t + STABLE) {
            return false;
        }
        edit.same = None;
        edit.asked = true;
        self.deadline = self.deadline.map(|t| t.max(now + FIRST_REPLY));
        true
    }

    /// Whether to ask what became of the last letter.
    fn unanswered(&mut self, now: Instant) -> bool {
        let waits = self.deadline.is_some() && !self.refreshing && self.insertion.is_none();
        self.ask = self.ask.filter(|_| waits);
        let Some((at, count)) = &mut self.ask else {
            return false;
        };
        if now < *at || *count >= 4 {
            return false;
        }
        *count += 1;
        *at = now + ASK * *count;
        true
    }

    /// When `doubtful` or `repair` may have something to do.
    fn check(&self) -> Option<Instant> {
        if let Some((at, _)) = self.ask.filter(|(_, count)| *count < 4) {
            return Some(at);
        }
        let edit = self.insertion.as_ref().filter(|i| i.can_retry)?;
        let from = if edit.reports >= 2 {
            edit.since
        } else {
            edit.same.filter(|_| edit.reports == 0)
        };
        from.map(|t| t + STABLE)
    }

    fn repair(&mut self, now: Instant) -> Option<(u32, u32, CString)> {
        if self.text.is_some() || now >= self.deadline? {
            return None;
        }
        let insertion = self.insertion.as_mut()?;
        let settled = insertion.since.is_some_and(|t| now >= t + STABLE);
        if !insertion.can_retry || insertion.reports < 2 || !settled {
            return None;
        }
        insertion.can_retry = false;
        let text = CString::new(&insertion.text[insertion.cursor..insertion.end]).ok()?;
        let bytes = insertion.end - insertion.start;
        Some((bytes as u32, insertion.after as u32, text))
    }

    pub(super) fn commit(&mut self, editor: &mut Editor) {
        let Some((mut text, mut cursor, mut anchor)) = self.text.take() else {
            return;
        };
        if text.is_empty() && self.probing {
            // From before that letter.
            return;
        }
        self.probing = false;
        let start = cursor.min(anchor);
        if self.wrote && start > 0 && start < cursor.max(anchor) {
            // A page suggests the rest of the word and selects it. What comes
            // next replaces that, so it is as if it were not there.
            if cursor.max(anchor) as usize == text.len() && text.is_char_boundary(start as usize) {
                text.truncate(start as usize);
                (cursor, anchor) = (start, start);
            }
        }
        let before = self.last.take();
        self.last = (cursor == anchor).then(|| (text.clone(), cursor));
        if self.refreshing && self.search.is_some() {
            return;
        }
        if let Some(e) = &mut self.erasure {
            if e.asked == 0 && before.is_some_and(|(old, _)| old == text) {
                e.until = e.until.min(Instant::now() + SOON);
            }
            e.done |= cursor == anchor && cursor as usize == e.cursor && text == e.left;
            return;
        }
        if text.is_empty() && cursor == 0 && anchor == 0 {
            self.empty_since.get_or_insert_with(Instant::now);
        } else {
            self.empty_since = None;
        }
        if self.deadline.is_some() && !self.refreshing {
            if self
                .insertion
                .as_mut()
                .is_some_and(|edit| edit.observe(&text, cursor, anchor))
            {
                return;
            }
            if !editor.confirmed(&text, cursor, anchor) {
                // A deletion can be acknowledged before the replacement.
                let old = before.is_some_and(|(old, _)| old == text);
                if let Some((at, _)) = self.ask.as_mut().filter(|ask| old && ask.1 == 0) {
                    *at = (*at).min(Instant::now() + SOON);
                }
                let left = text.get(..cursor as usize).unwrap_or_default();
                // The letter replaced all there was: Ctrl+L selects the address,
                // and no report tells.
                let alone = !old && left == text && text.chars().count() == 1;
                let alone = alone && editor.left().ends_with(left);
                if cursor != anchor || !(alone || emptied(left, editor.left())) {
                    return;
                }
            }
            self.echoes_edits = true;
        }
        if self.refreshing {
            // After a reactivation KWin can send a placeholder empty
            // snapshot before the first reply containing the actual word.
            if text.is_empty() {
                editor.sync(&text, cursor, anchor);
                self.confirmed = None;
                return;
            }
            self.last_key = Some(Instant::now());
            self.refreshing = false;
            self.silent = false;
            // Nothing is confirmed at the start of the text. Asking again
            // for the same key would never end.
            self.refreshed = true;
            let left = text.get(..cursor as usize).unwrap_or_default();
            if self.over(left) {
                editor.reset();
                self.deadline = None;
                self.insertion = None;
                self.confirmed = None;
                self.refreshed = true;
                return;
            }
        }
        self.deadline = None;
        self.ask = None;
        self.insertion = None;
        editor.sync(&text, cursor, anchor);
        self.confirmed = (cursor > 0 && editor.confirmed(&text, cursor, anchor))
            .then_some((text, cursor as usize));
    }

    fn prepare(&mut self, editor: &mut Editor, key: Key, now: Instant) -> bool {
        let previous = self.last_key.replace(now);
        let paused = previous.map_or(true, |t| now.duration_since(t) >= PAUSE);
        // Holding the first key even for a few milliseconds can lose it
        // when Chromium reactivates its input method during startup. Only
        // skip the refresh on first use of an already settled empty field.
        let empty = previous.is_none()
            && self
                .empty_since
                .is_some_and(|t| now.duration_since(t) >= PAUSE);
        let unknown = self.search.is_some()
            || !std::mem::take(&mut self.refreshed) && self.confirmed.is_none();
        if paused && !self.careful {
            // The application has long told where the caret went.
            self.search = None;
        }
        if (paused || unknown) && !empty && !self.selecting && matches!(key, Key::Char(_)) {
            if paused && self.careful {
                self.search.get_or_insert_with(Search::default);
            }
            if let Some(search) = &mut self.search {
                search.heard = self.last.clone();
                self.refreshing = true;
                self.deadline = Some(now + ROUND);
                return true;
            }
            if self.prompt && self.silent && self.confirmed.is_some() {
                return self.expect(editor, key, now);
            }
            // GTK may still report the caret from before a click.
            self.refreshing = true;
            self.deadline = Some(now + REFRESH);
            return true;
        }
        self.expect(editor, key, now)
    }

    /// Whether this is still the text from before Enter or Tab.
    fn over(&mut self, left: &str) -> bool {
        self.ended.take().is_some_and(|old| {
            !left.is_empty() && (old.starts_with(left) || left.ends_with(old.as_str()))
        })
    }

    /// The key goes to the application now. Always false.
    fn expect(&mut self, editor: &mut Editor, key: Key, now: Instant) -> bool {
        if self.selecting {
            // Ctrl+A may be reported as two collapsed cursors.
            editor.reset();
            editor.press(Key::Select);
        }
        self.selecting = key == Key::Select;
        // The application was too busy to say what Enter did.
        if matches!(key, Key::Char(_)) && self.over(editor.left()) {
            editor.reset();
            self.confirmed = None;
        }
        self.ended = (key == Key::Break).then(|| editor.left().to_owned());
        if matches!(key, Key::Cancel | Key::Escape) {
            self.shortcut = self.last.clone();
        } else if self
            .shortcut
            .take()
            .is_some_and(|old| self.last == Some(old))
        {
            editor.reset();
            self.confirmed = None;
        }
        self.empty_since = None;
        self.wrote = matches!(key, Key::Char(_));
        if !matches!(key, Key::Char(_) | Key::Backspace) {
            self.confirmed = None;
            let moves = matches!(key, Key::Left | Key::Right | Key::Home | Key::End);
            if self.careful || moves {
                self.moving();
            }
        }
        if matches!(key, Key::Char(_) | Key::Backspace) {
            let timeout = if self.echoes_edits {
                EDIT_REPLY
            } else {
                FIRST_REPLY
            };
            self.deadline = Some(now + timeout);
            self.typing = matches!(key, Key::Char(_));
            self.ask = self.typing.then_some((now + ASK, 0));
        }
        false
    }

    /// A key that is not text goes to the application.
    fn moving(&mut self) {
        let before = self.last.clone();
        self.search = Some(Search {
            before,
            ..Search::default()
        });
    }

    fn waiting(&mut self, editor: &mut Editor, now: Instant) -> Option<Instant> {
        let deadline = self.deadline?;
        if now < deadline && self.events.len() < 512 {
            return Some(deadline);
        }
        if let Some(mut search) = self.search.take().filter(|_| self.refreshing) {
            let found = self.last.is_some() && self.last != search.before;
            if !found || self.last != search.heard {
                if search.rounds < 6 && self.events.len() < 512 {
                    search.rounds += 1;
                    search.heard.clone_from(&self.last);
                    self.search = Some(search);
                    self.again = true;
                    self.deadline = Some(now + ROUND);
                    return self.deadline;
                }
                editor.reset();
                self.confirmed = None;
                self.refreshed = true;
            } else if let Some((text, cursor)) = self.last.clone() {
                editor.sync(&text, cursor, cursor);
                self.confirmed = (cursor > 0 && editor.confirmed(&text, cursor, cursor))
                    .then_some((text, cursor as usize));
                self.refreshed = true;
            }
            self.last_key = Some(now);
            self.refreshing = false;
        } else if self.refreshing {
            self.silent = true;
            self.last_key = Some(now);
            self.refreshing = false;
            self.refreshed = true;
        } else {
            self.echoes_edits = false;
            self.confirmed = None;
            self.insertion = None;
            editor.reset();
        }
        self.deadline = None;
        None
    }
}

impl Input {
    pub(super) unsafe fn drain(&mut self) -> Option<Instant> {
        let next = self.advance();
        match (next, self.blind) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
    /// Convert the words typed while Vietnamese was off, from memory. Ctrl
    /// must be up again, or Backspace would delete whole words.
    unsafe fn convert(&mut self, now: Instant) {
        if !self.blind.is_some_and(|t| now >= t) {
            return;
        }
        if self
            .layout
            .key(57)
            .is_some_and(|(_, flags)| flags & !1 != 0)
        {
            self.blind = Some(now + Duration::from_millis(10));
            return;
        }
        (self.blind, self.late) = (None, None);
        let action = self.aside.trust(&mut self.editor);
        self.editor.reset();
        let Some(action) = action else { return };
        if self.terminal {
            self.replace(&action, 0, 0);
            return;
        }
        for i in 0..action.count * 2 {
            let down = u32::from(i % 2 == 0);
            wl_proxy_marshal(self.context, 10, self.serial, 0u32, 14u32, down);
        }
        if let Some(q) = &mut self.kwin {
            // Committed text could overtake the keys.
            q.after = Some((now + Duration::from_millis(40), action.text));
        }
    }
    /// Whether the next event is a key that has to wait for `convert`.
    /// A shortcut must not: Ctrl would never come up behind it.
    fn early(&self) -> bool {
        let next = self.kwin.as_ref().and_then(|q| q.events.front());
        let Some(Event::Key(_, _, code, 1)) = next else {
            return false;
        };
        let key = self.layout.key(*code);
        self.blind.is_some()
            && key.is_some_and(|(sym, flags)| flags & !1 == 0 && !(0xffe1..=0xffee).contains(&sym))
    }
    /// The next letter replaces everything. GTK would show a composed word
    /// beside the selection, and the composer may still know the old text.
    unsafe fn clear_selection(&mut self) {
        if self.composer.idle() {
            self.composer.forget();
        }
        self.commit("");
    }
    unsafe fn advance(&mut self) -> Option<Instant> {
        loop {
            self.convert(Instant::now());
            if self.early() {
                return self.blind;
            }
            if let Some(q) = &mut self.kwin {
                if let Some((until, text)) = q.after.take() {
                    if Instant::now() < until {
                        q.after = Some((until, text));
                        return Some(until);
                    }
                    self.commit(&text);
                    self.word = text;
                    self.composed = true;
                    self.reports = false;
                }
            }
            if let Some(until) = self.probing(Instant::now()) {
                return Some(until);
            }
            if let Some((until, c)) = self.kwin.as_mut().and_then(|q| q.letter.take()) {
                if Instant::now() < until {
                    if let Some(q) = &mut self.kwin {
                        q.letter = Some((until, c));
                    }
                    return Some(until);
                }
                self.compose(Key::Char(c));
            }
            let direct = self.terminal || self.composing();
            let q = self.kwin.as_mut()?;
            if let Some(Event::Key(_, _, _, 0)) = q.events.front() {
                // Nothing has to be known for a release, and a late one may
                // miss the field.
                if let Some(event) = q.events.pop_front() {
                    self.deliver(event);
                }
                continue;
            }
            if let Some(release) = q.take_backspace_release() {
                self.deliver(release);
                continue;
            }
            let now = Instant::now();
            if let Some(e) = &mut q.erasure {
                if !e.done && now < e.until {
                    return Some(e.until);
                }
                if !e.done && e.asked < 4 {
                    e.asked += 1;
                    e.until = now + ASK * e.asked;
                    self.commit("");
                    continue;
                }
                let text = std::mem::take(&mut e.text);
                if let Some(e) = q.erasure.take().filter(|e| !e.done) {
                    q.confirmed = Some(e.original);
                    q.replacing(e.bytes, e.after, &text);
                }
                q.deadline = Some(now + EDIT_REPLY);
                self.commit(&text);
                continue;
            }
            if let Some((bytes, after, text)) = q.repair(now) {
                wl_proxy_marshal(self.context, 5, -(bytes as i32), bytes + after);
                wl_proxy_marshal(self.context, 1, self.serial, text.as_ptr());
            }
            if let Some((_, until)) = &q.erased {
                if now < *until {
                    return Some(*until);
                }
                q.erased = None;
            }
            if direct {
                // Nothing is reported here, so there is nothing to wait for
                // except that such keys are handled after committed text.
                if let Some(until) = q.settle.filter(|t| now < *t) {
                    return Some(until);
                }
                let event = q.events.pop_front()?;
                let text = |code| match self.layout.key(code) {
                    Some((0xffe1..=0xffee, _)) => true,
                    Some((sym, flags)) => matches!(Key::from_sym(sym, flags), Key::Char(_)),
                    None => false,
                };
                if matches!(event, Event::Key(_, _, code, 1) if self.disabled || !text(code)) {
                    q.settle = Some(now + Duration::from_millis(12));
                    if !self.terminal {
                        q.moving();
                    }
                }
                let (mut enter, mut letter, mut replaced) = (false, false, false);
                // Once at most in an application that reports nothing.
                let mut left = None;
                if let Event::Key(_, _, code, 1) = event {
                    let key = self.layout.key(code);
                    let key = key.filter(|(sym, _)| !(0xffe1..=0xffee).contains(sym));
                    let key = key.map(|(sym, flags)| Key::from_sym(sym, flags));
                    // GTK reports the selected word as if the caret were
                    // behind it. The next letter must not edit that word.
                    letter = matches!(key, Some(Key::Char(_)));
                    replaced = letter && q.selecting;
                    if key.is_some() {
                        q.selecting = key == Some(Key::Select);
                    }
                    enter = key == Some(Key::Break);
                    let fresh = self.composer.idle() && self.composed && !self.mute;
                    if key == Some(Key::Backspace) && fresh && !self.terminal {
                        let mut word = self.word.clone();
                        word.pop();
                        left = Some(word).filter(|word| !word.is_empty());
                    }
                }
                if replaced && !self.disabled && !self.terminal {
                    self.clear_selection();
                }
                self.deliver(event);
                if let Some((q, left)) = self.kwin.as_mut().zip(left) {
                    q.erased = Some((left, now + ERASED));
                }
                if let Some(q) = self.kwin.as_mut().filter(|_| enter || letter) {
                    let word = self.word.trim();
                    q.ended = (enter && !word.is_empty()).then(|| word.to_owned());
                }
                continue;
            }
            if q.doubtful(now) || q.unanswered(now) {
                wl_proxy_marshal(self.context, 1, self.serial, name!(""));
            }
            if self.turn.pending(now) {
                q.deadline = None;
                q.refreshing = false;
                q.search = None;
                q.confirmed = None;
                q.insertion = None;
                let event = q.events.pop_front()?;
                self.deliver(event);
                continue;
            }
            let edited = q.insertion.is_some() || (q.typing && !q.refreshing);
            let expected = q.deadline.is_some();
            if let Some(deadline) = q.waiting(&mut self.editor, now) {
                if std::mem::take(&mut q.again) {
                    wl_proxy_marshal(self.context, 1, self.serial, name!(""));
                }
                let check = q.check().map_or(deadline, |t| t.max(now));
                return Some(deadline.min(check));
            }
            if edited && expected && q.deadline.is_none() {
                q.typing = false;
                self.distrust();
                continue;
            }
            let event = q.events.pop_front()?;
            let key = match event {
                Event::Key(_, _, code, 1) if !(self.protected || self.masked || self.disabled) => {
                    self.layout
                        .key(code)
                        .filter(|(s, _)| !(0xffe1..=0xffee).contains(s))
                        .map(|(sym, flags)| Key::from_sym(sym, flags))
                }
                _ => None,
            };
            q.careful = self.mute;
            q.prompt = self.whole;
            let replaced = q.selecting && q.careful && matches!(key, Some(Key::Char(_)));
            if key.is_some_and(|key| q.prepare(&mut self.editor, key, now)) {
                q.events.push_front(event);
                wl_proxy_marshal(self.context, 1, self.serial, name!(""));
                return q.deadline;
            }
            if let (Some(Key::Backspace), Event::Key(_, _, code, 1)) = (key, event) {
                q.held_backspace = Some(code);
            }
            if replaced {
                self.clear_selection();
            }
            self.deliver(event);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_after_backspace_waits_for_the_shorter_word() {
        let mut q = Queue {
            erased: Some(("dầu".into(), Instant::now() + ERASED)),
            ..Queue::default()
        };
        // Reports from before the word, and from before Backspace.
        for (text, cursor) in [("", 0), ("dầu ", 6), ("dầu cuối", 0)] {
            q.update(text, cursor, cursor);
            assert!(q.erased.is_some(), "{text:?}");
        }
        q.update("xin dầu", 9, 9);
        assert!(q.erased.is_none());
    }

    #[test]
    fn a_word_from_before_enter_is_over_even_without_an_answer() {
        let (x, now) = (Key::Char('x'), Instant::now());
        let mut e = Editor::default();
        let mut q = Queue::default();
        e.sync("a", 1, 1);
        q.expect(&mut e, Key::Break, now);
        // The page is busy and still shows the old text.
        q.expect(&mut e, x, now);
        assert!(e.press(x).text.is_empty());
        // Or it says so after being asked more than once.
        q.careful = true;
        e.sync("a", 1, 1);
        q.expect(&mut e, Key::Break, now);
        q.update("a", 1, 1);
        q.commit(&mut e);
        assert!(q.prepare(&mut e, x, now + PAUSE));
        let mut t = now + PAUSE;
        while let Some(until) = q.waiting(&mut e, t) {
            t = until;
        }
        assert!(!q.prepare(&mut e, x, t));
        assert!(e.press(x).text.is_empty());
        // Without Enter it goes on.
        e.sync("a", 1, 1);
        q.expect(&mut e, x, now);
        assert_eq!(e.press(x).text, "ã");
    }

    #[test]
    fn an_edit_on_both_sides_waits_and_is_repaired_on_both_sides() {
        let (text, now) = ("🙂 tiếng cuối", Instant::now());
        let at = "🙂 ti".len() as u32;
        let mut e = Editor::default();
        let mut q = Queue::default();
        q.update(text, at, at);
        q.commit(&mut e);
        let report = q.report();
        let (action, right) = e.press_reported(Key::Char('f'), report.as_ref());
        assert_eq!((action.bytes, right), (0, "ế"));
        assert!(q.erase(&action, right.len()));
        for (shown, done) in [(text, false), ("🙂 ting cuối", true)] {
            q.update(shown, at, at);
            q.commit(&mut e);
            assert_eq!(q.erasure.as_ref().unwrap().done, done);
        }
        // The application inserted the text without the deletion.
        let mut q = Queue {
            confirmed: Some((text.into(), at as usize)),
            ..Queue::default()
        };
        q.replacing(0, right.len(), &action.text);
        q.deadline = Some(now + EDIT_REPLY);
        for _ in 0..2 {
            q.update("🙂 tiềếng cuối", at + 3, at + 3);
            q.commit(&mut e);
        }
        let (bytes, after, again) = q.repair(now + STABLE * 2).unwrap();
        assert_eq!((bytes, after, again.to_str()), (3, 3, Ok("ề")));
    }

    #[test]
    fn partial_deletion_cannot_release_the_next_key() {
        let mut e = Editor::default();
        let mut q = Queue::default();
        let now = Instant::now();
        assert!(q.prepare(&mut e, Key::Char('d'), now));
        q.update("xin dầu cuối", 9, 9);
        q.commit(&mut e);
        assert!(!q.prepare(&mut e, Key::Char('d'), Instant::now()));
        assert_eq!(e.press(Key::Char('d')).text, "đầu");
        q.update("xin  cuối", 4, 4);
        q.commit(&mut e);
        assert!(q.deadline.is_some());
        q.update("xin đầu cuối", 10, 10);
        q.commit(&mut e);
        assert!(q.deadline.is_none());
        assert_eq!(e.press(Key::Char('s')).text, "ấu");
    }

    #[test]
    fn no_reply_releases_key_without_repeated_refresh() {
        let mut e = Editor::default();
        let mut q = Queue::default();
        let now = Instant::now();
        let key = Key::Char('a');
        assert!(q.prepare(&mut e, key, now));
        let timeout = q.waiting(&mut e, now).unwrap();
        assert!(q.waiting(&mut e, timeout).is_none());
        assert!(!q.prepare(&mut e, key, timeout));
        e.press(key);
        assert!(q
            .waiting(&mut e, timeout + Duration::from_secs(1))
            .is_none());
        assert!(e.press(key).forward);
    }

    #[test]
    fn activation_can_report_empty_before_the_actual_caret() {
        let mut e = Editor::default();
        let mut q = Queue::default();
        let a = Key::Char('a');
        let now = Instant::now();
        assert!(q.prepare(&mut e, a, now));
        for _ in 0..2 {
            q.update("", 0, 0);
            q.commit(&mut e);
            assert_eq!(q.waiting(&mut e, now), Some(now + REFRESH));
        }
        q.update("da", 2, 2);
        q.commit(&mut e);
        assert_eq!(q.waiting(&mut e, now), None);
        assert!(!q.prepare(&mut e, a, Instant::now()));
        assert_eq!(e.press(a).text, "â");

        q.reset();
        q.update("", 0, 0);
        q.commit(&mut e);
        let later = Instant::now() + PAUSE;
        assert!(!q.prepare(&mut e, a, later));
        assert!(e.press(a).forward);
        q.update("a", 1, 1);
        q.commit(&mut e);
        q.update("", 0, 0);
        q.commit(&mut e);
        assert!(q.prepare(&mut e, a, later + PAUSE));
    }

    #[test]
    fn a_word_does_not_go_on_after_enter() {
        let mut e = Editor::default();
        let mut q = Queue::default();
        let (a, x) = (Key::Char('a'), Key::Char('x'));
        assert!(q.prepare(&mut e, a, Instant::now()));
        q.update("chào a", 7, 7);
        q.commit(&mut e);
        assert!(!q.prepare(&mut e, Key::Break, Instant::now()));
        e.press(Key::Break);
        // The page sends the line, but is slow and still shows it.
        assert!(q.prepare(&mut e, x, Instant::now()));
        q.update("chào a", 7, 7);
        q.commit(&mut e);
        assert!(!q.prepare(&mut e, x, Instant::now()));
        assert!(e.press(x).forward);
    }

    fn replacement() -> (Queue, Editor) {
        let mut e = Editor::default();
        let mut q = Queue::default();
        let d = Key::Char('d');
        assert!(q.prepare(&mut e, d, Instant::now()));
        q.update("🙂 dầu ăn", 10, 10);
        q.commit(&mut e);
        assert!(!q.prepare(&mut e, d, Instant::now()));
        let action = e.press(d);
        q.replacing(action.bytes, 0, &action.text);
        (q, e)
    }

    #[test]
    fn ignored_deletion_retries_once_at_the_confirmed_byte_offset() {
        let (mut q, mut e) = replacement();
        let now = Instant::now();
        q.update("🙂 dầu ăn", 10, 10);
        q.commit(&mut e);
        q.update("🙂 dầuđầu ăn", 16, 16);
        q.commit(&mut e);
        assert!(q.repair(now).is_none());
        q.update("🙂 dầuđầu ăn", 16, 16);
        q.commit(&mut e);
        assert!(q.repair(now).is_none());
        let now = now + STABLE * 2;
        let (n, _, s) = q.repair(now).unwrap();
        assert_eq!(n, "dầuđầu".len() as u32);
        assert_eq!(s.to_str().unwrap(), "đầu");
        q.update("🙂 dầuđầu ăn", 16, 16);
        q.commit(&mut e);
        assert!(q.repair(now).is_none());
        q.update("🙂 đầu ăn", 11, 11);
        q.commit(&mut e);
        assert_eq!(q.waiting(&mut e, now), None);
        assert_eq!(e.press(Key::Char('s')).text, "ấu");
    }

    #[test]
    fn unchanged_text_is_questioned_once() {
        let mut e = Editor::default();
        e.sync("dầu", 5, 5);
        let mut q = Queue {
            confirmed: Some(("dầu".into(), 5)),
            deadline: Some(Instant::now() + FIRST_REPLY),
            ..Queue::default()
        };
        q.replacing(5, 0, "đầu");
        e.press(Key::Char('d'));
        let now = Instant::now();
        assert!(!q.doubtful(now + STABLE));
        q.update("dầu", 5, 5);
        q.commit(&mut e);
        assert!(!q.doubtful(now));
        assert!(q.doubtful(now + STABLE * 2));
        q.update("dầu", 5, 5);
        q.commit(&mut e);
        assert!(!q.doubtful(now + STABLE * 4));
    }

    #[test]
    fn conflicting_reports_cannot_request_a_second_deletion() {
        for (text, cursor, anchor) in [
            ("🙂 dầuđầu an", 16, 16),
            ("🙂 dầuđầu ăn", 16, 10),
            ("🙂 dầuđầu ăn", 10, 10),
            ("🙂  ăn", 5, 5),
        ] {
            let (mut q, mut e) = replacement();
            q.update(text, cursor, anchor);
            q.commit(&mut e);
            for _ in 0..2 {
                q.update("🙂 dầuđầu ăn", 16, 16);
                q.commit(&mut e);
            }
            assert!(q.repair(Instant::now()).is_none());
        }
        let (mut q, mut e) = replacement();
        for _ in 0..2 {
            q.update("🙂 dầuđầu ăn", 16, 16);
            q.commit(&mut e);
        }
        let now = Instant::now();
        assert!(q.repair(now + EDIT_REPLY).is_none());
        q.reset();
        assert!(q.repair(now).is_none());
    }

    #[test]
    fn slow_client_keeps_the_syllable_until_its_reply() {
        let mut e = Editor::default();
        let mut q = Queue::default();
        let now = Instant::now();
        let a = Key::Char('a');
        assert!(q.prepare(&mut e, a, now));
        q.update("", 0, 0);
        q.commit(&mut e);
        let now = now + REFRESH;
        assert!(q.waiting(&mut e, now).is_none());
        assert!(!q.prepare(&mut e, a, now));
        assert_eq!(q.deadline, Some(now + FIRST_REPLY));
        assert!(e.press(a).forward);
        q.update("a", 1, 1);
        q.commit(&mut e);
        assert!(!q.prepare(&mut e, a, now));
        assert_eq!(e.press(a).text, "â");
        // Do not accept a delayed deletion as the full edit.
        q.update("", 0, 0);
        q.commit(&mut e);
        let late = now + Duration::from_millis(525);
        assert_eq!(q.waiting(&mut e, late), Some(now + EDIT_REPLY));
        q.update("â", 2, 2);
        q.commit(&mut e);
        assert!(q.waiting(&mut e, late).is_none());
        assert_eq!(e.press(Key::Char('s')).text, "ấ");

        // Once this client stops responding, return to the short timeout.
        q.prepare(&mut e, Key::Backspace, late);
        assert!(q.waiting(&mut e, late + EDIT_REPLY).is_none());
        assert!(!q.echoes_edits);
    }

    #[test]
    fn release_backspace_before_later_keys_waiting_for_the_client() {
        let mut q = Queue::default();
        let mut e = Editor::default();
        let now = Instant::now();
        q.prepare(&mut e, Key::Backspace, now);
        q.held_backspace = Some(14);
        q.push(Event::Key(2, 0, 32, 1));
        q.push(Event::Key(3, 0, 32, 0));
        assert!(q.take_backspace_release().is_none());
        q.push(Event::Key(4, 0, 14, 0));
        q.push(Event::Key(5, 0, 14, 1));
        q.push(Event::Key(6, 0, 14, 0));
        assert!(matches!(
            q.take_backspace_release(),
            Some(Event::Key(4, 0, 14, 0))
        ));
        assert!(q.take_backspace_release().is_none());
        assert!(q.waiting(&mut e, now).is_some());
        assert!(matches!(q.events.front(), Some(Event::Key(2, 0, 32, 1))));
        assert_eq!(q.events.len(), 4);
    }

    #[test]
    fn collapsed_selection_and_mask_order() {
        let mut q = Queue::default();
        let mut e = Editor::default();
        let now = Instant::now();
        assert!(!q.prepare(&mut e, Key::Select, now));
        q.update("dầu", 5, 5);
        q.commit(&mut e);
        assert!(!q.prepare(&mut e, Key::Char('d'), now + Duration::from_secs(1)));
        assert!(e.press(Key::Char('d')).forward);
        assert!(q.defer_mask(Event::Modifiers(2, 1, 0, 0, 0)));
        assert!(q.before_forward(Some((0xffe1, 1))).is_none());
        assert!(q.defer_mask(Event::Modifiers(3, 0, 0, 0, 0)));
        assert!(q.before_forward(Some((97, 0))).is_none());
        assert!(q.defer_mask(Event::Modifiers(4, 4, 0, 0, 0)));
        assert!(matches!(
            q.before_forward(Some((97, 4))),
            Some(Event::Modifiers(4, 4, ..))
        ));
        assert!(q.before_forward(Some((97, 4))).is_none());
    }

    #[test]
    fn a_mask_does_not_outlive_its_key() {
        let mut q = Queue::default();
        let down = Event::Modifiers(1, 4, 0, 0, 0);
        let up = Event::Modifiers(2, 0, 0, 0, 0);
        q.push(down);
        assert!(q.released().is_none());
        assert!(q.defer_mask(down));
        assert!(q.before_forward(Some((97, 4))).is_some());
        assert!(q.after_forward().is_none());
        // Ctrl goes up while the letters after it still wait for a report.
        q.push(up);
        assert_eq!(q.released().map(held), Some([0; 4]));
        assert!(q.released().is_none());
        // Another shortcut from before the release gets its Ctrl back.
        assert_eq!(
            q.before_forward(Some((99, 4))).map(held),
            Some([4, 0, 0, 0])
        );
        assert_eq!(q.after_forward().map(held), Some([0; 4]));
        assert!(q.defer_mask(up));
        assert!(q.before_forward(Some((97, 0))).is_none());
        // Ctrl is already down again, but this letter was typed before.
        q.push(down);
        assert_eq!(q.before_forward(Some((97, 0))).map(held), Some([0; 4]));
        assert_eq!(q.after_forward().map(held), Some([4, 0, 0, 0]));
        // Caps Lock is told at once.
        assert!(!q.defer_mask(Event::Modifiers(3, 0, 0, 2, 0)));
    }

    #[test]
    fn focus_loss_discards_pending_input() {
        let mut im = Input::new(null_mut(), false);
        let mut q = Queue::default();
        q.push(Event::Key(1, 2, 30, 1));
        q.update("dầu", 5, 5);
        q.defer_mask(Event::Modifiers(3, 1, 0, 0, 0));
        im.kwin = Some(q);
        // No Wayland objects have been created in this test.
        unsafe { im.close() };
        let q = im.kwin.unwrap();
        assert!(q.events.is_empty() && q.text.is_none() && q.mask.is_none());
    }

    fn said(q: &mut Queue, e: &mut Editor, text: &str, cursor: u32, anchor: u32) {
        q.update(text, cursor, anchor);
        q.commit(e);
    }
    fn typed(q: &mut Queue, e: &mut Editor, c: char) {
        q.expect(e, Key::Char(c), Instant::now());
        e.press(Key::Char(c));
    }

    #[test]
    fn the_start_of_a_text_is_asked_for_once() {
        let (mut q, mut e, now) = (Queue::default(), Editor::default(), Instant::now());
        said(&mut q, &mut e, "là", 3, 3);
        q.expect(&mut e, Key::Home, now);
        q.search = None;
        assert!(q.prepare(&mut e, Key::Char('d'), now));
        said(&mut q, &mut e, "là", 0, 0);
        assert!(q.confirmed.is_none());
        assert!(!q.prepare(&mut e, Key::Char('d'), Instant::now()));
    }

    #[test]
    fn an_old_text_is_asked_about_at_once() {
        let (mut q, mut e, now) = (Queue::default(), Editor::default(), Instant::now());
        said(&mut q, &mut e, "l", 1, 1);
        typed(&mut q, &mut e, 'a');
        assert!(!q.unanswered(now));
        // The caret is new, the text is not.
        said(&mut q, &mut e, "l", 2, 2);
        assert!(q.deadline.is_some());
        assert!(q.unanswered(Instant::now() + SOON));
        said(&mut q, &mut e, "la", 2, 2);
        assert!(q.deadline.is_none() && !q.unanswered(now + PAUSE));
        assert_eq!(e.press(Key::Char('f')).text, "à");
    }

    #[test]
    fn a_selected_suggestion_is_not_part_of_the_word() {
        let (mut q, mut e, now) = (Queue::default(), Editor::default(), Instant::now());
        typed(&mut q, &mut e, 't');
        typed(&mut q, &mut e, 'a');
        said(&mut q, &mut e, "tam giác", 9, 2);
        assert!(q.deadline.is_none());
        assert_eq!(q.confirmed, Some(("ta".into(), 2)));
        // What the user selects stays selected.
        q.expect(&mut e, Key::Left, now);
        said(&mut q, &mut e, "tam", 3, 2);
        assert!(q.confirmed.is_none());
    }

    #[test]
    fn a_page_can_empty_the_field_between_two_letters() {
        let (mut q, mut e) = (Queue::default(), Editor::default());
        said(&mut q, &mut e, "đây ", 6, 6);
        typed(&mut q, &mut e, 'l');
        said(&mut q, &mut e, "l", 1, 1);
        assert!(q.deadline.is_none());
        assert_eq!(e.left(), "l");
    }

    #[test]
    fn a_shortcut_ends_the_word_unless_the_text_changes() {
        for (text, left) in [("nong", "x"), ("thêm nong", "thêm nõng")] {
            let (mut q, mut e, now) = (Queue::default(), Editor::default(), Instant::now());
            said(&mut q, &mut e, "nong", 4, 4);
            q.expect(&mut e, Key::Cancel, now);
            // Chromium says so after Ctrl+L, which selects all of it.
            let at = text.len() as u32;
            said(&mut q, &mut e, text, at, at);
            typed(&mut q, &mut e, 'x');
            assert_eq!(e.left(), left);
        }
    }
}
