//! A newly opened Chromium tab can dispatch GTK input before exposing
//! its editable node through ATK. Compose only the current burst locally.
//! Never request a selection or remove text from an unidentified field.
use super::*;
use std::path::Path;
use std::time::{Duration, Instant};

const INTER_KEY: Duration = Duration::from_millis(30);

struct Burst {
    input: Session,
    last: Instant,
    grace: bool,
    active: Duration,
}

impl Burst {
    fn new(now: Instant) -> Self {
        Self {
            input: Session::default(),
            last: now,
            grace: false,
            active: Duration::ZERO,
        }
    }

    fn delay(&mut self, now: Instant) -> Option<u32> {
        let elapsed = now.duration_since(self.last);
        if elapsed < INTER_KEY {
            Some((INTER_KEY - elapsed).as_millis().max(1) as u32)
        } else if !self.grace {
            // A late GLib callback can run before queued X events after
            // a browser stall. Give the event loop one turn to drain them.
            self.grace = true;
            Some(8)
        } else {
            None
        }
    }

    // Deliver a short burst as one edit. Splitting on the first Space
    // can make a page's input handler move focus before the next word.
    fn push(&mut self, key: Key, now: Instant) -> Option<Session> {
        // Don't count a stalled event loop as typing time.
        self.active += now.duration_since(self.last).min(INTER_KEY);
        let boundary = self.active >= Duration::from_millis(140)
            && self.input.prefix().ends_with(' ')
            && matches!(key, Key::Char(c) if c.is_ascii_alphabetic());
        self.last = now;
        self.grace = false;
        let completed = boundary.then(|| {
            self.active = Duration::ZERO;
            std::mem::take(&mut self.input)
        });
        self.input.press(key);
        completed
    }

    fn full(&self) -> bool {
        self.input.prefix().len() >= 384 || self.active >= Duration::from_millis(300)
    }

    fn finish(mut self, key: Key) -> Session {
        if key == Key::Break {
            self.input.finish_word();
        }
        self.input
    }
}

unsafe fn commit(ctx: Ptr, input: Session) {
    let text = input.prefix();
    if !text.is_empty() {
        if let Ok(text) = CString::new(text) {
            g_signal_emit_by_name(ctx, cstr!("commit"), text.as_ptr());
        }
    }
}

struct Pending {
    burst: Burst,
    anchor: Option<accessible::Anchor>,
    /// The field as it was before the last commit. The same word can stand
    /// there twice in a row: unchanged, it does not show this one yet.
    before: Option<accessible::Anchor>,
    expected: String,
    left: Option<Instant>,
    deadline: Instant,
}

/// Chromium and the browsers made from it share the address bar and the way
/// they start. Programs on Electron or CEF have the same engine only.
fn is_browser(program: &Path) -> bool {
    let name = program.file_name().and_then(|v| v.to_str());
    if matches!(
        name,
        Some("chromium" | "chromium-browser" | "chrome" | "brave" | "msedge")
            | Some("vivaldi-bin" | "opera" | "thorium" | "yandex_browser")
    ) {
        return true;
    }
    let Some(dir) = program.parent() else {
        return false;
    };
    let has = |file: &str| dir.join(file).exists();
    let apps = ["app", "app.asar", "default_app.asar", "electron.asar"];
    has("chrome_100_percent.pak")
        && has("resources.pak")
        && !has("libcef.so")
        && !apps
            .iter()
            .any(|app| dir.join("resources").join(app).exists())
}

impl Pending {
    unsafe fn find(&mut self, s: &State) {
        if self.anchor.is_none() && !self.before.as_ref().is_some_and(|f| f.unchanged()) {
            self.anchor = accessible::Anchor::capture(s, &self.expected);
        }
    }
}

pub(super) struct Startup {
    deadline: Cell<Option<Instant>>,
    document: Cell<bool>,
    pending: Cell<Option<Box<Pending>>>,
    /// What was written last, until the field shows it.
    written: Cell<Option<(String, Instant)>>,
}

impl Startup {
    pub(super) fn chromium() -> bool {
        static CHROMIUM: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *CHROMIUM.get_or_init(|| std::env::current_exe().is_ok_and(|p| is_browser(&p)))
    }

    pub(super) fn new() -> Self {
        Self {
            deadline: Cell::new(Self::chromium().then(|| Instant::now() + Duration::from_secs(2))),
            document: Cell::new(false),
            pending: Cell::new(None),
            written: Cell::new(None),
        }
    }

    unsafe fn commit(&self, ctx: Ptr, input: Session) {
        self.written
            .set(Some((input.prefix().to_owned(), Instant::now())));
        commit(ctx, input);
    }

    /// The field turned up right after a commit and does not show it yet. The
    /// next letter would start a new word there.
    pub(super) unsafe fn unseen(&self, s: &State) -> bool {
        let Some((text, since)) = self.written.take() else {
            return false;
        };
        let pending = self.pending.take();
        let composing = pending.is_some();
        self.pending.set(pending);
        if composing || text.is_empty() || since.elapsed() > Duration::from_millis(400) {
            return false;
        }
        let shown = accessible::focused(s).map(|field| field.shows(&text));
        // Without a field the next burst goes the same way.
        if shown == Some(false) {
            self.written.set(Some((text, since)));
        }
        shown == Some(false)
    }

    pub(super) fn close(&self) {
        self.deadline.set(None);
        self.document.set(false);
        self.pending.set(None);
    }

    pub(super) fn reset(&self) {
        if self.pending.take().is_some() {
            self.close();
        }
    }

    // Chromium may re-announce the same text client during startup. Only
    // retain input if the same editable and caret can be verified for
    // this burst. Never emit anything from a focus callback.
    pub(super) unsafe fn leave(&self, ctx: Ptr) {
        let pending = self.pending.take();
        self.written.set(None);
        self.close();
        if let Some(mut p) = pending {
            if !ENABLED.load(Relaxed) || sensitive(ctx, nil()) || p.left.is_some() {
                return;
            }
            // Never bind to a newly focused field merely because it is
            // available at focus-out. Require a prior commit in that case.
            if !p.expected.is_empty() {
                p.find(state(ctx));
            }
            if p.anchor.as_ref().is_some_and(|f| f.unchanged()) {
                p.left = Some(Instant::now());
                self.pending.set(Some(p));
            }
        }
    }

    pub(super) unsafe fn enter(&self) {
        if let Some(mut p) = self.pending.take() {
            if p.left
                .take()
                .is_some_and(|t| t.elapsed() < Duration::from_millis(5))
                && p.anchor.as_ref().is_some_and(|f| f.unchanged())
            {
                self.pending.set(Some(p));
            }
        }
    }

    unsafe fn take_active(&self) -> Option<Box<Pending>> {
        let p = self.pending.take()?;
        if p.left.is_some() || p.anchor.as_ref().is_some_and(|f| !f.unchanged()) {
            return None;
        }
        Some(p)
    }

    pub(super) fn probe(&self) -> Option<&Self> {
        let deadline = self.deadline.get()?;
        self.document.set(false);
        if Instant::now() >= deadline {
            self.close();
            return None;
        }
        Some(self)
    }

    pub(super) fn observe(&self, role: &[u8], editable: bool) {
        if editable || role == b"password text" {
            self.close();
        } else if role == b"document web" && self.deadline.get().is_some() {
            self.document.set(true);
        }
    }

    pub(super) unsafe fn begin(&self, ctx: Ptr, key: Key) -> bool {
        if !self.document.get() || !matches!(key, Key::Char(c) if c.is_ascii_alphabetic()) {
            return false;
        }
        let now = Instant::now();
        let Some(deadline) = self.deadline.get().filter(|d| *d > now) else {
            return false;
        };
        let mut burst = Burst::new(now);
        burst.push(key, now);
        self.pending.set(Some(Box::new(Pending {
            burst,
            anchor: None,
            before: None,
            expected: String::new(),
            left: None,
            deadline,
        })));
        accessible::schedule(ctx, state(ctx), INTER_KEY.as_millis() as u32);
        true
    }

    pub(super) unsafe fn extend(&self, ctx: Ptr, key: Key, replacing: bool) -> Option<bool> {
        let mut p = self.take_active()?;
        if replacing {
            return None;
        }
        match key {
            Key::Char(_) | Key::Backspace => {
                let now = Instant::now();
                if now >= p.deadline {
                    p.burst.input.press(key);
                    self.commit(ctx, p.burst.input);
                } else if let Some(completed) = p.burst.push(key, now) {
                    p.before = p
                        .anchor
                        .take()
                        .or_else(|| accessible::Anchor::capture(state(ctx), ""));
                    p.expected.clear();
                    p.expected.push_str(completed.prefix());
                    self.pending.set(Some(p));
                    self.commit(ctx, completed);
                } else if p.burst.full() {
                    self.commit(ctx, p.burst.input);
                } else if !p.burst.input.prefix().is_empty() {
                    self.pending.set(Some(p));
                }
                Some(true)
            }
            Key::Select if state(ctx).select_all_until.get().is_some() => {
                self.pending.set(Some(p));
                Some(false)
            }
            _ => {
                self.commit(ctx, p.burst.finish(key));
                Some(false)
            }
        }
    }

    pub(super) unsafe fn tick(&self, ctx: Ptr, s: &State) {
        if let Some(mut p) = self.take_active() {
            if !ENABLED.load(Relaxed) || !s.widget.get().is_null() || sensitive(ctx, nil()) {
                self.close();
            } else if let Some(delay) = p.burst.delay(Instant::now()) {
                p.find(s);
                self.pending.set(Some(p));
                accessible::schedule(ctx, s, delay);
            } else {
                self.commit(ctx, p.burst.input);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_keys(keys: &str, gap: u64) -> String {
        let mut now = Instant::now();
        let mut burst = Burst::new(now);
        let mut out = String::new();
        for c in keys.chars() {
            let key = if c == '\u{8}' {
                Key::Backspace
            } else {
                Key::Char(c)
            };
            if let Some(done) = burst.push(key, now) {
                out.push_str(done.prefix());
            }
            now += Duration::from_millis(gap);
        }
        out.push_str(burst.input.prefix());
        out
    }

    #[test]
    fn a_browser_is_known_by_name_or_by_its_files() {
        for name in ["/opt/brave.com/brave/brave", "/opt/google/chrome/chrome"] {
            assert!(is_browser(Path::new(name)));
        }
        assert!(!is_browser(Path::new("/usr/share/code/code")));
        let root = std::env::temp_dir().join(format!("nboard-engine-{}", std::process::id()));
        std::fs::create_dir_all(root.join("resources")).unwrap();
        let program = root.join("another");
        assert!(!is_browser(&program));
        for file in ["chrome_100_percent.pak", "resources.pak"] {
            std::fs::write(root.join(file), "").unwrap();
        }
        assert!(is_browser(&program));
        std::fs::write(root.join("resources/app.asar"), "").unwrap();
        assert!(!is_browser(&program));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn space_is_still_editable_after_browser_stall() {
        for gap in [0, 5, 15, 30, 250] {
            assert_eq!(type_keys("daauf \u{8}d", gap), "đầu");
            assert_eq!(type_keys("daauf \u{8}ds", gap), "đấu");
        }
    }

    #[test]
    fn startup_sentence_preserves_spacing_and_case() {
        for gap in [0, 1, 5, 10, 20, 35] {
            assert_eq!(type_keys("Ddaay laf ddaif tieengs nois Vieetj Nam, phats thanh tuwf ddaif truyeenf hinhf  Haf Nooij.", gap),
                "Đây là đài tiếng nói Việt Nam, phát thanh từ đài truyền hình  Hà Nội.");
        }
    }

    #[test]
    fn late_timer_allows_queued_keys_to_run_first() {
        let start = Instant::now();
        let mut burst = Burst::new(start);
        burst.push(Key::Char('d'), start);
        let late = start + Duration::from_millis(250);
        assert!(burst.delay(late).is_some());
        burst.push(Key::Char('d'), late);
        assert!(!burst.full());
        assert!(burst.delay(late + INTER_KEY).is_some());
        assert!(burst
            .delay(late + INTER_KEY + Duration::from_millis(10))
            .is_none());
        assert_eq!(burst.input.prefix(), "đ");
    }

    #[test]
    fn restore_incomplete_telex_before_tab_or_enter() {
        let now = Instant::now();
        let mut burst = Burst::new(now);
        for c in "vieet".chars() {
            burst.push(Key::Char(c), now);
        }
        assert_eq!(burst.finish(Key::Break).prefix(), "vieet");
    }
}
