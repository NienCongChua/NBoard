//! Regression test for plain VS Code, recognized from its own executable
//! name, including xterm.js. Runs against native EditContext by default
//! (--disable-extensions, no settings changes), matching an unmodified
//! install. The test shell reads input as data. The fixture never
//! executes typed text.
use super::chromium::{focus_window, key, selected_text, Browser};
use super::*;
use std::path::Path;

#[path = "code_stall.rs"]
mod stall;

fn sleep(ms: u64) {
    thread::sleep(Duration::from_millis(ms));
}

unsafe fn type_keys(d: P, text: &str, delay: u64) {
    for c in text.chars() {
        let sym = if c == '\x08' { 0xff08 } else { c as usize };
        key(d, sym, false);
        sleep(delay);
    }
}

fn expect_line(file: &Path, n: usize, expected: &str) {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let text = fs::read_to_string(file).unwrap_or_default();
        if let Some(line) = text.lines().nth(n) {
            assert_eq!(line, expected, "Line {n} of {}", file.display());
            return;
        }
        assert!(
            Instant::now() < end,
            "Waiting for line {n} of {}",
            file.display()
        );
        sleep(30);
    }
}

// Run each instance through the normal parent so that it gets its own
// X server, D-Bus session, home, shell and editor profile.
pub(super) fn load() {
    for delays in [[60; 6], [40, 50, 60, 75, 90, 100]] {
        let mut children = Vec::new();
        for delay in delays {
            children.push(
                Command::new(env::current_exe().unwrap())
                    .env_remove("NBOARD_TEST_CODE_LOAD")
                    .env("NBOARD_TEST_CODE", "1")
                    .env("NBOARD_TEST_CODE_MS", delay.to_string())
                    .spawn()
                    .unwrap(),
            );
            // Avoid two xvfb-run processes trying to claim the same display.
            sleep(100);
        }
        let mut failures = Vec::new();
        for (i, mut child) in children.into_iter().enumerate() {
            if !child.wait().unwrap().success() {
                failures.push((i, delays[i]));
            }
        }
        assert!(
            failures.is_empty(),
            "Failed sessions (index, ms): {failures:?}"
        );
        println!("PASS six concurrent VS Code terminals at {delays:?} ms");
    }
}

pub unsafe fn run(home: &Path) {
    assert!(home.join("private-test").is_file());
    assert!(env::var_os("XAUTHORITY").is_some());
    assert_eq!(env::var("GTK_IM_MODULE").unwrap(), "nboard");
    // A plain VS Code profile, not one nboard install would set up. The
    // direct ATK path must come from recognizing the running executable.
    let profile = home.join("code-profile");
    let settings = profile.join("User/settings.json");
    let extra = r#"
    "workbench.startupEditor":"none",
    "security.workspace.trust.enabled":false,
    "window.restoreWindows":"none",
    "telemetry.telemetryLevel":"off",
    "update.mode":"none",
    "editor.quickSuggestions":{"comments":"off","other":"off","strings":"off"},
    "terminal.integrated.shellIntegration.enabled":false,
    "terminal.integrated.defaultProfile.linux":"NBoardTest",
    "terminal.integrated.profiles.linux":{
        "NBoardTest":{"path":"/bin/bash","args":["--norc","--noprofile","__FIXTURE__"]}
    }
}"#;
    let fixture = home.join("fixture");
    let mut extra = extra.replace("__FIXTURE__", fixture.to_str().unwrap());
    // The default test run exercises native EditContext, matching the
    // compatibility path NBoard ships for plain VS Code. NBOARD_TEST_CODE_LEGACY
    // forces editor.editContext:false instead, to test that fixture separately.
    if env::var_os("NBOARD_TEST_CODE_LEGACY").is_some() {
        extra.insert_str(0, r#""editor.editContext":false,"#);
    }
    if env::var_os("NBOARD_TEST_CODE_EDITOR").is_some() {
        let ms = env::var("NBOARD_TEST_CODE_AUTOSAVE")
            .map(|value| value.parse::<u32>().unwrap())
            .unwrap_or(200);
        if ms > 0 {
            extra.insert_str(
                0,
                &format!(r#""files.autoSave":"afterDelay","files.autoSaveDelay":{ms},"#),
            );
        }
    }
    let suggest = env::var_os("NBOARD_TEST_CODE_SUGGEST").is_some();
    if suggest {
        // Keep IntelliSense at its default, as in a new installation.
        let off = r#""editor.quickSuggestions":{"comments":"off","other":"off","strings":"off"},"#;
        assert!(extra.contains(off));
        extra = extra.replace(off, "");
    }
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(&settings, format!("{{{extra}")).unwrap();
    fs::write(
        fixture,
        r#"printf 'ready\n' > "$HOME/terminal"
while IFS= read -er line; do printf '%s\n' "$line" >> "$HOME/terminal"; done
"#,
    )
    .unwrap();
    let file = home.join("nboard-regression.txt");
    fs::write(&file, "").unwrap();
    let exe = env::var_os("NBOARD_TEST_CODE_BIN").unwrap_or_else(|| "/usr/share/code/code".into());
    let mut editor = Browser(
        Command::new(exe)
            .current_dir(home)
            .env("ACCESSIBILITY_ENABLED", "1")
            .args([
                "--force-renderer-accessibility",
                "--disable-gpu",
                "--disable-extensions",
                "--skip-welcome",
                "--skip-release-notes",
                "--password-store=basic",
                "--user-data-dir",
            ])
            .arg(&profile)
            .args(["--new-window", "--"])
            .arg(&file)
            .spawn()
            .unwrap(),
    );
    let d = XOpenDisplay(ptr::null());
    assert!(!d.is_null());
    let w = focus_window(&mut editor.0, "nboard-regression.txt");
    XSetInputFocus(d, w, 2, 0);
    XSync(d, 0);
    if suggest {
        sleep(4000);
        check_suggestions(d, &file);
        key(d, 113, true);
        XCloseDisplay(d);
        sleep(500);
        return;
    }
    if env::var_os("NBOARD_TEST_CODE_EDITOR").is_some() {
        sleep(5000);
        check_editor_load(d, &file, &editor.0, &profile);
        key(d, 113, true);
        XCloseDisplay(d);
        sleep(500);
        return;
    }
    let load_delay = env::var("NBOARD_TEST_CODE_MS")
        .ok()
        .map(|ms| ms.parse::<u64>().unwrap());
    let stall = env::var_os("NBOARD_TEST_CODE_STALL").is_some();
    let terminal_only = load_delay.is_some() || stall;
    sleep(if terminal_only { 5500 } else { 3500 });
    if !terminal_only {
        check_editor(d, &file);
    }
    key(d, 96, true);
    let terminal = home.join("terminal");
    expect_line(&terminal, 0, "ready");
    let mut line = 1;
    if terminal_only {
        // Finishing startup can return focus to the editor even though
        // Bash has already signalled readiness. Click inside the terminal
        // on the private 1280 x 1024 display before sending the first key.
        sleep(2700);
        assert_ne!(XTestFakeMotionEvent(d, -1, 320, 720, 0), 0);
        for down in [1, 0] {
            assert_ne!(XTestFakeButtonEvent(d, 1, down, 0), 0);
        }
        XSync(d, 0);
        sleep(300);
        if stall {
            stall::check(&editor.0, &profile, d, &terminal);
        } else if let Some(delay) = load_delay {
            check_terminal(d, &terminal, &mut line, delay, true);
        }
    } else {
        sleep(1000);
        for delay in [60, 30, 20, 15, 0] {
            check_terminal(d, &terminal, &mut line, delay, false);
        }
        check_return(d, &terminal, line);
    }
    key(d, 113, true);
    XCloseDisplay(d);
    sleep(500);
}

// Run inside the private Xvfb child. Pin that process and Code to two
// CPUs with taskset for the load test. The workers die with this process
// and also have a hard deadline, even if the editor stops responding.
unsafe fn check_editor_load(d: P, file: &Path, editor: &std::process::Child, profile: &Path) {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    // A window title can appear before the editor accepts input. Confirm
    // that the open file is editable and the save path is live first.
    type_keys(d, "q", 40);
    sleep(300);
    key(d, 's' as usize, true);
    expect_line(file, 0, "q");
    let mut workers = Vec::new();
    let stop = Arc::new(AtomicBool::new(false));
    let count = env::var("NBOARD_TEST_CODE_WORKERS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(2)
        .min(4);
    for _ in 0..count {
        let stop = stop.clone();
        workers.push(thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(85);
            while !stop.load(Ordering::Relaxed) && Instant::now() < until {
                for _ in 0..4096 {
                    std::hint::spin_loop();
                }
            }
        }));
    }
    let mut errors = 0;
    let mut total = 0;
    let stalls = env::var_os("NBOARD_TEST_CODE_STALL").is_some();
    // Inter-key delay, time for Ctrl+A, deletion key, time after
    // deletion, additional time before Ctrl+S. Include a save while a
    // replacement is still in flight, and a selection held for 300 ms.
    let backspace = 0xff08;
    let delete = 0xffff;
    for (delay, gap, erase, after, save) in [
        (60, 100, backspace, 200, 650),
        (120, 5, backspace, 10, 650),
        (15, 5, backspace, 10, 0),
        (0, 0, backspace, 0, 0),
        (60, 5, backspace, 10, 0),
        (60, 300, delete, 0, 650),
    ] {
        for (raw, want) in [
            ("ddaauf tieengs Vieetj", "đầu tiếng Việt"),
            ("windows truowngf", "windows trường"),
            ("visu\x08su", "visu"),
            ("asssistant", "assistant"),
            ("daauf \x08d", "đầu"),
            ("tieengs", "tiếng"),
            ("truowngf", "trường"),
            ("ddaauf", "đầu"),
        ] {
            key(d, 'a' as usize, true);
            sleep(gap);
            key(d, erase, false);
            sleep(after);
            if stalls {
                stall::type_with_pause(editor, profile, d, raw, delay);
            } else {
                type_keys(d, raw, delay);
            }
            sleep(save);
            let previous = fs::metadata(file).unwrap().modified().unwrap();
            key(d, 's' as usize, true);
            let deadline = Instant::now() + Duration::from_secs(2);
            while fs::metadata(file).unwrap().modified().unwrap() == previous
                && fs::read_to_string(file).unwrap() != want
                && Instant::now() < deadline
            {
                sleep(20);
            }
            sleep(130);
            total += 1;
            let actual = fs::read_to_string(file).unwrap();
            if actual != want {
                errors += 1;
                eprintln!("MISMATCH editor {delay} ms, wait {save} ms before save, {raw:?}: {actual:?} expected {want:?}");
            }
        }
        println!("Checked {total} editor phrases through {delay} ms, {errors} errors so far");
    }
    stop.store(true, Ordering::Relaxed);
    for worker in workers {
        worker.join().unwrap();
    }
    assert_eq!(errors, 0);
    println!("PASS VS Code editor, {total} saved phrases with {count} busy workers");
}

// Once the file holds words that match the one being typed, the suggestion
// list opens and takes the accessibility focus from the editor.
unsafe fn check_suggestions(d: P, file: &Path) {
    for (line, delay) in [60, 90, 30, 120, 60, 0].into_iter().enumerate() {
        type_keys(
            d,
            "Vieetj Nam ddaats nuwowcs tieengs Vieetj truwowngf hocj ",
            delay,
        );
        sleep(400);
        key(d, 115, true);
        expect_line(file, line, "Việt Nam đất nước tiếng Việt trường học ");
        key(d, 0xff0d, false);
        sleep(200);
    }
    println!("PASS VS Code editor with word suggestions open");
}

unsafe fn check_editor(d: P, file: &Path) {
    let text = "ddaauf tieengs Vieetj";
    type_keys(d, text, 35);
    sleep(400);
    key(d, 115, true);
    expect_line(file, 0, "đầu tiếng Việt");
    for (hotkey, prefix) in [('p', ""), ('P', ">"), ('f', ""), ('p', "")] {
        key(d, hotkey as usize, true);
        sleep(850);
        type_keys(d, text, 40);
        sleep(450);
        assert_eq!(
            selected_text(d),
            format!("{prefix}đầu tiếng Việt"),
            "Ctrl+{hotkey}"
        );
        key(d, 0xff1b, false);
        sleep(450);
    }
    key(d, 'a' as usize, true);
    sleep(450);
    key(d, 0xff08, false);
    sleep(200);
    type_keys(d, "daauf \x08ds asssistant visu\x08su.", 12);
    sleep(450);
    assert_eq!(selected_text(d), "đấu assistant visu.", "Telex regression");
    println!("PASS VS Code editor, Quick Open, Command Palette and Find");
}

// Only this private fixture reads lines as data. Give a guarded Return
// a second explicit confirmation and report it. Never retry on a mismatch.
unsafe fn confirm_if_needed(d: P, terminal: &Path, line: usize, delay: u64) {
    let until = Instant::now() + Duration::from_millis(750);
    while fs::read_to_string(terminal).unwrap().lines().count() == line {
        if Instant::now() >= until {
            println!("CONFIRM VS Code terminal line {line} at {delay} ms");
            key(d, 0xff0d, false);
            break;
        }
        sleep(20);
    }
}

unsafe fn check_terminal(d: P, terminal: &Path, line: &mut usize, delay: u64, under_load: bool) {
    let mut samples = vec![
        ("e ddaauf tieengs Vieetj", "e đầu tiếng Việt"),
        ("ddaauf tieengs Vieetj", "đầu tiếng Việt"),
        ("windows", "windows"),
        ("tieengs", "tiếng"),
        ("truowngf", "trường"),
        ("ddaauf", "đầu"),
        ("windows truowngf", "windows trường"),
        ("e windows truowngf", "e windows trường"),
    ];
    if !under_load {
        samples.push(("ddaauf tieengs Vieetj daauf \x08ds", "đầu tiếng Việt đấu"));
    }
    for (keys, expected) in samples {
        type_keys(d, keys, delay);
        sleep(160);
        key(d, 0xff0d, false);
        if under_load {
            confirm_if_needed(d, terminal, *line, delay);
        }
        expect_line(terminal, *line, expected);
        *line += 1;
        if !under_load {
            sleep(200);
        }
    }
    println!("PASS VS Code terminal at {delay} ms");
}

unsafe fn check_return(d: P, terminal: &Path, mut line: usize) {
    // Return racing the final tone must not submit an unaccented word.
    // If it confirmed the composition, a second explicit Return submits.
    for delay in [60, 0] {
        type_keys(d, "ddaau", delay);
        key(d, 'f' as usize, false);
        key(d, 0xff0d, false);
        sleep(500);
        if fs::read_to_string(terminal).unwrap().lines().count() == line {
            key(d, 0xff0d, false);
        }
        expect_line(terminal, line, "đầu");
        line += 1;
        sleep(250);
    }
    println!("PASS VS Code terminal Return with the final tone key");
}
