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

impl Layout {
    fn serves_gnome(&self) -> bool {
        let files = fs::read_dir(self.config().join("ibus/bus"));
        files.into_iter().flatten().flatten().any(|file| {
            let text = fs::read_to_string(file.path()).unwrap_or_default();
            let pid = text
                .lines()
                .find_map(|line| line.strip_prefix("IBUS_DAEMON_PID="));
            text.contains("NBoard") && pid.is_some_and(|pid| Path::new("/proc").join(pid).is_dir())
        })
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
        all.push(if l.serves_gnome() {
            good("GNOME đang gửi phím cho NBoard")
        } else if l.desktops().contains(&"GNOME") {
            bad("NBoard đã được chọn nhưng chưa chạy", again)
        } else {
            bad("GNOME chưa dùng NBoard", choose)
        });
    } else if wayland && is("KDE") {
        all.push(if !l.desktops().contains(&"KDE Plasma") {
            bad("KDE chưa chọn NBoard làm bàn phím ảo", choose)
        } else if runs("nboard-wayland") {
            good("KDE đang gửi phím cho NBoard")
        } else {
            bad("NBoard đã được chọn nhưng chưa chạy", again)
        });
    } else if wayland {
        all.push(if runs("nboard-wayland") {
            good("NBoard đang nhận phím qua Wayland")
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
        all.push(good("Ứng dụng mở trong phiên này đều nhận NBoard"));
    } else if l.active() {
        all.push(bad("NBoard sẽ chạy từ lần đăng nhập sau", again));
    } else {
        all.push(bad("NBoard chưa phải bộ gõ mặc định", choose));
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
