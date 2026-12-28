//! User settings, read from `~/.config/nboard`. Every input method process
//! reads the same two plain text files and notices a change by itself.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime};
use std::{env, fs, io};

/// Whether the session asks Chromium for an accessibility tree. Chromium
/// goes by the first of these variables that is set. Debian, Ubuntu and
/// Mint set the last one at login; Fedora, Arch and openSUSE set none.
pub fn chromium_accessibility() -> bool {
    static ANNOUNCED: OnceLock<bool> = OnceLock::new();
    *ANNOUNCED.get_or_init(|| {
        [
            "ACCESSIBILITY_ENABLED",
            "GNOME_ACCESSIBILITY",
            "QT_ACCESSIBILITY",
        ]
        .into_iter()
        .find_map(std::env::var_os)
        .is_some_and(|value| value == "1")
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Method {
    #[default]
    Telex,
    /// Telex in which a lone w stays w.
    Simple,
    Vni,
}

/// What one application changes. `None` follows the common setting.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct App {
    pub vietnamese: Option<bool>,
    pub method: Option<Method>,
    pub macros: Option<bool>,
    pub vim: Option<bool>,
    pub latex: Option<bool>,
    pub chat: Option<bool>,
}

fn on(value: bool) -> &'static str {
    if value {
        "on"
    } else {
        "off"
    }
}
impl Method {
    fn name(self) -> &'static str {
        match self {
            Self::Telex => "telex",
            Self::Simple => "simple",
            Self::Vni => "vni",
        }
    }
}
impl App {
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "method" => self.method.map(Method::name),
            "macros" => self.macros.map(on),
            "vim" => self.vim.map(on),
            "vietnamese" => self.vietnamese.map(on),
            "latex" => self.latex.map(on),
            "chat" => self.chat.map(on),
            _ => None,
        }
    }
    pub fn describe(&self) -> String {
        let set = APP_KEYS
            .iter()
            .filter_map(|k| Some(format!("{k}={}", self.get(k)?)));
        set.collect::<Vec<_>>().join(" ")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub method: Method,
    /// "hoà" instead of "hòa".
    pub modern_tone: bool,
    /// Keep English words, by dictionary and context.
    pub english: bool,
    /// Keep paths, addresses, options and identifiers as typed.
    pub code: bool,
    /// Repair an extra key, a missing Space and a short "ng" at the end.
    pub repair: bool,
    pub macros: bool,
    /// Escape leaves Vietnamese until the next insert command.
    pub vim: bool,
    /// `\\alpha` and the like become symbols.
    pub latex: bool,
    /// Chat shorthand such as "ko".
    pub chat: bool,
    /// "log" for "long".
    pub short: bool,
    /// Two keys in the wrong order.
    pub typo: bool,
    /// Add the marks to words typed without any.
    pub guess: bool,
    /// Convert the words just typed when Vietnamese is switched on.
    pub rescue: bool,
    /// Whether an application starts in Vietnamese.
    pub vietnamese: bool,
    /// Bring back the last Ctrl+Space choice of each application.
    pub remember: bool,
    pub apps: HashMap<String, App>,
    pub table: HashMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            method: Method::Telex,
            modern_tone: false,
            english: true,
            code: true,
            repair: true,
            macros: true,
            vim: false,
            latex: false,
            chat: false,
            short: false,
            typo: false,
            guess: false,
            rescue: true,
            vietnamese: true,
            remember: false,
            apps: HashMap::new(),
            table: HashMap::new(),
        }
    }
}

/// Names, accepted values and a description, for the command and the window.
pub const KEYS: [(&str, &str, &str); 15] = [
    ("method", "telex|simple|vni", "Kiểu gõ"),
    ("tone", "old|new", "Kiểu đặt dấu"),
    ("english", "on|off", "Giữ từ tiếng Anh"),
    ("code", "on|off", "Giữ đường dẫn, URL, email, tên biến"),
    (
        "repair",
        "on|off",
        "Sửa gõ thừa phím, dính chữ khi bấm Space",
    ),
    ("macros", "on|off", "Gõ tắt"),
    (
        "vim",
        "on|off",
        "Esc tạm tắt tiếng Việt cho tới lệnh chèn của Vim",
    ),
    ("latex", "on|off", "Đổi \\alpha, \\leq… thành ký hiệu"),
    ("chat", "on|off", "Viết tắt chat: ko, dc, vs…"),
    ("short", "on|off", "Gõ ngắn: g, h, k cuối từ là ng, nh, ch"),
    (
        "typo",
        "on|off",
        "Sửa phím gõ ngược hoặc gõ lặp: phmi, ttieens",
    ),
    ("guess", "on|off", "Đoán dấu khi gõ không dấu: toi di hoc"),
    ("rescue", "on|off", "Đổi chữ vừa gõ khi bật tiếng Việt"),
    ("vietnamese", "on|off", "Bật tiếng Việt khi mở ứng dụng"),
    (
        "remember",
        "on|off",
        "Nhớ lựa chọn Ctrl+Space của từng ứng dụng",
    ),
];
pub const APP_KEYS: [&str; 6] = ["vietnamese", "method", "macros", "chat", "latex", "vim"];

fn switch(value: &str) -> Option<bool> {
    match value {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}
fn method(value: &str) -> Option<Method> {
    match value {
        "telex" => Some(Method::Telex),
        "simple" => Some(Method::Simple),
        "vni" => Some(Method::Vni),
        _ => None,
    }
}

impl Settings {
    fn set(&mut self, key: &str, value: &str) -> Option<()> {
        match key {
            "method" => self.method = method(value)?,
            "tone" => {
                self.modern_tone = match value {
                    "old" => false,
                    "new" => true,
                    _ => return None,
                }
            }
            "english" => self.english = switch(value)?,
            "code" => self.code = switch(value)?,
            "repair" => self.repair = switch(value)?,
            "macros" => self.macros = switch(value)?,
            "vim" => self.vim = switch(value)?,
            "latex" => self.latex = switch(value)?,
            "chat" => self.chat = switch(value)?,
            "short" => self.short = switch(value)?,
            "typo" => self.typo = switch(value)?,
            "guess" => self.guess = switch(value)?,
            "rescue" => self.rescue = switch(value)?,
            "vietnamese" => self.vietnamese = switch(value)?,
            "remember" => self.remember = switch(value)?,
            _ => return None,
        }
        Some(())
    }
    fn set_app(&mut self, app: &str, key: &str, value: &str) -> Option<()> {
        let app = self.apps.entry(app.to_lowercase()).or_default();
        match key {
            "method" => app.method = Some(method(value)?),
            "macros" => app.macros = Some(switch(value)?),
            "vim" => app.vim = Some(switch(value)?),
            "vietnamese" => app.vietnamese = Some(switch(value)?),
            "latex" => app.latex = Some(switch(value)?),
            "chat" => app.chat = Some(switch(value)?),
            _ => return None,
        }
        Some(())
    }
    /// Unknown lines are skipped: a damaged file must never stop typing.
    pub fn parse(config: &str, macros: &str) -> Self {
        let mut all = Self::default();
        let mut app: Option<String> = None;
        for line in config.lines().map(str::trim) {
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                app = Some(name.trim().to_owned());
            } else if let Some((key, value)) = line.split_once('=') {
                let (key, value) = (key.trim(), value.trim());
                match &app {
                    Some(app) => all.set_app(app, key, value),
                    None => all.set(key, value),
                };
            }
        }
        all.table = parse_macros(macros).into_iter().collect();
        all
    }
    pub fn get(&self, key: &str) -> Option<&'static str> {
        Some(match key {
            "method" => self.method.name(),
            "tone" if self.modern_tone => "new",
            "tone" => "old",
            "english" => on(self.english),
            "code" => on(self.code),
            "repair" => on(self.repair),
            "macros" => on(self.macros),
            "vim" => on(self.vim),
            "latex" => on(self.latex),
            "chat" => on(self.chat),
            "short" => on(self.short),
            "typo" => on(self.typo),
            "guess" => on(self.guess),
            "rescue" => on(self.rescue),
            "vietnamese" => on(self.vietnamese),
            "remember" => on(self.remember),
            _ => return None,
        })
    }
    /// The settings one application sees.
    pub fn for_app(&self, name: &str) -> Self {
        let mut all = self.clone();
        if let Some(app) = self.apps.get(&name.to_lowercase()) {
            all.method = app.method.unwrap_or(all.method);
            all.macros = app.macros.unwrap_or(all.macros);
            all.vim = app.vim.unwrap_or(all.vim);
            all.latex = app.latex.unwrap_or(all.latex);
            all.chat = app.chat.unwrap_or(all.chat);
            all.vietnamese = app.vietnamese.unwrap_or(all.vietnamese);
        }
        all
    }
}

/// `key:text` lines, the format UniKey and EVKey export. A key is one word.
pub fn parse_macros(text: &str) -> Vec<(String, String)> {
    text.trim_start_matches('\u{feff}')
        .lines()
        .filter(|l| !l.starts_with(';') && !l.starts_with('#'))
        .filter_map(|l| l.trim_end_matches('\r').split_once(':'))
        .map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_owned()))
        .filter(|(k, v)| macro_key(k) && !v.is_empty())
        .collect()
}
pub fn macro_key(key: &str) -> bool {
    (1..=32).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_alphabetic())
}

pub fn directory() -> Option<PathBuf> {
    let absolute = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    absolute("XDG_CONFIG_HOME")
        .or_else(|| absolute("HOME").map(|h| h.join(".config")))
        .map(|d| d.join("nboard"))
}

fn read(dir: &Path) -> Settings {
    // Settings are small. Never let a wrong file fill an application.
    let text = |name| {
        let path = dir.join(name);
        match fs::metadata(&path) {
            Ok(m) if m.is_file() && m.len() <= 1 << 20 => fs::read(path).map_or_else(
                |_| String::new(),
                |b| String::from_utf8_lossy(&b).into_owned(),
            ),
            _ => String::new(),
        }
    };
    Settings::parse(&text("config"), &text("macros"))
}
pub fn load() -> Settings {
    directory().map_or_else(Settings::default, |d| read(&d))
}

type Stamp = [Option<(SystemTime, u64)>; 2];
fn stamp(dir: &Path) -> Stamp {
    ["config", "macros"].map(|name| {
        let data = fs::metadata(dir.join(name)).ok()?;
        Some((data.modified().ok()?, data.len()))
    })
}

struct Watch {
    dir: PathBuf,
    app: String,
    stamp: Stamp,
    checked: Instant,
}
static CURRENT: OnceLock<RwLock<Arc<Settings>>> = OnceLock::new();
static WATCH: Mutex<Option<Watch>> = Mutex::new(None);
const RECHECK: Duration = Duration::from_millis(500);

fn cell() -> &'static RwLock<Arc<Settings>> {
    CURRENT.get_or_init(RwLock::default)
}
/// The built-in settings until `watch` names an application.
pub fn current() -> Arc<Settings> {
    refresh();
    cell()
        .read()
        .map_or_else(|e| e.into_inner().clone(), |s| s.clone())
}
/// Follow the user's files from now on, as the application `app`.
pub fn watch(app: &str) {
    let Some(dir) = directory() else { return };
    let found = stamp(&dir);
    install(read(&dir).for_app(app));
    if let Ok(mut watch) = WATCH.lock() {
        *watch = Some(Watch {
            dir,
            app: app.to_owned(),
            stamp: found,
            checked: Instant::now(),
        });
    }
}
fn install(settings: Settings) {
    if let Ok(mut now) = cell().write() {
        *now = Arc::new(settings);
    }
}
fn refresh() {
    // Another thread is already looking: use what is there.
    let Ok(mut guard) = WATCH.try_lock() else {
        return;
    };
    let Some(watch) = guard.as_mut() else { return };
    if watch.checked.elapsed() < RECHECK {
        return;
    }
    watch.checked = Instant::now();
    let found = stamp(&watch.dir);
    if found != watch.stamp {
        watch.stamp = found;
        install(read(&watch.dir).for_app(&watch.app));
    }
}

fn save(name: &str, text: &str) -> io::Result<()> {
    let dir = directory().ok_or_else(|| io::Error::other("HOME is not set"))?;
    fs::create_dir_all(&dir)?;
    save_file(&dir.join(name), text)
}

fn save_file(path: &Path, text: &str) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    // Update the target of an existing symlink, just like the installer.
    let path = match fs::canonicalize(path) {
        Ok(target) => target,
        Err(e) if e.kind() == io::ErrorKind::NotFound => path.to_owned(),
        Err(e) => return Err(e),
    };
    let mode = match fs::metadata(&path) {
        Ok(meta) if meta.is_file() => Some(meta.permissions().mode() & 0o777),
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Not a regular file",
            ))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    crate::atomic::write_atomic(
        &path,
        text.as_bytes(),
        mode.unwrap_or(0o600),
        mode.is_some(),
    )
}
fn source(name: &str) -> io::Result<String> {
    let dir = directory().ok_or_else(|| io::Error::other("HOME is not set"))?;
    match fs::read_to_string(dir.join(name)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        other => other,
    }
}

/// `text` with one setting changed, or removed when `value` is `None`.
fn edited(text: &str, app: Option<&str>, key: &str, value: Option<&str>) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut here = app.is_none();
    let mut place = here.then_some(0);
    for line in text.lines() {
        let t = line.trim();
        if let Some(name) = t.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            here = app.is_some_and(|a| a.eq_ignore_ascii_case(name.trim()));
        } else if here && t.split_once('=').is_some_and(|(k, _)| k.trim() == key) {
            continue;
        }
        out.push(line.to_owned());
        if here && !t.is_empty() {
            place = Some(out.len());
        }
    }
    if let Some(value) = value {
        let line = format!("{key} = {value}");
        match (place, app) {
            (Some(at), _) => out.insert(at, line),
            (None, Some(app)) => out.extend([String::new(), format!("[{app}]"), line]),
            (None, None) => out.push(line),
        }
    }
    let mut text = out.join("\n");
    text.push('\n');
    text
}

pub fn change(app: Option<&str>, key: &str, value: Option<&str>) -> io::Result<()> {
    let bad = |what: String| Err(io::Error::new(io::ErrorKind::InvalidInput, what));
    let Some((_, values, _)) = KEYS.iter().find(|(k, ..)| *k == key) else {
        return bad(format!("Không có thiết lập {key}"));
    };
    if value.is_some_and(|v| !values.split('|').any(|x| x == v)) {
        return bad(format!(
            "{key} nhận một trong: {}",
            values.replace('|', ", ")
        ));
    }
    if let Some(app) = app {
        if !APP_KEYS.contains(&key) {
            return bad(format!("{key} không đặt riêng cho từng ứng dụng"));
        }
        if app.is_empty() || app.contains(['[', ']', '\n', '\r']) {
            return bad("Tên ứng dụng không hợp lệ".into());
        }
    }
    save("config", &edited(&source("config")?, app, key, value))
}

pub fn macros() -> io::Result<Vec<(String, String)>> {
    let mut all: Vec<_> = parse_macros(&source("macros")?)
        .into_iter()
        .collect::<HashMap<_, _>>()
        .into_iter()
        .collect();
    all.sort();
    Ok(all)
}
pub fn save_macros(all: &[(String, String)]) -> io::Result<()> {
    let text: String = all.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
    save("macros", &text)
}

fn state(app: &str) -> Option<PathBuf> {
    if app.is_empty() || app.contains('/') || app.starts_with('.') {
        return None;
    }
    let absolute = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    absolute("XDG_STATE_HOME")
        .or_else(|| absolute("HOME").map(|h| h.join(".local/state")))
        .map(|d| d.join("nboard").join(app.to_lowercase()))
}
/// Whether `app` starts in Vietnamese.
pub fn starts_vietnamese(app: &str) -> bool {
    let settings = load().for_app(app);
    if settings.remember {
        if let Some(kept) = state(app).and_then(|p| fs::read_to_string(p).ok()) {
            if let Some(on) = switch(kept.trim()) {
                return on;
            }
        }
    }
    settings.vietnamese
}
/// Note a Ctrl+Space choice, only when the user asked for that.
pub fn toggled(app: &str, on: bool) {
    if !load().remember {
        return;
    }
    if let Some(path) = state(app) {
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let _ = fs::write(path, if on { "on\n" } else { "off\n" });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_writes_are_private_and_preserve_existing_modes() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = env::temp_dir().join(format!("nboard-settings-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("config");
        let link = dir.join("link");
        save_file(&path, "one").unwrap();
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o077, 0);
        symlink(&path, &link).unwrap();
        for mode in [0o600, 0o640] {
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
            save_file(&link, "two").unwrap();
            assert!(link.is_symlink());
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, mode);
            assert_eq!(fs::read_to_string(&path).unwrap(), "two");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_are_read_line_by_line() {
        let s = Settings::parse(
            "# note\nmethod = vni\ntone=new\nenglish = maybe\nnoise\n[Code]\nvietnamese = off\nmethod=telex\n",
            "\u{feff};DO NOT DELETE THIS LINE*** version=1 ***\r\nKo:không\r\nvn:Việt Nam: nước\r\na b:x\nx1:y\nz:\n",
        );
        assert_eq!(
            (s.method, s.modern_tone, s.english),
            (Method::Vni, true, true)
        );
        let code = s.for_app("code");
        assert_eq!((code.method, code.vietnamese), (Method::Telex, false));
        assert!(s.for_app("xed").vietnamese);
        assert_eq!(s.table.len(), 2);
        assert_eq!(s.table["ko"], "không");
        assert_eq!(s.table["vn"], "Việt Nam: nước");
    }

    #[test]
    fn edits_keep_the_rest_of_the_file() {
        let text = "# mine\nmethod = vni\n\n[code]\nvim = on\n";
        let a = edited(text, None, "method", Some("telex"));
        assert_eq!(a, "# mine\nmethod = telex\n\n[code]\nvim = on\n");
        let b = edited(&a, Some("Code"), "vietnamese", Some("off"));
        assert_eq!(
            b,
            "# mine\nmethod = telex\n\n[code]\nvim = on\nvietnamese = off\n"
        );
        let c = edited(&b, Some("zed"), "vim", Some("on"));
        assert!(c.ends_with("\n[zed]\nvim = on\n"));
        assert_eq!(edited(&c, None, "method", None).lines().nth(1), Some(""));
        assert_eq!(edited("", None, "tone", Some("new")), "tone = new\n");
    }

    /// A change is found again, and no other line of the file is touched.
    #[test]
    fn any_change_is_read_back_and_leaves_the_rest() {
        let mut seed = 0x5a5a5u64;
        let mut random = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as usize % n
        };
        let lines = [
            "# mine",
            "",
            "method = vni",
            " tone=new",
            "[code]",
            "[Zed]",
            "vim = on",
            "noise",
            "chat=off",
            "[code]",
            "  # chat = on",
        ];
        for _ in 0..5_000 {
            let text: String = (0..random(9))
                .map(|_| format!("{}\n", lines[random(11)]))
                .collect();
            let app = [None, Some("code"), Some("zed"), Some("gedit")][random(4)];
            let (key, value) = [
                ("chat", "on"),
                ("chat", "off"),
                ("vim", "on"),
                ("method", "vni"),
            ][random(4)];
            let new = edited(&text, app, key, Some(value));
            let parsed = Settings::parse(&new, "");
            let found = match app {
                Some(app) => parsed.for_app(app).get(key),
                None => parsed.get(key),
            };
            assert_eq!(found, Some(value), "{app:?} {key} in {text:?}: {new:?}");
            assert_eq!(edited(&new, app, key, Some(value)), new);
            // Besides this line, only a missing section may be new.
            let header = app
                .filter(|a| !text.to_lowercase().contains(&format!("[{a}]")))
                .map(|a| format!("[{a}]"));
            let rest = |t: &str| -> Vec<String> {
                let other = |l: &&str| l.split('=').next().unwrap().trim() != key;
                let named = |l: &&str| !l.trim().is_empty() && Some(l.trim()) != header.as_deref();
                t.lines()
                    .filter(other)
                    .filter(named)
                    .map(str::to_owned)
                    .collect()
            };
            assert_eq!(rest(&new), rest(&text));
        }
    }
}
