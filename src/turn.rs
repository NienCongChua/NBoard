//! What happens to the keys that follow Tab.
use std::time::{Duration, Instant};

/// Tab, also with Shift: the next keys are meant for another field.
pub fn is_tab((sym, flags): (u32, u32)) -> bool {
    matches!(sym, 0xff09 | 0xfe20) && flags & !3 == 0
}

/// Whether an application has caught up with Tab. Until then the old field
/// would take text that was typed for the next one, perhaps a password. Keys
/// arrive in the right one, so they are passed on as they are.
#[derive(Default)]
pub struct Turn {
    pub tab: Option<Instant>,
    /// When the application was sent something, and has not answered yet.
    pub sent: Option<Instant>,
    lag: Duration,
    /// The last word from before Tab, until a report shows it. Firefox tells
    /// at once what it knew before the page got to the latest keys.
    pub word: Option<String>,
    /// The last key that was passed on.
    last: Option<Instant>,
}
/// Nobody types that fast for long. A password manager does, right after Tab.
const BURST: Duration = Duration::from_millis(45);
impl Turn {
    const LEAST: Duration = Duration::from_millis(150);
    const MOST: Duration = Duration::from_secs(3);
    pub fn send(&mut self, now: Instant) {
        self.sent.get_or_insert(now);
    }
    pub fn answer(&mut self, now: Instant) {
        if let Some(sent) = self.sent.take() {
            self.lag = now - sent;
        }
    }
    pub fn hear(&mut self, text: &str, now: Instant) {
        if self.word.as_ref().is_some_and(|word| text.contains(word)) {
            self.word = None;
            // Tab itself comes next.
            if let Some(tab) = self.tab.replace(now) {
                self.lag = self.lag.max(now - tab);
            }
        }
    }
    /// Whether this key has to be passed on as it is.
    pub fn key(&mut self, now: Instant) -> bool {
        let pending = self.pending(now);
        self.last = pending.then_some(now);
        pending
    }
    pub fn pending(&mut self, now: Instant) -> bool {
        let Some(tab) = self.tab else { return false };
        let silent = self.sent.map_or(Duration::ZERO, |sent| now - sent);
        let mut wait = (self.lag.max(silent) * 2).clamp(Self::LEAST, Self::MOST);
        if self.word.is_some() {
            wait = Self::MOST;
        }
        let burst = |last| now.saturating_duration_since(last) < BURST;
        if now - tab >= wait && !self.last.is_some_and(burst) {
            self.tab = None;
            self.last = None;
        }
        self.tab.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_after_tab_wait_for_a_slow_application() {
        let ms = Duration::from_millis;
        let start = Instant::now();
        let mut turn = Turn::default();
        assert!(!turn.pending(start));
        // One that answers at once has long changed the field.
        turn.send(start);
        turn.answer(start + ms(5));
        turn.tab = Some(start + ms(10));
        assert!(turn.pending(start + ms(100)));
        assert!(!turn.pending(start + ms(170)));
        // No answer yet: it has not come to Tab either.
        turn.send(start + ms(1000));
        turn.tab = Some(start + ms(1010));
        assert!(turn.pending(start + ms(2000)));
        turn.answer(start + ms(2100));
        assert!(turn.pending(start + ms(2200)));
        assert!(!turn.pending(start + ms(4100)));
        // It answers, but shows the text from before.
        turn = Turn {
            tab: Some(start),
            word: Some("tiếng".into()),
            ..Turn::default()
        };
        turn.hear("được rồi. tiên", start + ms(400));
        assert!(turn.pending(start + ms(500)));
        turn.hear("được rồi. tiếng ", start + ms(500));
        assert!(turn.pending(start + ms(1400)));
        assert!(!turn.pending(start + ms(1600)));
        // Typed by a program: all of it belongs together.
        turn = Turn {
            tab: Some(start),
            ..Turn::default()
        };
        for i in 1..20 {
            assert!(turn.key(start + ms(25 * i)));
        }
        assert!(!turn.key(start + ms(600)));
        assert!(!turn.key(start + ms(610)));
        assert!(is_tab((0xfe20, 1)) && !is_tab((0xff09, 4)));
    }
}
