//! Interpret the compositor's active XKB keymap. Unknown layouts and
//! modifiers fall back to the original key event without any conversion.
use std::ffi::{c_char, c_void, CString};
use std::fs::File;
use std::os::unix::fs::FileExt;

type P = *mut c_void;
#[link(name = "libxkbcommon.so.0", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn xkb_context_new(flags: u32) -> P;
    fn xkb_context_unref(ctx: P);
    fn xkb_keymap_new_from_string(ctx: P, text: *const c_char, format: u32, flags: u32) -> P;
    fn xkb_keymap_unref(keymap: P);
    fn xkb_state_new(keymap: P) -> P;
    fn xkb_state_unref(state: P);
    fn xkb_state_update_mask(
        state: P,
        dep: u32,
        latched: u32,
        locked: u32,
        a: u32,
        b: u32,
        group: u32,
    ) -> u32;
    fn xkb_state_key_get_one_sym(state: P, code: u32) -> u32;
    fn xkb_state_mod_name_is_active(state: P, name: *const c_char, component: u32) -> i32;
}

#[derive(Default)]
pub struct Layout {
    state: Option<std::ptr::NonNull<c_void>>,
    flags: u32,
    source: Option<CString>,
}
impl Drop for Layout {
    fn drop(&mut self) {
        if let Some(p) = self.state {
            unsafe { xkb_state_unref(p.as_ptr()) };
        }
    }
}
impl Layout {
    /// Return whether the virtual keyboard needs the new map. Read at
    /// offset zero so the same descriptor remains usable by the compositor.
    pub fn load(&mut self, file: &File, format: u32, size: u32) -> Option<bool> {
        if format != 1 || !(1..=4 * 1024 * 1024).contains(&size) {
            *self = Self::default();
            return None;
        }
        let mut bytes = vec![0; size as usize];
        if file.read_exact_at(&mut bytes, 0).is_err() {
            *self = Self::default();
            return None;
        }
        if bytes.last() == Some(&0) {
            bytes.pop();
        }
        if self.source.as_ref().is_some_and(|s| s.as_bytes() == bytes) {
            self.modifiers(0, 0, 0, 0);
            return Some(false);
        }
        *self = Self::default();
        let text = CString::new(bytes).ok()?;
        // The state owns a reference to its keymap after xkb_state_new.
        unsafe {
            let ctx = xkb_context_new(0);
            if ctx.is_null() {
                return None;
            }
            let map = xkb_keymap_new_from_string(ctx, text.as_ptr(), 1, 0);
            xkb_context_unref(ctx);
            if !map.is_null() {
                self.state = std::ptr::NonNull::new(xkb_state_new(map));
                xkb_keymap_unref(map);
            }
        }
        self.state?;
        self.source = Some(text);
        Some(true)
    }

    pub fn modifiers(&mut self, down: u32, held: u32, locked: u32, group: u32) {
        let Some(state) = self.state else {
            return;
        };
        let p = state.as_ptr();
        unsafe {
            xkb_state_update_mask(p, down, held, locked, 0, 0, group);
        }
        self.flags = 0;
        for (name, mask) in [
            ("Shift\0", 1),
            ("Control\0", 4),
            ("Mod1\0", 8),
            ("Mod4\0", 64),
            ("Mod5\0", 128),
        ] {
            if unsafe { xkb_state_mod_name_is_active(p, name.as_ptr().cast(), 8) } > 0 {
                self.flags |= mask;
            }
        }
    }

    pub fn key(&self, code: u32) -> Option<(u32, u32)> {
        let sym = unsafe { xkb_state_key_get_one_sym(self.state?.as_ptr(), code.checked_add(8)?) };
        (sym != 0).then_some((sym, self.flags))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuse_only_identical_keymaps() {
        use std::io::Write;
        let path = std::env::temp_dir().join(format!("nboard-keys-{}", std::process::id()));
        let mut file = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        std::fs::remove_file(&path).unwrap();
        let mut layout = Layout::default();
        for (letter, changed) in [('a', true), ('a', false), ('z', true)] {
            let source = format!(
                r#"xkb_keymap {{
                xkb_keycodes {{ minimum=8; maximum=255; <AC01>=38; }};
                xkb_types {{ type "ONE_LEVEL" {{ modifiers=None; map[None]=Level1; }}; }};
                xkb_compatibility {{}};
                xkb_symbols {{ key <AC01> {{ [ {letter} ] }}; }};
            }};"#
            );
            file.write_all_at(source.as_bytes(), 0).unwrap();
            file.flush().unwrap();
            assert_eq!(layout.load(&file, 1, source.len() as u32), Some(changed));
            assert_eq!(layout.key(30), Some((letter as u32, 0)));
        }
        assert_eq!(layout.load(&file, 1, 0), None);
        assert!(layout.key(30).is_none());
    }
}
