//! Composition: the word being typed stays in the preedit text of the client
//! and is committed at its end. For fields that report no text of their own.
use crate::{Key, Session};

/// The word being typed, for a client that shows it as preedit text.
#[derive(Default)]
pub struct Composer {
    input: Session,
    shown: String,
}

/// Text to commit first, the preedit string to show afterwards, and whether
/// the key was consumed. A key that is not consumed goes to the application.
#[derive(Debug, PartialEq, Eq)]
pub struct Step {
    pub commit: String,
    pub show: String,
    pub consumed: bool,
}

impl Composer {
    pub fn set_app(&mut self, app: &str) {
        self.input.set_app(app);
    }
    /// See `Session::vim_command`.
    pub fn vim_command(&mut self, key: Key) -> bool {
        self.input.vim_command(key)
    }
    pub fn forget(&mut self) {
        self.input.clear();
        self.shown.clear();
    }

    /// Whether nothing is being composed.
    pub fn idle(&self) -> bool {
        self.shown.is_empty()
    }

    /// The composed text, restored to its keystrokes if it is not
    /// Vietnamese. Leaves the composer empty.
    pub fn take(&mut self) -> String {
        self.take_before(' ')
    }
    fn take_before(&mut self, next: char) -> String {
        let mut text = String::new();
        if !self.shown.is_empty() {
            self.input.finish_before(next);
            text.push_str(self.input.prefix());
        }
        self.input.commit();
        self.shown.clear();
        text
    }

    pub fn key(&mut self, key: Key) -> Step {
        let composing = !self.shown.is_empty();
        let mut commit = String::new();
        let consumed = match key {
            Key::Char(c) if self.input.composes(c) => {
                if self.shown.ends_with(' ') {
                    commit = self.take();
                }
                self.input.press_untrimmed(key);
                true
            }
            Key::Char(' ') | Key::Backspace if composing => {
                self.input.press_untrimmed(key);
                if self.input.prefix().is_empty() {
                    self.input.commit();
                }
                true
            }
            Key::Char(c) if self.input.opens(c) => {
                commit = self.take();
                self.input.press(key);
                true
            }
            Key::Char(c) => {
                commit = self.take_before(c);
                commit.push(c);
                self.input.follow(c.encode_utf8(&mut [0; 4]));
                true
            }
            _ => {
                commit = self.take();
                // Let the session see where the line or Vim's mode ends.
                self.input.press(key);
                self.input.clear();
                false
            }
        };
        if self.input.prefix().len() > crate::HISTORY {
            if self.input.prefix().ends_with(' ') {
                // A macro can be larger than the whole history. It is
                // already finished, including its separator.
                commit.push_str(self.input.prefix());
                self.input.commit();
            } else {
                // Keep the editable tail of a long uninterrupted run.
                self.input.trim(Some(&mut commit));
            }
        }
        self.shown.clear();
        self.shown.push_str(self.input.prefix());
        Step {
            commit,
            show: self.shown.clone(),
            consumed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn an_address_is_committed_as_typed() {
        for (keys, want) in [
            ("tooi vans@vieetj.com nhes ", "tôi vans@vieetj.com nhé "),
            // What was committed before cannot be taken back.
            ("ddawng.nhaapj@vieetj.com ", "đăng.nhaapj@vieetj.com "),
        ] {
            let mut c = Composer {
                input: Session::with(Settings::default().into()),
                ..Composer::default()
            };
            let mut got = String::new();
            for k in keys.chars() {
                got += &c.key(Key::Char(k)).commit;
            }
            got += &c.take();
            assert_eq!(got, want);
        }
    }

    #[test]
    fn preedit_never_discards_an_uncommitted_prefix() {
        let expansion = "đầu 🙂 ".repeat(120);
        let mut settings = Settings::default();
        settings.table.insert("abc".into(), expansion.clone());
        let mut c = Composer {
            input: Session::with(settings.into()),
            ..Composer::default()
        };
        for n in [511, 512, 513, 1536] {
            let keys = "b".repeat(n);
            let mut got = String::new();
            for k in keys.chars() {
                let step = c.key(Key::Char(k));
                got += &step.commit;
                assert!(step.show.len() <= crate::HISTORY);
            }
            got += &c.key(Key::Break).commit;
            assert_eq!(got, keys);
        }
        let mut got = String::new();
        for k in "abc .".chars() {
            got += &c.key(Key::Char(k)).commit;
        }
        got += &c.take();
        assert_eq!(got, expansion + " .");
    }
}
