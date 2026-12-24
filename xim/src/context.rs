//! Optional, process-local channel for a GTK application launched by
//! nboard xim. No filesystem socket, desktop service or global key grab.
use std::{
    env, io,
    os::{
        fd::AsRawFd,
        unix::{net::UnixDatagram, process::CommandExt},
    },
    process::Command,
};

pub(super) struct Channel(UnixDatagram);
pub(super) fn connect(cmd: &mut Command, channel: &mut Option<Channel>) -> Option<UnixDatagram> {
    let exe = env::current_exe().ok()?;
    let base = exe.parent()?;
    let module = [
        base.join("gtk/4.0.0/immodules/libim-nboard.so"),
        base.join("libnboard_gtk.so"),
    ]
    .into_iter()
    .find(|p| p.is_file())?;
    // Keep a mixed-architecture or missing module from preventing XIM
    // startup. Only the direct GTK child participates in this exchange.
    let mut paths = vec![module];
    if let Some(other) = env::var_os("GTK_MODULES") {
        paths.extend(env::split_paths(&other));
    }
    let paths = env::join_paths(paths).ok()?;
    let (server, client) = UnixDatagram::pair().ok()?;
    server.set_nonblocking(true).ok()?;
    let fd = client.as_raw_fd();
    if fd < 3 {
        return None;
    }
    cmd.env("GTK_MODULES", paths)
        .env("NBOARD_XIM_FD", fd.to_string());
    // Clear FD_CLOEXEC only on the child's end, after fork. The GTK
    // module validates SO_PEERCRED and restores CLOEXEC during init.
    unsafe {
        cmd.pre_exec(move || {
            extern "C" {
                fn fcntl(fd: i32, op: i32, ...) -> i32;
            }
            if fcntl(fd, 2, 0) == 0 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            }
        });
    }
    *channel = Some(Channel(server));
    Some(client)
}
impl Channel {
    pub(super) fn prefix(&self, event: &[u8]) -> Option<String> {
        // Window ID, X timestamp and hardware keycode must all agree
        // with the same forwarded X11 key event. Discard stale packets
        // left by keys handled inside the app. No waits for a response.
        if event.len() < 24 || event[12..16] == [0; 4] {
            return None;
        }
        let mut data = [0u8; 80];
        for _ in 0..16 {
            let n = self.0.recv(&mut data).ok()?;
            if (9..=73).contains(&n)
                && data[0..4] == event[20..24]
                && data[4..8] == event[12..16]
                && data[8] == event[9]
            {
                let word = std::str::from_utf8(&data[9..n]).ok()?;
                if word.chars().count() <= 16 && nboard::correction_prefix(word) == word {
                    return Some(word.to_owned());
                }
                return None;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicked_word_is_consumed_only_for_its_window_time_and_key() {
        let (a, b) = UnixDatagram::pair().unwrap();
        a.set_nonblocking(true).unwrap();
        let receiver = Channel(a);
        let mut event = [0u8; 40];
        event[20] = 7;
        event[12] = 123;
        event[9] = 39;
        let packet = [7, 0, 0, 0, 123, 0, 0, 0, 39];
        let send = |header: &[u8], word: &[u8]| {
            b.send(&[header, word].concat()).unwrap();
        };
        for at in [0, 4, 8] {
            let mut wrong = packet;
            wrong[at] += 1;
            send(&wrong, b"ban");
            assert_eq!(receiver.prefix(&event), None);
        }
        for bad in [&[0xff][..], b"two words", b"0123", &[b'a'; 17], &[b'a'; 80]] {
            send(&packet, bad);
            assert_eq!(receiver.prefix(&event), None);
        }
        for word in ["dầu", "dầu ", "ban", ""] {
            send(&packet, word.as_bytes());
            assert_eq!(receiver.prefix(&event).as_deref(), Some(word));
            assert_eq!(receiver.prefix(&event), None);
        }
    }
}
