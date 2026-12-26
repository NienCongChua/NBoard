//! Firefox with a page that is slow, as on an old computer, in any of the
//! compositors. A password after Tab must be complete, and only there. The
//! page tells its text to this program, as titles are out of reach in there.
use super::{chromium::key, wayland::Process, *};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::{Arc, Mutex};

pub fn wanted() -> bool {
    env::var_os("NBOARD_TEST_SLOW_FIREFOX").is_some()
}

/// Every letter takes the page `slow` ms, at last anything up to 160 ms.
const PAGE: &str = r#"<!doctype html><meta charset=utf-8>
<textarea id=f autofocus style="width:90%;height:60%"></textarea><input id=p type=password>
<script>
const [f, p] = document.querySelectorAll('#f, #p'); let slow = 0, seed = 1, n = 0;
const tell = () => fetch(`/t/${n++}/${encodeURIComponent(`${slow}:${f.value}|${p.value}`)}`);
const busy = () => { const uneven = seed = seed * 5 % 163;
    const t = performance.now() + (slow === 120 ? uneven : slow); while (performance.now() < t); tell(); };
f.oninput = p.oninput = p.onfocus = busy;
onkeydown = e => {
    if (e.key === 'Enter') { e.preventDefault(); const t = performance.now() + 380; while (performance.now() < t);
        if (p.value) slow = (slow + 30) % 150;
        f.value = p.value = ''; f.focus(); tell(); }
};
onload = () => { f.focus(); tell(); };
</script>"#;

/// What the page says, with the number of the message.
type Told = Arc<Mutex<(i64, String)>>;

fn serve(listener: TcpListener, told: Told) {
    for stream in listener.incoming().flatten() {
        let mut stream = stream;
        let mut head = Vec::new();
        let mut part = [0; 4096];
        while !head.windows(4).any(|w| w == b"\r\n\r\n") {
            match stream.read(&mut part) {
                Ok(n) if n > 0 => head.extend_from_slice(&part[..n]),
                _ => break,
            }
        }
        let head = String::from_utf8_lossy(&head).into_owned();
        let path = head.split(' ').nth(1).unwrap_or_default();
        let message = path.strip_prefix("/t/").and_then(|t| t.split_once('/'));
        if let Some((n, text)) = message {
            let n = n.parse().unwrap();
            let mut told = told.lock().unwrap();
            if n > told.0 {
                *told = (n, decode(text));
            }
        }
        let body = if path == "/" { PAGE } else { "" };
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{body}",
            body.len()
        );
    }
}
fn decode(text: &str) -> String {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let hex = [bytes.next().unwrap(), bytes.next().unwrap()];
            out.push(u8::from_str_radix(std::str::from_utf8(&hex).unwrap(), 16).unwrap());
        } else {
            out.push(b);
        }
    }
    String::from_utf8(out).unwrap()
}

pub unsafe fn firefox(home: &Path, window: usize, display: &str) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let told = Told::new(Mutex::new((-1, String::new())));
    let copy = told.clone();
    thread::spawn(move || serve(listener, copy));
    let text = || told.lock().unwrap().1.clone();

    let profile = home.join("slow-firefox");
    fs::create_dir(&profile).unwrap();
    let prefs = [
        ("browser.aboutwelcome.enabled", "false"),
        ("browser.preonboarding.enabled", "false"),
        ("termsofuse.bypassNotification", "true"),
        ("datareporting.policy.dataSubmissionEnabled", "false"),
        ("browser.startup.homepage_override.mstone", "\"ignore\""),
        // The page is on this computer.
        ("network.proxy.type", "0"),
        ("browser.translations.automaticallyPopup", "false"),
        ("signon.rememberSignons", "false"),
    ];
    let prefs = prefs.map(|(name, value)| format!("user_pref(\"{name}\", {value});\n"));
    fs::write(profile.join("user.js"), prefs.concat()).unwrap();
    let _browser = Process(
        Command::new("firefox")
            .args(["--no-remote", "--profile"])
            .arg(profile)
            .arg(url)
            .env("WAYLAND_DISPLAY", display)
            .env("MOZ_ENABLE_WAYLAND", "1")
            .env("GDK_BACKEND", "wayland")
            .env("GTK_IM_MODULE", "wayland")
            .env_remove("DISPLAY")
            .spawn()
            .unwrap(),
    );
    super::wayland::wait_for("Firefox", || (text() == "0:|").then_some(()));
    let d = XOpenDisplay(ptr::null());
    XSetInputFocus(d, window, 2, 0);
    XSync(d, 0);
    thread::sleep(Duration::from_millis(1500));
    let mut failures = Vec::new();
    for delay in [120, 60, 25] {
        for slow in [0, 30, 60, 90, 120] {
            super::wayland::wait_for("empty fields", || {
                (text() == format!("{slow}:|")).then_some(())
            });
            thread::sleep(Duration::from_millis(400));
            // As in a chat. Emptying the field takes longer than the pause: the
            // first letters are on their way before the old text is gone.
            key(d, 'a' as usize, false);
            key(d, 0xff0d, false);
            thread::sleep(Duration::from_millis(300));
            for c in "xin chaof vieetj nam, dduowcj roofi. tieengs\tmatjkhaaur".chars() {
                key(d, if c == '\t' { 0xff09 } else { c as usize }, false);
                thread::sleep(Duration::from_millis(delay));
            }
            let end = Instant::now() + Duration::from_secs(15);
            let want = format!("{slow}:xin chào việt nam, được rồi. tiếng|matjkhaaur");
            while text() != want && Instant::now() < end {
                thread::sleep(Duration::from_millis(50));
            }
            let got = text();
            if got != want {
                eprintln!("{delay} ms/key, {got:?}");
                failures.push(format!("{delay} ms/key, {got:?}"));
            }
            key(d, 0xff0d, false);
        }
    }
    XCloseDisplay(d);
    assert!(failures.is_empty(), "Firefox:\n{}", failures.join("\n"));
    println!("PASS Firefox with a slow page");
}
