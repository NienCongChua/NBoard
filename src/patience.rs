//! How long an application usually takes to answer. A fixed delay is too long
//! for most of them and too short for a busy one. This follows the answers of
//! one field the way TCP follows its round trips (RFC 6298): the average, and
//! four times the usual deviation from it.
use std::time::Duration;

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
    /// The time after which an answer is late, never outside the limits.
    /// Without any experience that is the upper one.
    pub fn limit(&self, least: Duration, most: Duration) -> Duration {
        if !self.known {
            return most;
        }
        let ms = (self.average + 4.0 * self.deviation).clamp(0.0, 60_000.0);
        Duration::from_secs_f32(ms / 1000.0).clamp(least, most.max(least))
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
}
