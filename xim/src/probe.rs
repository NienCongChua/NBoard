//! Zed tells an input method nothing about the text around the caret. After
//! a click or a caret key NBoard asks it to select the word before the caret
//! with a key chord of its own, reads that selection once, and then replaces
//! or releases it. `nboard zed` binds the chord in Zed's keymap for text
//! editors only, so a terminal or Vim's normal mode never sees a selection.
use nboard::Edit;
use std::time::{Duration, Instant};

/// Control, Alt and Shift together with F12.
pub const CHORD: u16 = 1 | 4 | 8;
pub const CHORD_SYM: usize = 0xffc9;
pub const MARK: &str = "NBoard Telex (managed)";

// The selection can be announced over another connection than the answer.
const GRACE: Duration = Duration::from_millis(40);
const READ_LIMIT: Duration = Duration::from_millis(600);
// A frozen editor still has to select first. A letter sent too early would
// replace the word.
const ANSWER_LIMIT: Duration = Duration::from_secs(8);

pub enum Stage {
    Sent,
    Answered(Instant),
    Reading(Instant),
}

pub struct Probe {
    pub ic: u16,
    pub event: Vec<u8>,
    pub stage: Stage,
    pub selected: bool,
    since: Instant,
}

impl Probe {
    pub fn new(ic: u16, event: Vec<u8>) -> Self {
        Self {
            ic,
            event,
            stage: Stage::Sent,
            selected: false,
            since: Instant::now(),
        }
    }
    /// The held key press with another key code and modifiers.
    pub fn key(&self, code: u8, state: u16) -> Vec<u8> {
        let mut event = self.event.clone();
        event[9] = code;
        event[36..38].copy_from_slice(&state.to_ne_bytes());
        event
    }
    pub fn expired(&self) -> bool {
        match self.stage {
            Stage::Sent => self.since.elapsed() >= ANSWER_LIMIT,
            Stage::Answered(t) => t.elapsed() >= GRACE,
            Stage::Reading(t) => t.elapsed() >= READ_LIMIT,
        }
    }
    /// The whole selected word after an edit, or None if it stays as it is.
    pub fn replace(&self, word: &str, edit: &Edit) -> Option<String> {
        if edit.remove == 0 && edit.text.is_empty() {
            return None;
        }
        let keep = word.chars().count().checked_sub(edit.remove)?;
        let mut text: String = word.chars().take(keep).collect();
        text.push_str(&edit.text);
        // Letters are never forwarded together with an edit.
        (!edit.forward).then_some(text)
    }
}

/// The chord is bound, and Zed is where it would be used.
pub fn bound() -> bool {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config")));
    config.is_some_and(|dir| {
        std::fs::read_to_string(dir.join("zed/keymap.json")).is_ok_and(|text| text.contains(MARK))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selected_word_is_replaced_as_a_whole() {
        let probe = Probe::new(1, vec![0; 40]);
        let mut session = nboard::Session::default();
        for (word, key, want) in [
            ("dau", 's', Some("dáu")),
            ("tiêng", 's', Some("tiếng")),
            ("dầu", 'd', Some("đầu")),
            ("dau ", 's', None),
            ("ban", 'h', None),
        ] {
            session.clear();
            session.sync_partial(word, false);
            let edit = session.press(nboard::Key::Char(key));
            assert_eq!(probe.replace(word, &edit).as_deref(), want, "{word}+{key}");
        }
    }
}
