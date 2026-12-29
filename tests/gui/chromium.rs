//! Regression for a stale caret after a browser-native Backspace. This is
//! a child of the integration runner, with its own Xvfb and clipboard.
use super::*;
use std::process::{Child, Stdio};

pub(super) struct Browser(pub(super) Child);
impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
pub(super) fn focus_window(browser: &mut Child, title: &str) -> usize {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        assert!(
            browser.try_wait().unwrap().is_none(),
            "Application exited before opening {title}"
        );
        let windows = Command::new("xwininfo")
            .args(["-root", "-tree"])
            .output()
            .unwrap();
        for line in String::from_utf8_lossy(&windows.stdout).lines() {
            if line.contains(title) {
                let id = line.split_whitespace().next().unwrap();
                return usize::from_str_radix(id.trim_start_matches("0x"), 16).unwrap();
            }
        }
        assert!(
            Instant::now() < deadline,
            "Window for {title} did not open on private display {}",
            String::from_utf8_lossy(&windows.stdout)
        );
        thread::sleep(Duration::from_millis(80));
    }
}

// A renderer under load can take longer than 250 ms to process Tab. The
// fixture reports focus through the window title so we never send Ctrl+A
// into the previous field while a suffix replacement is still in progress.
pub(super) fn wait_field(window: usize, id: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    let marker = format!("NBoard regression {id}");
    loop {
        let result = Command::new("xwininfo")
            .args(["-id", &window.to_string()])
            .output()
            .unwrap();
        let info = String::from_utf8_lossy(&result.stdout);
        if info.contains(&marker) {
            return;
        }
        assert!(Instant::now() < deadline, "Waiting for {id}: {info}");
        thread::sleep(Duration::from_millis(25));
    }
}

fn wait_value(window: usize, expected: &str) {
    wait_field(window, &format!("value-{}!", expected.replace(' ', "_")));
}
pub(super) unsafe fn key(d: P, sym: usize, ctrl: bool) {
    let send = |sym, down| {
        let code = XKeysymToKeycode(d, sym);
        assert_ne!(code, 0);
        assert_ne!(XTestFakeKeyEvent(d, code.into(), down, 0), 0);
    };
    if ctrl {
        send(0xffe3, 1);
    }
    let letter = (65..=90).contains(&sym);
    let shifted = letter || sym == '@' as usize;
    if shifted {
        send(0xffe1, 1);
    }
    let code = if letter { sym + 32 } else { sym };
    send(code, 1);
    send(code, 0);
    if shifted {
        send(0xffe1, 0);
    }
    if ctrl {
        send(0xffe3, 0);
    }
    XSync(d, 0);
}
extern "C" {
    fn XInternAtom(d: P, name: *const c_char, only_if_exists: i32) -> usize;
    fn XGetSelectionOwner(d: P, selection: usize) -> usize;
    fn XSetSelectionOwner(d: P, selection: usize, owner: usize, time: usize) -> i32;
}

unsafe fn clipboard(d: P) -> usize {
    XInternAtom(d, b"CLIPBOARD\0".as_ptr().cast(), 0)
}

unsafe fn next_owner(d: P, previous: usize) -> Option<usize> {
    let selection = clipboard(d);
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let owner = XGetSelectionOwner(d, selection);
        if owner != 0 && owner != previous {
            return Some(owner);
        }
        if Instant::now() > deadline {
            return None;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

unsafe fn copy_selection(d: P) -> Option<String> {
    // Only the temporary X server is accessible to this process. The IM
    // itself never touches a clipboard. Copy after settling, never while
    // the browser still has an internal selection for a replacement.
    // Clear just the private Xvfb selection. Wait for the browser to take
    // ownership again so a slow copy cannot return the previous sample.
    XSetSelectionOwner(d, clipboard(d), 0, 0);
    XSync(d, 0);
    copy_after(d, 0)
}

unsafe fn copy_after(d: P, previous: usize) -> Option<String> {
    key(d, 'a' as usize, true);
    key(d, 'c' as usize, true);
    next_owner(d, previous)?;
    read_clipboard()
}

fn read_clipboard() -> Option<String> {
    let result = Command::new("timeout")
        .args(["3", "xclip", "-selection", "clipboard", "-o"])
        .output()
        .unwrap();
    result
        .status
        .success()
        .then(|| String::from_utf8(result.stdout).unwrap())
}
pub(super) unsafe fn selected_text(d: P) -> String {
    copy_selection(d).expect("No clipboard owner on the test display")
}

// A fresh profile never offers inline history completions. Visit one
// synthetic site on loopback, then prove the "d" prefix really completes.
unsafe fn history_completion(d: P, window: usize) {
    use std::io::Write;
    let url = local_page("<title>NBoard regression history</title>".into())
        .replace("127.0.0.1", "daily.test");
    let sleep = |ms| thread::sleep(Duration::from_millis(ms));
    let address = || {
        key(d, 'l' as usize, true);
        sleep(100);
    };
    address();
    let before = XGetSelectionOwner(d, clipboard(d));
    let mut clip = Command::new("xclip")
        .args(["-selection", "clipboard", "-in"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    clip.stdin
        .take()
        .unwrap()
        .write_all(url.as_bytes())
        .unwrap();
    assert!(clip.wait().unwrap().success());
    // xclip can fork before taking ownership. Keep it alive until the
    // browser has actually pasted and copied the loopback URL back.
    let source = next_owner(d, before).expect("xclip did not acquire the test clipboard");
    assert_eq!(read_clipboard().as_deref(), Some(url.as_str()));
    // Chromium caches the clipboard's offered formats asynchronously.
    // Only the history fixture needs a paste, outside all typing timers.
    sleep(300);
    key(d, 'v' as usize, true);
    sleep(650);
    assert_eq!(copy_after(d, source).as_deref(), Some(url.as_str()));
    key(d, 0xff0d, false);
    wait_field(window, "history");
    sleep(350);
    address();
    key(d, 'd' as usize, false);
    sleep(350);
    // Vivaldi leaves out what is before and after the name.
    let shown = selected_text(d);
    let short = url.trim_start_matches("http://").trim_end_matches('/');
    assert!(
        shown == url || shown == short,
        "inline completion {shown:?}"
    );
    // Try both a long pause with the suggestion visible and an immediate
    // burst after it appears. Do not navigate to any of these strings.
    for (pause, rest, delay, want) in [
        (750, "daauf", 120, "đầu"),
        (55, "aauf \x08ds", 0, "đấu"),
        (120, "d", 0, "đ"),
        // Backspace takes only the suggestion away. Vivaldi has none yet by
        // then, and it takes the letter.
        (150, "\x08d", 0, if shown == url { "đ" } else { "d" }),
    ] {
        address();
        key(d, 'd' as usize, false);
        sleep(pause);
        for c in rest.chars() {
            key(d, if c == '\x08' { 0xff08 } else { c as usize }, false);
            sleep(delay);
        }
        sleep(350);
        assert_eq!(
            selected_text(d),
            want,
            "inline URL suggestion before {rest:?}"
        );
    }
    // A manual backwards selection must replace only "12". The first
    // replacement can immediately trigger a new suggestion for "da".
    for (initial, replacement, want) in [
        ("a12", "s", "as"),
        ("d12", "aauf", "dầu"),
        ("d12", "daauf", "ddầu"),
    ] {
        address();
        for c in initial.chars() {
            key(d, c as usize, false);
        }
        sleep(250);
        let shift = XKeysymToKeycode(d, 0xffe1);
        assert_ne!(shift, 0);
        XTestFakeKeyEvent(d, shift.into(), 1, 0);
        key(d, 0xff51, false);
        key(d, 0xff51, false);
        XTestFakeKeyEvent(d, shift.into(), 0, 0);
        XSync(d, 0);
        sleep(150);
        for c in replacement.chars() {
            key(d, c as usize, false);
            sleep(120);
        }
        sleep(250);
        assert_eq!(selected_text(d), want, "manual selection in {initial}");
    }
    println!("PASS Chromium inline URL completion, Telex, manual selection and Backspace");
}

// Like an online typing test: Space scores the word and clears the field
// inside the same input event, so the browser never reports that Space
// or the word before it. F2 restarts the test.
const TYPING_PAGE: &str = r#"<!doctype html><meta charset=utf-8>
    <title>NBoard regression</title>
    <input id=field autofocus autocomplete=off spellcheck=false>
    <script>
    let words=[], restarts=0;
    const title=s=>document.title='NBoard regression '+s;
    const ready=()=>{if(document.hasFocus() && document.activeElement===field) title('ready')};
    field.onfocus=window.onfocus=window.onload=ready;
    field.onkeydown=e=>{
        if(e.key!=='F2') return;
        e.preventDefault();
        words=[]; field.value='';
        title('restart-'+(++restarts)+'!');
    };
    field.oninput=()=>{
        if(field.value.endsWith(' ')){ words.push(field.value.slice(0,-1)); field.value=''; }
        title('value-'+words.join('/')+'|'+field.value+'!');
    };
    </script>"#;

// Fedora, Arch and openSUSE set none of the variables that make Chromium
// build its accessibility tree. Words are composed there.
const PLAIN_PAGE: &str = r#"<!doctype html><meta charset=utf-8>
    <title>NBoard regression</title>
    <input id=field autofocus autocomplete=off spellcheck=false>
    <script>
    const title=s=>document.title='NBoard regression '+s;
    const ready=()=>{if(document.hasFocus() && document.activeElement===field) title('ready')};
    field.onfocus=window.onfocus=window.onload=ready;
    field.oninput=()=>title('value-'+field.value.replaceAll(' ','_')+'!');
    </script>"#;

unsafe fn plain_test(d: P, w: usize) {
    let mut expected = String::new();
    for (pace, keys, text) in [
        (60, "tieengs Vieetj.", "tiếng Việt."),
        (30, " Ddaay laf Haf Nooij,", " Đây là Hà Nội,"),
        (
            12,
            " truowngf hocj windows ddepj.",
            " trường học windows đẹp.",
        ),
        (4, " Ddaay laf tieengs Vieetj.", " Đây là tiếng Việt."),
        (0, " Tooi yeeu tieengs Vieetj.", " Tôi yêu tiếng Việt."),
        (60, " daauf \u{8}ds.", " đấu."),
        (15, " vans@vieetj.com", " vans@vieetj.com"),
    ] {
        for c in keys.chars() {
            key(d, if c == '\u{8}' { 0xff08 } else { c as usize }, false);
            thread::sleep(Duration::from_millis(pace));
        }
        expected.push_str(text);
        wait_value(w, &expected);
        thread::sleep(Duration::from_millis(250));
        wait_value(w, &expected);
    }
    println!("PASS plain text composition at 60, 30, 12, 4 and 0 ms");
}

fn window_title(window: usize) -> String {
    let result = Command::new("xwininfo")
        .args(["-id", &window.to_string()])
        .output()
        .unwrap();
    let info = String::from_utf8_lossy(&result.stdout);
    info.lines()
        .find_map(|line| {
            let (a, b) = (line.find('"')?, line.rfind('"')?);
            (b > a).then(|| line[a + 1..b].to_owned())
        })
        .unwrap_or_else(|| info.into_owned())
}

// Wait for an exact page state, then make sure no late commit follows.
fn settles(window: usize, expected: &str, limit: Duration) -> Result<Duration, String> {
    let marker = format!("NBoard regression value-{expected}!");
    let since = Instant::now();
    loop {
        let title = window_title(window);
        if title == marker || title.starts_with(&format!("{marker} - ")) {
            break;
        }
        if since.elapsed() > limit {
            return Err(format!("{title:?} after {limit:?}"));
        }
        thread::sleep(Duration::from_millis(10));
    }
    let took = since.elapsed();
    thread::sleep(Duration::from_millis(300));
    let title = window_title(window);
    if title == marker || title.starts_with(&format!("{marker} - ")) {
        Ok(took)
    } else {
        Err(format!("late change to {title:?}"))
    }
}

// The real site keeps no Space in its field, so NBoard never sees an
// acknowledgement for it. The next word must not wait for one.
unsafe fn typing_test(d: P, w: usize) {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    let sleep = |ms| thread::sleep(Duration::from_millis(ms));
    // Optional busy workers. Run the whole test under taskset to keep
    // them on the same CPUs as the browser. They stop with this test.
    let stop = Arc::new(AtomicBool::new(false));
    let workers: Vec<_> = (0..env::var("NBOARD_TEST_TYPING_WORKERS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0)
        .min(8))
        .map(|_| {
            let stop = stop.clone();
            thread::spawn(move || {
                let until = Instant::now() + Duration::from_secs(100);
                while !stop.load(Ordering::Relaxed) && Instant::now() < until {
                    for _ in 0..4096 {
                        std::hint::spin_loop();
                    }
                }
            })
        })
        .collect();
    let mut restarts = 0;
    let mut restart = || {
        restarts += 1;
        key(d, 0xffbf, false);
        wait_field(w, &format!("restart-{restarts}!"));
        sleep(150);
    };
    let typed = |keys: &str, delay: u64| {
        for c in keys.chars() {
            key(d, if c == '\x08' { 0xff08 } else { c as usize }, false);
            sleep(delay);
        }
    };
    let mut failures = Vec::new();
    // The first letter after each cleared Space must appear promptly.
    for delay in [40, 90] {
        restart();
        typed("tieengs ", delay);
        sleep(60);
        typed("V", 0);
        match settles(w, "tiếng|V", Duration::from_millis(400)) {
            Ok(took) => println!("next word after {delay} ms/key: {took:?}"),
            Err(e) => {
                eprintln!("FAIL next word, {delay} ms/key: {e}");
                failures.push(format!("next word, {delay} ms/key: {e}"));
            }
        }
    }
    let sentence = "Ddaay laf ddaif tieengs nois Vieetj Nam, phats thanh tuwf ddaif truyeenf hinhf Haf Nooij. ";
    let words = "Đây/là/đài/tiếng/nói/Việt/Nam,/phát/thanh/từ/đài/truyền/hình/Hà/Nội.|";
    let corrections = "tir\x08eengs Vier\x08etj ddaa\x08\x08ddaay ";
    for delay in [120, 60, 30, 15, 10, 5, 2, 0] {
        for (keys, expected) in [(sentence, words), (corrections, "tiếng/Việt/đây|")] {
            restart();
            typed(keys, delay);
            match settles(w, expected, Duration::from_millis(1500)) {
                Ok(took) => println!("{delay} ms/key settled {took:?} after the last key"),
                Err(e) => {
                    eprintln!("FAIL {keys:?} at {delay} ms/key: {e}");
                    failures.push(format!("{keys:?} at {delay} ms/key: {e}"));
                }
            }
        }
    }
    stop.store(true, Ordering::Relaxed);
    let count = workers.len();
    for worker in workers {
        worker.join().unwrap();
    }
    assert!(
        failures.is_empty(),
        "typing test page:\n{}",
        failures.join("\n")
    );
    println!("PASS Chromium typing test page that clears its field on Space, {count} busy workers");
}

// A bare contenteditable has the role "panel", and Chromium's preloaded
// address bar popup holds a hidden text box that always claims the focus.
// The combo box moves accessibility focus to a suggestion on every input.
const SUGGEST_PAGE: &str = r#"<!doctype html><meta charset=utf-8>
    <title>NBoard regression</title>
    <div id=plain contenteditable autofocus style="height:9em"></div>
    <input id=combo role=combobox aria-autocomplete=list aria-controls=list>
    <ul id=list role=listbox></ul>
    <input id=inline><input id=secret type=password>
    <script>
    const title=s=>document.title='NBoard regression '+s;
    secret.onfocus=()=>title('secret');
    plain.onfocus=()=>title('ready');
    combo.onfocus=()=>title('combo');
    if(document.activeElement===plain) title('ready');
    inline.onfocus=()=>title('inline');
    // The page writes the rest of the word itself and selects it.
    inline.oninput=e=>{
        const s=inline.value, all='đường Huế';
        if(e.inputType.startsWith('insert') && s && all.startsWith(s)){
            inline.value=all; inline.setSelectionRange(s.length,all.length);
        }
        title('value-'+s.replace(/[ \u00a0]/g,'_')+'!');
        e.stopPropagation();
    };
    secret.oninput=e=>{
        title('value-'+inline.value.replaceAll(' ','_')+'|'+secret.value+'!');
        e.stopPropagation();
    };
    document.oninput=e=>{
        const s=e.target===combo?combo.value:plain.textContent;
        title('value-'+s.replace(/[ \u00a0]/g,'_')+'!');
        if(e.target!==combo) return;
        const word=s.split(' ').pop();
        list.innerHTML=word&&[0,1,2].map(i=>`<li role=option id=o${i}>${word} ${i}</li>`).join('');
        if(word) combo.setAttribute('aria-activedescendant','o0');
        else combo.removeAttribute('aria-activedescendant');
    };
    </script>"#;

unsafe fn suggest_test(d: P, window: usize) {
    for field in ["ready", "combo"] {
        wait_field(window, field);
        let mut text = String::new();
        for (delay, keys, word) in [
            (40, "Ddaay ", "Đây "),
            (15, "tieengs ", "tiếng "),
            (90, "Vieetj ", "Việt "),
            (0, "truwowngf ", "trường "),
        ] {
            for c in keys.chars() {
                key(d, c as usize, false);
                thread::sleep(Duration::from_millis(delay));
            }
            text.push_str(word);
            let started = Instant::now();
            wait_value(window, &text);
            // Writing to the hidden box took four seconds to give up.
            assert!(
                started.elapsed() < Duration::from_secs(2),
                "{field}: {text}"
            );
        }
        key(d, 0xff09, false);
    }
    for (delay, tab) in [(40, 40), (10, 10), (0, 0)] {
        wait_field(window, "inline");
        for c in "dduwowngf Huees".chars() {
            key(d, c as usize, false);
            thread::sleep(Duration::from_millis(delay));
        }
        wait_value(window, "đường Huế");
        // The first letters follow Tab before the browser has moved.
        key(d, 0xff09, false);
        for c in "wowsers9".chars() {
            thread::sleep(Duration::from_millis(tab));
            key(d, c as usize, false);
        }
        wait_value(window, "đường Huế|wowsers9");
        // Both fields empty again, and back to the first.
        for sym in ['a' as usize, 0xff08] {
            key(d, sym, sym == 'a' as usize);
        }
        wait_value(window, "đường Huế|");
        let shift = XKeysymToKeycode(d, 0xffe1);
        XTestFakeKeyEvent(d, shift.into(), 1, 0);
        key(d, 0xff09, false);
        XTestFakeKeyEvent(d, shift.into(), 0, 0);
        XSync(d, 0);
        wait_field(window, "inline");
        for sym in ['a' as usize, 0xff08] {
            key(d, sym, sym == 'a' as usize);
        }
        wait_value(window, "");
        thread::sleep(Duration::from_millis(300));
        // The next round starts as this one did.
        key(d, 0xff09, false);
        XTestFakeKeyEvent(d, shift.into(), 1, 0);
        key(d, 0xff09, false);
        XTestFakeKeyEvent(d, shift.into(), 0, 0);
        XSync(d, 0);
    }
    println!("PASS Chromium bare contenteditable, suggestions, and a password after Tab");
}

// Managed browsers can allow HTTP while blocking file: and data: URLs.
// Serve only the synthetic test page, never files from the test profile.
// Each GUI child runs one fixture and exits with its listener.
pub(super) fn local_page(page: String) -> String {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    thread::spawn(move || {
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
            page.len()
        );
        for mut client in listener.incoming().flatten() {
            let timeout = Some(Duration::from_secs(1));
            let _ = client.set_read_timeout(timeout);
            let _ = client.set_write_timeout(timeout);
            let mut request = [0; 8192];
            let mut used = 0;
            while let Ok(n) = client.read(&mut request[used..]) {
                used += n;
                if n == 0 || request[..used].ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            if request[..used].starts_with(b"GET / ") {
                let _ = client.write_all(response.as_bytes());
            } else {
                let _ = client.write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n");
            }
        }
    });
    url
}

pub unsafe fn run(home: &std::path::Path) {
    assert!(home.join("private-test").is_file());
    assert!(env::var_os("XAUTHORITY").is_some());
    assert_eq!(env::var("GTK_IM_MODULE").unwrap(), "nboard");
    let normal_page = concat!(
        "<!doctype html><meta charset=utf-8><title>NBoard regression</title>",
        "<input autofocus value='bạn ' onfocus=\"document.title='NBoard regression first'\" ",
        "oninput=\"if(this.value==='d' && !this.dataset.delayed){this.dataset.delayed=1;",
        "const end=performance.now()+440;while(performance.now()&lt;end){}}",
        "if(this.value==='k'){const end=performance.now()+900;",
        "while(performance.now()&lt;end){}}",
        "document.title='NBoard regression value-'+this.value.replaceAll(' ','_')+'!'\">",
        "<input value='next field' onfocus=\"document.title='NBoard regression second-'+this.previousElementSibling.value+'!'\">",
        r#"<main>
            <div contenteditable></div>
            <div contenteditable><p>mot</p><p>hai&nbsp;</p></div>
            <div contenteditable><div>mot</div><div>hai&nbsp;</div></div>
            <input value="🙂 ">
            <div contenteditable>🙂&nbsp;</div>
            <input oninput="this.value=this.value.toUpperCase()">
            <input role=combobox>
            <h1 contenteditable></h1>
            <ul><li tabindex=0 contenteditable>muc&nbsp;</li></ul>
            <article contenteditable></article>
            <blockquote contenteditable></blockquote>
            <input list=words><datalist id=words><option value=zzz></datalist>
            <aside></aside><input>
            <div id=paragraphs contenteditable role=textbox><p><br></p></div>
            <div contenteditable role=textbox><p>đã</p><p><br></p></div>
            <textarea></textarea>
            <input oninput="this.value=this.value.toUpperCase()">
            <input id=chat>
            </main>
            <script>
            const first=document.querySelector('input');
            first.onkeydown=e=>{
                if(e.key==='F3'){
                    e.preventDefault();
                    setTimeout(()=>first.nextElementSibling.focus(),10);
                    return;
                }
                if(e.key==='F4'){
                    e.preventDefault();
                    first.value='🙂 tiếng kia';
                    first.setSelectionRange(5,5); // DOM offsets are UTF-16.
                    document.title='NBoard regression vowel';
                    return;
                }
                if(e.key!=='F2') return;
                e.preventDefault();
                first.value='mua dầu ăn';
                first.setSelectionRange(4,7);
                document.title='NBoard regression substring';
            };
            const main=document.querySelector('main'), sent=[];
            let stalls=0;
            function stall(ms=300){
                ++stalls;
                const until=performance.now()+ms;
                while(performance.now()<until){}
            }
            const fields=[...main.querySelectorAll('input,textarea,[contenteditable]')];
            const title=s=>document.title='NBoard regression '+s;
            main.addEventListener("focusin",e=>{
                const t=e.target;
                if(t.dataset.visited) return; t.dataset.visited=1;
                if(t.tagName=='TEXTAREA') t.value='\n';
                if(t.setSelectionRange) t.setSelectionRange(t.value.length,t.value.length);
                else if(t.lastChild) getSelection().collapse(t.lastChild,t.lastChild.length??t.lastChild.childNodes.length);
                title('field-'+fields.indexOf(t)+'!');
            });
            main.oninput=e=>{
                if(e.target===chat && sent.length===4 && stalls===0) stall();
                const s=e.target.id==='paragraphs'?[...e.target.children].map(p=>p.textContent).join('/'):
                    e.target.isContentEditable?e.target.textContent:e.target.value;
                title('value-'+s.replace(/[ \u00a0]/g,'_').replaceAll('\n','/')+'!');
            };
            main.onkeydown=e=>{
                if(e.target==chat && e.key=='Enter'){
                    if(sent.length===8) stall();
                    if(sent.length===12) stall(550);
                    if(sent.length===16) stall(420);
                    e.preventDefault(); sent.push(chat.value); chat.value='';
                    title('sent-'+stalls+'-'+sent.join('/')+'!');
                }
            };
            document.querySelector('aside').innerHTML='<span>node</span>'.repeat(1300);
            </script>"#
    );
    let startup = env::var_os("NBOARD_TEST_STARTUP").is_some();
    let twice = env::var("NBOARD_TEST_STARTUP").is_ok_and(|v| v == "twice");
    let typing = env::var_os("NBOARD_TEST_TYPING").is_some();
    let suggest = env::var_os("NBOARD_TEST_SUGGEST").is_some();
    let plain = env::var_os("NBOARD_TEST_PLAIN").is_some();
    let page = if plain {
        PLAIN_PAGE
    } else if typing {
        TYPING_PAGE
    } else if suggest {
        SUGGEST_PAGE
    } else if twice {
        // A busy page shows each word a little late.
        r#"<!doctype html><meta charset=utf-8>
            <title>NBoard regression</title><input id=first autofocus>
            <script>
            const title=s=>document.title='NBoard regression '+s;
            // The window can have focus before the autofocus task runs.
            const ready=()=>{if(document.hasFocus() && document.activeElement===first) title('ready')};
            first.onfocus=window.onfocus=window.onload=ready;
            document.oninput=()=>{
                const end=performance.now()+20; while(performance.now()<end);
                title('value-'+first.value.replaceAll(' ','_')+'!');
            };
            </script>"#
    } else if startup {
        // A page can advance focus on the first input event. No part
        // of the initial burst should be replayed into the next field.
        r#"<!doctype html><meta charset=utf-8>
            <title>NBoard regression</title>
            <input id=first autofocus value="abc"><input id=second value="other">
            <script>
            const title=s=>document.title='NBoard regression '+s;
            const ready=()=>{if(document.hasFocus() && document.activeElement===first) title('ready')};
            first.onfocus=window.onfocus=window.onload=ready;
            first.onselect=()=>{if(first.selectionStart===0 && first.selectionEnd===3) title('selected')};
            document.oninput=()=>{
                if(first.value.startsWith('xin ')) second.focus();
                title('value-'+(first.value+'|'+second.value).replaceAll(' ','_')+'!');
            };
            </script>"#
    } else {
        normal_page
    };
    let url = local_page(page.to_owned());
    // Keep one connection alive. Otherwise Xvfb may reset when the
    // initial xwininfo exits just as Chromium is opening its connection.
    let d = XOpenDisplay(ptr::null());
    assert!(!d.is_null());
    let mut command = if let Some(exe) = env::var_os("NBOARD_TEST_ELECTRON").filter(|_| plain) {
        let script = home.join("electron.cjs");
        fs::write(&script, include_str!("electron.cjs")).unwrap();
        let mut cmd = Command::new(exe);
        cmd.arg(script);
        cmd
    } else {
        Command::new(super::browser())
    };
    let mut browser = Browser(
        command
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-networking",
                "--no-proxy-server",
                "--host-resolver-rules=MAP daily.test 127.0.0.1, MAP * ~NOTFOUND, EXCLUDE 127.0.0.1",
                "--disable-sync",
                "--disable-gpu",
                "--password-store=basic",
                "--disable-extensions",
            ])
            .arg(format!(
                "--user-data-dir={}",
                home.join("chromium").display()
            ))
            .arg(if startup || suggest || plain {
                format!("--app={url}")
            } else {
                url
            })
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let w = focus_window(&mut browser.0, "NBoard regression");
    let sleep = |ms| thread::sleep(Duration::from_millis(ms));
    if plain {
        XSetInputFocus(d, w, 2, 0);
        XSync(d, 0);
        wait_field(w, "ready");
        plain_test(d, w);
        key(d, 'q' as usize, true);
        XCloseDisplay(d);
        return;
    }
    if typing {
        XSetInputFocus(d, w, 2, 0);
        XSync(d, 0);
        wait_field(w, "ready");
        typing_test(d, w);
        key(d, 'q' as usize, true);
        XCloseDisplay(d);
        return;
    }
    if suggest {
        XSetInputFocus(d, w, 2, 0);
        XSync(d, 0);
        suggest_test(d, w);
        key(d, 'q' as usize, true);
        XCloseDisplay(d);
        return;
    }
    if startup {
        XSetInputFocus(d, w, 2, 0);
        XSync(d, 0);
        wait_field(w, "ready");
        if twice {
            // The word before must not stand in for the same word after it.
            for c in "ddaauf ".repeat(12).chars() {
                key(d, c as usize, false);
                sleep(35);
            }
            wait_value(w, &"đầu ".repeat(12));
            key(d, 'q' as usize, true);
            XCloseDisplay(d);
            println!("PASS the same word again and again in a new Chromium");
            return;
        }
        key(d, 'a' as usize, true);
        wait_field(w, "selected");
        for c in "xin daauf \u{8}ds".chars() {
            key(d, if c == '\u{8}' { 0xff08 } else { c as usize }, false);
        }
        wait_value(w, "xin đấu|other");
        sleep(250);
        wait_value(w, "xin đấu|other");
        key(d, 'q' as usize, true);
        XCloseDisplay(d);
        println!("PASS Chromium startup, Space + Backspace, automatic focus change");
        return;
    }
    // The X window can be visible before the initial field is focused.
    // Don't inject the first test sequence until its fixture is readable.
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        sleep(350);
        XSetInputFocus(d, w, 2, 0);
        XSync(d, 0);
        sleep(120);
        let initial = copy_selection(d);
        // Use a different word from the first replacement. If Chromium
        // re-announces the field during that burst, a lost commit is visible.
        if initial.as_deref() == Some("bạn ") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "Test field not ready: {initial:?}"
        );
    }
    // The renderer can re-announce the selected input while the initial
    // 'd' has been sent, but before ATK has echoed the new word.
    key(d, 'd' as usize, false);
    sleep(162);
    // Leave off the space so wait_value cannot see the same title as
    // the first Space + Backspace trial immediately below.
    for c in "aauf".chars() {
        key(d, c as usize, false);
        sleep(10);
    }
    wait_value(w, "dầu");
    assert_eq!(selected_text(d), "dầu");
    println!("PASS initial replacement across a delayed first commit");
    for delay in [0, 4, 20, 40] {
        for (word, before, count, mark, expected) in [
            ("daauf ", "dầu ", 1, 'd', "đầu"),
            ("ddaauf ", "đầu ", 1, 's', "đấu"),
            ("tieengx", "tiễng", 1, 's', "tiến"),
            ("daauf  ", "dầu  ", 2, 'd', "đầu"),
        ] {
            for c in word.chars() {
                key(d, c as usize, false);
                sleep(15);
            }
            wait_value(w, before);
            assert_eq!(selected_text(d), before);
            key(d, 0xff57, false); // End, collapse selection at the end of the field
            sleep(150);
            for _ in 0..count {
                key(d, 0xff08, false);
                sleep(delay);
            }
            key(d, mark as usize, false);
            wait_value(w, expected);
            assert_eq!(
                selected_text(d),
                expected,
                "after {before:?}, delay {delay} ms"
            );
        }
    }
    // No caret refresh or pause between the word, Space, Backspace
    // and the correction. The last check left "đầu" selected. Alternate
    // expected values so wait_value cannot accept the previous page title.
    for (keys, expected) in [
        ("daauf \x08ds", "đấu"),
        ("daauf \x08d", "đầu"),
        ("ddaauf \x08s daauf \x08d", "đấu đầu"),
        ("tir\x08eengs Vier\x08etj", "tiếng Việt"),
        ("Aae\x08ron, ddas\x08auf", "Aaron, đầu"),
        ("visu\x08su", "visu"),
        ("visu\x08sual", "visual"),
        ("asss", "ass"),
        ("asssistant", "assistant"),
        ("assi", "asi"),
        ("abc\x08\x08\x08ddaauf", "đầu"),
    ] {
        for c in keys.chars() {
            key(d, if c == '\x08' { 0xff08 } else { c as usize }, false);
        }
        wait_value(w, expected);
        assert_eq!(selected_text(d), expected, "burst {keys:?}");
    }
    println!("PASS Chromium corrections without pauses");
    key(d, 0xffc1, false); // F4 puts the caret between i and ế.
    wait_field(w, "vowel");
    sleep(120);
    key(d, 'f' as usize, false);
    wait_value(w, "🙂 tiềng kia");
    assert_eq!(selected_text(d), "🙂 tiềng kia");
    println!("PASS Chromium correction across the caret after an emoji");
    key(d, 0xffbf, false); // F2 selects only "dầu", without Ctrl+A.
    wait_field(w, "substring");
    sleep(120);
    for c in "daauf \x08ds".chars() {
        key(d, if c == '\x08' { 0xff08 } else { c as usize }, false);
    }
    wait_value(w, "mua đấu ăn");
    assert_eq!(selected_text(d), "mua đấu ăn");
    println!("PASS Chromium selected word between two other words");
    // Press Tab while the second d may still be waiting for the browser
    // to select the first one. Check both fields after the focus change.
    for c in "ban d".chars() {
        key(d, c as usize, false);
        sleep(20);
    }
    wait_value(w, "ban d");
    assert_eq!(selected_text(d), "ban d");
    key(d, 0xff57, false);
    sleep(150);
    key(d, 'd' as usize, false);
    key(d, 0xff09, false);
    wait_field(w, "second");
    assert_eq!(selected_text(d), "next field");
    let shift = XKeysymToKeycode(d, 0xffe1);
    XTestFakeKeyEvent(d, shift.into(), 1, 0);
    key(d, 0xff09, false);
    XTestFakeKeyEvent(d, shift.into(), 0, 0);
    XSync(d, 0);
    wait_field(w, "first");
    assert_eq!(selected_text(d), "ban đ");
    println!("PASS Tab immediately after dd");
    // Stall the local renderer on the initial k for longer than the old
    // 600 ms expiry. Only the fixture is delayed, never the IM process.
    for c in "kieemr thuwr".chars() {
        key(d, c as usize, false);
        sleep(20);
    }
    wait_value(w, "kiểm thử");
    assert_eq!(selected_text(d), "kiểm thử");
    println!("PASS queued input during a 900 ms renderer stall");
    for delay in [0, 2, 7, 15] {
        for c in "ddaauf".chars() {
            key(d, c as usize, false);
            sleep(10);
        }
        wait_value(w, "đầu");
        key(d, 'a' as usize, true);
        sleep(delay);
        for c in "daauf ".chars() {
            key(d, c as usize, false);
            sleep(6);
        }
        wait_value(w, "dầu ");
        assert_eq!(selected_text(d), "dầu ", "after Ctrl+A at {delay} ms");
    }
    println!("PASS fast Ctrl+A replacement at 0, 2, 7 and 15 ms");
    // Also replace the entire field before the first word has settled.
    for (delay, input, expected) in [(0, "daauf an", "dầu an"), (10, "daauf em", "dầu em")] {
        for c in "ddaauf".chars() {
            key(d, c as usize, false);
            sleep(3);
        }
        sleep(delay);
        key(d, 'a' as usize, true);
        for c in input.chars() {
            key(d, c as usize, false);
            sleep(6);
        }
        wait_value(w, expected);
        assert_eq!(selected_text(d), expected, "Ctrl+A during a pending edit");
    }
    println!("PASS Ctrl+A while the previous edit is still pending");
    // A function key that does nothing must not take the edit before it along.
    for (gap, delay) in [(3, 0), (12, 20), (0, 0), (5, 10)] {
        // The page stands still for 900 ms after the 'k'.
        for (word, expected) in [("dd", "đx"), ("vieetj", "việtx"), ("kieem", "kiêmx")] {
            key(d, 'a' as usize, true);
            sleep(20);
            for c in word.chars() {
                key(d, c as usize, false);
                sleep(gap);
            }
            key(d, 0xffc5, false);
            sleep(delay);
            key(d, 'x' as usize, false);
            wait_value(w, expected);
            assert_eq!(selected_text(d), expected, "F8 after {word}");
        }
    }
    println!("PASS a function key right after an edit");
    key(d, 'a' as usize, true);
    sleep(20);
    for c in "daauf em".chars() {
        key(d, c as usize, false);
        sleep(20);
    }
    wait_value(w, "dầu em");
    sleep(100);
    key(d, 'a' as usize, true);
    sleep(100);
    // The page changes focus just after the press, while ATK can still
    // report the selection in the first field. Never write 'd' to the next.
    key(d, 0xffc0, false);
    key(d, 'd' as usize, false);
    // Check the key reached the original field, too. Discarding a pending
    // replacement on blur would leave the new field intact but lose the key.
    wait_field(w, "second-d!");
    sleep(120);
    assert_eq!(selected_text(d), "next field");
    println!("PASS pending text stays out of an automatically focused field");
    for i in 0..=17 {
        key(d, 0xff09, false);
        wait_field(w, &format!("field-{i}!"));
        sleep(100);
        if i == 17 {
            let mut sent = Vec::new();
            let mixed = [
                ("ddaauf", "đầu"),
                ("xin chaof", "xin chào"),
                ("thuowr", "thuở"),
                ("tieengs vieetj", "tiếng việt"),
            ];
            for (stalls, delay) in [12, 0, 25, 32, 12].into_iter().enumerate() {
                let mut batch = if stalls == 0 { [mixed[1]; 4] } else { mixed };
                if stalls >= 2 {
                    // Enter may still expose the selection used for "ào"
                    // while the next two messages arrive in the same box.
                    batch.swap(0, 1);
                }
                for (raw, expected) in batch {
                    for c in raw.chars() {
                        key(d, c as usize, false);
                        // The first message may still be invisible when
                        // the second one pauses just before the tone key.
                        let pause = stalls == 4 && raw == "ddaauf" && c == 'u';
                        sleep(if pause { 32 } else { delay });
                    }
                    key(d, 0xff0d, false);
                    sleep(delay);
                    sent.push(expected);
                }
                let marker = format!("sent-{stalls}-{}!", sent.join("/"));
                wait_field(w, &marker);
                // A late input into the cleared field changes the title.
                sleep(150);
                wait_field(w, &marker);
            }
            // Wait for the final commit before Enter. There is no pending
            // renderer edit left to flush, but finish() must still run.
            for c in "vieet".chars() {
                key(d, c as usize, false);
                sleep(35);
            }
            wait_value(w, "viêt");
            sleep(200);
            key(d, 0xff0d, false);
            sent.push("vieet");
            wait_field(w, &format!("sent-4-{}!", sent.join("/")));
            println!("PASS 20 consecutive messages including four stalls and a delayed Enter");
            break;
        }
        if i == 13 {
            // Enter can move to the new paragraph before the accessibility
            // tree has cleared its selection of "ệt" in the previous one.
            for c in "ddaauf tieengs Vieetj\ntruowngf\nDdaay laf ddaif".chars() {
                key(d, if c == '\n' { 0xff0d } else { c as usize }, false);
                sleep(12);
            }
            wait_value(w, "đầu tiếng Việt/trường/Đây là đài");
            continue;
        }
        // Allow the first character to be acknowledged separately.
        let raw = if i == 16 {
            "windows truowngf"
        } else {
            "ddaauf tieengs Vieetj"
        };
        for c in raw.chars() {
            key(d, c as usize, false);
            sleep(if i >= 14 {
                60
            } else if i % 2 == 0 {
                5
            } else {
                20
            });
        }
        let expected = match i {
            1 | 2 => "mothai đầu tiếng Việt",
            3 | 4 => "🙂 đầu tiếng Việt",
            5 => "ĐẦU TIẾNG VIỆT",
            8 => "muc đầu tiếng Việt",
            14 => "đãđầu tiếng Việt",
            15 => "/đầu tiếng Việt",
            16 => "WINDOWS TRƯỜNG",
            _ => "đầu tiếng Việt",
        };
        wait_value(w, expected);
    }
    println!("PASS rich text, caret after br, real newline, uppercase input, emoji and large page");
    // The omnibox is a native browser control, distinct from an HTML input.
    // Keep searches local and never submit any of the synthetic text.
    for delay in [Some(0), Some(60), Some(15), Some(5), Some(0), None, Some(0)] {
        key(d, 'l' as usize, true);
        sleep(100);
        // Alternate short bursts with gaps on both sides of the 18 ms
        // batching threshold, as well as longer breaks within words.
        let gaps = [0, 0, 5, 16, 19, 34, 0, 0, 138];
        let sentence = "Ddaay laf ddaif tieengs nois Vieetj Nam, phats thanh tuwf ddaif truyeenf hinhf  Haf Nooij.";
        for (i, c) in sentence.chars().enumerate() {
            key(d, c as usize, false);
            sleep(delay.unwrap_or(gaps[i % gaps.len()]));
        }
        sleep(500);
        assert_eq!(
            selected_text(d),
            "Đây là đài tiếng nói Việt Nam, phát thanh từ đài truyền hình  Hà Nội.",
            "omnibox delay in ms (None for variable timing): {delay:?}"
        );
    }
    println!("PASS Chromium omnibox at 60, 15, 5, 0 ms and variable timing");
    for delay in [30, 120] {
        key(d, 'l' as usize, true);
        sleep(100);
        for c in "ddaaud\x08s".chars() {
            key(d, if c == '\x08' { 0xff08 } else { c as usize }, false);
            sleep(delay);
        }
        sleep(500);
        assert_eq!(selected_text(d), "đấu", "omnibox delay {delay} ms");
    }
    println!("PASS Chromium omnibox Backspace plus s at 30 and 120 ms");
    for delay in [60, 5, 0] {
        let typing = |keys: &str| {
            for c in keys.chars() {
                key(d, if c == '\x08' { 0xff08 } else { c as usize }, false);
                sleep(delay);
            }
        };
        key(d, 'l' as usize, true);
        sleep(100);
        typing("coongty \x08");
        sleep(400);
        assert_eq!(selected_text(d), "coongty", "undo, {delay} ms");
        key(d, 'l' as usize, true);
        sleep(100);
        key(d, 0x20, true);
        typing("tieengs vieetj");
        sleep(400);
        key(d, 0x20, true);
        sleep(200);
        typing(" nhes");
        sleep(400);
        assert_eq!(selected_text(d), "tiếng việt nhé", "rescue, {delay} ms");
    }
    println!("PASS Chromium undo and rescue");
    history_completion(d, w);
    key(d, 'q' as usize, true);
    XCloseDisplay(d);
    for _ in 0..30 {
        if browser.0.try_wait().unwrap().is_some() {
            break;
        }
        sleep(50);
    }
    println!("PASS Chromium Backspace plus d/s at 0, 4, 20, 40 ms");
}
