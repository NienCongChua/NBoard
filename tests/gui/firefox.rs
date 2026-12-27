//! Drive a local Firefox page through the actual GTK module in Xvfb.
//! The window title includes the field generation so a previous matching
//! value can never satisfy a later check.
use super::chromium::{focus_window, key, selected_text, wait_field, Browser};
use super::*;
use std::path::Path;

// Bookmarks make the address bar complete a typed prefix and select the
// rest. A BackSpace then removed only that rest: "dow" became "doơ".
const SITES: [&str; 6] = ["docs", "tieng", "gooz", "truong", "facet", "aab"];
const TYPED: &[(&str, &str)] = &[
    ("dow", "dơ"),
    ("doos", "dố"),
    ("dowf ", "dờ "),
    ("tieengs", "tiếng"),
    ("truowngf", "trường"),
    ("gox", "gõ"),
    ("goof", "gồ"),
    ("fas", "fas"),
    ("facebook", "facebook"),
    ("aab", "aab"),
    ("aa", "â"),
    ("doc", "doc"),
    ("dow\x08o", "do"),
    ("tiengs vieetj", "tiengs việt"),
    ("tww", "tw"),
    ("wowf ", "wowf "),
    ("aaa", "aa"),
    ("daauf \x08ds", "đấu"),
    ("ddaay laf dow", "đây là dơ"),
    ("w", "ư"),
    ("ww", "w"),
    ("www.google", "www.google"),
    ("facebook.com", "facebook.com"),
];

unsafe fn address_bar(d: P) {
    let mut failures = Vec::new();
    for delay in [120, 45, 15, 0] {
        for &(keys, want) in TYPED {
            key(d, 'l' as usize, true);
            thread::sleep(Duration::from_millis(60));
            key(d, 0xff08, false);
            thread::sleep(Duration::from_millis(160));
            for c in keys.chars() {
                key(d, if c == '\x08' { 0xff08 } else { c as usize }, false);
                thread::sleep(Duration::from_millis(delay));
            }
            thread::sleep(Duration::from_millis(260));
            // The completion after the typed text is Firefox's own.
            let got = selected_text(d);
            // Firefox copies a complete address with its scheme.
            let got = got.strip_prefix("https://").unwrap_or(&got).to_owned();
            let completed = got.strip_prefix(want).is_some_and(|rest| {
                rest.is_empty() || SITES.iter().any(|s| got == format!("{s}.sites.vn/"))
            });
            if !completed {
                failures.push(format!("{keys:?} at {delay} ms: {got:?}, not {want:?}"));
            }
        }
    }
    assert!(failures.is_empty(), "address bar:\n{}", failures.join("\n"));
    println!("PASS Firefox address bar with completions");
}

pub unsafe fn run(home: &Path) {
    assert!(home.join("private-test").is_file());
    assert!(env::var_os("XAUTHORITY").is_some());
    assert_eq!(env::var("GTK_IM_MODULE").unwrap(), "nboard");
    let page = home.join("typing.html");
    fs::write(
        &page,
        r#"<!doctype html><meta charset=utf-8>
    <input id=f autofocus>
    <script>
    const field = document.querySelector('input');
    let trial=0, delayed=false, words=null, restarts=0;
    const echo=()=>document.title='NBoard regression '+(words?'words-'+words.join('/')+'|':trial+'-')+field.value+'!';
    field.oninput=()=>{
        // F2 turns the page into a typing test: Space scores the word
        // and clears the field in the same input event.
        if(words && field.value.endsWith(' ')){ words.push(field.value.slice(0,-1)); field.value=''; }
        echo();
        if(trial%3===2 && field.value.length===3 && !delayed){
            delayed=true;
            const until=performance.now()+145;
            while(performance.now()<until){}
        }
    };
    field.onkeydown=e=>{
        // F3 moves the caret after the 2nd character, like a mouse click.
        if(e.key==='F3') { e.preventDefault(); field.setSelectionRange(2,2); }
        if(e.key==='F2') {
            e.preventDefault(); words=[]; field.value='';
            document.title='NBoard regression restart-'+(++restarts)+'!';
        }
        if(e.key==='Enter') {
            e.preventDefault(); field.value=''; delayed=false; trial++; echo();
        }
    };
    window.onload=()=>{field.focus(); echo()};
    </script>"#,
    )
    .unwrap();
    let profile = home.join("firefox-profile");
    fs::create_dir(&profile).unwrap();
    fs::write(
        profile.join("user.js"),
        r#"
        user_pref("browser.shell.checkDefaultBrowser", false);
        user_pref("datareporting.policy.dataSubmissionEnabled", false);
        user_pref("browser.aboutwelcome.enabled", false);
        // Its terms of use would cover the page and take all keys.
        user_pref("browser.preonboarding.enabled", false);
        user_pref("termsofuse.bypassNotification", true);
        user_pref("browser.startup.homepage_override.mstone", "ignore");
        user_pref("browser.places.importBookmarksHTML", true);
        user_pref("browser.urlbar.suggest.searches", false);
    "#,
    )
    .unwrap();
    let bookmarks: String = SITES
        .iter()
        .map(|s| format!("<DT><A HREF=\"https://{s}.sites.vn/\">{s}</A>\n"))
        .collect();
    fs::write(
        profile.join("bookmarks.html"),
        format!("<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<H1>Bookmarks</H1>\n<DL><p>\n{bookmarks}</DL><p>\n"),
    )
    .unwrap();
    let mut browser = Browser(
        Command::new("firefox")
            .args(["--no-remote", "--profile"])
            .arg(profile)
            .arg(page)
            .spawn()
            .unwrap(),
    );
    let d = XOpenDisplay(ptr::null());
    assert!(!d.is_null());
    let w = focus_window(&mut browser.0, "NBoard regression 0-!");
    XSetInputFocus(d, w, 2, 0);
    XSync(d, 0);
    thread::sleep(Duration::from_millis(950));
    if env::var_os("NBOARD_TEST_FIREFOX_BAR").is_some() {
        thread::sleep(Duration::from_millis(2500));
        address_bar(d);
        key(d, 'q' as usize, true);
        XCloseDisplay(d);
        return;
    }
    let mut trial = 0;
    for delay in [60, 30, 12, 0] {
        for (input, want) in [
            ("nguwowif", "người"),
            ("truowngf", "trường"),
            ("ddaauf", "đầu"),
            ("dduowcj", "được"),
            ("windows", "windows"),
            ("tieengs", "tiếng"),
            ("vans@vieetj.com", "vans@vieetj.com"),
            ("ddawng.nhaapj@a.vn", "ddawng.nhaapj@a.vn"),
        ] {
            for repeat in 0..3 {
                // Type the second copy immediately after Enter, before
                // the parent process sees that the page cleared the field.
                if repeat != 1 {
                    wait_field(w, &format!("{trial}-!"));
                }
                for c in input.chars() {
                    key(d, c as usize, false);
                    thread::sleep(Duration::from_millis(delay));
                }
                wait_field(w, &format!("{trial}-{want}!"));
                key(d, 0xff0d, false);
                trial += 1;
            }
        }
        println!("PASS Firefox at {delay} ms including six 145 ms input stalls");
    }
    wait_field(w, &format!("{trial}-!"));
    // Tone keys inside a clicked word. A synthetic BackSpace left Firefox
    // with a stale caret, so the second key here turned "đầy" into "âyy".
    let steps = [
        ('f', "đầy là "),
        ('z', "đây là "),
        ('s', "đấy là "),
        ('j', "đậy là "),
        ('z', "đây là "),
    ];
    for (delay, gap) in [(40, 250), (15, 40), (0, 0)] {
        for c in "ddaay laf ".chars() {
            key(d, c as usize, false);
            thread::sleep(Duration::from_millis(delay));
        }
        wait_field(w, &format!("{trial}-đây là !"));
        key(d, 0xffc0, false);
        thread::sleep(Duration::from_millis(150));
        for (c, want) in steps {
            key(d, c as usize, false);
            if gap > 0 {
                wait_field(w, &format!("{trial}-{want}!"));
                thread::sleep(Duration::from_millis(gap));
            }
        }
        wait_field(w, &format!("{trial}-đây là !"));
        thread::sleep(Duration::from_millis(300));
        wait_field(w, &format!("{trial}-đây là !"));
        key(d, 0xff0d, false);
        trial += 1;
        wait_field(w, &format!("{trial}-!"));
    }
    println!("PASS Firefox tone keys inside a clicked word");
    // Backspace right after Space gives the keys back, and Ctrl+Space
    // converts what was typed with Vietnamese off.
    for delay in [40, 5] {
        let typing = |keys: &str| {
            for c in keys.chars() {
                key(d, if c == '\x08' { 0xff08 } else { c as usize }, false);
                thread::sleep(Duration::from_millis(delay));
            }
        };
        typing("coongty \x08");
        wait_field(w, &format!("{trial}-coongty!"));
        key(d, 0x20, true);
        typing(" tieengs vieetj");
        wait_field(w, &format!("{trial}-coongty tieengs vieetj!"));
        key(d, 0x20, true);
        wait_field(w, &format!("{trial}-coongty tiếng việt!"));
        typing(" nhes");
        wait_field(w, &format!("{trial}-coongty tiếng việt nhé!"));
        thread::sleep(Duration::from_millis(300));
        wait_field(w, &format!("{trial}-coongty tiếng việt nhé!"));
        key(d, 0xff0d, false);
        trial += 1;
        wait_field(w, &format!("{trial}-!"));
    }
    println!("PASS Firefox undo and rescue");
    let sentence = "Ddaay laf ddaif tieengs nois Vieetj Nam, phats thanh tuwf ddaif truyeenf hinhf Haf Nooij. ";
    let words = "Đây/là/đài/tiếng/nói/Việt/Nam,/phát/thanh/từ/đài/truyền/hình/Hà/Nội.";
    for (restart, delay) in [120, 60, 30, 15, 5, 0].into_iter().enumerate() {
        key(d, 0xffbf, false);
        wait_field(w, &format!("restart-{}!", restart + 1));
        thread::sleep(Duration::from_millis(150));
        for c in sentence.chars() {
            key(d, c as usize, false);
            thread::sleep(Duration::from_millis(delay));
        }
        wait_field(w, &format!("words-{words}|!"));
        thread::sleep(Duration::from_millis(300));
        wait_field(w, &format!("words-{words}|!"));
    }
    println!("PASS Firefox typing test page that clears its field on Space");
    key(d, 'q' as usize, true);
    XCloseDisplay(d);
    for _ in 0..40 {
        if browser.0.try_wait().unwrap().is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
}
