//! From the key press to the text in the field, in real applications. Every
//! key is stamped when it is sent. The field must then show the text that the
//! composer predicts for that key, or for a later one if it skipped ahead.
//! The same keys are measured with Vietnamese off first: that part belongs to
//! the desktop and the application, only the rest is ours.
use super::{chromium::key, *};
use std::path::Path;
use std::time::SystemTime;

const TEXT: &str = "Ddaay laf ddaif tieengs nois Vieetj Nam, phats thanh tuwf Haf Nooij. \
    Chungs tooi hocj react hooks owr truwowngf, roofi ddi awn phowr cungf banj bef.";
/// Milliseconds between two keys: quick typing, very quick typing, a burst.
const PACES: [u64; 3] = [90, 25, 4];

pub(super) fn wanted() -> bool {
    env::var_os("NBOARD_TEST_LATENCY").is_some()
}
fn now() -> f64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    since.unwrap().as_secs_f64() * 1000.0
}

/// Keep some processor cores busy, as a compiler or a video call does.
fn load() {
    let count = env::var("NBOARD_TEST_LOAD").map_or(0, |n| n.parse().unwrap());
    for _ in 0..count {
        thread::spawn(|| loop {
            std::hint::black_box(0);
        });
    }
}

struct Run {
    /// What the field shows after each key.
    states: Vec<String>,
    sent: Vec<f64>,
    shown: Vec<Option<f64>>,
    next: usize,
    last: String,
}
impl Run {
    fn new(vietnamese: bool) -> Self {
        let mut session = nboard::Session::default();
        let mut raw = String::new();
        let states: Vec<_> = TEXT
            .chars()
            .map(|c| {
                raw.push(c);
                session.press(nboard::Key::Char(c));
                if vietnamese {
                    session.prefix().to_owned()
                } else {
                    raw.clone()
                }
            })
            .collect();
        Self {
            sent: Vec::new(),
            shown: vec![None; states.len()],
            states,
            next: 0,
            last: String::new(),
        }
    }
    fn see(&mut self, text: &str, at: f64) {
        if text == self.last {
            return;
        }
        text.clone_into(&mut self.last);
        let sent = self.sent.iter().filter(|t| **t <= at + 1.0).count();
        let known = &self.states[self.next.min(sent)..sent];
        if let Some(i) = known.iter().position(|state| state == text) {
            for shown in &mut self.shown[self.next..=self.next + i] {
                *shown = Some(at);
            }
            self.next += i + 1;
        }
    }
    fn done(&self) -> bool {
        self.next == self.states.len()
    }
    /// Prints one line and returns whether the text came out right.
    fn report(&self, place: &str, what: &str) -> bool {
        let mut all: Vec<f64> = (self.sent.iter().zip(&self.shown))
            .filter_map(|(sent, shown)| Some((shown.as_ref()? - sent).max(0.0)))
            .collect();
        println!("COVERAGE {place} {what} {}/{}", all.len(), self.sent.len());
        all.sort_by(f64::total_cmp);
        let at = |part: f64| {
            all.get(((all.len().max(1) - 1) as f64 * part).round() as usize)
                .copied()
                .unwrap_or(f64::NAN)
        };
        let right = self.last == *self.states.last().unwrap();
        println!(
            "LATENCY {place:<22} {what:<12} p50 {:6.1}  p95 {:6.1}  p99 {:6.1}  max {:6.1} ms{}",
            at(0.5),
            at(0.95),
            at(0.99),
            at(1.0),
            if right { "" } else { "  WRONG TEXT" }
        );
        if !right {
            println!("  got  {:?}\n  want {:?}", self.last, self.states.last());
        }
        right
    }
}

unsafe fn press(d: P, c: char, down: i32) {
    let send = |sym| {
        let code = XKeysymToKeycode(d, sym);
        assert_ne!(XTestFakeKeyEvent(d, code.into(), down, 0), 0);
    };
    if c.is_ascii_uppercase() {
        send(0xffe1);
    }
    send(c.to_ascii_lowercase() as usize);
    XSync(d, 0);
}

/// Type the text at each pace. `watch` looks at the field until the given
/// time and tells the run what it saw.
unsafe fn all(d: P, place: &str, mut watch: impl FnMut(&mut Run, f64)) {
    load();
    let mut right = true;
    let mut round = |vietnamese: bool, pace: u64| {
        key(d, 'a' as usize, true);
        let mut run = Run::new(vietnamese);
        let quiet = now() + 400.0;
        watch(&mut run, quiet);
        run.last.clear();
        let mut due = now();
        for c in TEXT.chars() {
            run.sent.push(now());
            press(d, c, 1);
            // A finger stays on a key for a good part of the time.
            let held = (pace as f64 * 0.7).min(60.0);
            watch(&mut run, due + held);
            press(d, c, 0);
            due += pace as f64;
            watch(&mut run, due);
        }
        let limit = now() + 5000.0;
        while !run.done() && now() < limit {
            let soon = now() + 20.0;
            watch(&mut run, soon);
        }
        let name = if vietnamese { "Telex" } else { "off" };
        let right = run.report(place, &format!("{name} {pace} ms"));
        // The right text is not enough: it once took 1200 ms.
        let slowest = (run.sent.iter().zip(&run.shown))
            .filter_map(|(sent, shown)| Some(shown.as_ref()? - sent))
            .fold(0.0, f64::max);
        assert!(pace != PACES[0] || slowest < 400.0, "{place} stood still");
        right
    };
    let toggle = || {
        key(d, 0x20, true);
        thread::sleep(Duration::from_millis(200));
    };
    toggle();
    for pace in PACES {
        right &= round(false, pace);
    }
    toggle();
    for pace in PACES {
        right &= round(true, pace);
    }
    assert!(right, "{place}: the text came out wrong");
}

pub(super) unsafe fn entry(d: P, entry: P, place: &str) {
    all(d, place, |run, until| loop {
        while gtk_events_pending() != 0 {
            gtk_main_iteration_do(0);
            let text = CStr::from_ptr(gtk_entry_get_text(entry)).to_str().unwrap();
            run.see(text, now());
        }
        if now() >= until {
            return;
        }
        thread::sleep(Duration::from_micros(100));
    });
}

/// Added to a page: says what the field `f` shows, and when.
pub(super) const SCRIPT: &str = "<script>f.addEventListener('input',()=>\
    console.log('NB-'+'LAT['+(performance.timeOrigin+performance.now())+' '+f.value+']END'))</script>";

pub(super) unsafe fn page(d: P, log: &Path, place: &str) {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = fs::File::open(log).unwrap();
    file.seek(SeekFrom::End(0)).unwrap();
    let mut rest = Vec::new();
    all(d, place, |run, until| loop {
        file.read_to_end(&mut rest).unwrap();
        while let Some(end) = rest.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = rest.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            let said = line
                .split_once("NB-LAT[")
                .and_then(|(_, s)| s.split_once("]END"));
            if let Some((at, text)) = said.and_then(|(s, _)| s.split_once(' ')) {
                run.see(text, at.parse().unwrap());
            }
        }
        if now() >= until {
            return;
        }
        thread::sleep(Duration::from_micros(500));
    });
}

/// Chromium with the GTK module on X11.
pub(super) unsafe fn chromium(home: &Path) {
    let page_file = home.join("latency.html");
    fs::write(
        &page_file,
        format!(
            "<!doctype html><meta charset=utf-8><title>NBoard regression</title>\
             <input id=f autofocus autocomplete=off spellcheck=false size=90>\
             <script>onload=()=>document.title='NBoard regression ready'</script>{SCRIPT}"
        ),
    )
    .unwrap();
    let mut url = String::from("file://");
    for byte in page_file.as_os_str().as_encoded_bytes() {
        use std::fmt::Write;
        write!(url, "%{byte:02X}").unwrap();
    }
    let url = url.replace("%2F", "/");
    let log = home.join("latency.log");
    let d = XOpenDisplay(ptr::null());
    assert!(!d.is_null());
    let mut browser = chromium::Browser(
        Command::new(super::browser())
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-networking",
                "--host-resolver-rules=MAP * ~NOTFOUND",
                "--disable-sync",
                "--disable-gpu",
                "--password-store=basic",
                "--disable-extensions",
                "--enable-logging=stderr",
            ])
            .arg(format!(
                "--user-data-dir={}",
                home.join("chromium").display()
            ))
            .arg(format!("--app={url}"))
            .stdout(std::process::Stdio::null())
            .stderr(fs::File::create(&log).unwrap())
            .spawn()
            .unwrap(),
    );
    let window = chromium::focus_window(&mut browser.0, "NBoard regression");
    XSetInputFocus(d, window, 2, 0);
    XSync(d, 0);
    chromium::wait_field(window, "ready");
    thread::sleep(Duration::from_millis(2500));
    let kind = if env::var_os("NBOARD_TEST_PLAIN").is_some() {
        "Chromium X11 plain"
    } else {
        "Chromium X11"
    };
    page(d, &log, kind);
    drop(browser);
    XCloseDisplay(d);
}
