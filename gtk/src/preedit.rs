//! Composition mode for editors that keep the text around the caret to
//! themselves and expose no accessible field for it. The word being typed
//! stays in the preedit string, as with other Vietnamese input methods on
//! Linux, and is committed at the next separator, Enter, Tab, shortcut or
//! navigation key. No text outside that word is read or deleted.
//!
//! Spaces after the word stay in the preedit string until the next letter
//! or other key, so Backspace can still reopen the word ("daauf", Space,
//! Backspace, "d").
//!
//! VS Code and its variants use the direct ATK path instead, even with no
//! dedicated profile and no accessible field. Two things lead here: the
//! editor itself says that it is not accessible (see `Field::mute`), or the
//! user asks for it with NBOARD_PREEDIT=1.
use super::*;
use nboard::compose::{Composer, Step};

pub(super) struct Preedit {
    on: Cell<bool>,
    composer: RefCell<Composer>,
    // What get_preedit_string reports while the signals are emitted.
    visible: RefCell<String>,
    // The editor of VS Code, see `Field::mute`.
    editor: Cell<bool>,
}

impl Default for Preedit {
    fn default() -> Self {
        Self {
            on: Cell::new(wanted()),
            composer: RefCell::default(),
            visible: RefCell::default(),
            editor: Cell::default(),
        }
    }
}

/// NBOARD_PREEDIT=1 force-selects composition, even for VS Code and its
/// variants. Otherwise the field decides: see accessible::focused and
/// accessible::tree_empty, and Field::mute for those.
pub(super) fn wanted() -> bool {
    static WANTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *WANTED.get_or_init(|| matches!(std::env::var("NBOARD_PREEDIT").as_deref(), Ok("1")))
}

impl Preedit {
    pub(super) fn on(&self) -> bool {
        self.on.get()
    }

    /// Fall back only for the current field. A GTK input context can
    /// outlive the widget or web field that triggered the fallback.
    pub(super) fn enable(&self) {
        self.on.set(true);
    }

    pub(super) fn enable_editor(&self) {
        self.enable();
        self.editor.set(true);
    }

    pub(super) fn new_field(&self) {
        self.forget();
        self.editor.set(false);
        self.on.set(wanted());
    }

    /// Drop the local copy only. Chromium confirms or cancels its own
    /// composition before it resets the context or moves the focus, so a
    /// commit here could insert the word twice.
    pub(super) fn forget(&self) {
        self.composer.borrow_mut().forget();
        self.visible.borrow_mut().clear();
    }

    pub(super) fn showing(&self) -> bool {
        !self.visible.borrow().is_empty()
    }

    /// Commit text as a composition that ends at once, for a program that
    /// inserts compositions directly but delays plain commits.
    pub(super) unsafe fn commit_composed(&self, ctx: Ptr, text: &CStr) {
        let Ok(shown) = text.to_str() else { return };
        self.show(ctx, shown);
        self.visible.borrow_mut().clear();
        g_signal_emit_by_name(ctx, cstr!("commit"), text.as_ptr());
        g_signal_emit_by_name(ctx, cstr!("preedit-changed"));
        g_signal_emit_by_name(ctx, cstr!("preedit-end"));
    }

    unsafe fn show(&self, ctx: Ptr, text: &str) {
        let was = std::mem::replace(&mut *self.visible.borrow_mut(), text.to_owned());
        if was == text {
            return;
        }
        if was.is_empty() {
            g_signal_emit_by_name(ctx, cstr!("preedit-start"));
        }
        g_signal_emit_by_name(ctx, cstr!("preedit-changed"));
        if text.is_empty() {
            g_signal_emit_by_name(ctx, cstr!("preedit-end"));
        }
    }

    // Like GtkIMContextSimple, end the preedit before committing.
    unsafe fn apply(&self, ctx: Ptr, step: Step) -> bool {
        if !step.commit.is_empty() {
            self.show(ctx, "");
            if let Ok(text) = CString::new(step.commit) {
                g_signal_emit_by_name(ctx, cstr!("commit"), text.as_ptr());
            }
        }
        self.show(ctx, &step.show);
        step.consumed
    }

    /// Returns whether the key was consumed. A key that is not consumed is
    /// handled by the application after the word has been committed.
    pub(super) unsafe fn filter(&self, ctx: Ptr, s: &State, sym: u32, flags: u32) -> bool {
        if (0xffe1..=0xffee).contains(&sym) {
            return false;
        }
        let toggle = nboard::is_toggle(sym, flags);
        if sensitive(ctx, s.widget.get()) {
            // Never commit an earlier composition into a protected field.
            self.forget();
            if toggle {
                toggle_language();
            }
            return toggle;
        }
        if toggle || !ENABLED.load(Relaxed) {
            let commit = self.composer.borrow_mut().take();
            self.apply(
                ctx,
                Step {
                    commit,
                    show: String::new(),
                    consumed: toggle,
                },
            );
            if toggle {
                toggle_language();
            }
            return toggle;
        }
        let key = Key::from_sym(sym, flags);
        if self.composer.borrow_mut().vim_command(key) {
            return false;
        }
        let idle = self.composer.borrow().idle();
        let mut step = self.composer.borrow_mut().key(key);
        // The editor closes a bracket or a quote only if that is all of an
        // insertion.
        let ends = !idle && step.show.is_empty() && self.editor.get();
        let sign = match key {
            Key::Char(c) if ends && !c.is_alphanumeric() && step.commit.ends_with(c) => {
                step.commit.pop()
            }
            _ => None,
        };
        let consumed = self.apply(ctx, step);
        if let Some(sign) = sign {
            commit_next(ctx, sign);
        }
        consumed
    }

    /// Whether Tab would end a word the editor has not seen yet, so that it
    /// had no time to suggest how the word goes on.
    pub(super) fn ends_word(&self, sym: u32, flags: u32) -> bool {
        self.editor.get() && sym == 0xff09 && flags & 0x1c00_00cd == 0 && {
            let word = self.visible.borrow();
            word.ends_with(char::is_alphanumeric)
        }
    }

    pub(super) unsafe fn get(&self, text: *mut Str, attrs: *mut Ptr, pos: *mut i32) {
        extern "C" {
            fn pango_attr_list_new() -> Ptr;
        }
        let word = self.visible.borrow();
        if !text.is_null() {
            let c = CString::new(word.as_str()).unwrap_or_default();
            *text = g_strdup(c.as_ptr());
        }
        if !attrs.is_null() {
            // Supply a valid list without requesting any decoration.
            *attrs = pango_attr_list_new();
        }
        if !pos.is_null() {
            *pos = word.chars().count() as i32;
        }
    }
}

// Commit on its own, still before the next key.
unsafe fn commit_next(ctx: Ptr, sign: char) {
    extern "C" {
        fn g_object_ref(p: Ptr) -> Ptr;
        fn g_timeout_add_full(
            priority: i32,
            interval: u32,
            tick: unsafe extern "C" fn(Ptr) -> i32,
            data: Ptr,
            drop: unsafe extern "C" fn(Ptr),
        ) -> u32;
    }
    unsafe extern "C" fn commit(data: Ptr) -> i32 {
        let (ctx, sign) = &*data.cast::<(Ptr, char)>();
        if let Ok(text) = CString::new(sign.to_string()) {
            g_signal_emit_by_name(*ctx, cstr!("commit"), text.as_ptr());
        }
        0
    }
    unsafe extern "C" fn drop(data: Ptr) {
        extern "C" {
            fn g_object_unref(p: Ptr);
        }
        let data = Box::from_raw(data.cast::<(Ptr, char)>());
        g_object_unref(data.0);
    }
    let data = Box::into_raw(Box::new((g_object_ref(ctx), sign)));
    g_timeout_add_full(-100, 0, commit, data.cast(), drop);
}

#[cfg(test)]
mod tests {
    use super::{Composer, Key};

    #[test]
    fn automatic_fallback_is_scoped_to_the_focused_field() {
        let p = super::Preedit::default();
        p.enable();
        p.composer.borrow_mut().key(Key::Char('a'));
        p.forget(); // reset in the same field
        assert!(p.on() && p.composer.borrow().idle());
        p.new_field();
        assert_eq!(p.on(), super::wanted());
    }

    fn key(c: char) -> Key {
        match c {
            '\x08' => Key::Backspace,
            '\n' => Key::Break,
            '\u{1b}' => Key::Cancel,
            _ => Key::Char(c),
        }
    }

    /// The editor's text: commits, then any key the composer passed on.
    /// Returns None if a passed Backspace reached text committed earlier.
    fn type_into_editor(keys: &str) -> Option<String> {
        let mut c = Composer::default();
        let mut doc = String::new();
        let mut reopened = false;
        for k in keys.chars().map(key).chain([Key::Break]) {
            let step = c.key(k);
            doc.push_str(&step.commit);
            if !step.consumed {
                match k {
                    Key::Backspace => reopened |= doc.pop().is_some(),
                    Key::Char(ch) => doc.push(ch),
                    _ => {}
                }
            }
        }
        (!reopened).then_some(doc)
    }

    #[test]
    fn words_are_composed_and_committed_at_boundaries() {
        for (typed, want) in [
            ("Tieengs Vieetj raats ddepj", "Tiếng Việt rất đẹp"),
            (
                "Ddaay laf ddaif tieengs nois Vieetj Nam, phats thanh tuwf ddaif truyeenf hinhf  Haf Nooij.",
                "Đây là đài tiếng nói Việt Nam, phát thanh từ đài truyền hình  Hà Nội.",
            ),
            ("daauf \x08d", "đầu"),
            ("daauf \x08ds", "đấu"),
            ("ddaauf  \x08\x08s", "đấu"),
            ("vieet \x08j", "việt"),
            ("ass \x08i", "asi"),
            ("xooong \x08s", "xoóng"),
            ("visu\x08su\x08u", "visu"),
            ("asssistant asss assi", "assistant ass asi"),
            ("windows, linux; Firefox!", "windows, linux; Firefox!"),
            ("xin chaof\nbanj", "xin chào\nbạn"),
            ("thuws 2 ngayf 15/12", "thứ 2 ngày 15/12"),
        ] {
            let got = type_into_editor(typed).expect(typed);
            let got = got.replace('\n', "");
            assert_eq!(got, want.replace('\n', ""), "{typed:?}");
        }
    }

    #[test]
    fn keys_outside_a_word_reach_the_application() {
        let mut c = Composer::default();
        assert!(!c.key(Key::Backspace).consumed);
        assert!(!c.key(Key::Break).consumed);
        for ch in "dduowngf".chars() {
            assert!(c.key(Key::Char(ch)).consumed);
        }
        // Enter, Tab, arrows and shortcuts commit the word, then pass.
        let step = c.key(Key::Break);
        assert_eq!((step.commit.as_str(), step.show.as_str()), ("đường", ""));
        assert!(!step.consumed);
        for ch in "aa".chars() {
            c.key(Key::Char(ch));
        }
        let step = c.key(Key::Cancel);
        assert_eq!((step.commit.as_str(), step.consumed), ("â", false));
        // A focus change drops the copy without committing.
        c.key(Key::Char('a'));
        c.forget();
        assert_eq!(c.key(Key::Break).commit, "");
    }

    #[test]
    fn spaces_stay_composed_until_the_next_word() {
        let mut c = Composer::default();
        for ch in "ddaauf ".chars() {
            c.key(Key::Char(ch));
        }
        let step = c.key(Key::Char('b'));
        assert_eq!((step.commit.as_str(), step.show.as_str()), ("đầu ", "b"));
    }

    #[test]
    fn matches_the_batch_converter() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let alphabet: Vec<char> = "aaddeeoowwsfrxjzuiyngthcmA D,.\x08\x08 ".chars().collect();
        let mut compared = 0;
        for _ in 0..40_000 {
            let mut typed = String::new();
            for _ in 0..(seed % 14 + 1) {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                typed.push(alphabet[(seed % alphabet.len() as u64) as usize]);
            }
            // A letter right after a dot can make a site of both words, as in
            // "vans.io". The first one has left the composition by then.
            let mut site = false;
            let mut after = false;
            for c in typed.chars() {
                site |= after && c.is_ascii_alphabetic();
                after = c == '.' || after && c == '\x08';
            }
            if site {
                continue;
            }
            if let Some(got) = type_into_editor(&typed) {
                assert_eq!(got, nboard::convert(&typed), "{typed:?}");
                compared += 1;
            }
        }
        assert!(compared > 20_000, "{compared}");
    }
}
