//! Why Vietnamese does or does not work here, in words the user can act on.
use super::*;

pub struct Finding {
    pub good: bool,
    pub what: String,
    /// What to do about it, if anything.
    pub advice: String,
}
fn good(what: impl Into<String>) -> Finding {
    Finding {
        good: true,
        what: what.into(),
        advice: String::new(),
    }
}
fn bad(what: impl Into<String>, advice: impl Into<String>) -> Finding {
    Finding {
        good: false,
        what: what.into(),
        advice: advice.into(),
    }
}

/// The names of the programs this user can see running.
pub(super) fn processes() -> Vec<String> {
    let all = fs::read_dir("/proc").into_iter().flatten().flatten();
    all.filter_map(|p| fs::read_to_string(p.path().join("comm")).ok())
        .map(|name| name.trim().to_owned())
        .collect()
}
fn set(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}

/// Whether a program has connected to this socket. Such connections have the
/// path of the socket and the state 3 in /proc/net/unix.
fn connected(sockets: &str, path: &str) -> bool {
    sockets.lines().any(|line| {
        let mut parts = line.split_whitespace();
        parts.nth(5) == Some("03") && parts.nth(1) == Some(path)
    })
}

/// Whether the accessibility service can be started from one of these.
fn describes(dirs: &str) -> bool {
    env::split_paths(dirs).any(|dir| dir.join("dbus-1/services/org.a11y.Bus.service").is_file())
}

impl Layout {
    /// The sockets at which NBoard waits for GNOME.
    fn gnome_sockets(&self) -> Vec<String> {
        let files = fs::read_dir(self.config().join("ibus/bus"));
        let files = files.into_iter().flatten().flatten();
        files
            .filter_map(|file| {
                let text = fs::read_to_string(file.path()).ok()?;
                let value = |name| text.lines().find_map(|line| line.strip_prefix(name));
                let pid = value("IBUS_DAEMON_PID=")?;
                let runs = text.contains("NBoard") && Path::new("/proc").join(pid).is_dir();
                let address = value("IBUS_ADDRESS=unix:path=").filter(|_| runs)?;
                Some(address.split(',').next()?.to_owned())
            })
            .collect()
    }
}

pub fn examine() -> Vec<Finding> {
    let mut all = Vec::new();
    let Ok(l) = location() else {
        return vec![bad("Không tìm thấy thư mục nhà", "Đặt lại biến HOME")];
    };
    if l.verify().is_err() {
        return vec![bad("NBoard chưa được cài", "Chạy: nboard install")];
    }
    all.push(good(format!(
        "NBoard {} đã cài cho tài khoản này",
        env!("CARGO_PKG_VERSION")
    )));
    if !l.enabled() {
        all.push(bad("NBoard đang tắt", "Chạy: nboard enable"));
        return all;
    }
    let running_now = processes();
    let runs = |name: &str| running_now.iter().any(|p| p == name);
    let desktop = set("XDG_CURRENT_DESKTOP").unwrap_or_else(|| "không rõ".into());
    let wayland = set("WAYLAND_DISPLAY").is_some();
    let kind = if wayland { "Wayland" } else { "X11" };
    all.push(good(format!("Phiên {desktop} trên {kind}")));
    let is = |name: &str| {
        desktop
            .split(':')
            .any(|part| part.eq_ignore_ascii_case(name))
    };
    let choose = "Chạy: nboard default";
    let again = "Đăng xuất rồi đăng nhập lại";
    if wayland && is("GNOME") {
        let ours = l.gnome_sockets();
        let sockets = fs::read_to_string("/proc/net/unix").unwrap_or_default();
        all.push(if ours.iter().any(|path| connected(&sockets, path)) {
            good("Có kết nối tới NBoard qua IBus của phiên GNOME")
        } else if !ours.is_empty() {
            bad("NBoard đang chạy nhưng GNOME chưa nối tới nó", again)
        } else if l.desktops().contains(&"GNOME") {
            bad("NBoard đã được chọn nhưng chưa chạy", again)
        } else {
            bad("GNOME chưa dùng NBoard", choose)
        });
    } else if wayland && is("KDE") {
        all.push(if !l.desktops().contains(&"KDE Plasma") {
            bad("KDE chưa chọn NBoard làm bàn phím ảo", choose)
        } else if runs("nboard-wayland") {
            good("KDE đã chọn NBoard và tiến trình nboard-wayland đang chạy")
        } else {
            bad("NBoard đã được chọn nhưng chưa chạy", again)
        });
    } else if wayland {
        all.push(if runs("nboard-wayland") {
            good("Tiến trình nboard-wayland đang chạy")
        } else if let Some(c) = compositors::current() {
            if l.desktops().contains(&c.name) {
                bad(
                    format!(
                        "{} đã được đặt để chạy NBoard nhưng NBoard chưa chạy",
                        c.name
                    ),
                    format!(
                        "Tắt bộ gõ khác nếu có. {again}{}",
                        if c.name == "labwc" {
                            ". Cần labwc 0.7.2 trở lên"
                        } else {
                            ""
                        }
                    ),
                )
            } else {
                bad(format!("{} chưa chạy NBoard", c.name), choose)
            }
        } else {
            bad(
                "Màn hình Wayland này chưa chạy NBoard",
                format!(
                    "Cho tệp cấu hình của nó tự chạy: {}",
                    l.base.join("nboard-wayland").display()
                ),
            )
        });
    } else if set("NBOARD_SESSION").is_some() {
        all.push(good("Phiên X11 này đã đặt biến NBOARD_SESSION"));
    } else if l.active() {
        all.push(bad("NBoard sẽ chạy từ lần đăng nhập sau", again));
    } else {
        all.push(bad("NBoard chưa phải bộ gõ mặc định", choose));
    }
    // Environment and process checks cannot tell what an individual
    // widget supports. Give useful hints without changing the exit status.
    if let Some(session) = all.last_mut().filter(|f| f.good) {
        session.advice = if wayland && is("KDE") {
            "Trên KDE, trình duyệt có thể phải soạn tạm nếu KWin nhận vị trí con trỏ chậm."
        } else if !wayland && set("NBOARD_PREEDIT").as_deref() == Some("1") {
            "NBOARD_PREEDIT=1 đang ép mô-đun GTK soạn tạm. Bỏ biến này rồi mở lại ứng dụng để thử ghi trực tiếp."
        } else if !wayland && set("GTK_IM_MODULE").as_deref() == Some("xim") {
            "XIM thuần thiếu thông tin về con trỏ và ô mật khẩu. Với GTK, thử mở ứng dụng bằng nboard run."
        } else if !wayland && !nboard::settings::chromium_accessibility() {
            "Phiên này chưa yêu cầu cây trợ năng. Nếu Chromium phải soạn tạm, thoát hẳn rồi thử ACCESSIBILITY_ENABLED=1 chromium."
        } else {
            "Để thử trong ứng dụng dùng Telex, đặt con trỏ ngay sau từ dầu rồi bấm d. Nếu sửa được từ cũ, kết quả là đầu."
        }.into();
    }
    let dirs = set("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    if wayland && !is("GNOME") && !is("KDE") && runs("nboard-wayland") && !describes(&dirs) {
        // Typing works, so this is a hint as well.
        all.push(Finding {
            advice: "Cài gói at-spi2-core rồi đăng nhập lại. Khi chưa có nó, hãy bấm Ctrl+Space \
                     trước khi nhập mật khẩu trong ứng dụng GTK của Ubuntu 22.04"
                .into(),
            ..good("Gõ được từ mới, nhưng máy thiếu dịch vụ trợ năng để sửa từ cũ trong Chromium")
        });
    }
    for other in ["fcitx5", "fcitx"] {
        if runs(other) {
            all.push(bad(
                format!("{other} cũng đang chạy và có thể giành phím"),
                format!("Tắt {other} trong danh sách ứng dụng tự khởi động"),
            ));
        }
    }
    if wayland {
        for name in ["GTK_IM_MODULE", "QT_IM_MODULE"] {
            if let Some(value) = set(name).filter(|value| value.starts_with("fcitx")) {
                all.push(bad(
                    format!("{name}={value} khiến ứng dụng bỏ qua NBoard"),
                    "Xoá dòng này trong ~/.profile, ~/.config/environment.d hoặc /etc/environment",
                ));
            }
        }
    }
    all
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_accessibility_service_is_looked_for_in_every_directory() {
        let dir = std::env::temp_dir().join(format!("nboard-a11y-{}", std::process::id()));
        let services = dir.join("dbus-1/services");
        std::fs::create_dir_all(&services).unwrap();
        let dirs = format!("/nowhere:{}", dir.display());
        assert!(!super::describes(&dirs));
        std::fs::write(services.join("org.a11y.Bus.service"), "").unwrap();
        assert!(super::describes(&dirs));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_socket_without_a_client_is_not_connected() {
        let line = |state| format!("0000: 00000003 00000000 00000000 0001 {state} 18 /run/a/bus\n");
        let head = "Num RefCount Protocol Flags Type St Inode Path\n";
        let waiting = head.to_owned() + &line("01");
        assert!(!super::connected(&waiting, "/run/a/bus"));
        let both = waiting + &line("03");
        assert!(super::connected(&both, "/run/a/bus"));
        assert!(!super::connected(&both, "/run/b/bus"));
    }
}
