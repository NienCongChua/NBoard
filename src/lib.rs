//! A deterministic, per-field editing session. No timer, global key listener,
//! clipboard, or background tasks are needed by the composer.
#![forbid(unsafe_code)]
#[doc(hidden)]
pub mod atomic;
pub mod charset;
pub mod compose;
mod correction;
mod english;
mod extras;
pub mod guess;
pub mod patience;
#[doc(hidden)]
pub mod sandbox;
pub mod settings;
mod telex;
pub mod turn;
mod vim;
use settings::{Method, Settings};
use std::sync::{Arc, OnceLock};
use telex::{letter, Change};

/// Whether this is what a field shows instead of a password. Some do not say
/// that they are for one.
pub fn masked(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| "●•⚫⬤".contains(c))
}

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
    /// Like `Cancel`, and the end of Vim's insert mode.
    Escape,
}

// Control, Alt, Super, AltGr and the virtual Super/Hyper/Meta masks.
const SHORTCUT: u32 = 4 | 8 | 64 | 128 | 0x1c00_0000;

/// Only Ctrl+Space switches languages. Leave e.g. Ctrl+Super+Space to
/// the desktop even when it is delivered to the input method first.
pub fn is_toggle(sym: u32, state: u32) -> bool {
    sym == 32 && state & (SHORTCUT | 1) == 4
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
        if sym == 0xff1b || state & 4 != 0 && sym == '[' as u32 {
            return Self::Escape;
        }
        if state & SHORTCUT != 0 {
            return Self::Cancel;
        }
        if nav != Self::Break {
            return nav;
        }
        match sym {
            0xff08 => Self::Backspace,
            0xffff | 0xff9f => Self::Delete,
            0xff0d | 0xff8d => Self::Break,
            _ if turn::is_tab((sym, state)) => Self::Break,
            32..=126 => Self::Char(char::from_u32(sym).unwrap()),
            // KP_0 .. KP_9, only when the layout actually resolves a digit.
            // With Num Lock off these keys have navigation symbols above.
            0xffb0..=0xffb9 => Self::Char((b'0' + (sym - 0xffb0) as u8) as char),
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

#[derive(Clone, Default)]
pub struct Session {
    // `None` follows the settings of this process.
    fixed: Option<Arc<Settings>>,
    // Set where one process serves many applications.
    app: Option<String>,
    // Cache the override across words, invalidated by a new settings Arc.
    app_rules: Option<(Arc<Settings>, Arc<Settings>)>,
    vim: vim::Vim,
    // Text before `left` that the client already took, for context only.
    earlier: String,
    rules: Option<Arc<Settings>>,
    // What the last Space or switch changed, as (keys, end of `left`).
    // Backspace gives the keys back.
    undo: Option<(String, String)>,
    // A word of this text was typed with its marks, so none are missing.
    marking: bool,
    // The last word, when its marks were guessed.
    guessed: Option<String>,
    /// The words and signs before this one, up to a space, as shown and as
    /// typed: "đăng." and "ddawng.". They may turn out to be an address.
    token: Option<(String, String)>,
    // Every key of the current word, only while all of them are known.
    typed: String,
    // The word the Telex rules made, while `left` shows the English keys.
    composed: Option<String>,
    // The key whose English word was just refused with Backspace.
    refused: Option<char>,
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
    let mut start = input.len();
    for c in input.chars().rev().take_while(|c| letter(*c)) {
        start -= c.len_utf8();
    }
    &input[start..]
}

/// Limit a browser context request to one Telex word and the spaces that
/// can be removed to reopen it. Do not include the rest of the field.
pub fn correction_prefix(input: &str) -> &str {
    let trimmed = input.trim_end_matches([' ', '\u{a0}']);
    let word = trimmed
        .rsplit(|c| !correction::part(c))
        .next()
        .unwrap_or("");
    &input[trimmed.len() - word.len()..]
}
/// The rest of that word, behind the caret.
pub fn correction_suffix(input: &str) -> &str {
    let end = input.find(|c| !correction::part(c));
    &input[..end.unwrap_or(input.len())]
}

/// Count cursor steps in an already validated Vietnamese deletion range.
/// A leading mark would belong to a letter outside that range.
pub fn vietnamese_steps(text: &str) -> Option<usize> {
    (!text.starts_with(correction::combining))
        .then(|| text.chars().filter(|c| !correction::combining(*c)).count())
}

impl Session {
    /// A session with its own settings instead of those of the process.
    pub fn with(settings: Arc<Settings>) -> Self {
        Self {
            fixed: Some(settings),
            ..Self::default()
        }
    }
    // Settings change only between words.
    fn rules(&mut self) -> Arc<Settings> {
        let (fixed, rules) = (&self.fixed, &mut self.rules);
        rules
            .get_or_insert_with(|| match (fixed, &self.app) {
                (Some(own), _) => own.clone(),
                (None, Some(app)) => {
                    let current = settings::current();
                    if let Some((base, derived)) = &self.app_rules {
                        if Arc::ptr_eq(base, &current) {
                            return derived.clone();
                        }
                    }
                    if !current.apps.contains_key(app) {
                        self.app_rules = None;
                        return current;
                    }
                    let derived = Arc::new(current.for_app(app));
                    self.app_rules = Some((current, derived.clone()));
                    derived
                }
                (None, None) => settings::current(),
            })
            .clone()
    }
    /// Use the settings of this application from the next word on.
    pub fn set_app(&mut self, app: &str) {
        self.app = Some(app.to_lowercase());
        self.app_rules = None;
        self.rules = None;
    }
    /// Text that was committed and is no longer part of the prefix. It only
    /// helps to tell English and code from Vietnamese.
    pub fn follow(&mut self, text: &str) {
        self.earlier.push_str(text);
        if self.earlier.len() > 256 {
            let start = self.earlier.char_indices().map(|(i, _)| i);
            let cut = start.into_iter().find(|i| self.earlier.len() - i <= 128);
            self.earlier.drain(..cut.unwrap_or(0));
        }
    }
    /// The prefix has been committed for good: keep it as context only.
    pub fn commit(&mut self) {
        let text = std::mem::take(&mut self.left);
        let earlier = std::mem::take(&mut self.earlier);
        let marking = self.marking;
        self.clear();
        self.marking = marking;
        self.earlier = earlier;
        self.follow(&text);
    }
    fn before(&self, start: usize) -> std::borrow::Cow<'_, str> {
        if self.earlier.is_empty() {
            self.left[..start].into()
        } else {
            (self.earlier.clone() + &self.left[..start]).into()
        }
    }
    /// Whether Vim takes this key as a command, so that it must reach the
    /// program untouched. Ask before `press`, for every key, once it is sure
    /// to be delivered. Asking again about a refused key changes nothing.
    pub fn vim_command(&mut self, key: Key) -> bool {
        if !self.rules().vim {
            self.vim = vim::Vim::Insert;
            return false;
        }
        match key {
            Key::Char(c) if !self.vim.text(c) => {
                self.clear();
                return true;
            }
            Key::Escape => self.vim.escape(),
            Key::Break => self.vim.enter(),
            _ => {}
        }
        false
    }
    /// Another field has the keyboard.
    pub fn vim_reset(&mut self) {
        self.vim = vim::Vim::Insert;
    }
    /// Whether `c` starts a LaTeX command that may become a symbol.
    pub fn opens(&mut self, c: char) -> bool {
        c == '\\' && self.rules().latex
    }
    /// Whether `c` belongs to the word being typed instead of ending it.
    pub fn composes(&mut self, c: char) -> bool {
        c.is_ascii_alphabetic() || self.marks(c)
    }
    // Replays old keys by the bare rules.
    fn replay(&self) -> Self {
        let rules = self.rules.clone().or_else(|| self.fixed.clone());
        let rules = rules.unwrap_or_else(settings::current);
        // A repair replays the keys many times. Only these two settings
        // matter, so there are six different sessions at most.
        #[allow(clippy::declare_interior_mutable_const)]
        const EMPTY: OnceLock<Arc<Settings>> = OnceLock::new();
        static BARE: [OnceLock<Arc<Settings>>; 6] = [EMPTY; 6];
        let bare = &BARE[rules.method as usize * 2 + usize::from(rules.modern_tone)];
        let bare = bare.get_or_init(|| {
            Arc::new(Settings {
                method: rules.method,
                modern_tone: rules.modern_tone,
                english: false,
                code: false,
                repair: false,
                macros: false,
                ..Settings::default()
            })
        });
        Self::with(bare.clone())
    }
    pub fn clear(&mut self) {
        self.undo = None;
        self.guessed = None;
        self.token = None;
        self.marking = false;
        self.left.clear();
        self.earlier.clear();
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
        self.typed.clear();
        self.composed = None;
        self.refused = None;
        self.rules = None;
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
    /// Like `sync_partial`, for the word around the caret.
    pub fn sync_word(&mut self, left: &str, right: &str) {
        self.import(left, right, false, true);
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
    fn trim(&mut self, overflow: Option<&mut String>) {
        if self.left.len() > HISTORY {
            let mut start = self.left.len() - HISTORY * 3 / 4;
            while !self.left.is_char_boundary(start) {
                start += 1
            }
            self.replacement = self.replacement.map(|index| index.saturating_sub(start));
            if let Some(commit) = overflow {
                commit.push_str(&self.left[..start]);
            }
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
        self.undo = None;
        let shown = self.word().to_owned();
        let start = self.left.len() - shown.len();
        self.marking |= !self.typed.is_empty() && !shown.is_ascii() && telex::native(&shown);
        let guessed = self.guessed.take();
        if shown.is_empty() {
            return self.finish_spelling();
        }
        let rules = self.rules();
        if rules.latex && self.left[..start].ends_with('\\') {
            if let Some(symbol) = extras::latex(&shown) {
                return self.substitute(start - 1, symbol, true);
            }
        }
        if let Some(text) = self.expansion(&shown, start) {
            // Keeping an English word is no change worth taking back.
            let changed = text != self.typed;
            return self.substitute(start, &text, changed);
        }
        if let Some(edit) = self.dotted(&rules, &shown) {
            return edit;
        }
        if let Some((from, text)) = self.guess(&rules, guessed.as_deref(), &shown, start) {
            let edit = self.substitute(from, &text, true);
            if let Some((keys, _)) = &mut self.undo {
                if from != start {
                    *keys = tail(keys).to_owned();
                    let kept = text.len() - tail(&text).len();
                    *keys = text[..kept].to_owned() + keys;
                }
            }
            self.guessed = Some(guess::plain(&shown));
            return edit;
        }
        self.finish_spelling()
    }
    /// Like `finish_word`, when `c` follows. A word in front of "@" is the
    /// name in an address: "vans@" and not "ván@".
    fn finish_before(&mut self, c: char) -> Edit {
        self.address(c).unwrap_or_else(|| self.finish_word())
    }
    fn address(&mut self, c: char) -> Option<Edit> {
        // A sign that only code and English put right behind a word:
        // "vans_count", "max(price)", "didn't".
        let word = match c {
            '@' => false,
            '_' | '(' | '[' | '=' => english::known(&self.typed),
            '\'' | '’' => english::negated(&self.typed),
            _ => return None,
        };
        let rules = self.rules();
        if !(rules.code || rules.english && c != '@') || c != '@' && !word {
            return None;
        }
        let shown = self.word();
        let macros = |key: &str| rules.macros && rules.table.contains_key(&key.to_lowercase());
        if macros(&self.typed) || macros(shown) {
            return None;
        }
        // What the user made of an English word stays: "coffee".
        if c != '@' && (shown.is_ascii() || self.composed.is_some()) {
            return None;
        }
        self.as_typed(c == '@')
    }
    // The name of a file or site, "vans.com": its last part has just ended.
    // Vietnamese goes on without a space there as well, "đi.Tôi", so only
    // known endings count, and most of them only after an English word.
    fn dotted(&mut self, rules: &Settings, shown: &str) -> Option<Edit> {
        let (text, keys) = self.token.as_ref()?;
        let keys = keys.strip_suffix('.')?;
        if !rules.code || text.is_ascii() || self.typed != shown {
            return None;
        }
        let known = keys
            .split(|c: char| !c.is_ascii_alphabetic())
            .filter(|w| !w.is_empty())
            .all(english::known);
        // "học.Com" starts a sentence, "vieetj.com" does not.
        let mut letters = shown.chars();
        let sentence = letters.next().is_some_and(char::is_uppercase)
            && letters.next().is_some_and(char::is_lowercase);
        match english::ending(shown)? {
            _ if sentence && !known => None,
            english::Ending::Suffix if !known => None,
            _ => self.as_typed(true),
        }
    }
    // Give back the keys of this word, and of those before it in the token.
    fn as_typed(&mut self, token: bool) -> Option<Edit> {
        let word = self.word();
        let mut from = self.left.len() - word.len();
        let mut keys = keys_of(word, &self.typed)?.to_owned();
        if let Some((shown, typed)) = self.token.as_ref().filter(|_| token) {
            let start = token_start(&self.left[..from]);
            if self.replacement.is_none() && self.left[start..from] == **shown {
                from = start;
                keys.insert_str(0, typed);
            }
        }
        let old = self.left.split_off(from);
        self.left.push_str(&keys);
        self.token = None;
        self.undo = None;
        self.guessed = None;
        self.forget_spelling();
        Some(Edit::replace(&old, &keys, true))
    }
    // The word that just ended goes on after `c`, as in "nguyen.van".
    fn join(&mut self, c: char, typed: &str) {
        let before = self.token.take();
        if !(".-+_".contains(c) || c.is_ascii_digit()) {
            return;
        }
        let token = &self.left[token_start(&self.left)..];
        // Clients only know so much of the text, and nobody has longer names.
        if token.chars().count() > 20 {
            return;
        }
        let word = tail(token);
        let head = &token[..token.len() - word.len()];
        let mut keys = match before {
            Some((shown, typed)) if shown == head => typed,
            _ if head.is_ascii() => head.to_owned(),
            _ => return,
        };
        let Some(typed) = keys_of(word, typed) else {
            return;
        };
        keys.push_str(typed);
        keys.push(c);
        self.token = Some((format!("{token}{c}"), keys));
    }
    fn substitute(&mut self, start: usize, text: &str, undo: bool) -> Edit {
        let old = self.left.split_off(start);
        self.left.push_str(text);
        let keys = if self.typed.is_empty() {
            old.clone()
        } else {
            self.typed.clone()
        };
        self.forget_spelling();
        if undo {
            // A symbol and a guess give back what was on the screen.
            let same = old.starts_with('\\') || old.contains(' ');
            self.undo = Some((if same { old.clone() } else { keys }, text.to_owned()));
        }
        Edit::replace(&old, text, true)
    }
    // The start of the change and its text, from the word guessed before on.
    fn guess(
        &self,
        rules: &Settings,
        guessed: Option<&str>,
        shown: &str,
        start: usize,
    ) -> Option<(usize, String)> {
        if !rules.guess
            || self.marking
            || !shown.is_ascii()
            || self.typed != shown
            || shown.len() < 2
        {
            return None;
        }
        if shown.len() > 1 && !shown.bytes().any(|b| b.is_ascii_lowercase()) {
            return None;
        }
        let small = shown.to_ascii_lowercase();
        let line = &self.left[..start];
        let last = line.strip_suffix(' ').map(tail).filter(|w| !w.is_empty());
        let ahead = last.map(|w| &line[..line.len() - 1 - w.len()]);
        let model = guess::model();
        if let (Some(last), Some(plain), Some(ahead)) = (last, guessed, ahead) {
            let before = ahead.strip_suffix(' ').map(|l| tail(l).to_lowercase());
            let (a, b) = model.guess(
                before.as_deref().filter(|w| !w.is_empty()),
                Some(plain),
                &small,
            )?;
            let a = recase(&a?, last);
            let b = recase(&b, shown);
            if guess::plain(last).eq_ignore_ascii_case(plain) {
                return Some((ahead.len(), format!("{a} {b}")));
            }
        }
        let before = last.map(str::to_lowercase);
        // An English word goes on in English.
        if before.as_deref().is_some_and(|w| !telex::native(w)) {
            return None;
        }
        let (_, b) = model.guess(before.as_deref(), None, &small)?;
        Some((start, recase(&b, shown)))
    }
    /// Vietnamese was just switched on: convert the words typed without it at
    /// the end of the prefix, "tieengs vieetj". The next key can be Backspace
    /// to take that back.
    pub fn rescue(&mut self) -> Edit {
        self.rules = None;
        if self.selection || !self.rules().rescue || self.rules().vim {
            return Edit::PASS;
        }
        let line = self.left.rsplit('\n').next().unwrap_or("").to_owned();
        let body = line.trim_end_matches(' ');
        let spaces = &line[body.len()..];
        let mut from = body.len();
        let mut changed = false;
        // Reach back over words that are Vietnamese once converted.
        for (count, word) in body.rsplit(' ').take(12).enumerate() {
            if !word.is_ascii() {
                break;
            }
            // After the first word, `from` also includes the separating
            // space. Use the same boundary for context and replacement.
            let start = from - word.len() - usize::from(count > 0);
            let keys = word.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
            let mut one = Session::with(self.rules());
            one.follow(&body[..start]);
            for c in keys.chars() {
                one.press(Key::Char(c));
            }
            one.finish_word();
            let turned = one.left != keys;
            if !telex::native(&one.left.to_lowercase()) || count == 0 && !turned {
                break;
            }
            changed |= turned;
            from = start;
        }
        let old = body[from..].trim_start_matches(' ').to_owned();
        if !changed || old.is_empty() {
            return Edit::PASS;
        }
        let mut whole = Session::with(self.rules());
        whole.follow(&body[..body.len() - old.len()]);
        let new = convert_with(whole, &old);
        let start = self.left.len() - spaces.len() - old.len();
        self.left.truncate(start);
        self.left.push_str(&new);
        self.left.push_str(spaces);
        self.forget_spelling();
        let (old, new) = (old + spaces, new + spaces);
        let edit = Edit::replace(&old, &new, false);
        self.undo = Some((old, new));
        edit
    }
    /// A key the program handles by itself while Vietnamese is off. The text
    /// is only kept for `rescue`.
    pub fn observe(&mut self, key: Key) {
        if self.selection {
            self.clear();
        }
        match key {
            Key::Char(c) => {
                self.forget_spelling();
                self.undo = None;
                self.left.push(c);
                self.trim(None);
            }
            Key::Backspace => {
                self.forget_spelling();
                self.left.pop();
            }
            _ => self.clear(),
        }
    }
    /// Whether Backspace would now give back the keys of the last word, so
    /// that a client which tracks the field should bring it up to date first.
    pub fn undoable(&self) -> bool {
        let undo = self.undo.as_ref();
        undo.is_some_and(|(_, shown)| self.left.ends_with(shown.as_str()))
    }
    // What a word becomes at its end, before the bare rules are asked.
    fn expansion(&mut self, shown: &str, start: usize) -> Option<String> {
        if self.typed.is_empty() {
            return None;
        }
        let rules = self.rules();
        let typed = &self.typed;
        if rules.macros && !rules.table.is_empty() {
            let text = |key: &str| rules.table.get(&key.to_lowercase());
            if let Some(text) = text(typed).or_else(|| text(shown)) {
                return Some(recase(text, typed));
            }
        }
        if rules.chat {
            if let Some(text) = extras::chat(typed).or_else(|| extras::chat(shown)) {
                return Some(recase(text, typed));
            }
        }
        if self.composed.is_some() {
            return None;
        }
        let before = &self.before(start);
        let same = typed == shown;
        if rules.english
            && (english::always(typed) || !same && english::in_context(typed, before))
            && !english::phrase(typed, before)
        {
            return (!same).then(|| typed.clone());
        }
        // Undoing a mark is deliberate, so only restored keys are repaired. But
        // nobody undoes the o of "vowjtooi" and leaves the mark below it.
        if (same || !self.literal || !shown.is_ascii()) && !telex::valid(shown) {
            let slip = || self.swapped().or_else(|| self.doubled());
            let repaired = rules.repair.then(|| self.repaired()).flatten();
            return repaired
                .or_else(|| rules.short.then(|| self.shortened()).flatten())
                .or_else(|| rules.typo.then(slip).flatten())
                // A key far behind took back half of a mark: "Paẻte" for
                // "Parsetree". In "đw" for "ddww" the user did that.
                .or_else(|| {
                    let mut most = shown.chars();
                    most.next_back();
                    let odd = !shown.is_ascii() && !telex::valid(most.as_str());
                    (self.literal && !same && odd).then(|| typed.clone())
                });
        }
        None
    }
    // The syllable these keys write by the bare rules.
    fn spelled(&self, keys: &str) -> Option<String> {
        let mut one = self.replay();
        for c in keys.chars() {
            one.type_letter(c);
        }
        // Nothing may have been undone or restored on the way.
        (one.tracked && !one.literal && telex::native(&one.left)).then_some(one.left)
    }
    // Shorter consonants: "log", "nhah", "sack", "zuowcj", "fair", "jaf".
    fn shortened(&self) -> Option<String> {
        let keys = self.typed.as_str();
        if !keys.is_ascii() || !(2..=12).contains(&keys.len()) {
            return None;
        }
        let vowel = |b: u8| b"aeiouwyAEIOUWY".contains(&b);
        let full = |rest: &str, c: char| {
            if c.is_uppercase() {
                rest.to_uppercase()
            } else {
                rest.to_owned()
            }
        };
        let mut whole = keys.to_owned();
        let end = keys.trim_end_matches(|c: char| "sfrxjz012345".contains(c.to_ascii_lowercase()));
        if let Some(c) = end.chars().next_back() {
            let long = match c.to_ascii_lowercase() {
                'g' => "ng",
                'h' => "nh",
                'k' => "ch",
                _ => "",
            };
            let at = end.len() - 1;
            if !long.is_empty() && at > 0 && vowel(end.as_bytes()[at - 1]) {
                whole.replace_range(at..end.len(), &full(long, c));
            }
        }
        // "for" and "just" are no phỏ and giút.
        let first = keys.chars().next();
        if let Some(c) =
            first.filter(|_| keys.len() > 2 && vowel(keys.as_bytes()[1]) && !english::kept(keys))
        {
            let long = match c.to_ascii_lowercase() {
                'f' => "ph",
                'j' => "gi",
                'z' => "dd",
                _ => "",
            };
            if !long.is_empty() {
                whole.replace_range(..1, &recase(long, &c.to_string()));
            }
        }
        if whole == keys {
            return None;
        }
        self.spelled(&whole)
    }
    // Two neighbouring keys in the wrong order, if only one swap helps.
    fn swapped(&self) -> Option<String> {
        let keys: Vec<char> = self.typed.chars().collect();
        if !(4..=9).contains(&keys.len())
            || english::kept(&self.typed)
            || !self.typed.bytes().all(|b| b.is_ascii_lowercase())
        {
            return None;
        }
        let mut found: Option<String> = None;
        for at in 0..keys.len() - 1 {
            let mut other = keys.clone();
            other.swap(at, at + 1);
            let Some(word) = self.spelled(&other.iter().collect::<String>()) else {
                continue;
            };
            if found.as_ref().is_some_and(|f| *f != word) {
                return None;
            }
            found = Some(word);
        }
        found
    }
    // A key that was hit twice, "ttieens", if leaving out one makes only one
    // word, and one that has a mark.
    fn doubled(&self) -> Option<String> {
        let keys = self.typed.as_str();
        if !(4..=12).contains(&keys.len())
            || english::kept(keys)
            || !keys.bytes().all(|b| b.is_ascii_lowercase())
        {
            return None;
        }
        let mut found: Option<String> = None;
        for at in 1..keys.len() {
            if keys.as_bytes()[at] != keys.as_bytes()[at - 1] {
                continue;
            }
            let less = format!("{}{}", &keys[..at], &keys[at + 1..]);
            let Some(word) = self.spelled(&less).filter(|w| !w.is_ascii()) else {
                continue;
            };
            // "letters", "apps" and "llama" are words as they are.
            let tones = less.bytes().filter(|b| b"sfrxj".contains(b)).count();
            let sure = less.ends_with(['f', 'j', 'x'])
                || ["aa", "aw", "ee", "oo", "ow", "uw", "dd"]
                    .iter()
                    .any(|pair| less.contains(pair));
            if tones > 1 || !sure {
                continue;
            }
            if found.as_ref().is_some_and(|f| *f != word) {
                return None;
            }
            found = Some(word);
        }
        found
    }
    // Vietnamese keys with a slip in them. Each repair wants a mark that
    // English spelling does not produce by itself.
    fn repaired(&self) -> Option<String> {
        let typed = self.typed.clone();
        if !typed.is_ascii() || !(4..=16).contains(&typed.len()) {
            return None;
        }
        let spell = |keys: &str| self.spelled(keys);
        let shaped = telex::shaped;
        // A mark written next to its letter, as in "coong", and not the far
        // apart keys that names like "banana" are full of.
        let vni = self.rules.as_ref().is_some_and(|r| r.method == Method::Vni);
        let close = |keys: &str| {
            let keys = keys.to_ascii_lowercase();
            vni || ["aa", "aw", "ee", "oo", "ow", "uw", "dd"]
                .iter()
                .any(|pair| keys.contains(pair))
        };
        // A short ending: nhuwg, khoog.
        if let Some(at) = typed.rfind(['g', 'G']) {
            let vowel = |b: u8| b"aeiouwy".contains(&b.to_ascii_lowercase());
            let tail = &typed[at + 1..];
            if at > 1
                && close(&typed)
                && vowel(typed.as_bytes()[at - 1])
                && tail
                    .bytes()
                    .all(|b| b"sfrxjz012345".contains(&b.to_ascii_lowercase()))
            {
                let n = if typed.as_bytes()[at] == b'G' {
                    'N'
                } else {
                    'n'
                };
                let full = format!("{}{n}{}", &typed[..at], &typed[at..]);
                if let Some(word) = spell(&full).filter(|w| shaped(w)) {
                    return Some(word);
                }
            }
        }
        if let Some(words) = self.split(close) {
            return Some(words);
        }
        if !close(&typed) {
            return None;
        }
        // An extra key at the end: dduowjcd.
        let word = spell(&typed[..typed.len() - 1])?;
        (shaped(&word) && telex::has_tone(&word)).then_some(word)
    }
    // A missing Space: coongty, cungfbanj. Only one way to split it may exist.
    fn split(&self, close: impl Fn(&str) -> bool) -> Option<String> {
        let typed = self.typed.as_str();
        let vowel = |b: u8| b"aeiouwy".contains(&b.to_ascii_lowercase());
        let tone = |b: u8| b"sfrxj12345".contains(&b.to_ascii_lowercase());
        let mut found = None;
        for at in 2..typed.len() - 1 {
            let (before, here) = (typed.as_bytes()[at - 1], typed.as_bytes()[at]);
            // A word begins with a vowel only where a tone key ended the last.
            let yeu = here == b'y' && typed.as_bytes()[at + 1] == b'e';
            if vowel(here) && !yeu && !tone(before) {
                continue;
            }
            let (left, right) = typed.split_at(at);
            let (Some(a), Some(b)) = (self.spelled(left), self.spelled(right)) else {
                continue;
            };
            // Both have marks, and the second one is no end of an English
            // word, as in "after", "cartoon", "sixteen" and "confirms".
            let keys = right.to_ascii_lowercase();
            let last = keys.as_bytes()[keys.len() - 1];
            let foreign = keys.starts_with("dd")
                || ["aa", "uw", "ooi", "eeu", "uoo", "iee", "yee", "uow", "owi"]
                    .iter()
                    .any(|group| keys.contains(group));
            let slides = matches!(before, b'f' | b'F' | b'j' | b'J' | b'1'..=b'5');
            let marked = tone(before)
                && telex::has_tone(&a)
                && !b.is_ascii()
                && (foreign && (slides || !vowel(here))
                    || slides && close(right) && last != b'w'
                    || (slides || !vowel(here)) && matches!(last, b'f' | b'j' | b'1'..=b'5'));
            if marked || (yeu || !vowel(here)) && telex::shaped(&a) && close(left) {
                if found.is_some() {
                    return None;
                }
                found = Some(format!("{a} {b}"));
            }
        }
        found
    }
    fn finish_spelling(&mut self) -> Edit {
        if self.composed.is_some() || !self.tracked || self.literal {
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
            let mut before = self.replay();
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
            let mut retry = self.replay();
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

    // The bare rules work on `left`. When the keys are an English word, `left`
    // shows them and `composed` keeps what the rules made, so that the next
    // key can still turn "too" into "tôi".
    fn type_letter(&mut self, c: char) -> Edit {
        let start = self.left.len() - self.word().len();
        let shown = self.left[start..].to_owned();
        if shown.is_empty() {
            self.typed.clear();
            self.composed = None;
            self.rules = None;
        }
        let rules = self.rules();
        if rules.code && english::code(&self.before(start)) {
            // Never compose here, nor when the word ends.
            self.forget_spelling();
            self.literal = true;
            self.left.push(c);
            return Edit::PASS;
        }
        if self.refused.take() == Some(c.to_ascii_lowercase()) {
            self.typed.clear();
        }
        let known = shown.is_empty() || !self.typed.is_empty();
        let mut covered = false;
        let again = self.typed.ends_with(|l: char| l.eq_ignore_ascii_case(&c));
        if let Some(composed) = self.composed.take() {
            let mut meant = composed.clone();
            meant.push(c);
            if self.literal && !again && english::known(&meant) {
                // "tesst" is how "test" is typed, and not the name Tess.
                self.left.truncate(start);
                self.left.push_str(&composed);
                self.raw.clone_from(&composed);
                covered = true;
            } else if self.literal && !again {
                // "password" cannot become Vietnamese any more, so
                // "passwords" goes on from what is shown. Only "passs"
                // still means the keys that write "pass".
                self.raw.clone_from(&self.typed);
            } else {
                covered = true;
                self.left.truncate(start);
                self.left.push_str(&composed);
            }
        }
        let edit = self.compose(c);
        if known && self.typed.len() < RAW_LIMIT {
            self.typed.push(c);
        } else {
            self.typed.clear();
        }
        let word = &self.left[start..];
        if !self.typed.is_empty() && word != self.typed && self.keep_keys(&rules, start, word) {
            self.composed = Some(word.to_owned());
            self.left.truncate(start);
            self.left.push_str(&self.typed);
        } else if !covered {
            return edit;
        }
        let word = &self.left[start..];
        if word.strip_suffix(c) == Some(&shown) {
            Edit::PASS
        } else {
            Edit::replace(&shown, word, false)
        }
    }
    fn keep_keys(&self, rules: &Settings, start: usize, word: &str) -> bool {
        // Without a tone the word may be half of a syllable: "coo" is on its
        // way to "công" more often than it is English.
        rules.english
            && (self.literal || telex::has_tone(word) || telex::impossible(word))
            && english::always(&self.typed)
            && !english::phrase(&self.typed, &self.before(start))
            || rules.code && english::identifier(&self.typed, word)
    }

    fn compose(&mut self, c: char) -> Edit {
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
            let edit = self.finish_spelling();
            self.left.push(c);
            self.literal = true;
            self.push_key(c);
            return edit;
        }
        if self.tracked {
            self.raw.push(c);
        }
        self.push_key(c);
        let rules = self.rules();
        let word = &self.left[start..];
        let vni = rules.method == Method::Vni;
        let change = if c.is_ascii_digit() {
            // `press` asked first whether the digit makes a mark.
            telex::type_digit(word, c, rules.modern_tone).unwrap_or(Change::Append)
        } else if vni || rules.method == Method::Simple && word.is_empty() {
            telex::append_letter(word, c, rules.modern_tone)
        } else {
            telex::type_letter(word, c, rules.modern_tone)
        };
        let mut result = match change {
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
                if self.tracked
                    && !vni
                    && !self.raw.contains(['u', 'U'])
                    && c.eq_ignore_ascii_case(&'w')
                {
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

    // A VNI digit that changes the current word.
    fn marks(&mut self, c: char) -> bool {
        if !c.is_ascii_digit() || self.word().is_empty() || self.rules().method != Method::Vni {
            return false;
        }
        let modern = self.rules().modern_tone;
        !self.literal && telex::type_digit(self.word(), c, modern).is_some()
    }

    pub fn press(&mut self, key: Key) -> Edit {
        self.press_inner(key, false).0
    }

    fn press_inner(&mut self, key: Key, across: bool) -> (Edit, usize) {
        let result = self
            .correction(key, across)
            .unwrap_or_else(|| (self.press_untrimmed(key), 0));
        self.trim(None);
        result
    }

    // Composer must commit overflow before trimming: unlike normal edits,
    // its prefix is still the only copy of the uncommitted text.
    fn press_untrimmed(&mut self, key: Key) -> Edit {
        if self.selection {
            self.clear();
            // Shift with an arrow again only selects more.
            self.selection = key == Key::Select;
            if let Key::Char(c) = key {
                if c.is_ascii_alphabetic() {
                    // The first key replaces the selection, never the text
                    // next to it. It can already be a full letter (w → ư).
                    let edit = self.type_letter(c);
                    self.replacement = Some(0);
                    return edit;
                }
                self.left.push(c);
            }
            return Edit::PASS;
        }
        let undoable = self.undoable();
        let undo = self.undo.take();
        let mut edit = Edit::PASS;
        match key {
            Key::Char(c) if self.composes(c) => edit = self.type_letter(c),
            Key::Char(c) => {
                let typed = self.typed.clone();
                edit = self.finish_before(c);
                if c != ' ' {
                    self.undo = None;
                    self.guessed = None;
                } else if let Some((_, shown)) = &mut self.undo {
                    shown.push(c);
                }
                self.join(c, &typed);
                self.left.push(c);
            }
            Key::Break => {
                edit = self.finish_word();
                self.clear();
            }
            Key::Cancel | Key::Escape => self.clear(),
            Key::Select => {
                self.clear();
                self.selection = true;
            }
            Key::Backspace if undoable => {
                // Instead of deleting, give the keys back.
                let (keys, shown) = undo.unwrap_or_default();
                self.left.truncate(self.left.len() - shown.len());
                self.left.push_str(&keys);
                self.forget_spelling();
                self.guessed = None;
                edit = Edit::replace(&shown, &keys, false);
            }
            Key::Backspace => {
                self.guessed = None;
                // Deleting into kept English asks for the syllable: "is",
                // Backspace, s gives í.
                let last = self.typed.pop();
                self.refused = None;
                if self.composed.take().is_some() {
                    self.raw.clear();
                    self.keys.clear();
                    self.refused = last.map(|c| c.to_ascii_lowercase());
                } else if last.is_some() {
                    // Keep the keys only if they still give what is left.
                    let mut before = self.replay();
                    for c in self.typed.chars() {
                        before.type_letter(c);
                    }
                    let word = self.word();
                    let mut left = word.chars();
                    left.next_back();
                    if before.left != left.as_str() {
                        self.typed.clear();
                    }
                }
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
        edit
    }
}

/// The keys to give back for a word: its own letters if it has no marks, or
/// none if they are not known.
fn keys_of<'a>(word: &'a str, typed: &'a str) -> Option<&'a str> {
    if word.is_ascii() {
        return Some(word);
    }
    (!typed.is_empty() && typed.is_ascii()).then_some(typed)
}
fn token_start(left: &str) -> usize {
    let ends = |c: char| c.is_whitespace() || "()[]{}<>\"'`,;:".contains(c);
    left.rfind(ends).map_or(0, |i| {
        i + left[i..].chars().next().map_or(0, char::len_utf8)
    })
}

/// "Ko" expands to "Không" and "KO" to "KHÔNG".
fn recase(text: &str, like: &str) -> String {
    let upper = like.chars().filter(|c| c.is_uppercase()).count();
    if upper == 0 {
        text.to_owned()
    } else if upper == like.chars().count() && upper > 1 {
        text.to_uppercase()
    } else if like.starts_with(char::is_uppercase) {
        let mut chars = text.chars();
        chars
            .next()
            .map(|c| c.to_uppercase().chain(chars).collect())
            .unwrap_or_default()
    } else {
        text.to_owned()
    }
}

/// Whether `word` is a syllable of Vietnamese spelling. For the word list.
#[doc(hidden)]
pub fn is_syllable(word: &str) -> bool {
    telex::native(word)
}

/// Plain-text batch input is useful for tests and non-graphical environments.
pub fn convert(input: &str) -> String {
    convert_with(Session::default(), input)
}
pub fn convert_with(mut state: Session, input: &str) -> String {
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
