//! Wayland offsets are bytes, the composer reports Unicode scalar counts.
//! Keep just the last few expected suffixes so an echo of a previous key
//! cannot roll back a burst of keystrokes.
use nboard::{Key, Session};
use std::collections::VecDeque;

#[derive(Clone, Default)]
pub struct Editor {
    input: Session,
    expected: VecDeque<String>,
    /// The space before the caret is U+00A0 in the field, one byte more.
    hard: bool,
}

pub struct Action {
    pub bytes: usize,
    pub count: usize,
    pub text: String,
    pub forward: bool,
}

/// How the client lets its text be changed.
#[derive(Clone, Copy)]
enum By {
    /// It is told how much to delete before the caret.
    Left,
    /// And after it.
    Range,
    /// It is sent keys that delete.
    Backspace,
    #[allow(dead_code)]
    Delete,
}

fn suffix(left: &str) -> &str {
    let start = left.char_indices().rev().nth(15).map_or(0, |(i, _)| i);
    &left[start..]
}

/// The page emptied the field between two of the letters typed, and only the
/// later ones are left: all of them have arrived.
#[allow(dead_code)]
pub fn emptied(left: &str, typed: &str) -> bool {
    let first = typed.chars().next();
    !left.is_empty() && !left.starts_with(|c| Some(c) == first) && typed.ends_with(left)
}

impl Editor {
    pub fn reset(&mut self) {
        self.input.clear();
        self.expected.clear();
    }

    pub fn confirmed(&self, text: &str, cursor: u32, anchor: u32) -> bool {
        let predicted = self.input.prefix();
        cursor == anchor
            && text.get(..cursor as usize).is_some_and(|left| {
                if predicted.is_empty() {
                    left.is_empty()
                } else {
                    // Web pages keep a space at the end as U+00A0.
                    let plain = |text: &str| suffix(text).replace('\u{a0}', " ");
                    left.ends_with(suffix(predicted)) || plain(left).ends_with(&plain(predicted))
                }
            })
    }

    // A direct caret query is authoritative even if the same word also
    // happens to appear in the list of unconfirmed compositor echoes.
    #[allow(dead_code)]
    pub fn refresh_word(&mut self, left: &str, right: &str) {
        self.expected.clear();
        self.input.sync_word(left, right);
    }

    pub fn sync(&mut self, text: &str, cursor: u32, anchor: u32) {
        let (cursor, anchor) = (cursor as usize, anchor as usize);
        if !text.is_char_boundary(cursor) || !text.is_char_boundary(anchor) {
            self.reset();
            return;
        }
        let (left, right) = text.split_at(cursor);
        self.hard = cursor == anchor
            && left.ends_with('\u{a0}')
            && self.input.prefix().ends_with(' ')
            && self.confirmed(text, cursor as u32, anchor as u32);
        if self.hard {
            // Backspace can still undo the last word.
            self.expected.clear();
            return;
        }
        if cursor == anchor {
            let tail = suffix(left);
            if let Some(i) = self.expected.iter().position(|v| v == tail) {
                self.expected.drain(..=i);
                if !self.expected.is_empty() {
                    return;
                }
            }
        }
        self.expected.clear();
        self.input.sync(left, right, cursor != anchor);
    }

    pub fn vim_command(&mut self, key: Key) -> bool {
        self.input.vim_command(key)
    }
    /// A new field: forget the old one, and Vim's mode there.
    pub fn focus(&mut self) {
        self.reset();
        self.input.vim_reset();
    }
    /// The report may show how the text was some keys ago.
    #[allow(dead_code)]
    pub fn echoes(&self, text: &str, cursor: u32, anchor: u32) -> bool {
        let left = text.get(..cursor as usize).unwrap_or_default();
        cursor == anchor
            && self.expected.iter().any(|v| {
                if v.is_empty() {
                    left.is_empty()
                } else {
                    left.ends_with(v.as_str())
                }
            })
    }
    /// The report shows the text as it will be, but it already was the same a
    /// few keys ago: after a letter, Space and Backspace. Only the later one
    /// of the two says that all keys arrived.
    #[allow(dead_code)]
    pub fn early(&mut self, text: &str, cursor: u32) -> bool {
        let tail = suffix(text.get(..cursor as usize).unwrap_or_default());
        let Some(first) = self.expected.iter().position(|v| v == tail) else {
            return false;
        };
        let early = self.expected.back().is_some_and(|v| v == tail)
            && self.expected.iter().skip(first).any(|v| v != tail);
        if early {
            self.expected.drain(..=first);
        }
        early
    }
    /// The field held another text than known when these letters were typed,
    /// and shows how it was before all or the last of them. They are still on
    /// their way, so they follow it. Returns `false` if all have arrived.
    #[allow(dead_code)]
    pub fn rebase(&mut self, text: &str, cursor: u32, typed: &str) -> bool {
        let Some(left) = text.get(..cursor as usize) else {
            return false;
        };
        let mut ends = typed.char_indices().map(|(i, _)| i).chain([typed.len()]);
        let done = ends.rfind(|&i| left.ends_with(&typed[..i]));
        let rest = &typed[done.unwrap_or(0)..];
        if rest.is_empty() || emptied(left, typed) {
            return false;
        }
        self.follow(text, cursor, rest);
        true
    }
    /// These letters are on their way to the caret of this text.
    #[allow(dead_code)]
    pub fn follow(&mut self, text: &str, cursor: u32, rest: &str) {
        let at = cursor as usize;
        let (Some(left), Some(right)) = (text.get(..at), text.get(at..)) else {
            return;
        };
        let mut whole = left.to_owned();
        self.reset();
        for c in rest.chars() {
            whole.push(c);
            self.expected.push_back(suffix(&whole).to_owned());
        }
        self.input.sync(&whole, right, false);
    }
    /// The text known before the caret.
    #[allow(dead_code)]
    pub fn left(&self) -> &str {
        self.input.prefix()
    }
    /// Characters known before the caret.
    #[allow(dead_code)]
    pub fn length(&self) -> usize {
        self.input.prefix().chars().count()
    }
    /// The application handles a key without NBoard: its report counts.
    #[allow(dead_code)]
    pub fn press_plain(&mut self) {
        self.expected.clear();
    }
    /// Convert the words in `typed` if they stand before the caret.
    #[allow(dead_code)]
    pub fn rescue(&mut self, typed: &mut Session) -> Option<Action> {
        let words = typed.prefix().to_owned();
        let before = self.input.prefix().strip_suffix(words.as_str())?;
        let joined =
            words.starts_with(char::is_alphanumeric) && before.ends_with(char::is_alphanumeric);
        if words.is_empty() || joined {
            return None;
        }
        let edit = typed.rescue();
        if edit.remove == 0 {
            return None;
        }
        let gone = words.chars().rev().take(edit.remove);
        let bytes = gone.map(char::len_utf8).sum();
        std::mem::swap(&mut self.input, typed);
        self.expected.clear();
        self.expected
            .push_back(suffix(self.input.prefix()).to_owned());
        Some(Action {
            bytes,
            count: edit.remove,
            text: edit.text,
            forward: false,
        })
    }
    pub fn press(&mut self, key: Key) -> Action {
        self.press_reported(key, None).0
    }

    // Only for clients that synthesize Backspace instead of sending
    // offsets. The GNOME backend includes this module but uses IBus.
    #[allow(dead_code)]
    pub fn press_backspace_client(&mut self, key: Key) -> Action {
        self.press_inner(key, By::Backspace).0
    }
    /// The same for a client that is sent Delete, too: how many graphemes to
    /// erase behind the caret.
    #[allow(dead_code)]
    pub fn press_delete_client(&mut self, key: Key) -> (Action, usize) {
        self.press_inner(key, By::Delete)
    }

    /// The returned slice is the exact additional text to erase on the
    /// right. Wayland counts its bytes, IBus its characters. Never erase
    /// across a selection, a stale echo or a locally predicted caret.
    pub fn press_reported<'a>(
        &mut self,
        key: Key,
        report: Option<&'a (String, u32, u32)>,
    ) -> (Action, &'a str) {
        let right = report.and_then(|(text, at, end)| {
            let i = *at as usize;
            if at != end
                || i >= text.len()
                || self.hard
                || !self.expected.is_empty()
                || !text.get(..i)?.ends_with(self.input.prefix())
            {
                return None;
            }
            let suffix = self.input.suffix();
            (!suffix.is_empty() && text[i..].starts_with(&suffix)).then_some(&text[i..])
        });
        let by = if right.is_some() { By::Range } else { By::Left };
        let (action, after) = self.press_inner(key, by);
        let right = right.unwrap_or_default();
        let bytes: usize = right.chars().take(after).map(char::len_utf8).sum();
        (action, &right[..bytes])
    }

    fn press_inner(&mut self, key: Key, by: By) -> (Action, usize) {
        let left = self.input.prefix();
        let start = left.char_indices().rev().nth(31).map_or(0, |(i, _)| i);
        let mut before = left[start..].to_owned();
        let (mut result, after) = match by {
            By::Left => (self.input.press(key), 0),
            By::Range => self.input.press_range(key),
            By::Backspace => (self.input.press_backspace_client(key), 0),
            By::Delete => self.input.press_delete_client(key),
        };
        let hard = std::mem::take(&mut self.hard);
        let n = result.remove;
        if n > before.chars().count() {
            self.reset();
            return (
                Action {
                    bytes: 0,
                    count: 0,
                    text: String::new(),
                    forward: true,
                },
                0,
            );
        }
        // Some clients echo every intermediate deletion. A single edit
        // can produce several such echoes followed by the final commit.
        let original = before.len();
        for _ in 0..n {
            before.pop();
            self.expected.push_back(suffix(&before).to_owned());
        }
        if result.forward && (n != 0 || !result.text.is_empty()) {
            if let Key::Char(c) = key {
                result.text.push(c);
                result.forward = false;
            }
        }
        if matches!(key, Key::Char(_) | Key::Backspace | Key::Left | Key::Right) {
            self.expected
                .push_back(suffix(self.input.prefix()).to_owned());
            while self.expected.len() > 128 {
                self.expected.pop_front();
            }
        } else {
            self.expected.clear();
        }
        (
            Action {
                bytes: original - before.len() + usize::from(hard && n > 0),
                count: n,
                text: result.text,
                forward: result.forward,
            },
            after,
        )
    }
}

/// What happens in a field while Vietnamese is off: the keys, and the text
/// the application reports. Switching on can then convert the last words.
#[allow(dead_code)]
#[derive(Default)]
pub struct Aside {
    typed: Session,
    last: Option<std::time::Instant>,
    heard: Option<(String, u32, u32)>,
    /// The application reported some text since then.
    reported: bool,
}
#[allow(dead_code)]
impl Aside {
    pub fn clear(&mut self) {
        self.typed.clear();
        self.heard = None;
        self.reported = false;
    }
    pub fn key(&mut self, key: Key) {
        self.typed.observe(key);
        self.last = Some(std::time::Instant::now());
    }
    /// Whether there is something to convert, should a report confirm it.
    pub fn asks(&self) -> bool {
        !self.typed.prefix().trim().is_empty()
    }
    /// No report confirms the words, but none denies them either: some
    /// applications say nothing, or say it much later. The keys went there a
    /// moment ago, so convert them from memory.
    pub fn trust(&mut self, editor: &mut Editor) -> Option<Action> {
        let recent = self.last.is_some_and(|t| t.elapsed().as_secs() < 8);
        let words = self.typed.prefix().to_owned();
        let denied = self.heard.take().is_some_and(|(text, cursor, anchor)| {
            let left = text.get(..cursor as usize).unwrap_or_default();
            let part = words
                .char_indices()
                .skip(1)
                .any(|(i, _)| left.ends_with(&words[..i]));
            cursor != anchor || !(left.is_empty() || part || left.ends_with(&words))
        });
        if !recent || denied {
            self.clear();
            return None;
        }
        let n = words.len() as u32;
        self.hear(&words, n, n);
        let action = self.finish(editor);
        self.clear();
        action
    }
    /// How long to wait for a report before `trust`. An application that
    /// reports may be busy, and would get the keys and the text out of order.
    pub fn patience(&self, reliable: bool) -> std::time::Duration {
        std::time::Duration::from_millis(if self.reported && reliable { 500 } else { 60 })
    }
    pub fn reported(&self) -> bool {
        self.reported
    }
    pub fn news(&self) -> bool {
        self.heard.is_some()
    }
    pub fn hear(&mut self, text: &str, cursor: u32, anchor: u32) {
        self.reported |= !text.is_empty();
        self.heard = (text.len() <= 4000).then(|| (text.to_owned(), cursor, anchor));
    }
    /// Vietnamese is on again. Without a report that ends with the typed
    /// words, nothing is known and nothing is changed.
    pub fn finish(&mut self, editor: &mut Editor) -> Option<Action> {
        editor.reset();
        let mut typed = self.typed.clone();
        let (text, cursor, anchor) = self.heard.take()?;
        if cursor != anchor {
            return None;
        }
        editor.sync(&text, cursor, anchor);
        let action = editor.rescue(&mut typed);
        if action.is_none() {
            editor.reset();
        } else {
            self.clear();
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_that_delete_reach_both_sides_of_the_caret() {
        // The letters before and after the caret, a key, and what is there.
        for (left, right, key, count, after, text, forward) in [
            ("ti", "ếng", 'f', 0, 1, "ề", false),
            ("ti", "ếng", 'z', 0, 1, "ê", false),
            ("d", "ầu", 'd', 1, 0, "đ", false),
            ("tiê", "ng", 's', 1, 0, "ế", false),
            ("ti", "", 's', 1, 0, "í", false),
            // Delete takes the whole grapheme. Never split one.
            ("ti", "e\u{302}\u{301}ng", 'f', 0, 1, "ề", false),
            ("tie", "\u{302}\u{301}ng", 'f', 0, 0, "", true),
            ("ho\u{301}", "a", 'f', 2, 0, "ò", false),
        ] {
            let mut editor = Editor::default();
            editor.refresh_word(left, right);
            let (action, behind) = editor.press_delete_client(Key::Char(key));
            assert_eq!(
                (action.count, behind, &*action.text, action.forward),
                (count, after, text, forward),
                "{left}|{right} {key}"
            );
        }
    }

    #[test]
    fn erase_across_the_caret_only_after_a_matching_report() {
        let at = "🙂 ti".len() as u32;
        let report = ("🙂 tiếng cuối".to_owned(), at, at);
        let mut e = Editor::default();
        e.sync(&report.0, at, at);
        for wrong in [
            ("🙂 tiếng cuối".into(), at, at + 3),
            ("🙂 tiên".into(), at, at),
            ("🙂 taếng cuối".into(), at, at),
            (report.0.clone(), 2, 2),
        ] {
            let (a, right) = e.clone().press_reported(Key::Char('f'), Some(&wrong));
            assert!(right.is_empty() && a.forward && a.bytes == 0);
        }
        let (a, right) = e.press_reported(Key::Char('f'), Some(&report));
        assert_eq!((a.bytes, right, a.text.as_str()), (0, "ế", "ề"));
        assert_eq!(right.len(), 3);
        assert_eq!(e.left(), "🙂 tiề");
        assert!(e.press_reported(Key::Char('s'), Some(&report)).1.is_empty());
    }

    #[test]
    fn a_space_at_the_end_of_a_web_field_is_confirmed() {
        let mut editor = Editor::default();
        editor.sync("tiếng", 7, 7);
        editor.press(Key::Char(' '));
        assert!(editor.confirmed("tiếng\u{a0}", 9, 9));
        assert!(!editor.confirmed("tiếng", 7, 7));

        // Backspace after a corrected word brings the keys back.
        let mut editor = Editor::default();
        for c in "coongty ".chars() {
            editor.press(Key::Char(c));
        }
        editor.sync("công ty\u{a0}", 10, 10);
        let undo = editor.press(Key::Backspace);
        assert_eq!((undo.bytes, undo.text.as_str()), (9, "oongty"));
    }

    #[test]
    fn the_same_text_from_before_is_not_a_confirmation() {
        let mut editor = Editor::default();
        editor.sync("thuo", 4, 4);
        for key in [Key::Char('w'), Key::Char(' '), Key::Backspace] {
            editor.press(key);
        }
        assert!(editor.confirmed("thuơ", 5, 5));
        assert!(editor.early("thuơ", 5));
        assert!(!editor.early("thuơ ", 6));
        assert!(!editor.early("thuơ", 5));
        // A letter that is only reported twice is no reason to wait.
        let mut editor = Editor::default();
        editor.sync("th", 2, 2);
        editor.press(Key::Char('u'));
        assert!(!editor.early("thu", 3));
    }

    #[test]
    fn letters_on_their_way_follow_an_old_report() {
        let mut editor = Editor::default();
        editor.sync("tiếng ", 8, 8);
        for c in "xin".chars() {
            editor.press(Key::Char(c));
        }
        // The field was emptied before, and only says so now.
        assert!(editor.rebase("", 0, "xin"));
        assert_eq!(editor.left(), "xin");
        assert!(editor.echoes("xi", 2, 2) && editor.confirmed("xin", 3, 3));
        assert!(editor.rebase("một x", 7, "xin"));
        assert_eq!(editor.left(), "một xin");
        assert_eq!(editor.press(Key::Char('f')).text, "ìn");
        assert!(!editor.rebase("một xin", 9, "xin"));
    }

    #[test]
    fn switching_on_converts_only_confirmed_words() {
        let typing = |report: &str| {
            let (mut aside, mut e) = (Aside::default(), Editor::default());
            for c in "tieengs vieetj".chars() {
                aside.key(Key::Char(c));
            }
            let n = report.len() as u32;
            aside.hear(report, n, n);
            aside.finish(&mut e).map(|a| (a.bytes, a.count, a.text))
        };
        let (bytes, count, text) = typing("đã gõ tieengs vieetj").unwrap();
        assert_eq!(bytes, count);
        let kept = &"tieengs vieetj"[..14 - bytes];
        assert_eq!(format!("{kept}{text}"), "tiếng việt");
        // Late, elsewhere, or joined to an older word.
        for report in ["tieengs vieet", "", "atieengs vieetj"] {
            assert!(typing(report).is_none(), "{report}");
        }
    }
    #[test]
    fn silence_is_trusted_but_other_text_is_not() {
        for (report, ok) in [
            (None, true),
            (Some(""), true),
            (Some("tieen"), true),
            (Some("trang khác"), false),
        ] {
            let (mut aside, mut e) = (Aside::default(), Editor::default());
            for c in "tieengs".chars() {
                aside.key(Key::Char(c));
            }
            if let Some(text) = report {
                aside.hear(text, text.len() as u32, text.len() as u32);
            }
            assert_eq!(aside.trust(&mut e).is_some(), ok, "{report:?}");
            assert!(!aside.asks());
        }
    }
    #[test]
    fn cursor_bytes_and_selection() {
        let mut e = Editor::default();
        let i = "🙂 dầu".len() as u32;
        e.sync("🙂 dầu ăn", i, i);
        let a = e.press(Key::Char('d'));
        assert_eq!((a.bytes, a.text.as_str()), (5, "đầu"));
        e.sync("🙂 đầu ăn", i + 1, i + 1);
        let a = e.press(Key::Char('s'));
        assert_eq!((a.bytes, a.text.as_str()), (4, "ấu"));
        e.sync("🙂 dầu ăn", i, 5);
        assert!(e.press(Key::Char('d')).forward);
        e.sync("🙂 dầu ăn", 2, 2);
        assert!(e.press(Key::Char('s')).forward);
    }

    #[test]
    fn late_echo_does_not_erase_newer_keys() {
        let mut e = Editor::default();
        for ch in "daauf ".chars() {
            e.press(Key::Char(ch));
        }
        for word in ["d", "da", "d", "dâ", "dâu", "dâ", "d", "dầu"] {
            let n = word.len() as u32;
            e.sync(word, n, n);
        }
        e.press(Key::Backspace);
        let a = e.press(Key::Char('d'));
        assert_eq!((a.bytes, a.text.as_str()), (5, "đầu"));
    }

    /// An application that is any number of keys behind, and leaves out some
    /// of its reports, still gets the text that a quick one gets.
    #[test]
    fn reports_from_before_never_change_the_result() {
        let mut seed = 0x1a5a5u64;
        let mut random = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as usize % n
        };
        let keys: Vec<char> = "aaeeoouwwddsfrxjnghtivyc  \u{8}\u{8}.🙂".chars().collect();
        for _ in 0..4_000 {
            let start = ["", "đã gõ ", "🙂 tiê", "a"][random(4)];
            let rest = ["", " sau", "ng"][random(3)];
            let (mut quick, mut slow) = (Editor::default(), Editor::default());
            let (mut a, mut b) = (start.to_owned(), start.to_owned());
            let n = start.len() as u32;
            quick.sync(&format!("{start}{rest}"), n, n);
            slow.sync(&format!("{start}{rest}"), n, n);
            let mut reports = VecDeque::new();
            let mut typed = String::new();
            for _ in 0..random(40) {
                let c = keys[random(keys.len())];
                typed.push(c);
                let key = if c == '\u{8}' {
                    Key::Backspace
                } else {
                    Key::Char(c)
                };
                for (editor, text, lags) in [(&mut quick, &mut a, false), (&mut slow, &mut b, true)]
                {
                    let action = editor.press(key);
                    assert!(action.bytes <= text.len(), "{typed:?}");
                    let kept = text.len() - action.bytes;
                    assert!(text.is_char_boundary(kept), "{typed:?}");
                    assert_eq!(text[kept..].chars().count(), action.count);
                    text.truncate(kept);
                    if lags && action.bytes > 0 {
                        reports.push_back(text.clone());
                    }
                    text.push_str(&action.text);
                    if action.forward {
                        match key {
                            Key::Char(c) => text.push(c),
                            _ => drop(text.pop()),
                        }
                    }
                    if lags {
                        reports.push_back(text.clone());
                    }
                }
                assert_eq!(a, b, "{start:?} {typed:?}");
                while !reports.is_empty() && random(3) > 0 {
                    let text = reports.pop_front().unwrap();
                    if random(4) > 0 {
                        let n = text.len() as u32;
                        slow.sync(&(text + rest), n, n);
                    }
                }
            }
        }
    }

    #[test]
    fn a_page_empties_a_field_between_two_letters() {
        assert!(super::emptied("l", "đây l"));
        assert!(super::emptied("là", "đây là"));
        // All of it is there, or it is another text.
        for left in ["", "đây l", "đ", "m"] {
            assert!(!super::emptied(left, "đây l"), "{left}");
        }
    }
}
