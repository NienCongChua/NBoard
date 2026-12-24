//! Regression for LibreOffice Writer, which buffers letters while more
//! input is queued. Runs with a private profile on the parent's Xvfb.
use super::chromium::{focus_window, key, selected_text, Browser};
use super::*;

pub unsafe fn run(home: &std::path::Path) {
    assert!(home.join("private-test").is_file());
    assert!(env::var_os("XAUTHORITY").is_some());
    let sleep = |ms| thread::sleep(Duration::from_millis(ms));
    // LibreOffice accepts only a URL here, and the test home has spaces.
    let mut profile = String::from("-env:UserInstallation=file://");
    for byte in home.join("office").as_os_str().as_encoded_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._".contains(byte) {
            profile.push(*byte as char);
        } else {
            use std::fmt::Write;
            write!(profile, "%{byte:02X}").unwrap();
        }
    }
    let d = XOpenDisplay(ptr::null());
    assert!(!d.is_null());
    // The launcher script replaces itself; soffice.bin stays a child of it.
    let mut office = Browser(
        Command::new("soffice")
            .arg(profile)
            .args(["--norestore", "--nologo", "--writer"])
            .spawn()
            .unwrap(),
    );
    let w = focus_window(&mut office.0, "Untitled");
    XSetInputFocus(d, w, 2, 0);
    XSync(d, 0);
    sleep(5000);
    for (keys, expected) in [
        (
            "Ddaay laf mootj ddoanj vawn banr tieengs Vieetj ddeer thuwr booj gox, 15 tuwf.",
            "Đây là một đoạn văn bản tiếng Việt để thử bộ gõ, 15 từ.",
        ),
        ("Daauf \x08ds tir\x08eengs vieet \x08j", "Đấu tiếng việt"),
        // Writer alone handles these Backspaces after the later letters.
        ("Abcd\x08x Vieetj Nam\x08\x08\x08\x08hai", "Abcx Việthai"),
        // Space still reaches AutoCorrect, which capitalizes sentences.
        ("ddaay laf nhaf. tooi ddi ", "Đây là nhà. Tôi đi "),
    ] {
        // With no delay every key is queued before Writer handles the first.
        for delay in [0, 15, 60] {
            for c in keys.chars() {
                key(d, if c == '\x08' { 0xff08 } else { c as usize }, false);
                sleep(delay);
            }
            sleep(900);
            assert_eq!(
                selected_text(d).trim_end_matches('\n'),
                expected,
                "{keys:?} at {delay} ms/key"
            );
            key(d, 0xff08, false);
            sleep(200);
        }
    }
    XCloseDisplay(d);
    println!("PASS LibreOffice Writer bursts, corrections and AutoCorrect");
}
