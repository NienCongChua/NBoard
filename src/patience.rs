//! How long an application usually takes to answer. A fixed delay is too long
//! for most of them and too short for a busy one. This follows the answers of
//! one field the way TCP follows its round trips (RFC 6298): the average, and
//! four times the usual deviation from it.
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default)]
pub struct Patience {
    average: f32,
    deviation: f32,
    known: bool,
}

impl Patience {
    /// An answer came after this time.
    pub fn answered(&mut self, after: Duration) {
        let ms = after.as_secs_f32() * 1000.0;
        if self.known {
            self.deviation += ((ms - self.average).abs() - self.deviation) / 4.0;
            self.average += (ms - self.average) / 8.0;
        } else {
            (self.average, self.deviation, self.known) = (ms, ms / 2.0, true);
        }
    }
    /// No answer came in time: it is slower than it was.
    pub fn missed(&mut self) {
        if self.known {
            self.average = (self.average * 2.0).min(10_000.0);
            self.deviation = (self.deviation * 2.0).min(10_000.0);
        }
    }
    /// What even slow answers take, if that is known.
    pub fn usual(&self) -> Option<Duration> {
        let ms = (self.average + 4.0 * self.deviation).clamp(0.0, 60_000.0);
        self.known.then(|| Duration::from_secs_f32(ms / 1000.0))
    }
    /// The time after which an answer is late, never outside the limits.
    /// Without any experience that is the upper one.
    pub fn limit(&self, least: Duration, most: Duration) -> Duration {
        let most = most.max(least);
        self.usual().map_or(most, |usual| usual.clamp(least, most))
    }
}

/// Whether the keys come one by one, as from somebody typing, or in bursts.
/// Holding the first letter of a word for the next key only helps in a burst.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rhythm {
    last: Option<Instant>,
    calm: u8,
}
/// Two keys closer than this belong to a burst.
const BURST: Duration = Duration::from_millis(45);
const CALM: u8 = 6;

impl Rhythm {
    pub fn key(&mut self, now: Instant) {
        if let Some(last) = self.last.replace(now) {
            let quick = now.saturating_duration_since(last) < BURST;
            self.calm = if quick { 0 } else { (self.calm + 1).min(CALM) };
        }
    }
    /// No two of the last few keys were close to each other.
    pub fn is_calm(&self) -> bool {
        self.calm == CALM
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const LEAST: Duration = Duration::from_millis(4);
    const MOST: Duration = Duration::from_millis(100);
    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn nothing_is_assumed_about_an_unknown_application() {
        let mut p = Patience::default();
        assert_eq!(p.limit(LEAST, MOST), MOST);
        p.missed();
        assert_eq!(p.limit(LEAST, MOST), MOST);
    }

    #[test]
    fn a_quick_application_is_not_waited_for_long() {
        let mut p = Patience::default();
        for _ in 0..20 {
            p.answered(ms(2));
        }
        assert!(p.limit(LEAST, MOST) <= ms(5));
        assert!(p.limit(LEAST, MOST) >= LEAST);
    }

    #[test]
    fn one_slow_answer_buys_time_at_once_and_is_forgotten_later() {
        let mut p = Patience::default();
        for _ in 0..20 {
            p.answered(ms(2));
        }
        p.answered(ms(60));
        assert!(p.limit(LEAST, MOST) > ms(50));
        for _ in 0..40 {
            p.answered(ms(2));
        }
        assert!(p.limit(LEAST, MOST) < ms(10));
    }

    #[test]
    fn silence_makes_it_patient_up_to_the_limit() {
        let mut p = Patience::default();
        p.answered(ms(10));
        let before = p.limit(LEAST, MOST);
        p.missed();
        assert!(p.limit(LEAST, MOST) > before);
        for _ in 0..200 {
            p.missed();
        }
        assert_eq!(p.limit(LEAST, MOST), MOST);
        p.answered(ms(2));
        assert_eq!(p.limit(LEAST, MOST), MOST);
    }

    #[test]
    fn one_quick_pair_ends_a_calm_rhythm() {
        let (mut r, mut now) = (Rhythm::default(), Instant::now());
        for _ in 0..CALM {
            r.key(now);
            assert!(!r.is_calm());
            now += ms(120);
        }
        r.key(now);
        assert!(r.is_calm());
        r.key(now + ms(15));
        assert!(!r.is_calm());
    }
}
