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
        let mut text = String::new();
        if !self.shown.is_empty() {
            self.input.finish_word();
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
                self.input.press(key);
                true
            }
            Key::Char(' ') | Key::Backspace if composing => {
                self.input.press(key);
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
                commit = self.take();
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
        self.shown.clear();
        self.shown.push_str(self.input.prefix());
        Step {
            commit,
            show: self.shown.clone(),
            consumed,
        }
    }
}
