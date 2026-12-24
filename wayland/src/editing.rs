//! Wayland offsets are bytes, the composer reports Unicode scalar counts.
//! Keep just the last few expected suffixes so an echo of a previous key
//! cannot roll back a burst of keystrokes.
use nboard::{Key, Session};
use std::collections::VecDeque;

#[derive(Default)]
pub struct Editor {
    input: Session,
    expected: VecDeque<String>,
}

pub struct Action {
    pub bytes: usize,
    pub count: usize,
    pub text: String,
    pub forward: bool,
}

fn suffix(left: &str) -> &str {
    let start = left.char_indices().rev().nth(15).map_or(0, |(i, _)| i);
    &left[start..]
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
                    left.ends_with(suffix(predicted))
                }
            })
    }

    // A direct caret query is authoritative even if the same word also
    // happens to appear in the list of unconfirmed compositor echoes.
    pub fn refresh_prefix(&mut self, text: &str) {
        self.expected.clear();
        self.input.sync_partial(text, false);
    }

    pub fn sync(&mut self, text: &str, cursor: u32, anchor: u32) {
        let (cursor, anchor) = (cursor as usize, anchor as usize);
        if !text.is_char_boundary(cursor) || !text.is_char_boundary(anchor) {
            self.reset();
            return;
        }
        let (left, right) = text.split_at(cursor);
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

    pub fn press(&mut self, key: Key) -> Action {
        let left = self.input.prefix();
        let start = left.char_indices().rev().nth(31).map_or(0, |(i, _)| i);
        let mut before = left[start..].to_owned();
        let mut result = self.input.press(key);
        let n = result.remove;
        if n > before.chars().count() {
            self.reset();
            return Action {
                bytes: 0,
                count: 0,
                text: String::new(),
                forward: true,
            };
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
        Action {
            bytes: original - before.len(),
            count: n,
            text: result.text,
            forward: result.forward,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
}
