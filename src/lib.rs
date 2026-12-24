//! A deterministic, per-field editing session. No timer, global key listener,
//! clipboard, dictionary, or background tasks are needed by the composer.
#![forbid(unsafe_code)]
mod telex;
use telex::{letter, Change};

const HISTORY: usize = 512;
const RAW_LIMIT: usize = 64;
// `keys` only needs to support a local Backspace retry, never a whole
// pasted or auto-repeated word. Longer runs stop recording it.
const KEYS_LIMIT: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
    Select,
    Break,
    Cancel,
}

impl Key {
    /// X11, GDK and xkbcommon share these keysyms. Navigation on the keypad
    /// has its own symbol range, independent of the hardware layout.
    pub fn from_sym(sym: u32, state: u32) -> Self {
        let nav = match sym {
            0xff51 | 0xff96 => Self::Left,
            0xff53 | 0xff98 => Self::Right,
            0xff50 | 0xff95 => Self::Home,
            0xff57 | 0xff9c => Self::End,
            0xff52 | 0xff54 | 0xff55 | 0xff56 | 0xff97 | 0xff99 | 0xff9a | 0xff9b => Self::Cancel,
            _ => Self::Break,
        };
        if (state & 1 != 0 && nav != Self::Break) || (state & 4 != 0 && matches!(sym, 65 | 97)) {
            return Self::Select;
        }
        if state & (4 | 8 | 64 | 128 | 0x1c00_0000) != 0 {
            return Self::Cancel;
        }
        if nav != Self::Break {
            return nav;
        }
        match sym {
            0xff08 => Self::Backspace,
            0xffff | 0xff9f => Self::Delete,
            0xff0d | 0xff8d | 0xff09 | 0xfe20 => Self::Break,
            32..=126 => Self::Char(char::from_u32(sym).unwrap()),
            _ => Self::Cancel,
        }
    }
}

/// Replace the indicated number of Unicode scalar values immediately before
/// the caret, then optionally let the application process the physical key.
#[derive(Debug, PartialEq, Eq)]
pub struct Edit {
    pub remove: usize,
    pub text: String,
    pub forward: bool,
}
impl Edit {
    pub const PASS: Self = Self {
        remove: 0,
        text: String::new(),
        forward: true,
    };
    fn common_bytes(old: &str, new: &str) -> usize {
        old.chars()
            .zip(new.chars())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum()
    }
    fn replace(old: &str, new: &str, forward: bool) -> Self {
        let common = Self::common_bytes(old, new);
        Self {
            remove: old[common..].chars().count(),
            text: new[common..].to_owned(),
            forward,
        }
    }
}

#[derive(Default)]
pub struct Session {
    left: String,
    right: Vec<char>,
    raw: String,
    // Unlike `raw`, never overwritten by an escape (Literal/DoubleO). Keeps
    // the actual keystrokes so a later Backspace can still replay them.
    keys: String,
    tracked: bool,
    literal: bool,
    selection: bool,
    replacement: Option<usize>,
    reopen: bool,
    // Once `keys` hits KEYS_LIMIT mid-word, stop recording entirely rather
    // than reusing a truncated prefix that no longer matches the word.
    overflowed: bool,
    // `left` reaches back to the start of the line, and `right` reaches the
    // end of it. Only then can Home or End move text between them. A client
    // that reports a single word, or none at all, leaves both unknown.
    start_known: bool,
    end_known: bool,
}

fn adjacent_qwerty(a: char, b: char) -> bool {
    let a = a.to_ascii_lowercase();
    let b = b.to_ascii_lowercase();
    ["qwertyuiop", "asdfghjkl", "zxcvbnm"].iter().any(|row| {
        row.find(a)
            .zip(row.find(b))
            .is_some_and(|(i, j)| i.abs_diff(j) == 1)
    })
}

fn tail(input: &str) -> &str {
    input.rsplit(|c| !letter(c)).next().unwrap_or("")
}

/// Limit a browser context request to one Telex word and the spaces that
/// can be removed to reopen it. Do not include the rest of the field.
pub fn correction_prefix(input: &str) -> &str {
    let trimmed = input.trim_end_matches([' ', '\u{a0}']);
    &input[trimmed.len() - tail(trimmed).len()..]
}

impl Session {
    pub fn clear(&mut self) {
        self.left.clear();
        self.right.clear();
        self.selection = false;
        self.start_known = false;
        self.end_known = false;
        self.forget_spelling();
    }
    fn push_key(&mut self, c: char) {
        if self.overflowed {
            return;
        }
        // A click or paste can land the caret mid-word without any of the
        // preceding letters having gone through `type_letter`. Only start
        // recording from the first key of a tracked word, never mid-word.
        if self.keys.is_empty() && !(self.tracked && self.raw.chars().count() == 1) {
            return;
        }
        if self.keys.len() < KEYS_LIMIT {
            self.keys.push(c);
        } else {
            self.overflowed = true;
            self.keys.clear();
        }
    }
    fn forget_spelling(&mut self) {
        self.raw.clear();
        self.keys.clear();
        self.overflowed = false;
        self.tracked = false;
        self.literal = false;
        self.reopen = false;
        self.replacement = None;
    }
    pub fn prefix(&self) -> &str {
        &self.left
    }
    /// The known text after the caret, in reading order.
    pub fn suffix(&self) -> String {
        self.right.iter().rev().collect()
    }
    /// Both `prefix` and `suffix` reach the ends of the line or field.
    pub fn whole_line(&self) -> bool {
        self.start_known && self.end_known
    }
    fn word(&self) -> &str {
        tail(&self.left[self.replacement.unwrap_or(0)..])
    }

    /// Update from an authoritative application snapshot of the whole line
    /// or field. Unchanged spelling preserves the physical keystrokes even if
    /// a client reset its IM context.
    pub fn sync(&mut self, left: &str, right: &str, selection: bool) {
        self.import(left, right, selection, false);
    }

    fn import(&mut self, left: &str, right: &str, selection: bool, partial: bool) {
        if selection {
            self.clear();
            self.selection = true;
            return;
        }
        // Our own copy, the report, or both can be cut at the front.
        let cut = partial || !self.start_known || left.len() > HISTORY;
        self.start_known = left.len() <= HISTORY;
        self.end_known = right.chars().nth(HISTORY).is_none();
        let left = if left.len() > HISTORY {
            let mut start = left.len() - HISTORY;
            while !left.is_char_boundary(start) {
                start += 1
            }
            &left[start..]
        } else {
            left
        };
        let same_end = cut
            && !left.is_empty()
            && !self.left.is_empty()
            && (self.left.ends_with(left) || left.ends_with(&self.left));
        if self.left != left && same_end && self.replacement.is_none() && self.word() == tail(left)
        {
            // Only the length of the known text differs, so the user moved
            // nothing. Keep the keystrokes, even right after Backspace.
            self.left.clear();
            self.left.push_str(left);
        } else if self.left != left {
            // After replacing a selection we initially know only the inserted
            // letters. Keep their boundary if importing the old prefix would
            // make the initial consonants impossible (d + dầu). A valid
            // onset (t + iếng, d + ầu) still belongs to the same word.
            let inserted = self.word();
            let whole = tail(left);
            if self.replacement.is_some()
                && !inserted.is_empty()
                && whole.len() > inserted.len()
                && whole.ends_with(inserted)
                && telex::invalid_onset(whole)
            {
                self.replacement = Some(left.len() - inserted.len());
            } else if self.reopen || whole != inserted {
                self.forget_spelling()
            } else {
                self.replacement = None;
            }
            self.left.clear();
            self.left.push_str(left);
        }
        self.selection = false;
        self.right.clear();
        self.right.extend(right.chars().take(HISTORY));
        self.right.reverse();
    }

    /// Like `sync`, for a client that reports only some text before the
    /// caret, such as the current word. Home and End then forget the context
    /// instead of guessing what lies beyond it.
    pub fn sync_partial(&mut self, left: &str, selection: bool) {
        self.import(left, "", selection, true);
        self.start_known = false;
        self.end_known = false;
    }
    /// The client dropped all text before `kept`, the end of the prefix,
    /// without a key from the user: a web page can clear its field after
    /// each word. Unlike `sync`, keep the keystrokes of a word within
    /// `kept`, even right after Backspace. Returns false, changing
    /// nothing, when the prefix does not end with `kept`.
    pub fn retain_suffix(&mut self, kept: &str) -> bool {
        if self.selection || !self.left.ends_with(kept) {
            return false;
        }
        let start = self.left.len() - kept.len();
        if tail(&self.left).len() > kept.len() {
            // The start of the current word is gone as well.
            self.forget_spelling();
        }
        self.replacement = self.replacement.map(|index| index.saturating_sub(start));
        self.left.drain(..start);
        self.right.clear();
        self.start_known = false;
        self.end_known = false;
        true
    }
    fn trim(&mut self) {
        if self.left.len() > HISTORY {
            let mut start = self.left.len() - HISTORY * 3 / 4;
            while !self.left.is_char_boundary(start) {
                start += 1
            }
            self.replacement = self.replacement.map(|index| index.saturating_sub(start));
            self.left.drain(..start);
            self.start_known = false;
        }
        if self.right.len() > HISTORY {
            self.right.drain(..self.right.len() - HISTORY * 3 / 4);
            self.end_known = false;
        }
    }
    /// Finalize spelling without adding a separator or clearing the prefix.
    pub fn finish_word(&mut self) -> Edit {
        if !self.tracked || self.literal {
            self.forget_spelling();
            return Edit::PASS;
        }
        let word = self.word();
        let mut edit = Edit::PASS;
        if self.raw != word && !telex::valid(word) {
            edit = Edit::replace(word, &self.raw, true);
            self.left.truncate(self.left.len() - word.len());
            self.left.push_str(&self.raw);
        }
        self.forget_spelling();
        edit
    }
    // Backspace always deletes one visible character. If the next letter
    // corrects a typo, recover the spelling of the current word only.
    fn retry_after_delete(&mut self, c: char) -> Option<Edit> {
        let word = tail(&self.left);
        // Once the entire word is gone the next letter starts fresh,
        // even if it happens to be next to the previous tone key.
        if word.is_empty() {
            self.raw.clear();
            self.keys.clear();
            self.overflowed = false;
            return None;
        }
        let mistyped_key = self
            .keys
            .chars()
            .last()
            .is_some_and(|last| self.keys[..self.keys.len() - last.len_utf8()] == *word);
        if let Some(mistake) = self.keys.pop() {
            let mut before = Session::default();
            for ch in self.keys.chars() {
                before.type_letter(ch);
            }
            if before.left == word {
                // A physical letter was deleted. Keep the original Telex
                // spelling so later punctuation can restore an English word.
                self.raw = before.raw;
                self.keys = before.keys;
                self.tracked = before.tracked;
                self.literal = before.literal;
                return None;
            }
            self.raw.clear();
            self.keys.clear();
            // A mistyped Telex modifier can change a previous letter
            // instead of appending one. Only infer that mistake for a
            // neighbouring key on the same keyboard row.
            if adjacent_qwerty(mistake, c) {
                // A Latin prefix can continue as plain English even if
                // that combination is not a Vietnamese syllable.
                let unconverted = before.left.is_ascii();
                before.type_letter(c);
                if !telex::impossible(&before.left) || (unconverted && before.left.is_ascii()) {
                    return Some(self.adopt(before));
                }
            }
        }

        // A previous word boundary can have restored the raw spelling
        // ("vieet"). "viee" + j still needs a final c or t, so retain
        // its spelling for another check at the next boundary.
        if (2..=12).contains(&word.len()) && word.is_ascii() {
            let mut retry = Session::default();
            for ch in word.chars() {
                retry.type_letter(ch);
            }
            // A word that already settled into a complete Vietnamese
            // syllable (like "xoong") reads better as-is than replayed from
            // scratch with the new key.
            if telex::valid(word) {
                return None;
            }
            let recomposed = retry.left != word;
            if !mistyped_key && telex::has_tone(&retry.left) {
                return None;
            }
            retry.type_letter(c);
            if retry.tracked
                && !retry.literal
                && retry.left != retry.raw
                && (recomposed || telex::valid(&retry.left))
            {
                return Some(self.adopt(retry));
            }
        }
        None
    }

    fn adopt(&mut self, retry: Session) -> Edit {
        let word = tail(&self.left);
        let edit = Edit::replace(word, &retry.left, false);
        self.left.truncate(self.left.len() - word.len());
        self.left.push_str(&retry.left);
        self.raw = retry.raw;
        self.keys = retry.keys;
        self.tracked = retry.tracked;
        self.literal = retry.literal;
        edit
    }

    fn type_letter(&mut self, c: char) -> Edit {
        if std::mem::take(&mut self.reopen) {
            if let Some(edit) = self.retry_after_delete(c) {
                return edit;
            }
        }
        if self.literal {
            // "ww" is a plain w, and web addresses still start with "www".
            if c.eq_ignore_ascii_case(&'w')
                && self.raw.eq_ignore_ascii_case("w")
                && self.word().eq_ignore_ascii_case("w")
            {
                let text = String::from_iter([c, c]);
                self.left.push_str(&text);
                return Edit {
                    remove: 0,
                    text,
                    forward: false,
                };
            }
            self.left.push(c);
            self.push_key(c);
            return Edit::PASS;
        }
        let start = self.left.len() - self.word().len();
        if start == self.left.len() {
            self.forget_spelling();
            self.tracked = true;
        }
        if self.tracked && self.raw.len() == RAW_LIMIT {
            let edit = self.finish_word();
            self.left.push(c);
            self.literal = true;
            self.push_key(c);
            return edit;
        }
        if self.tracked {
            self.raw.push(c);
        }
        self.push_key(c);
        let word = &self.left[start..];
        let mut result = match telex::type_letter(word, c) {
            Change::Append => {
                let restore =
                    self.tracked && self.raw.len() > 1 && word != &self.raw[..self.raw.len() - 1];
                self.left.push(c);
                if restore {
                    let current = &self.left[start..];
                    if telex::impossible(current) {
                        let old = &current[..current.len() - 1];
                        let edit = Edit::replace(old, &self.raw, false);
                        self.left.truncate(self.left.len() - current.len());
                        self.left.push_str(&self.raw);
                        self.literal = true;
                        self.tracked = false;
                        return edit;
                    }
                }
                return Edit::PASS;
            }
            Change::Replace(s) => s,
            Change::DoubleO(s) => {
                // The third o undoes ô. Leave oo editable for "xoóng",
                // without restoring that third key at the next boundary.
                self.tracked = false;
                self.raw.clear();
                // Keep typo recovery for a syllable with an onset ("hooo" + "ij" -> "hội").
                if s.eq_ignore_ascii_case("oo") {
                    self.keys.clear();
                }
                s
            }
            Change::Literal(mut s) => {
                // A lone w wrote this ư, so repeating it gives back the w
                // and not a u that nobody typed: ww, tww.
                if self.tracked && !self.raw.contains(['u', 'U']) && c.eq_ignore_ascii_case(&'w') {
                    let mut end = s.char_indices().rev();
                    let (last, before) = (end.next(), end.next());
                    if let (Some((at, _)), Some((_, u @ ('u' | 'U')))) = (last, before) {
                        s.truncate(at - 1);
                        s.push(if u == 'U' { 'W' } else { 'w' });
                    }
                }
                let mut chars = self.raw.chars().rev();
                let last = chars.next();
                let prev = chars.next();
                let repeat = last
                    .zip(prev)
                    .is_some_and(|(a, b)| a.eq_ignore_ascii_case(&b));
                if self.tracked && !repeat {
                    // A shape key undid its own mark instead of repeating a
                    // key, not a clear double-key escape. Fall back to the
                    // raw keystrokes typed so far; the common-prefix logic
                    // below will turn this into the actual edit.
                    self.literal = true;
                    self.tracked = false;
                    self.raw.clone()
                } else {
                    // An escaped modifier belongs to the displayed text. Once
                    // "ass" has produced "as", the next s only appends one s.
                    // Remember that visible prefix across suffix deletions.
                    self.literal = true;
                    self.tracked = false;
                    self.raw.clear();
                    self.raw.push_str(&s);
                    // Keep typo recovery for a syllable with an onset ("maaa" + "sy" -> "mấy").
                    let bare_doubled_vowel =
                        s.eq_ignore_ascii_case("aa") || s.eq_ignore_ascii_case("ee");
                    if matches!(
                        c.to_ascii_lowercase(),
                        's' | 'f' | 'r' | 'x' | 'j' | 'd' | 'w'
                    ) || bare_doubled_vowel
                    {
                        // A tone, đ or horn key undid its own mark by
                        // repeating it. That is final: a later Backspace
                        // into this very escape must not revive the hidden
                        // mark from keystrokes that no longer apply.
                        self.keys.clear();
                    }
                    s
                }
            }
        };
        // Reuse the rendered string for the outgoing edit. The unchanged
        // prefix is already present both in our buffer and in the widget.
        let common = Edit::common_bytes(word, &result);
        let remove = word[common..].chars().count();
        result.drain(..common);
        self.left.truncate(start + common);
        self.left.push_str(&result);
        Edit {
            remove,
            text: result,
            forward: false,
        }
    }

    pub fn press(&mut self, key: Key) -> Edit {
        if self.selection {
            self.clear();
            if let Key::Char(c) = key {
                self.left.push(c);
                if c.is_ascii_alphabetic() {
                    self.replacement = Some(0);
                    self.tracked = true;
                    self.raw.push(c);
                    self.push_key(c);
                }
            }
            return Edit::PASS;
        }
        let mut edit = Edit::PASS;
        match key {
            Key::Char(c) if c.is_ascii_alphabetic() => edit = self.type_letter(c),
            Key::Char(c) => {
                edit = self.finish_word();
                self.left.push(c);
            }
            Key::Break => {
                edit = self.finish_word();
                self.clear();
            }
            Key::Cancel => self.clear(),
            Key::Select => {
                self.clear();
                self.selection = true;
            }
            Key::Backspace => {
                // A literal prefix already restored to the screen stays
                // literal while editing its suffix (visu -> vis -> visu).
                // Erasing into that prefix enables Telex corrections again.
                if self.literal && !self.raw.is_empty() {
                    let word = self.word();
                    if word.len() > self.raw.len() && word.starts_with(&self.raw) {
                        self.left.pop();
                        self.keys.pop();
                        return Edit::PASS;
                    }
                }
                self.replacement = None;
                // Retain at most one short, locally typed spelling until
                // the next key. A second deletion or navigation cancels it.
                if !self.tracked || !(2..=12).contains(&self.raw.len()) {
                    self.raw.clear();
                }
                // A second consecutive Backspace (the first already left
                // `reopen` set without a letter in between) has no single
                // mistyped key left to recover; stop remembering keystrokes.
                if self.reopen {
                    self.keys.clear();
                }
                self.tracked = false;
                self.literal = false;
                // At the start of a line, Backspace joins the previous one.
                if self.left.pop().is_none() {
                    self.start_known = false;
                }
                self.reopen = true;
            }
            _ => {
                self.forget_spelling();
                // Moving past the known text, for instance onto another
                // line, makes the context unknown. Never guess it: a wrong
                // prefix would make the next edit delete unrelated text.
                match key {
                    Key::Delete => {
                        if self.right.pop().is_none() {
                            self.end_known = false;
                        }
                    }
                    Key::Left => {
                        if let Some(c) = self.left.pop() {
                            self.right.push(c)
                        } else {
                            self.clear()
                        }
                    }
                    Key::Right => {
                        if let Some(c) = self.right.pop() {
                            self.left.push(c)
                        } else {
                            self.clear()
                        }
                    }
                    Key::Home => {
                        if self.start_known {
                            self.right.extend(self.left.chars().rev());
                        } else {
                            self.right.clear();
                            self.end_known = false;
                        }
                        self.left.clear();
                        self.start_known = true;
                    }
                    Key::End if self.end_known => self.left.extend(self.right.drain(..).rev()),
                    Key::End => self.clear(),
                    _ => unreachable!(),
                }
            }
        }
        self.trim();
        edit
    }
}

/// Plain-text batch input is useful for tests and non-graphical environments.
pub fn convert(input: &str) -> String {
    let mut state = Session::default();
    let mut output = String::with_capacity(input.len());
    for c in input.chars().chain(['\0']) {
        let key = match c {
            '\0' | '\n' | '\r' | '\t' => Key::Break,
            '\x08' => Key::Backspace,
            _ => Key::Char(c),
        };
        let edit = state.press(key);
        for _ in 0..edit.remove {
            output.pop();
        }
        output.push_str(&edit.text);
        if edit.forward {
            match c {
                '\x08' => {
                    output.pop();
                }
                '\0' => (),
                _ => output.push(c),
            }
        }
    }
    output
}
