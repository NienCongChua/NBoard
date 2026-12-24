//! KWin translates text-input-v2/v3 to input-method-v1. Forwarded key
//! events and text edits travel through different queues in the client.
use super::*;
use std::collections::VecDeque;
use std::time::Duration;

// A client that echoed an edit can stall for several frames before the
// next one. Keep that edit in order, but do not impose the longer timeout
// on clients that never report surrounding text.
const FIRST_REPLY: Duration = Duration::from_millis(100);
const EDIT_REPLY: Duration = Duration::from_millis(600);
const REFRESH: Duration = Duration::from_millis(35);
const PAUSE: Duration = Duration::from_millis(120);

// A client can accept commit_string while ignoring the preceding
// delete_surrounding_text. Only repair an exact insertion at the original
// caret. A suffix match alone could erase unrelated text after a click.
struct Insertion {
    text: String,
    start: usize,
    cursor: usize,
    end: usize,
    reports: u8,
    can_retry: bool,
}

impl Insertion {
    fn observe(&mut self, text: &str, cursor: u32, anchor: u32) -> bool {
        if cursor == anchor && cursor as usize == self.end && text == self.text {
            self.reports = self.reports.saturating_add(1);
            true
        } else {
            // KWin can repeat the original snapshot while a request is in
            // flight. Any other edit, cursor move or selection disarms the
            // retry, even if the old text later happens to reappear.
            self.can_retry &= self.reports == 0
                && cursor == anchor
                && cursor as usize == self.cursor
                && text.strip_prefix(&self.text[..self.cursor]) == Some(&self.text[self.end..]);
            self.reports = 0;
            false
        }
    }
}

#[derive(Default)]
pub(super) struct Queue {
    events: VecDeque<Event>,
    text: Option<(String, u32, u32)>,
    confirmed: Option<(String, usize)>,
    insertion: Option<Insertion>,
    empty_since: Option<Instant>,
    deadline: Option<Instant>,
    refreshing: bool,
    echoes_edits: bool,
    held_backspace: Option<u32>,
    last_key: Option<Instant>,
    selecting: bool,
    pending_mods: Option<Event>,
}

impl Queue {
    pub(super) fn push(&mut self, event: Event) {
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

    // KWin feeds forwarded masks back into the keyboard grab. A stale
    // Shift mask can hide the following physical press. Only publish a
    // depressed mask if the client will receive a matching raw key.
    pub(super) fn defer_mask(&mut self, event: Event) -> bool {
        self.pending_mods = match event {
            Event::Modifiers(_, down, ..) if down != 0 => Some(event),
            _ => None,
        };
        self.pending_mods.is_some()
    }

    pub(super) fn before_forward(&mut self, key: Option<(u32, u32)>) -> Option<Event> {
        if key.is_some_and(|(sym, _)| (0xffe1..=0xffee).contains(&sym)) {
            return None;
        }
        self.pending_mods.take()
    }

    pub(super) fn reset(&mut self) {
        self.text = None;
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
        self.text = (s.len() <= 4000).then(|| (s.to_owned(), cursor, anchor));
        if self.text.is_none() {
            self.confirmed = None;
            self.insertion = None;
            self.empty_since = None;
        }
    }

    pub(super) fn replacing(&mut self, bytes: usize, text: &str) {
        let Some((mut original, cursor)) = self.confirmed.take() else {
            return;
        };
        if text.is_empty()
            || bytes == 0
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
            reports: 0,
            can_retry: true,
        });
    }

    fn repair(&mut self, now: Instant) -> Option<(u32, CString)> {
        if self.text.is_some() || now >= self.deadline? {
            return None;
        }
        let insertion = self.insertion.as_mut()?;
        if !insertion.can_retry || insertion.reports < 2 {
            return None;
        }
        insertion.can_retry = false;
        let text = CString::new(&insertion.text[insertion.cursor..insertion.end]).ok()?;
        Some(((insertion.end - insertion.start) as u32, text))
    }

    pub(super) fn commit(&mut self, editor: &mut Editor) {
        let Some((text, cursor, anchor)) = self.text.take() else {
            return;
        };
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
                return;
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
        }
        self.deadline = None;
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
        if paused && !empty && !self.selecting && matches!(key, Key::Char(_)) {
            // GTK may still report the caret from before a click.
            self.refreshing = true;
            self.deadline = Some(now + REFRESH);
            return true;
        }
        if self.selecting {
            // Ctrl+A may be reported as two collapsed cursors.
            editor.reset();
            editor.press(Key::Select);
        }
        self.selecting = key == Key::Select;
        self.empty_since = None;
        if !matches!(key, Key::Char(_)) {
            self.confirmed = None;
        }
        if matches!(key, Key::Char(_) | Key::Backspace) {
            let timeout = if self.echoes_edits {
                EDIT_REPLY
            } else {
                FIRST_REPLY
            };
            self.deadline = Some(now + timeout);
        }
        false
    }

    fn waiting(&mut self, editor: &mut Editor, now: Instant) -> Option<Instant> {
        let deadline = self.deadline?;
        if now < deadline && self.events.len() < 512 {
            return Some(deadline);
        }
        if self.refreshing {
            self.last_key = Some(now);
            self.refreshing = false;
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
        loop {
            let q = self.kwin.as_mut()?;
            if let Some(release) = q.take_backspace_release() {
                self.deliver(release);
                continue;
            }
            let now = Instant::now();
            if let Some((bytes, text)) = q.repair(now) {
                wl_proxy_marshal(self.context, 5, -(bytes as i32), bytes);
                wl_proxy_marshal(self.context, 1, self.serial, text.as_ptr());
            }
            if let Some(deadline) = q.waiting(&mut self.editor, now) {
                return Some(deadline);
            }
            let event = q.events.pop_front()?;
            let key = match event {
                Event::Key(_, _, code, 1) if !self.protected && !self.disabled => self
                    .layout
                    .key(code)
                    .filter(|(s, _)| !(0xffe1..=0xffee).contains(s))
                    .map(|(sym, flags)| Key::from_sym(sym, flags)),
                _ => None,
            };
            if key.is_some_and(|key| q.prepare(&mut self.editor, key, now)) {
                q.events.push_front(event);
                wl_proxy_marshal(self.context, 1, self.serial, name!(""));
                return q.deadline;
            }
            if let (Some(Key::Backspace), Event::Key(_, _, code, 1)) = (key, event) {
                q.held_backspace = Some(code);
            }
            self.deliver(event);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn replacement() -> (Queue, Editor) {
        let mut e = Editor::default();
        let mut q = Queue::default();
        let d = Key::Char('d');
        assert!(q.prepare(&mut e, d, Instant::now()));
        q.update("🙂 dầu ăn", 10, 10);
        q.commit(&mut e);
        assert!(!q.prepare(&mut e, d, Instant::now()));
        let action = e.press(d);
        q.replacing(action.bytes, &action.text);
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
        let (n, s) = q.repair(now).unwrap();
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
        assert!(!q.defer_mask(Event::Modifiers(3, 0, 0, 0, 0)));
        assert!(q.before_forward(Some((97, 0))).is_none());
        assert!(q.defer_mask(Event::Modifiers(4, 4, 0, 0, 0)));
        assert!(matches!(
            q.before_forward(Some((97, 4))),
            Some(Event::Modifiers(4, 4, ..))
        ));
        assert!(q.before_forward(Some((97, 4))).is_none());
    }

    #[test]
    fn focus_loss_discards_pending_input() {
        let mut im = Input::new(false);
        let mut q = Queue::default();
        q.push(Event::Key(1, 2, 30, 1));
        q.update("dầu", 5, 5);
        q.defer_mask(Event::Modifiers(3, 1, 0, 0, 0));
        im.kwin = Some(q);
        // No Wayland objects have been created in this test.
        unsafe { im.close() };
        let q = im.kwin.unwrap();
        assert!(q.events.is_empty() && q.text.is_none() && q.pending_mods.is_none());
    }
}
