//! What happens to the keys that follow Tab.
use std::time::{Duration, Instant};

/// Tab, also with Shift: the next keys are meant for another field.
pub fn is_tab((sym, flags): (u32, u32)) -> bool {
    // Shift, the locks and the keyboard group, which X11 puts in the same
    // word, do not change the target.
    matches!(sym, 0xff09 | 0xfe20 | 0xff89) && flags & crate::SHORTCUT == 0
}

/// The last words, enough to tell them from the text before.
pub fn tail(text: &str) -> &str {
    let mut starts = text.rmatch_indices(' ').map(|(at, _)| at + 1);
    let start = starts.find(|at| text.len() - at > 24).unwrap_or_default();
    &text[start..]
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
    word: Option<String>,
    /// The latest report.
    text: String,
    /// The text that Tab was typed after, once a report shows it. Another one
    /// tells that Tab is done and that the caret is still in this field.
    seen: Option<String>,
    /// The last key that was passed on.
    last: Option<Instant>,
    /// When the latest key was pressed. It can take a while to come in.
    pressed: Option<Instant>,
    /// The time of the first key, on the clock of the keyboard as well.
    clock: Option<(Instant, u32)>,
}
/// Nobody types that fast for long. A password manager does, right after Tab.
const BURST: Duration = Duration::from_millis(45);
/// Without spaces, which may have been on their way with Tab.
fn bare(text: &str) -> String {
    text.replace([' ', '\u{a0}'], "")
}
impl Turn {
    const LEAST: Duration = Duration::from_millis(150);
    const MOST: Duration = Duration::from_secs(4);
    /// The page takes even longer than its browser, which gives the answers.
    const SLOW: Duration = Duration::from_millis(250);
    /// Another field has the focus.
    pub fn field(&mut self) {
        *self = Self {
            lag: self.lag,
            clock: self.clock,
            ..Self::default()
        };
    }
    /// A key that was pressed at this time, in milliseconds, comes in now. If
    /// that takes long, the whole computer is slow.
    pub fn stamp(&mut self, time: u32, now: Instant) {
        self.pressed = Some(now);
        let clock = self.clock.get_or_insert((now, time));
        let real = now.saturating_duration_since(clock.0).as_millis() as i64;
        let late = real - i64::from(time.wrapping_sub(clock.1) as i32);
        if !(0..=5000).contains(&late) {
            // The first one was late itself, or this is another keyboard.
            *clock = (now, time);
        } else {
            self.pressed = now.checked_sub(Duration::from_millis(late as u64));
            if late >= 100 {
                self.lag = self.lag.max(Self::SLOW);
            }
        }
    }
    pub fn send(&mut self, now: Instant) {
        self.sent.get_or_insert(now);
    }
    pub fn answer(&mut self, now: Instant) {
        if let Some(sent) = self.sent.take() {
            // One quick answer among slow ones may belong to an earlier key.
            self.lag = (now - sent).max(self.lag * 3 / 4);
        }
    }
    /// Tab goes out after this word. Without one, it is not known whether the
    /// application tells its text.
    pub fn leave(&mut self, word: Option<&str>, now: Instant) {
        self.tab = Some(now);
        (self.word, self.seen) = (None, None);
        match word.map(str::trim).filter(|word| !word.is_empty()) {
            Some(word) if self.text.contains(word) => self.seen = Some(bare(&self.text)),
            word => self.word = word.map(str::to_owned),
        }
    }
    pub fn hear(&mut self, text: &str, now: Instant) {
        self.text.clear();
        self.text.push_str(text);
        let other = |seen: &String| !text.is_empty() && bare(text) != *seen;
        if self.seen.as_ref().is_some_and(other) {
            (self.tab, self.seen, self.last) = (None, None, None);
        }
        if self.word.as_ref().is_some_and(|word| text.contains(word)) {
            self.word = None;
            self.seen = Some(bare(text));
            // Tab itself comes next.
            if let Some(tab) = self.tab.replace(now) {
                self.lag = self.lag.max(now - tab);
            }
        }
    }
    /// Whether this key has to be passed on as it is.
    pub fn key(&mut self, now: Instant) -> bool {
        let pending = self.pending(now);
        self.last = pending.then_some(self.pressed.unwrap_or(now));
        pending
    }
    pub fn pending(&mut self, now: Instant) -> bool {
        let Some(tab) = self.tab else { return false };
        let silent = self.sent.map_or(Duration::ZERO, |sent| now - sent);
        let mut wait = (self.lag.max(silent) * 2).clamp(Self::LEAST, Self::MOST);
        let slow = self.lag.max(silent) >= Self::SLOW;
        if slow || self.word.is_some() || self.seen.is_some() {
            wait = Self::MOST;
        }
        let pressed = self.pressed.unwrap_or(now);
        let burst = |last| pressed.saturating_duration_since(last) < BURST;
        if now - tab >= wait && !self.last.is_some_and(burst) {
            self.tab = None;
            self.last = None;
            self.seen = None;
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
        assert!(turn.pending(start + ms(4900)));
        assert!(!turn.pending(start + ms(5100)));
        // It answers, but shows the text from before.
        turn = Turn::default();
        turn.leave(Some("tiếng "), start);
        turn.hear("được rồi. tiên", start + ms(400));
        assert!(turn.pending(start + ms(500)));
        turn.hear("được rồi. tiếng", start + ms(500));
        turn.hear("được rồi. tiếng ", start + ms(510));
        assert!(turn.pending(start + ms(4400)));
        assert!(!turn.pending(start + ms(4600)));
        // It has gone on in the same field.
        turn.leave(Some("tiếng"), start);
        turn.hear("được rồi. tiếng ", start + ms(10));
        assert!(turn.pending(start + ms(400)));
        turn.hear("được rồi. tiếng \tm", start + ms(500));
        assert!(!turn.pending(start + ms(500)));
        // The keys themselves come late.
        turn = Turn::default();
        turn.stamp(u32::MAX - 50, start);
        turn.leave(None, start);
        turn.stamp(49, start + ms(110));
        assert!(!turn.pending(start + ms(200)));
        turn.leave(None, start + ms(200));
        turn.stamp(149, start + ms(500));
        assert!(turn.pending(start + ms(3000)));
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
        assert!(crate::masked("●●") && !crate::masked("") && !crate::masked("• a"));
        assert!(is_tab((0xfe20, 1)) && !is_tab((0xff09, 4)));
    }

    /// "Keys after Tab never end up in the old field": nothing is composed
    /// before the application shows the text from before Tab, or time is up.
    #[test]
    fn no_key_is_taken_before_the_old_text_arrived() {
        let mut seed = 0x3a5a5u64;
        let mut random = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as usize % n
        };
        let ms = |n: usize| Duration::from_millis(n as u64);
        for _ in 0..5_000 {
            let start = Instant::now();
            let mut turn = Turn::default();
            turn.leave(Some("tiếng"), start);
            let mut now = start;
            for _ in 0..random(20) {
                now += ms(random(300));
                if now - start >= Turn::MOST {
                    break;
                }
                match random(3) {
                    0 => turn.hear(["", "ti", "một tiến"][random(3)], now),
                    1 => turn.send(now),
                    _ => turn.answer(now),
                }
                assert!(turn.key(now), "{:?}", now - start);
            }
            // It does not wait for ever either.
            now += Turn::MOST + ms(100);
            assert!(!turn.key(now));
            // Another field starts anew.
            turn.leave(Some("tiếng"), now);
            turn.field();
            assert!(!turn.key(now));
        }
    }
}
