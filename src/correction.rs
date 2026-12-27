//! Corrections to existing text. Keep the widget's exact spelling for all
//! offsets, and normalize only the short syllable passed to the Telex rules.
use super::{charset, letter, telex, Change, Edit, Key, Method, Session, HISTORY};

fn combining(c: char) -> bool {
    matches!(
        c,
        '\u{300}'
            | '\u{301}'
            | '\u{302}'
            | '\u{303}'
            | '\u{306}'
            | '\u{309}'
            | '\u{31b}'
            | '\u{323}'
            | '\u{335}'
    )
}

pub(super) fn part(c: char) -> bool {
    letter(c) || combining(c)
}

impl Session {
    /// A synthetic Backspace may erase a whole grapheme. Never send a
    /// sequence counted in scalars across a decomposed Vietnamese syllable.
    pub fn press_backspace_client(&mut self, key: Key) -> Edit {
        if matches!(key, Key::Char(_))
            && self
                .left
                .rsplit(|ch| !part(ch))
                .next()
                .is_some_and(|word| word.contains(combining))
        {
            self.observe(key);
            return Edit::PASS;
        }
        self.press(key)
    }

    /// The same for a client that is sent Delete as well. The second result
    /// is how many characters to delete after the caret. Delete erases marks
    /// together with their letter, so there must be none.
    pub fn press_delete_client(&mut self, key: Key) -> (Edit, usize) {
        let marks = |ch: &&char| part(**ch) && !combining(**ch);
        let plain = self.right.iter().rev().find(|ch| !marks(ch));
        let word = self.left.rsplit(|ch| !part(ch)).next().unwrap_or("");
        if word.contains(combining) || plain.is_some_and(|ch| combining(*ch)) {
            return (self.press_backspace_client(key), 0);
        }
        self.press_range(key)
    }

    /// Like press, for an authoritative surrounding-text snapshot. The
    /// second result is how many scalar values to delete AFTER the caret,
    /// in the same operation as Edit::remove. Insert at the start of that
    /// range. Only use with a client that accepts two-sided deletion.
    pub fn press_range(&mut self, key: Key) -> (Edit, usize) {
        self.press_inner(key, true)
    }

    fn inside_vowels(&self, c: char) -> bool {
        matches!(
            c.to_ascii_lowercase(),
            's' | 'f' | 'r' | 'x' | 'j' | 'z' | '0'..='5'
        ) && self.left.ends_with(|v| telex::is_vowel(v) || combining(v))
    }

    /// For a prefix-only snapshot which can be extended on demand. Skip
    /// the second query during ordinary typing and at word boundaries.
    pub fn press_with_suffix(
        &mut self,
        key: Key,
        read: impl FnOnce() -> Option<String>,
    ) -> (Edit, usize) {
        if !self.selection && !self.tracked && matches!(key, Key::Char(c) if self.inside_vowels(c))
        {
            if let Some(right) = read() {
                self.right.clear();
                self.right.extend(right.chars().take(HISTORY));
                self.right.reverse();
                self.end_known = false;
                return self.press_range(key);
            }
        }
        (self.press(key), 0)
    }

    pub(super) fn correction(&mut self, key: Key, across: bool) -> Option<(Edit, usize)> {
        let Key::Char(c) = key else { return None };
        if self.selection
            || self.tracked
            || self.literal
            || self.replacement.is_some()
            || self.left.is_empty()
            || !matches!(
                c.to_ascii_lowercase(),
                'a' | 'e' | 'o' | 'w' | 'd' | 's' | 'f' | 'r' | 'x' | 'j' | 'z' | '0'..='9'
            )
        {
            return None;
        }
        let next = self.right.last().copied();
        let middle =
            self.inside_vowels(c) && next.is_some_and(|v| telex::is_vowel(v) || combining(v));
        let raw = self.left.rsplit(|ch| !part(ch)).next()?;
        // A Vietnamese base plus shape and tone is at most three
        // scalars (at most seven bytes with a precomposed base).
        if raw.is_empty() || raw.len() > telex::LIMIT * 7 || !(middle || raw.contains(combining)) {
            return None;
        }
        let at = self.left.len() - raw.len();
        let rules = self.rules();
        if rules.code && super::english::code(&self.before(at)) {
            return None;
        }
        let left = &self.left[at..];
        let right: String = if middle {
            self.right
                .iter()
                .rev()
                .copied()
                .take_while(|ch| part(*ch))
                .take(telex::LIMIT * 3 + 1)
                .collect()
        } else {
            String::new()
        };
        let word = charset::compose(&[left, &right].concat());
        if !word.chars().all(letter) {
            return None;
        }
        let change = match rules.method {
            Method::Vni => telex::type_digit(&word, c, rules.modern_tone)?,
            _ if c.is_ascii_alphabetic() => telex::type_letter(&word, c, rules.modern_tone),
            _ => return None,
        };
        let mut new = match change {
            Change::Replace(new) => new,
            Change::Literal(new) | Change::DoubleO(new) if right.is_empty() => new,
            Change::Literal(_) if middle => {
                // A repeated mark inside an existing nucleus should not
                // move a literal key to the end of the word.
                self.observe(key);
                return Some((Edit::PASS, 0));
            }
            _ => return None,
        };
        // Leave the unchanged end (including final consonants) in place.
        let keep = right
            .chars()
            .rev()
            .zip(new.chars().rev())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum::<usize>();
        let after = right[..right.len() - keep].chars().count();
        if after > 0 && !across {
            // A prefix-only backend must not put a second tone on the
            // previous vowel or simulate moving the caret.
            self.observe(key);
            return Some((Edit::PASS, 0));
        }
        new.truncate(new.len() - keep);
        let edit = Edit::replace(left, &new, false);
        self.left.truncate(at);
        self.left.push_str(&new);
        self.right.truncate(self.right.len() - after);
        self.forget_spelling();
        self.undo = None;
        self.guessed = None;
        Some((edit, after))
    }
}
