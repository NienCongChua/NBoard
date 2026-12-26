//! The settings window. GTK 3 is loaded only here and only when asked for,
//! so the command itself keeps working on machines without it.
use crate::install::doctor;
use nboard::{charset, settings, Session};
use std::collections::BTreeSet;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::ptr::{null, null_mut};
use std::sync::{Arc, OnceLock};
use std::{env, fs, io};

type P = *mut c_void;
type Str = *const c_char;

macro_rules! c {
    ($s:expr) => {
        concat!($s, "\0").as_ptr().cast::<c_char>()
    };
}
#[cfg_attr(target_env = "gnu", link(name = "dl"))]
extern "C" {
    fn dlopen(name: Str, flags: c_int) -> P;
    fn dlsym(handle: P, name: Str) -> P;
}
macro_rules! gtk {
    ($($name:ident: $ty:ty),* $(,)?) => {
        struct Api { $($name: $ty),* }
        unsafe fn load() -> io::Result<Api> {
            let handle = dlopen(c!("libgtk-3.so.0"), 0x102);
            if handle.is_null() {
                return Err(io::Error::other("Cần GTK 3 để mở cửa sổ. Dùng lệnh: nboard set"));
            }
            Ok(Api { $($name: {
                let sym = dlsym(handle, c!(stringify!($name)));
                if sym.is_null() { return Err(io::Error::other(stringify!($name))); }
                std::mem::transmute::<P, $ty>(sym)
            }),* })
        }
    }
}
type Call = unsafe extern "C" fn(P);
gtk! {
    gtk_init_check: unsafe extern "C" fn(P, P) -> c_int,
    gtk_builder_new_from_string: unsafe extern "C" fn(Str, isize) -> P,
    gtk_builder_get_object: unsafe extern "C" fn(P, Str) -> P,
    gtk_main: unsafe extern "C" fn(),
    gtk_main_quit: unsafe extern "C" fn(),
    gtk_window_set_default_icon_name: unsafe extern "C" fn(Str),
    gtk_window_present: Call,
    gtk_widget_show_all: Call,
    gtk_widget_set_sensitive: unsafe extern "C" fn(P, c_int),
    gtk_combo_box_get_active_id: unsafe extern "C" fn(P) -> Str,
    gtk_combo_box_set_active_id: unsafe extern "C" fn(P, Str) -> c_int,
    gtk_combo_box_text_append: unsafe extern "C" fn(P, Str, Str),
    gtk_combo_box_text_get_active_text: unsafe extern "C" fn(P) -> P,
    gtk_switch_get_active: unsafe extern "C" fn(P) -> c_int,
    gtk_switch_set_active: unsafe extern "C" fn(P, c_int),
    gtk_label_set_text: unsafe extern "C" fn(P, Str),
    gtk_text_buffer_set_text: unsafe extern "C" fn(P, Str, c_int),
    g_object_get: unsafe extern "C" fn(P, Str, ...),
    g_object_get_data: unsafe extern "C" fn(P, Str) -> P,
    g_object_set_data: unsafe extern "C" fn(P, Str, P),
    g_signal_connect_data: unsafe extern "C" fn(P, Str, P, P, P, c_int) -> usize,
    g_free: Call,
    gtk_entry_get_text: unsafe extern "C" fn(P) -> Str,
    gtk_label_set_markup: unsafe extern "C" fn(P, Str),
    gtk_toggle_button_get_active: unsafe extern "C" fn(P) -> c_int,
    gtk_toggle_button_set_active: unsafe extern "C" fn(P, c_int),
    gtk_css_provider_new: unsafe extern "C" fn() -> P,
    gtk_css_provider_load_from_data: unsafe extern "C" fn(P, Str, isize, P) -> c_int,
    gtk_style_context_add_provider_for_screen: unsafe extern "C" fn(P, P, u32),
    gdk_screen_get_default: unsafe extern "C" fn() -> P,
}
static API: OnceLock<Api> = OnceLock::new();
fn api() -> &'static Api {
    API.get().expect("GTK is loaded first")
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}
fn choice(value: &str) -> &str {
    match value {
        "telex" => "Telex",
        "simple" => "Telex đơn giản (w vẫn là w)",
        "vni" => "VNI",
        "old" => "Kiểu cũ: hòa, thúy",
        "new" => "Kiểu mới: hoà, thuý",
        "on" => "Bật",
        "off" => "Tắt",
        "tcvn3" => "TCVN3 (.VnTime)",
        "vni-windows" => "VNI Windows (VNI-Times)",
        "unicode" => "Unicode",
        "default" => "Theo cài đặt chung",
        other => other,
    }
}
/// One accent, the red of lacquer; everything else follows the theme of the
/// desktop, light or dark.
const STYLE: &str = "
@define-color placeholder_text_color rgba(255,255,255,.75);
stacksidebar row:selected { background: #a32a23; color: #fff; }
stacksidebar row:selected label { color: #fff; }
.try { background: linear-gradient(100deg, #8f1d18, #b3322a); color: #fff; padding: 18px 22px; }
.try label { color: #fff; }
.try entry { background: rgba(255,255,255,.14); color: #fff; border: 1px solid rgba(255,255,255,.45);
  border-radius: 8px; box-shadow: none; padding: 7px 11px; caret-color: #fff; }
.try entry:focus { border-color: #fff; }
.try entry selection { background: #fff; color: #8f1d18; }
#shown { font-size: 25px; font-weight: 600; }
.hint { opacity: .72; font-size: 90%; }
.title { font-weight: 600; }
.page { padding: 20px 24px; }
.sample { font-family: monospace; font-size: 90%; padding: 2px 8px; border-radius: 6px;
  background: alpha(currentColor, .08); }
.card { padding: 11px 14px; border-radius: 10px; }
.card:checked { background: #a32a23; color: #fff; border-color: #a32a23; text-shadow: none; }
.card:checked label { color: #fff; }
switch:checked { background: #a32a23; border-color: #a32a23; }
.keys { font-family: monospace; font-size: 95%; }
#status { padding: 8px 24px; }
";

/// What each choice does, shown rather than described.
fn sample(key: &str) -> &'static str {
    match key {
        "english" => "windows file → windows file",
        "code" => "~/tieengs → ~/tieengs",
        "repair" => "tieengsvieetj → tiếng việt",
        "vim" => "Esc dd → dd",
        "macros" => "vn → Việt Nam",
        "latex" => "\\alpha → α",
        "chat" => "ko dc → không được",
        "short" => "log → long",
        "typo" => "phmi → phim",
        "guess" => "toi di hoc → tôi đi học",
        "rescue" => "tieengs, Ctrl+Space → tiếng",
        _ => "",
    }
}

fn class(names: &str) -> String {
    let all: String = names
        .split(' ')
        .map(|n| format!("<class name='{n}'/>"))
        .collect();
    format!("<style>{all}</style>")
}
fn label(id: &str, text: &str, style: &str) -> String {
    let id = if id.is_empty() {
        String::new()
    } else {
        format!(" id='{id}'")
    };
    format!(
        "<object class='GtkLabel'{id}><property name='label'>{}</property>\
         <property name='xalign'>0</property><property name='wrap'>1</property>\
         <property name='max-width-chars'>58</property>{}</object>",
        escape(text),
        class(style)
    )
}
/// What a screen reader says for a control without a text of its own.
fn spoken(name: &str) -> String {
    format!(
        "<child internal-child='accessible'><object class='AtkObject'>\
         <property name='accessible-name'>{}</property></object></child>",
        escape(name)
    )
}
fn combo(id: &str, name: &str, values: &[&str]) -> String {
    let items: String = values
        .iter()
        .map(|v| format!("<item id='{v}'>{}</item>", escape(choice(v))))
        .collect();
    format!(
        "<object class='GtkComboBoxText' id='{id}'><property name='valign'>center</property>\
         <items>{items}</items>{}</object>",
        spoken(name)
    )
}
fn boxed(vertical: bool, spacing: u32, style: &str, children: &[String]) -> String {
    let way = if vertical { "vertical" } else { "horizontal" };
    let children: String = children
        .iter()
        .map(|c| format!("<child>{c}</child>"))
        .collect();
    format!(
        "<object class='GtkBox'><property name='orientation'>{way}</property>\
         <property name='spacing'>{spacing}</property>{children}{}</object>",
        class(style)
    )
}
fn column(children: &[String]) -> String {
    boxed(true, 14, "page", children)
}
/// A line with its text on the left, taking the room, and a control.
fn line(text: &str, control: &str) -> String {
    format!(
        "<object class='GtkBox'><property name='spacing'>18</property>\
         <child>{text}<packing><property name='expand'>1</property>\
         <property name='fill'>1</property></packing></child><child>{control}</child></object>"
    )
}
fn option(key: &str) -> String {
    let about = settings::KEYS.iter().find(|k| k.0 == key);
    let about = about.map_or("", |k| k.2);
    let mut text = vec![label("", about, "title")];
    let shown = sample(key);
    if !shown.is_empty() {
        let chip = label("", shown, "sample");
        let chip = chip.replacen(
            "<property name='xalign'>0</property>",
            "<property name='halign'>start</property>",
            1,
        );
        text.push(chip);
    }
    line(
        &boxed(true, 4, "text", &text),
        &format!("<object class='GtkSwitch' id='{key}'><property name='valign'>center</property>{}</object>", spoken(about)),
    )
}
fn options(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|k| option(k)).collect()
}
/// One of several large buttons, joined to the first of them.
fn card(key: &str, value: &str, first: &str, title: &str, about: &str) -> String {
    let group = if value == first {
        String::new()
    } else {
        format!("<property name='group'>{key}-{first}</property>")
    };
    format!(
        "<object class='GtkRadioButton' id='{key}-{value}'>{group}\
         <property name='draw-indicator'>0</property><property name='hexpand'>1</property>\
         <child>{}</child>{}</object>",
        boxed(
            true,
            3,
            "text",
            &[label("", title, "title"), label("", about, "hint")]
        ),
        class("card")
    )
}
fn area(id: &str, name: &str) -> String {
    format!(
        "<object class='GtkScrolledWindow'><property name='shadow-type'>in</property>\
         <property name='min-content-height'>120</property><property name='vexpand'>1</property>\
         <child><object class='GtkTextView'><property name='buffer'>{id}</property>\
         <property name='wrap-mode'>word-char</property><property name='left-margin'>10</property>\
         <property name='top-margin'>10</property>{}</object></child></object>",
        spoken(name)
    )
}
fn button(id: &str, label: &str) -> String {
    format!(
        "<object class='GtkButton' id='{id}'><property name='label'>{label}</property>\
         <property name='halign'>end</property></object>"
    )
}
fn page(name: &str, title: &str, content: &str) -> String {
    format!(
        "<child><object class='GtkScrolledWindow'><property name='hscrollbar-policy'>never</property>\
         <child><object class='GtkViewport'><property name='shadow-type'>none</property>\
         <child>{content}</child></object></child></object>\
         <packing><property name='name'>{name}</property>\
         <property name='title'>{title}</property></packing></child>"
    )
}

fn layout() -> String {
    let typing = column(&[
        boxed(
            false,
            10,
            "text",
            &[
                card(
                    "method",
                    "telex",
                    "telex",
                    "Telex",
                    "aa ow dd, dấu s f r x j",
                ),
                card(
                    "method",
                    "simple",
                    "telex",
                    "Telex đơn giản",
                    "như Telex, riêng w đứng một mình vẫn là w",
                ),
                card("method", "vni", "telex", "VNI", "a6 o7 d9, dấu 1 2 3 4 5"),
            ],
        ),
        label("keys", "", "keys"),
        label("", "Đặt dấu thanh", "title"),
        boxed(
            false,
            10,
            "text",
            &[
                card(
                    "tone",
                    "old",
                    "old",
                    "hòa, thúy",
                    "Kiểu cũ, quen thuộc trong sách báo",
                ),
                card(
                    "tone",
                    "new",
                    "old",
                    "hoà, thuý",
                    "Kiểu mới, dấu nằm trên âm chính",
                ),
            ],
        ),
    ]);
    let smart = column(&options(&[
        "english", "code", "repair", "rescue", "short", "typo", "guess", "vim",
    ]));
    let mut shorthand = options(&["macros", "chat", "latex"]);
    shorthand.extend([
        label("", "Mỗi dòng một mục dạng từ:nội dung, ví dụ vn:Việt Nam. Có thể dán nội dung tệp gõ tắt của UniKey hoặc EVKey.", "hint"),
        area("macro-text", "Bảng gõ tắt"),
        button("macro-save", "Lưu gõ tắt"),
    ]);
    let mut apps = options(&["vietnamese", "remember"]);
    apps.extend([
        label("", "Cài đặt riêng cho một ứng dụng", "title"),
        label("", "Chọn chương trình đang chạy hoặc gõ tên tệp chạy của nó, ví dụ code. Trên GNOME Wayland, hệ thống không cho biết phím thuộc ứng dụng nào, nên phần này chỉ có tác dụng ở phiên X11.", "hint"),
        line(
            &label("", "Chương trình", "text"),
            &format!("<object class='GtkComboBoxText' id='app'><property name='has-entry'>1</property>{}</object>", spoken("Chương trình")),
        ),
    ]);
    for (key, values, about) in settings::KEYS {
        if settings::APP_KEYS.contains(&key) {
            let values: Vec<_> = std::iter::once("default")
                .chain(values.split('|'))
                .collect();
            apps.push(line(
                &label("", about, "text"),
                &combo(&format!("app-{key}"), about, &values),
            ));
        }
    }
    let charsets = ["unicode", "tcvn3", "vni-windows"];
    let change = column(&[
        area("source", "Chữ cần chuyển mã"),
        boxed(
            false,
            10,
            "text",
            &[
                combo("from", "Bảng mã gốc", &charsets),
                label("", "→", "title"),
                combo("to", "Bảng mã đích", &charsets),
                button("convert", "Chuyển"),
            ],
        ),
        area("result", "Kết quả chuyển mã"),
    ]);
    let check = column(&[
        label(
            "",
            "Kiểm tra cấu hình và kết nối của phiên hiện tại. Khả năng sửa chữ còn tùy từng ô nhập.",
            "hint",
        ),
        label("findings", "", "text"),
        button("examine", "Kiểm tra lại"),
    ]);
    let pages = [
        page("typing", "Kiểu gõ", &typing),
        page("smart", "Thông minh", &smart),
        page("shorthand", "Gõ tắt", &column(&shorthand)),
        page("apps", "Ứng dụng", &column(&apps)),
        page("charset", "Chuyển mã", &change),
        page("check", "Kiểm tra máy", &check),
    ]
    .concat();
    let buffers: String = ["macro-text", "source", "result"]
        .map(|id| format!("<object class='GtkTextBuffer' id='{id}'/>"))
        .concat();
    // The field takes the bare keys, whatever input method is active.
    let test = boxed(
        true,
        9,
        "try",
        &[
            label("", "Gõ thử: phím bạn bấm ở trên, chữ NBoard cho ra ở dưới", "hint"),
            format!("<object class='GtkEntry' id='typed'><property name='im-module'>gtk-im-context-simple</property>\
             <property name='placeholder-text'>tieengs vieetj</property>{}</object>", spoken("Gõ thử")),
                            "<object class='GtkLabel' id='shown'><property name='name'>shown</property>\
                 <property name='xalign'>0</property><property name='ellipsize'>start</property>\
                 <property name='label'>tiếng việt</property></object>".to_owned(),
        ],
    );
    format!(
        "<interface>{buffers}<object class='GtkWindow' id='window'>\
         <property name='title'>NBoard</property>\
         <property name='default-width'>760</property><property name='default-height'>620</property>\
         <child><object class='GtkBox'><property name='orientation'>vertical</property>\
         <child>{test}</child>\
         <child><object class='GtkBox'><property name='vexpand'>1</property>\
         <child><object class='GtkStackSidebar'><property name='stack'>pages</property>\
         <property name='width-request'>160</property></object></child>\
         <child><object class='GtkStack' id='pages'><property name='hexpand'>1</property>\
         <property name='transition-type'>crossfade</property>{pages}</object></child>\
         </object></child>\
         <child><object class='GtkLabel' id='status'><property name='name'>status</property>\
         <property name='label'>Thay đổi có hiệu lực ngay từ chữ tiếp theo.</property>\
         <property name='xalign'>0</property>{}</object></child>\
         </object></child></object></interface>",
        class("hint")
    )
}

/// Everything the callbacks need: the builder, kept for the whole run.
unsafe fn object(ui: P, id: &str) -> P {
    let id = CString::new(id).unwrap_or_default();
    (api().gtk_builder_get_object)(ui, id.as_ptr())
}
unsafe fn string(s: Str) -> String {
    if s.is_null() {
        return String::new();
    }
    CStr::from_ptr(s).to_string_lossy().into_owned()
}
unsafe fn taken(s: P) -> String {
    let text = string(s.cast());
    (api().g_free)(s);
    text
}
unsafe fn content(ui: P, id: &str) -> String {
    let mut text: P = null_mut();
    (api().g_object_get)(object(ui, id), c!("text"), &mut text, null::<c_char>());
    taken(text)
}
unsafe fn fill(ui: P, id: &str, text: &str) {
    let len = text.len() as c_int;
    (api().gtk_text_buffer_set_text)(object(ui, id), text.as_ptr().cast(), len);
}
unsafe fn pick(widget: P, id: &str) {
    let id = CString::new(id).unwrap_or_default();
    (api().gtk_combo_box_set_active_id)(widget, id.as_ptr());
}
unsafe fn report(ui: P, result: io::Result<()>, done: &str) {
    let text = match result {
        Ok(()) => done.to_owned(),
        Err(e) => format!("Chưa lưu được: {e}"),
    };
    let text = CString::new(text).unwrap_or_default();
    (api().gtk_label_set_text)(object(ui, "status"), text.as_ptr());
    try_out(null_mut(), ui);
}
/// Show what the keys in the field give with the settings of this moment.
unsafe extern "C" fn try_out(_: P, ui: P) {
    let keys = string((api().gtk_entry_get_text)(object(ui, "typed")));
    let now = settings::load();
    let table = match now.method {
        settings::Method::Vni => {
            "a6 â   a8 ă   e6 ê   o6 ô   o7 ơ   u7 ư   d9 đ\n1 sắc   2 huyền   3 hỏi   4 ngã   5 nặng   0 bỏ dấu"
        }
        _ => {
            "aa â   aw ă   ee ê   oo ô   ow ơ   uw ư   dd đ\ns sắc   f huyền   r hỏi   x ngã   j nặng   z bỏ dấu"
        }
    };
    let vni = now.method == settings::Method::Vni;
    let example = if vni {
        "tie6ng1 vie6t5"
    } else {
        "tieengs vieetj"
    };
    let keys = if keys.is_empty() { example } else { &keys };
    let text = nboard::convert_with(Session::with(Arc::new(now)), keys);
    for (id, text) in [("shown", text.as_str()), ("keys", table)] {
        let text = CString::new(text).unwrap_or_default();
        (api().gtk_label_set_text)(object(ui, id), text.as_ptr());
    }
}
unsafe extern "C" fn examine(_: P, ui: P) {
    let mut text = String::new();
    for f in doctor::examine() {
        let (mark, colour) = if f.good {
            ("✓", "#2e8b57")
        } else {
            ("✗", "#d0342c")
        };
        text += &format!(
            "<span foreground='{colour}' weight='bold'>{mark}</span>  {}\n",
            escape(&f.what)
        );
        if !f.advice.is_empty() {
            text += &format!("     <b>{}</b>\n", escape(&f.advice));
        }
        text.push('\n');
    }
    let text = CString::new(text).unwrap_or_default();
    (api().gtk_label_set_markup)(object(ui, "findings"), text.as_ptr());
}
const SAVED: &str = "Đã lưu. Có hiệu lực ngay từ chữ tiếp theo.";

unsafe fn key_of(widget: P) -> &'static str {
    let at = (api().g_object_get_data)(widget, c!("key")) as usize;
    settings::KEYS[at - 1].0
}
/// A large button: `key` says which setting, `value` which of its values.
unsafe extern "C" fn chosen(widget: P, ui: P) {
    if (api().gtk_toggle_button_get_active)(widget) == 0 {
        return;
    }
    let at = (api().g_object_get_data)(widget, c!("value")) as usize;
    let values = settings::KEYS
        .iter()
        .find(|k| k.0 == key_of(widget))
        .map_or("", |k| k.1);
    let value = values.split('|').nth(at - 1);
    report(ui, settings::change(None, key_of(widget), value), SAVED);
}
unsafe extern "C" fn switched(widget: P, _: P, ui: P) {
    let on = (api().gtk_switch_get_active)(widget) != 0;
    let value = if on { "on" } else { "off" };
    report(
        ui,
        settings::change(None, key_of(widget), Some(value)),
        SAVED,
    );
}
unsafe fn app(ui: P) -> String {
    let text = (api().gtk_combo_box_text_get_active_text)(object(ui, "app"));
    taken(text).trim().to_owned()
}
// Marks that `picked` is filling the lists, so nothing is saved.
unsafe fn loading(ui: P, on: bool) {
    (api().g_object_set_data)(object(ui, "app"), c!("loading"), usize::from(on) as P);
}
unsafe extern "C" fn picked(_: P, ui: P) {
    let name = app(ui);
    let all = settings::load();
    let own = all.apps.get(&name.to_lowercase());
    loading(ui, true);
    for key in settings::APP_KEYS {
        let list = object(ui, &format!("app-{key}"));
        pick(list, own.and_then(|a| a.get(key)).unwrap_or("default"));
        (api().gtk_widget_set_sensitive)(list, c_int::from(!name.is_empty()));
    }
    loading(ui, false);
}
unsafe extern "C" fn app_changed(widget: P, ui: P) {
    let name = app(ui);
    if name.is_empty() || !(api().g_object_get_data)(object(ui, "app"), c!("loading")).is_null() {
        return;
    }
    let value = string((api().gtk_combo_box_get_active_id)(widget));
    let value = (value != "default").then_some(value.as_str());
    report(
        ui,
        settings::change(Some(&name), key_of(widget), value),
        SAVED,
    );
}
unsafe extern "C" fn save_macros(_: P, ui: P) {
    let text = content(ui, "macro-text");
    let found = settings::parse_macros(&text);
    let lines = text
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with([';', '#']))
        .count();
    let skipped = lines - found.len();
    let done = match skipped {
        0 => format!("Đã lưu {} mục gõ tắt.", found.len()),
        // Saving would silently drop them, so let the user mend them first.
        _ => {
            let e = format!(
                "{skipped} dòng sai. Từ gõ tắt chỉ gồm chữ cái không dấu, rồi đến dấu hai chấm."
            );
            return report(ui, Err(io::Error::other(e)), "");
        }
    };
    report(ui, settings::save_macros(&found), &done);
}
unsafe extern "C" fn convert(_: P, ui: P) {
    let named = |id| {
        let name = string((api().gtk_combo_box_get_active_id)(object(ui, id)));
        charset::Charset::named(&name).unwrap_or(charset::Charset::Unicode)
    };
    let out = charset::change(&content(ui, "source"), named("from"), named("to"));
    fill(ui, "result", &out);
}
unsafe extern "C" fn quit(_: P, _: P) {
    (api().gtk_main_quit)();
}

/// Programs worth a choice: those configured, and those now running that use
/// a toolkit or X11 directly.
fn programs() -> BTreeSet<String> {
    let mut all: BTreeSet<String> = settings::load().apps.into_keys().collect();
    let own = env::current_exe().ok();
    for process in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Ok(exe) = fs::read_link(process.path().join("exe")) else {
            continue;
        };
        if Some(&exe) == own.as_ref() {
            continue;
        }
        let Some(name) = exe.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with("nboard") || all.contains(name) {
            continue;
        }
        let maps = fs::read_to_string(process.path().join("maps")).unwrap_or_default();
        if ["libgtk-", "libQt", "libX11.so", "libwayland-client"]
            .iter()
            .any(|l| maps.contains(l))
        {
            all.insert(name.trim_end_matches(" (deleted)").to_owned());
        }
    }
    all
}

pub fn run() -> io::Result<()> {
    unsafe {
        if API.set(load()?).is_err() {
            return Ok(());
        }
        if (api().gtk_init_check)(null_mut(), null_mut()) == 0 {
            return Err(io::Error::other(
                "Không mở được màn hình. Dùng lệnh: nboard set",
            ));
        }
        (api().gtk_window_set_default_icon_name)(c!("input-keyboard"));
        let css = (api().gtk_css_provider_new)();
        (api().gtk_css_provider_load_from_data)(
            css,
            STYLE.as_ptr().cast(),
            STYLE.len() as isize,
            null_mut(),
        );
        // 600: above the theme, below the user's own style.
        (api().gtk_style_context_add_provider_for_screen)(
            (api().gdk_screen_get_default)(),
            css,
            600,
        );
        let xml = CString::new(layout())?;
        let ui = (api().gtk_builder_new_from_string)(xml.as_ptr(), -1);
        let now = settings::load();
        let on = |widget: P, signal: Str, call: P| {
            (api().g_signal_connect_data)(widget, signal, call, ui, null_mut(), 0);
        };
        for (i, (key, values, _)) in settings::KEYS.iter().enumerate() {
            let value = now.get(key).unwrap_or_default();
            if *values == "on|off" {
                let widget = object(ui, key);
                (api().g_object_set_data)(widget, c!("key"), (i + 1) as P);
                (api().gtk_switch_set_active)(widget, c_int::from(value == "on"));
                on(widget, c!("notify::active"), switched as P);
            } else {
                for (at, name) in values.split('|').enumerate() {
                    let widget = object(ui, &format!("{key}-{name}"));
                    (api().g_object_set_data)(widget, c!("key"), (i + 1) as P);
                    (api().g_object_set_data)(widget, c!("value"), (at + 1) as P);
                    if name == value {
                        (api().gtk_toggle_button_set_active)(widget, 1);
                    }
                    on(widget, c!("toggled"), chosen as P);
                }
            }
            if settings::APP_KEYS.contains(key) {
                let widget = object(ui, &format!("app-{key}"));
                (api().g_object_set_data)(widget, c!("key"), (i + 1) as P);
                on(widget, c!("changed"), app_changed as P);
            }
        }
        for name in programs() {
            let name = CString::new(name).unwrap_or_default();
            (api().gtk_combo_box_text_append)(object(ui, "app"), null(), name.as_ptr());
        }
        on(object(ui, "app"), c!("changed"), picked as P);
        picked(null_mut(), ui);
        let macros: String = settings::macros()?
            .iter()
            .map(|(k, v)| format!("{k}:{v}\n"))
            .collect();
        fill(ui, "macro-text", &macros);
        on(object(ui, "macro-save"), c!("clicked"), save_macros as P);
        pick(object(ui, "from"), "tcvn3");
        pick(object(ui, "to"), "unicode");
        on(object(ui, "convert"), c!("clicked"), convert as P);
        on(object(ui, "typed"), c!("changed"), try_out as P);
        try_out(null_mut(), ui);
        on(object(ui, "examine"), c!("clicked"), examine as P);
        examine(null_mut(), ui);
        let window = object(ui, "window");
        on(window, c!("destroy"), quit as P);
        (api().gtk_widget_show_all)(window);
        (api().gtk_window_present)(window);
        (api().gtk_main)();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The samples in the window are promises about the typing itself.
    #[test]
    fn samples_show_what_the_choice_does() {
        for (key, ..) in settings::KEYS {
            let (typed, shown) = match (key, sample(key).split_once(" → ")) {
                // These depend on keys that are not text, or on the user's list.
                (_, None) | ("vim" | "rescue" | "macros", _) => continue,
                (_, Some(pair)) => pair,
            };
            let mut now = settings::Settings::default();
            match key {
                "latex" => now.latex = true,
                "chat" => now.chat = true,
                "short" => now.short = true,
                "typo" => now.typo = true,
                "guess" => now.guess = true,
                _ => {}
            }
            let session = Session::with(Arc::new(now));
            let got = nboard::convert_with(session, &format!("{typed} "));
            assert_eq!(got.trim_end(), shown, "{key}");
        }
    }
}
