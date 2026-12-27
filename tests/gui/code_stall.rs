//! Optional Xvfb regression for delayed editor and xterm.js input. Only the
//! editor launched by this fixture can supply a renderer. The test never
//! looks up a process by name, and uses a pidfd to prevent PID reuse.
use super::*;
use std::collections::HashSet;
use std::ffi::{c_int, c_long};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::process::Child;

// Linux syscall numbers shared by i686, x86-64, AArch64 and ARM EABI.
// Do not introduce a dependency on the libc version adding pidfd wrappers.
extern "C" {
    fn syscall(number: c_long, ...) -> c_long;
}
const PIDFD_OPEN: c_long = 434;
const PIDFD_SEND_SIGNAL: c_long = 424;
const STOP: c_int = 19;
const CONTINUE: c_int = 18;

// Some kernels omit /proc/PID/task/TID/children (CONFIG_CHECKPOINT_RESTORE).
// Reconstruct only the private editor's tree from parent IDs in that case.
// Renderer identity, profile and ancestry are still checked after pidfd_open.
fn children(pid: u32, result: &mut HashSet<u32>) {
    if Path::new("/proc/thread-self/children").exists() {
        task_children(pid, result);
        return;
    }
    let mut tree = std::collections::HashMap::<u32, Vec<u32>>::new();
    for entry in fs::read_dir("/proc").unwrap().flatten() {
        let Ok(id) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Ok(status) = fs::read_to_string(entry.path().join("status")) else {
            continue;
        };
        if let Some(parent) = status
            .lines()
            .find_map(|line| line.strip_prefix("PPid:")?.trim().parse::<u32>().ok())
        {
            tree.entry(parent).or_default().push(id);
        }
    }
    let mut stack = vec![pid];
    while let Some(parent) = stack.pop() {
        for child in tree.remove(&parent).unwrap_or_default() {
            if result.insert(child) {
                stack.push(child);
            }
        }
    }
}

fn task_children(pid: u32, result: &mut HashSet<u32>) {
    let Ok(tasks) = fs::read_dir(format!("/proc/{pid}/task")) else {
        return;
    };
    for task in tasks.flatten() {
        let Ok(ids) = fs::read_to_string(task.path().join("children")) else {
            continue;
        };
        for id in ids.split_whitespace().filter_map(|s| s.parse().ok()) {
            if result.insert(id) {
                task_children(id, result);
            }
        }
    }
}

fn renderers(editor: &Child, profile: &Path) -> Vec<OwnedFd> {
    let mut ids = HashSet::new();
    children(editor.id(), &mut ids);
    let mut targets = Vec::new();
    for id in ids {
        let raw = unsafe { syscall(PIDFD_OPEN, id, 0u32) };
        if raw < 0 {
            continue;
        }
        let fd = unsafe { OwnedFd::from_raw_fd(raw as c_int) };
        let Ok(cmd) = fs::read(format!("/proc/{id}/cmdline")) else {
            continue;
        };
        // Electron can collapse argv into a single process title.
        let renderer = cmd
            .split(|b| *b == 0 || b.is_ascii_whitespace())
            .any(|s| s == b"--type=renderer");
        let path = profile.as_os_str().as_bytes();
        if renderer && cmd.windows(path.len()).any(|s| s == path) {
            let mut current = HashSet::new();
            children(editor.id(), &mut current);
            if current.contains(&id) {
                targets.push(fd);
            }
        }
    }
    assert!(
        !targets.is_empty(),
        "Need the private editor's renderer and Linux pidfd support"
    );
    targets
}

fn signal(fd: &OwnedFd, which: c_int) -> bool {
    unsafe {
        syscall(
            PIDFD_SEND_SIGNAL,
            fd.as_raw_fd(),
            which,
            ptr::null::<c_void>(),
            0u32,
        ) == 0
    }
}

struct Paused<'a>(&'a [OwnedFd]);
impl Drop for Paused<'_> {
    fn drop(&mut self) {
        for fd in self.0 {
            signal(fd, CONTINUE);
        }
    }
}

fn private_renderers(editor: &Child, profile: &Path, root: &Path) -> Vec<OwnedFd> {
    if !matches!(env::consts::ARCH, "x86" | "x86_64" | "arm" | "aarch64") {
        panic!("Unsupported architecture for the optional renderer suspension test");
    }
    assert!(root.join("private-test").is_file());
    assert_eq!(profile, root.join("code-profile"));
    renderers(editor, profile)
}

pub(super) unsafe fn type_with_pause(editor: &Child, profile: &Path, d: P, raw: &str, delay: u64) {
    let targets = private_renderers(editor, profile, profile.ancestors().nth(1).unwrap());
    let (first, rest) = raw.split_at(1);
    type_keys(d, first, delay);
    let paused = Paused(&targets);
    for fd in &targets {
        assert!(signal(fd, STOP));
    }
    let n = (270 / delay.max(1) as usize).min(rest.len());
    type_keys(d, &rest[..n], delay);
    sleep(300 - delay * n as u64);
    drop(paused);
    type_keys(d, &rest[n..], delay);
}

pub(super) unsafe fn check(editor: &Child, profile: &Path, d: P, terminal: &Path) {
    let targets = private_renderers(editor, profile, terminal.parent().unwrap());
    let mut line = 1;
    for (ms, remaining) in [(900, 0), (1150, 0), (900, 2), (1150, 2)] {
        for (raw, expected) in [
            ("ddaauf tieengs Vieetj", "đầu tiếng Việt"),
            ("windows", "windows"),
            ("tieengs", "tiếng"),
            ("truowngf", "trường"),
            ("ddaauf", "đầu"),
            ("windows truowngf", "windows trường"),
            ("e ddaauf tieengs Vieetj", "e đầu tiếng Việt"),
        ] {
            // Freeze either after the final key or while the marker is
            // still too short. All simulated keys here are ASCII.
            let (before, during) = raw.split_at(raw.len() - remaining);
            type_keys(d, before, 27);
            let paused = Paused(&targets);
            for fd in &targets {
                assert!(signal(fd, STOP));
            }
            type_keys(d, during, 27);
            sleep(665);
            key(d, 0xff0d, false);
            sleep(ms - 665 - remaining as u64 * 27);
            drop(paused);
            confirm_if_needed(d, terminal, line, ms);
            expect_line(terminal, line, expected);
            line += 1;
            sleep(70);
        }
        println!("PASS seven VS Code lines, {ms} ms stalls with {remaining} keys left");
    }
}
