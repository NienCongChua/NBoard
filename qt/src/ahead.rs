//! Which reports of a Qt program are out of date.
//!
//! A program that does not wait for the answer to a key can be several keys
//! behind. It then reports texts from before the latest edits, and to go on
//! from one of those would put the next edit in the wrong place.
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// This much of the text before the caret tells one state from another.
const TAIL: usize = 48;
/// A program that has not caught up by then has changed the text itself.
const LATE: Duration = Duration::from_secs(4);

fn tail(text: &str) -> &str {
    let start = text.char_indices().rev().nth(TAIL - 1);
    start.map_or(text, |(i, _)| &text[i..])
}

#[derive(Default)]
pub struct Ahead {
    /// The text before the caret after all that was sent, if that is known.
    left: Option<String>,
    /// The texts on the way there, the one reported last at the front.
    sent: VecDeque<String>,
    last: Option<Instant>,
}
impl Ahead {
    fn push(&mut self, left: String) {
        self.sent.push_back(tail(&left).to_owned());
        if self.sent.len() > 200 {
            self.sent.pop_front();
        }
        self.left = Some(left);
    }
    /// Characters are erased, and then text is written.
    pub fn edit(&mut self, remove: usize, text: &str, now: Instant) {
        self.last = Some(now);
        let Some(mut left) = self.left.take() else {
            return;
        };
        if remove > 0 {
            let end = left.char_indices().rev().nth(remove - 1);
            left.truncate(end.map_or(0, |(i, _)| i));
            self.push(left.clone());
        }
        if !text.is_empty() {
            left.push_str(text);
            self.push(left);
        } else {
            self.left = Some(left);
        }
    }
    /// A key whose effect only the program knows, such as an arrow or Tab.
    pub fn unknown(&mut self, now: Instant) {
        self.last = Some(now);
        self.left = None;
    }
    /// Whether this text before the caret, or before the selection, is news.
    pub fn hear(&mut self, left: &str, now: Instant) -> bool {
        let late = |last| now.saturating_duration_since(last) > LATE;
        if self.last.map_or(true, late) {
            self.sent.clear();
        }
        if let Some(at) = self.sent.iter().position(|old| old == tail(left)) {
            self.sent.drain(..at);
            if self.sent.len() > 1 || self.left.is_none() {
                return false;
            }
        }
        self.sent.clear();
        self.push(left.to_owned());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_from_before_the_last_edits_is_no_news() {
        let now = Instant::now();
        let mut ahead = Ahead::default();
        assert!(ahead.hear("", now));
        for (remove, text) in [(0, "v"), (0, "i"), (0, "e"), (1, "ê"), (0, "t")] {
            ahead.edit(remove, text, now);
        }
        // Each is said twice, and one between the two steps of an edit.
        for old in ["", "v", "v", "vie", "vie", "vi", "viê"] {
            assert!(!ahead.hear(old, now), "{old}");
        }
        assert!(ahead.hear("viêt", now));
        // Nothing is on its way: the caret was moved with the mouse.
        assert!(ahead.hear("vi", now));
        ahead.edit(0, "x", now);
        // The program replaced the word.
        assert!(ahead.hear("via ", now));
        // The same text again later on is still the old one at first.
        ahead.edit(1, "", now);
        ahead.edit(0, " ", now);
        assert!(!ahead.hear("via ", now) && !ahead.hear("via", now));
        // After Tab the old field does not count, and the next one does.
        ahead.edit(0, "b", now);
        ahead.unknown(now);
        assert!(!ahead.hear("via b", now));
        assert!(ahead.hear("", now));
        // It never got there.
        ahead.edit(0, "a", now);
        assert!(!ahead.hear("", now) && ahead.hear("", now + LATE * 2));
    }

    /// Whatever is typed, only the text after all of it is news.
    #[test]
    fn only_the_last_of_many_texts_is_news() {
        let mut seed = 0x2a5a5u64;
        let mut random = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as usize % n
        };
        let now = Instant::now();
        for _ in 0..2_000 {
            let mut ahead = Ahead::default();
            let mut text = String::new();
            assert!(ahead.hear("", now));
            let mut states = Vec::new();
            for _ in 0..random(60) + 1 {
                let remove = random(3).min(text.chars().count());
                let new = ["a", "ê", "🙂", "", " "][random(5)];
                ahead.edit(remove, new, now);
                if remove > 0 {
                    for _ in 0..remove {
                        text.pop();
                    }
                    states.push(text.clone());
                }
                text += new;
                states.push(text.clone());
            }
            for old in &states {
                // The same text may come up twice on the way.
                let news = ahead.hear(old, now);
                assert!(!news || *old == text, "{old:?} before {text:?}");
                if news {
                    break;
                }
            }
        }
    }
}
