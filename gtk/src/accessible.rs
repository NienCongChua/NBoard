//! Local ATK support for clients with a virtual (non-widget) text field.
//! Only query the focused editable field. No desktop bus or global listener.
use super::*;
extern "C" {
    fn g_object_unref(p: Ptr);
    fn g_object_ref(p: Ptr) -> Ptr;
}
pub struct Field {
    obj: Ptr,
    target: Ptr,
    unresolved: bool,
    pub caret: i32,
    pub selected: bool,
    /// The rest of a word that the page added and selected, see `offer`.
    offered: Option<(i32, i32)>,
}
impl Drop for Field {
    fn drop(&mut self) {
        unsafe {
            g_object_unref(self.target);
            g_object_unref(self.obj)
        }
    }
}

/// Chromium in an Electron program has no children under the ATK root
/// while its accessibility support is off.
pub unsafe fn tree_empty() -> bool {
    let r = root();
    r.is_null()
        || symbol!(
            "atk_object_get_n_accessible_children",
            unsafe extern "C" fn(Ptr) -> i32
        )
        .map_or(true, |count| count(r) <= 0)
}

pub use nboard::settings::chromium_accessibility as announced;

unsafe fn root() -> Ptr {
    if let Some(get) = symbol!("atk_get_root", unsafe extern "C" fn() -> Ptr) {
        get()
    } else {
        nil()
    }
}
pub unsafe fn activate() {
    let r = root();
    if r.is_null() {
        return;
    }
    if let (Some(count), Some(child), Some(attrs), Some(free)) = (
        symbol!(
            "atk_object_get_n_accessible_children",
            unsafe extern "C" fn(Ptr) -> i32
        ),
        symbol!(
            "atk_object_ref_accessible_child",
            unsafe extern "C" fn(Ptr, i32) -> Ptr
        ),
        symbol!(
            "atk_object_get_attributes",
            unsafe extern "C" fn(Ptr) -> Ptr
        ),
        symbol!("atk_attribute_set_free", unsafe extern "C" fn(Ptr)),
    ) {
        for i in 0..count(r).min(32) {
            let frame = child(r, i);
            if !frame.is_null() {
                let a = attrs(frame);
                if !a.is_null() {
                    free(a);
                }
                g_object_unref(frame);
            }
        }
    }
}

fn normalize(c: char) -> char {
    if c == '\u{a0}' {
        ' '
    } else {
        c
    }
}
fn uppercased(typed: &str, observed: &str) -> bool {
    if typed == observed || typed.is_empty() || observed.is_empty() {
        return false;
    }
    let mut actual = observed.chars().rev().map(normalize);
    for c in typed.chars().rev().take(64) {
        let mut upper = normalize(c).to_uppercase();
        if actual.next() != upper.next() || upper.next().is_some() {
            return false;
        }
    }
    actual.next().is_none()
}

unsafe fn check(obj: Ptr) -> Option<Field> {
    inspect(obj, None)
}

unsafe fn object_states(obj: Ptr) -> Option<(bool, bool)> {
    let states = symbol!("atk_object_ref_state_set", unsafe extern "C" fn(Ptr) -> Ptr)?(obj);
    if states.is_null() {
        return None;
    }
    let contains = symbol!(
        "atk_state_set_contains_state",
        unsafe extern "C" fn(Ptr, i32) -> i32
    )?;
    let focused = contains(states, 11) != 0;
    let editable = contains(states, 6) != 0;
    g_object_unref(states);
    Some((focused, editable))
}

unsafe fn inspect(obj: Ptr, startup: Option<&startup::Startup>) -> Option<Field> {
    let (focused, editable) = object_states(obj)?;
    let focused = focused || (editable && suggesting(obj));
    if !focused && !editable {
        return None;
    }
    if !editable && startup.is_none() {
        return None;
    }
    let role = symbol!("atk_object_get_role", unsafe extern "C" fn(Ptr) -> i32)?(obj);
    let role_name = symbol!("atk_role_get_name", unsafe extern "C" fn(i32) -> Str)?(role);
    if !focused
        && (role_name.is_null()
            || !matches!(
                CStr::from_ptr(role_name).to_bytes(),
                b"entry" | b"combo box"
            )
            || !controls_focused_option(obj))
    {
        return None;
    }
    if let Some(startup) = startup {
        if !role_name.is_null() {
            startup.observe(CStr::from_ptr(role_name).to_bytes(), editable);
        }
    }
    if !editable {
        return None;
    }
    if role_name.is_null()
        || !matches!(
            CStr::from_ptr(role_name).to_bytes(),
            b"entry"
                | b"text"
                | b"paragraph"
                | b"document web"
                | b"section"
                | b"combo box"
                | b"heading"
                | b"list item"
                | b"block quote"
                | b"article"
                // Chromium reports a contenteditable without a role as a
                // group, and a cell or form can be edited in place.
                | b"panel"
                | b"grouping"
                | b"form"
                | b"table cell"
                | b"landmark"
        )
    {
        return None;
    }
    let mut f = field(obj, obj)?;
    // An editable host can expose a single object replacement character
    // for each paragraph. Its focused descendant owns the actual offsets.
    let mut remaining = 256;
    for _ in 0..12 {
        if !f.unresolved || remaining == 0 {
            break;
        }
        let count = symbol!(
            "atk_object_get_n_accessible_children",
            unsafe extern "C" fn(Ptr) -> i32
        )?(f.target);
        let child = symbol!(
            "atk_object_ref_accessible_child",
            unsafe extern "C" fn(Ptr, i32) -> Ptr
        )?;
        let mut active = None;
        let first = f.caret.min(count - 1);
        for i in std::iter::once(first)
            .chain((0..count).filter(|&n| n != first))
            .take(remaining)
        {
            remaining -= 1;
            if i < 0 {
                break;
            }
            let node = child(f.target, i);
            if !node.is_null() {
                active = field(obj, node);
                g_object_unref(node);
                if active.is_some() {
                    break;
                }
            }
        }
        match active {
            Some(c) => f = c,
            None => break,
        }
    }
    Some(f)
}

unsafe fn field(obj: Ptr, target: Ptr) -> Option<Field> {
    let ty = symbol!("atk_text_get_type", unsafe extern "C" fn() -> Type)?();
    if g_type_check_instance_is_a(target, ty) == 0 {
        return None;
    }
    let caret = symbol!(
        "atk_text_get_caret_offset",
        unsafe extern "C" fn(Ptr) -> i32
    )?(target);
    if caret < 0 {
        return None;
    }
    let selected = symbol!(
        "atk_text_get_n_selections",
        unsafe extern "C" fn(Ptr) -> i32
    )?(target)
        > 0;
    let mut f = Field {
        obj: g_object_ref(obj),
        target: g_object_ref(target),
        caret,
        selected,
        unresolved: false,
        offered: None,
    };
    f.unresolved = f
        .read((caret - 1).max(0), caret.saturating_add(1), |t| {
            t.contains('\u{fffc}')
        })
        .unwrap_or(false);
    Some(f)
}

// Chromium preloads its address bar suggestions as a hidden page whose
// text box always claims the focus. Text committed for it never arrives.
// Accept it only while its own window is the active one.
unsafe fn idle_omnibox_popup(obj: Ptr) -> bool {
    let (Some(parent), Some(states), Some(has)) = (
        symbol!("atk_object_get_parent", unsafe extern "C" fn(Ptr) -> Ptr),
        symbol!("atk_object_ref_state_set", unsafe extern "C" fn(Ptr) -> Ptr),
        symbol!(
            "atk_state_set_contains_state",
            unsafe extern "C" fn(Ptr, i32) -> i32
        ),
    ) else {
        return false;
    };
    if !startup::Startup::chromium() {
        return false;
    }
    let mut node = obj;
    for _ in 0..96 {
        node = parent(node);
        if node.is_null() {
            return false;
        }
        if Field::has_class(node, "RoundedOmniboxResultsFrame") {
            let window = parent(node);
            if window.is_null() {
                return true;
            }
            let set = states(window);
            if set.is_null() {
                return true;
            }
            let active = has(set, 1) != 0; // ATK_STATE_ACTIVE
            g_object_unref(set);
            return !active;
        }
    }
    false
}

unsafe fn search(
    obj: Ptr,
    depth: u32,
    left: &mut i32,
    startup: Option<&startup::Startup>,
) -> Option<Field> {
    if depth == 0 || *left <= 0 {
        return None;
    }
    *left -= 1;
    if let Some(f) = inspect(obj, startup) {
        if !idle_omnibox_popup(obj) {
            return Some(f);
        }
    }
    let count = symbol!(
        "atk_object_get_n_accessible_children",
        unsafe extern "C" fn(Ptr) -> i32
    )?(obj);
    let child = symbol!(
        "atk_object_ref_accessible_child",
        unsafe extern "C" fn(Ptr, i32) -> Ptr
    )?;
    for i in 0..count.min(*left) {
        if *left <= 0 {
            break;
        }
        let c = child(obj, i);
        if !c.is_null() {
            let result = search(c, depth - 1, left, startup);
            g_object_unref(c);
            if result.is_some() {
                return result;
            }
        }
    }
    None
}

pub unsafe fn focused(s: &State) -> Option<Field> {
    // The ATK tree can be large. Recheck focus/role on each use but only
    // walk the tree when the previously focused object is gone or changed.
    if !s.cached.get().is_null() {
        if let Some(f) = check(s.cached.get()) {
            return Some(f);
        }
    }
    let current = find_focus(s, s.startup.probe());
    if current.is_none()
        && s.pending
            .borrow()
            .as_ref()
            .is_some_and(|p| p.wait_for_editor(s))
    {
        // Keep the identity for the pending timer. Do not expose an
        // unfocused field to callers or commit anything to it.
        return None;
    }
    if current.is_some() {
        s.startup.close();
        s.missed.set(None);
        s.input.borrow_mut().clear();
    }
    State::track(&s.cached, current.as_ref().map_or(nil(), |f| f.obj));
    current
}
unsafe fn find_focus(s: &State, startup: Option<&startup::Startup>) -> Option<Field> {
    let r = root();
    if r.is_null() {
        return None;
    }
    if let Some(get) = symbol!("atk_get_focus_object", unsafe extern "C" fn() -> Ptr) {
        let obj = get();
        if !obj.is_null() {
            if let Some(f) = inspect(obj, startup) {
                if !idle_omnibox_popup(obj) {
                    return Some(f);
                }
            }
        }
    }
    // Back off only after an expensive unsuccessful tree walk. Focus
    // notifications and direct focus queries are still handled immediately.
    if s.missed
        .get()
        .is_some_and(|t| t.elapsed() < Duration::from_millis(120))
    {
        return None;
    }
    let mut remaining = 20_000;
    let found = search(r, 96, &mut remaining, startup);
    if remaining <= 0 && startup.is_some() {
        s.startup.close();
    }
    if found.is_none() && remaining < 18_800 {
        s.missed.set(Some(Instant::now()));
    }
    found
}

impl Field {
    unsafe fn read<T>(&self, start: i32, end: i32, use_text: impl FnOnce(&str) -> T) -> Option<T> {
        let get = symbol!(
            "atk_text_get_text",
            unsafe extern "C" fn(Ptr, i32, i32) -> *mut c_char
        )?;
        let data = get(self.target, start, end);
        if data.is_null() {
            return None;
        }
        let result = CStr::from_ptr(data).to_str().ok().map(use_text);
        g_free(data.cast());
        result
    }
    /// The caret stands right after `text`, which starts a word.
    pub unsafe fn follows(&self, text: &str) -> bool {
        let n = i32::try_from(text.chars().count()).unwrap_or(i32::MAX);
        let start = self.caret.saturating_sub(n);
        !self.selected
            && start >= 0
            && self.read((start - 1).max(0), self.caret, |found| {
                ends_apart(found, text)
            }) == Some(true)
    }
    /// The caret stands right after `text`, also within a word.
    pub unsafe fn shows(&self, text: &str) -> bool {
        let n = i32::try_from(text.chars().count()).unwrap_or(i32::MAX);
        let plain = |text: &str| text.replace('\u{a0}', " ");
        self.caret >= n
            && self.read(self.caret - n, self.caret, |found| {
                plain(found) == plain(text)
            }) == Some(true)
    }
    pub unsafe fn sync(&self, s: &State, completion: Option<(i32, i32)>) {
        let completion = completion.or(self.offered);
        let suggested = completion.is_some() && completion == self.completion();
        if self.unresolved
            || self
                .read((self.caret - 64).max(0), self.caret, |left| {
                    let mut input = s.input.borrow_mut();
                    // After replacing only a selection, the session starts
                    // with the inserted letters. The field can still have
                    // a prefix before them. A long field has the opposite
                    // shape because we only read the last 64 characters.
                    let typed = input.prefix();
                    let keep = suggested
                        && !left.is_empty()
                        && !typed.is_empty()
                        && (typed.ends_with(left) || left.ends_with(typed));
                    // A script can uppercase every commit synchronously.
                    // Keep the original Telex spelling only for that exact
                    // transformation, so Space can still restore "windows".
                    if !self.selected && uppercased(typed, left) {
                        return;
                    }
                    input.sync_partial(left, self.selected && !keep);
                })
                .is_none()
        {
            s.input.borrow_mut().clear();
        }
    }
    // Read only the remainder of the syllable near the known caret.
    // Never extend an unresolved range or an autocomplete selection.
    pub unsafe fn suffix(&self) -> Option<String> {
        if self.selected || self.unresolved || code_profile() || self.caret < 0 {
            return None;
        }
        let count = symbol!(
            "atk_text_get_character_count",
            unsafe extern "C" fn(Ptr) -> i32
        )?(self.target);
        if self.caret >= count {
            return None;
        }
        let end = count.min(self.caret.saturating_add(40));
        self.read(self.caret, end, str::to_owned)
    }

    // Some Chromium releases convert the already-scalar selection
    // offsets from UTF-16 a second time. Accept that precise echo only
    // when the independently reported caret still equals our end.
    unsafe fn confirms(&self, start: i32, end: i32) -> bool {
        if !self.selected {
            return false;
        }
        let Some(pair) = self.range() else {
            return false;
        };
        if pair == (start, end) {
            return true;
        }
        if self.caret != end || pair.1 >= end {
            return false;
        }
        self.read(0, end, |text| {
            let scalar = |limit: i32| {
                let mut units = 0;
                text.chars()
                    .take_while(|ch| {
                        units += ch.len_utf16() as i32;
                        units <= limit
                    })
                    .count() as i32
            };
            pair == (scalar(start), scalar(end))
        })
        .unwrap_or(false)
    }
    // Chromium selects the suggested URL *backwards* from the end of its
    // native address bar to the last character typed. HTML fields and
    // ordinary user selections must retain their usual replace semantics.
    unsafe fn completion(&self) -> Option<(i32, i32)> {
        if self.offered.is_some() {
            return self.offered;
        }
        if !self.selected || self.caret <= 0 || self.obj != self.target || self.unresolved {
            return None;
        }
        let (start, end) = self.range()?;
        let count = symbol!(
            "atk_text_get_character_count",
            unsafe extern "C" fn(Ptr) -> i32
        )?;
        if start != self.caret || end <= start || end != count(self.target) {
            return None;
        }
        // The address bar of Vivaldi is a web page.
        if Self::has_class(self.obj, "vivaldi-addressfield") {
            return Some((start, end));
        }
        if !Self::is_view(self.obj, "OmniboxViewViews") {
            return None;
        }
        let parent = symbol!("atk_object_get_parent", unsafe extern "C" fn(Ptr) -> Ptr)?(self.obj);
        (!parent.is_null() && Self::is_view(parent, "LocationBarView")).then_some((start, end))
    }
    /// A page can complete a word as an address bar does: it adds the rest
    /// behind the caret and selects it, up to the end of the field. Only call
    /// this when nothing but typing can have made a selection. `typed` is what
    /// was typed last and has to stand right before it.
    pub unsafe fn offer(&mut self, typed: &str) {
        if !self.selected
            || typed.is_empty()
            || self.offered.is_some()
            || self.unresolved
            || self.obj != self.target
            || code_profile()
        {
            return;
        }
        let Some((start, end)) = self.range() else {
            return;
        };
        let count = symbol!(
            "atk_text_get_character_count",
            unsafe extern "C" fn(Ptr) -> i32
        );
        if start <= 0 || end <= start || count.map(|count| count(self.target)) != Some(end) {
            return;
        }
        // Such a selection has the caret at its end.
        let caret = std::mem::replace(&mut self.caret, start);
        if self.matches(typed) {
            self.offered = Some((start, end));
        } else {
            self.caret = caret;
        }
    }
    /// Brave puts its name before the class of a view it extends.
    unsafe fn is_view(obj: Ptr, class: &str) -> bool {
        Self::attribute(obj, "class", |classes| {
            classes
                .split_ascii_whitespace()
                .any(|c| c.strip_prefix("Brave").unwrap_or(c) == class)
        })
    }
    unsafe fn set_range(&self, start: i32, end: i32) -> bool {
        symbol!(
            "atk_text_set_selection",
            unsafe extern "C" fn(Ptr, i32, i32, i32) -> i32
        )
        .is_some_and(|set| set(self.target, 0, start, end) != 0)
    }
    unsafe fn request(&self, start: i32, end: i32) -> bool {
        if self.selected {
            return self.set_range(start, end);
        }
        symbol!(
            "atk_text_add_selection",
            unsafe extern "C" fn(Ptr, i32, i32) -> i32
        )
        .is_some_and(|add| add(self.target, start, end) != 0)
    }
    unsafe fn select_from(&self, start: i32) -> Option<i32> {
        if start < 0 || start >= self.caret {
            return None;
        }
        if self.selected {
            let (_, end) = self.completion()?;
            return self.set_range(start, end).then_some(end);
        }
        let add = symbol!(
            "atk_text_add_selection",
            unsafe extern "C" fn(Ptr, i32, i32) -> i32
        )?;
        (add(self.target, start, self.caret) != 0).then_some(self.caret)
    }
}

use nboard::patience::Rhythm;
use std::time::{Duration, Instant};

extern "C" {
    fn g_timeout_add_full(
        priority: i32,
        interval: u32,
        tick: unsafe extern "C" fn(Ptr) -> i32,
        data: Ptr,
        drop: unsafe extern "C" fn(Ptr),
    ) -> u32;
}

// A browser's accessibility tree is asynchronous. Do not treat our own
// temporary selection as a user selection or use it as a new cursor position.
// Combine subsequent keystrokes into one suffix replacement while waiting.
pub struct Pending {
    field: Field,
    end: i32,
    start: i32,
    alternate_offset: i32,
    selection: Option<(i32, i32)>,
    replacing_all: bool,
    confirmed_all: bool,
    rebase: bool,
    next_message: bool,
    selecting: Option<i32>,
    editor_selection: Option<Box<EditorSelection>>,
    editor_commit: Option<EditorCommit>,
    focus_gap: Cell<Option<Instant>>,
    in_flight: bool,
    since: Instant,
    batch: Option<Instant>,
    text: String,
    expected: String,
    from_delete: bool,
    // The field at the last commit, and whether it still looks the same.
    before: Option<(i32, bool, i32)>,
    silent: bool,
    // When the last commit was first seen in the field.
    shown: Option<Instant>,
    // What the last commit should have replaced, and how often it did not.
    replaced: Option<Replaced>,
    // When the editor first showed the requested selection, and whether it
    // grew or came late.
    ranged: Option<Instant>,
    widened: bool,
    repairs: u8,
    // A repair waiting for the editor to settle.
    redo: Option<Instant>,
    // Kept across a leave and enter of the same field.
    resumed: bool,
    // Since when a swallowed key has postponed this edit.
    held: Option<Instant>,
    /// The old letters are being deleted with keys. The text comes behind.
    /// The text goes to this position.
    pub(super) erasing: Option<i32>,
}

// The range a commit was meant to replace, its text, and the length of the
// whole document afterwards.
struct Replaced {
    start: i32,
    end: i32,
    text: String,
    total: i32,
}

// Monaco can publish the updated document before it publishes the new
// caret. Remember only a range selected by us, never a user's selection.
struct EditorCommit {
    range: (i32, i32),
    length: i32,
}

impl EditorCommit {
    unsafe fn capture(f: &Field, start: i32, end: i32, text: &str) -> Option<Self> {
        if text.is_empty()
            || f.caret != end
            || f.range()? != (start, end)
            || f.read(start, end, |before| before == text)?
        {
            return None;
        }
        let count = symbol!(
            "atk_text_get_character_count",
            unsafe extern "C" fn(Ptr) -> i32
        )?;
        let total = count(f.target);
        if total < end {
            return None;
        }
        Some(Self {
            range: (start, end),
            length: (total - (end - start))
                .checked_add(i32::try_from(text.chars().count()).ok()?)?,
        })
    }

    unsafe fn matches(&self, current: &Field, end: i32, expected: &str) -> bool {
        let Some(count) = symbol!(
            "atk_text_get_character_count",
            unsafe extern "C" fn(Ptr) -> i32
        ) else {
            return false;
        };
        !current.unresolved
            && current.selected
            && current.caret == self.range.1
            && current.range() == Some(self.range)
            && count(current.target) == self.length
            && current.read(self.range.0, end, |t| t == expected) == Some(true)
    }
}

// Monaco sometimes keeps the old range indefinitely, even though the
// ATK call succeeded. Only repeat the range request, never a commit.
// The Pending field holds a strong reference to the original target.
struct EditorSelection {
    previous: Option<(i32, i32)>,
    prefix: String,
    attempts: usize,
}

impl EditorSelection {
    unsafe fn capture(f: &Field) -> Option<Box<Self>> {
        if !f.code_editor() || f.unresolved || f.caret <= 0 {
            return None;
        }
        let previous = if f.selected { Some(f.range()?) } else { None };
        let begin = (f.caret - 32).max(0);
        let prefix = f.read(begin, f.caret, str::to_owned)?;
        if prefix.chars().count() != (f.caret - begin) as usize {
            return None;
        }
        Some(Box::new(Self {
            previous,
            prefix,
            attempts: 0,
        }))
    }

    unsafe fn retry(&mut self, f: &Field, start: i32, end: i32, age: Duration) {
        const DELAYS: [u64; 2] = [160, 400];
        let Some(&due) = DELAYS.get(self.attempts) else {
            return;
        };
        if age < Duration::from_millis(due) {
            return;
        }
        if f.caret != end
            || f.unresolved
            || start < (end - 32).max(0)
            || f.selected != self.previous.is_some()
            || (f.selected && f.range() != self.previous)
            || f.read((end - 32).max(0), end, |s| s == self.prefix) != Some(true)
        {
            self.attempts = DELAYS.len();
            return;
        }
        self.attempts += 1;
        if f.selected {
            f.set_range(start, end);
        } else {
            f.select_from(start);
        }
    }
}
// An unacknowledged commit with no further input can be forgotten quickly.
// Once keystrokes are queued, discarding it also discards the user's text.
// Bound the wait per renderer operation, not per key, and back off polling.
// At the start of a word, keys arriving within one frame can still
// change the first letter. Keep those keys local until a pause, punctuation,
// or the hard limit. After Enter the previous message can
// still be visible, so give the first pair of keys more time to arrive.
const INTER_KEY: Duration = Duration::from_millis(18);
thread_local! {
    static RHYTHM: Cell<Rhythm> = Cell::default();
}
/// A key that is text was pressed.
pub(super) fn beat() {
    RHYTHM.with(|r| {
        let mut rhythm = r.get();
        rhythm.key(Instant::now());
        r.set(rhythm);
    });
}
/// The same for somebody whose keys never came that close together lately.
const CALM_INTER_KEY: Duration = Duration::from_millis(3);
const REBASE_INTER_KEY: Duration = Duration::from_millis(40);
// In a stable field, show even an uninterrupted burst within about
// three 60 Hz frames. Keep the longer windows for focus and editor races.
const TYPING_GAP: Duration = Duration::from_millis(12);
const TYPING_LIMIT: Duration = Duration::from_millis(48);
const BATCH_LIMIT: Duration = Duration::from_millis(140);
const AFTER_ENTER_INTER_KEY: Duration = Duration::from_millis(72);
const EDITOR_PAIR_GAP: Duration = Duration::from_millis(24);
const AFTER_ENTER_LIMIT: Duration = Duration::from_millis(320);
const BOUNDARY_LIMIT: Duration = Duration::from_millis(300);
const ACK_LIMIT: Duration = Duration::from_millis(600);
const QUEUED_LIMIT: Duration = Duration::from_secs(4);
// A field that has not changed at all since the commit has a renderer that
// is busy, not one that rewrote the text. Forgetting the word then made the
// next key read the old text and edit the wrong letters.
const SILENT_LIMIT: Duration = Duration::from_millis(1500);
// ATK can see a native EditContext commit before Monaco is ready to move
// its selection to the just-inserted range: selecting that early inserts
// instead of replacing. Briefly keep Pending alive to hold off only that
// re-selection, never a delete ack or an already-selected range.
const EDIT_CONTEXT_SELECTION_GAP: Duration = Duration::from_millis(58);
const SLOW_RANGE: Duration = Duration::from_millis(60);
const RANGE_PAUSE: Duration = Duration::from_millis(45);
const REDO_PAUSE: Duration = Duration::from_millis(90);
const MAX_REPAIRS: u8 = 6;
const RANGE_LOST: Duration = Duration::from_millis(300);
// The editor can publish a commit well before the caret behind it.
const CARET_WAIT: Duration = Duration::from_millis(200);
// The same pause counted from when the commit became visible. A renderer
// that was busy shows it late and still needs this time afterwards.
const EDIT_CONTEXT_SHOWN_GAP: Duration = Duration::from_millis(42);

// Chromium takes a commit that follows a swallowed key within the same turn
// of its main loop as the result of that key: the text is lost and a
// Backspace runs natively. Every later key then waited for that text. Leave
// a moment in between. Keys that keep arriving join the same edit, but
// cannot postpone it forever.
const SETTLE: Duration = Duration::from_millis(3);
const SETTLE_LIMIT: Duration = Duration::from_millis(40);

fn settling(swallowed: Option<Duration>, age: Duration) -> bool {
    swallowed.is_some_and(|t| t < SETTLE) && age < SETTLE_LIMIT
}

// The timer runs every few milliseconds. A much longer gap means that this
// whole process was held up, so nothing could be confirmed meanwhile. Such a
// gap must not use up the time the renderer has to answer.
const LATE: Duration = Duration::from_millis(60);

fn held_up(gap: Duration, planned: Duration) -> Duration {
    gap.checked_sub(planned + LATE).unwrap_or_default()
}

pub(super) struct Anchor {
    field: Field,
    selection: Option<(i32, i32)>,
}

// Chromium sometimes re-announces one text client in the middle of a
// burst. Retain local input only, never an in-flight selection.
// The existing GLib timer discards it if focus does not return first.
pub(super) struct Suspended {
    left: Instant,
    anchor: Option<Anchor>,
    pending: Pending,
    input: Session,
}

pub(super) fn reset_batch(s: &State) {
    s.suspended.set(None);
    // An actual field switch can reset the IM before ATK reports the new
    // field. An unchanged selection in that old snapshot is not sufficient.
    if s.pending
        .borrow()
        .as_ref()
        .is_some_and(|p| p.can_suspend() || p.resumed)
    {
        s.pending.take();
        s.input.borrow_mut().clear();
    }
}

pub(super) unsafe fn suspend_batch(ctx: Ptr, s: &State) {
    s.suspended.set(None);
    let Some(p) = s.pending.take() else { return };
    let acking_delete = p.acking_delete();
    let awaiting = p.awaiting_echo() || p.awaiting_selection();
    if !acking_delete && !awaiting && (!p.can_suspend() || p.text.is_empty())
        || p.rebase
        || p.field.unresolved
        || s.cached.get() != p.field.obj
        || s.busy.get()
        || s.timer_ms.get() == 0
        || !s.widget.get().is_null()
        || !startup::Startup::chromium()
        || !ENABLED.load(Relaxed)
        || sensitive(ctx, nil())
    {
        return;
    }
    let anchor = match check(p.field.obj).and_then(Anchor::from_field) {
        Some(anchor) => Some(anchor),
        // The field can report a momentary focus loss right as the
        // renderer acks our Backspace. resume_batch re-checks the real
        // text and caret against p.field itself before reviving anything.
        None if acking_delete => None,
        None => return,
    };
    if let Some(anchor) = &anchor {
        // ATK may still show the original selection, or it may already
        // show the first commit. advance() must verify that commit again
        // before touching any of the letters we sent.
        let original = anchor.field.caret == p.field.caret
            && anchor.field.selected == p.field.selected
            && (p.replacing_all || anchor.selection == p.selection)
            || p.awaiting_echo() && p.before == Some(anchor.field.shape())
            || p.awaiting_selection()
                && anchor.field.caret == p.end
                && (!anchor.field.selected
                    || anchor.selection == p.selecting.map(|start| (start, p.end)));
        if anchor.field.target != p.field.target
            || !(original || (p.batch.is_none() && p.confirmed(&anchor.field)))
        {
            return;
        }
    }
    s.suspended.set(Some(Box::new(Suspended {
        left: Instant::now(),
        anchor,
        pending: p,
        input: s.input.take(),
    })));
}

pub(super) unsafe fn resume_batch(ctx: Ptr, s: &State) {
    let Some(batch) = s.suspended.take() else {
        return;
    };
    // The next timer tick discards it anyway. A busy machine can pause
    // this process between the two notifications.
    if batch.left.elapsed() >= Duration::from_millis(50)
        || !ENABLED.load(Relaxed)
        || sensitive(ctx, nil())
    {
        return;
    }
    if batch.pending.acking_delete() {
        // Nothing left to write or replay. Only revive the session; the
        // deletion itself is already done and must not be queued again.
        if check(batch.pending.field.obj).is_some_and(|f| {
            f.target == batch.pending.field.target
                && !f.unresolved
                && !f.selected
                && f.caret == batch.pending.end
                && f.matches(&batch.pending.expected)
        }) {
            State::track(&s.cached, batch.pending.field.obj);
            s.input.replace(batch.input);
        }
        return;
    }
    if batch.anchor.is_some_and(|a| a.unchanged()) {
        State::track(&s.cached, batch.pending.field.obj);
        s.input.replace(batch.input);
        let mut pending = batch.pending;
        pending.resumed = pending.awaiting_echo() || pending.awaiting_selection();
        s.pending.replace(Some(pending));
    }
}

impl Anchor {
    pub(super) unsafe fn capture(s: &State, expected: &str) -> Option<Self> {
        let field = find_focus(s, None)?;
        if !field.matches(expected) {
            return None;
        }
        Self::from_field(field)
    }

    fn from_field(field: Field) -> Option<Self> {
        if field.unresolved {
            return None;
        }
        let selection = if field.selected {
            Some(field.range()?)
        } else {
            None
        };
        Some(Self { field, selection })
    }

    pub(super) unsafe fn unchanged(&self) -> bool {
        check(self.field.obj).is_some_and(|f| {
            f.target == self.field.target
                && f.caret == self.field.caret
                && self.field.selected == f.selected
                && !f.unresolved
                && (!f.selected || self.selection == f.range())
        })
    }
}

impl Field {
    pub(super) unsafe fn all_selected(&self) -> bool {
        self.selected
            && self.range().is_some_and(|(start, end)| {
                start == 0
                    && end > 0
                    && symbol!(
                        "atk_text_get_character_count",
                        unsafe extern "C" fn(Ptr) -> i32
                    )
                    .is_some_and(|count| count(self.target) == end)
            })
    }

    // The character that ends at this offset, unless a line starts there.
    unsafe fn letter_before(&self, at: i32) -> Option<char> {
        if at < 1 {
            return None;
        }
        self.read(at - 1, at, |text| text.chars().next())?
            .filter(|&c| !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}' | '\u{fffc}'))
    }

    unsafe fn shape(&self) -> (i32, bool, i32) {
        let count = symbol!(
            "atk_text_get_character_count",
            unsafe extern "C" fn(Ptr) -> i32
        )
        .map_or(0, |count| count(self.target));
        (self.caret, self.selected, count)
    }

    fn is_empty(&self) -> bool {
        self.caret == 0
            && !self.selected
            && !self.unresolved
            && unsafe {
                symbol!(
                    "atk_text_get_character_count",
                    unsafe extern "C" fn(Ptr) -> i32
                )
                .is_some_and(|count| count(self.target) == 0)
            }
    }
    fn range(&self) -> Option<(i32, i32)> {
        unsafe {
            let read = symbol!(
                "atk_text_get_selection",
                unsafe extern "C" fn(Ptr, i32, *mut i32, *mut i32) -> Ptr
            )?;
            let mut a = 0;
            let mut b = 0;
            let data = read(self.target, 0, &mut a, &mut b);
            if data.is_null() {
                return None;
            }
            g_free(data);
            Some((a.min(b), a.max(b)))
        }
    }
    unsafe fn matches(&self, expected: &str) -> bool {
        let start = self.caret - expected.chars().count() as i32;
        if start < 0 {
            return false;
        }
        if expected.is_empty() {
            return true;
        }
        self.read(start, self.caret, |v| {
            v.chars().map(normalize).eq(expected.chars().map(normalize))
                || v.chars()
                    .map(normalize)
                    .flat_map(char::to_lowercase)
                    .eq(expected.chars().map(normalize).flat_map(char::to_lowercase))
        })
        .unwrap_or(false)
    }
    pub unsafe fn submit(
        self,
        ctx: Ptr,
        s: &State,
        n: i32,
        after: i32,
        text: String,
        replacing_all: bool,
    ) -> bool {
        let mut end = self.caret;
        let mut alternate_offset = 0;
        let mut selection = None;
        if self.selected && !replacing_all {
            let Some(range) = self.range() else {
                return false;
            };
            end = range.0;
            selection = Some(range);
        }
        if replacing_all {
            // Let the browser apply its native selection to the first commit.
            // If the page consumed Ctrl+A, the caret will instead advance
            // from the old insertion point. Accept only a verified commit.
            alternate_offset = end;
            end = 0;
        } else if !self.selected
            && n == 0
            && end == 1
            && self.read(0, 2, |s| s == "\n") == Some(true)
        {
            // A paragraph containing just <br> can report a caret after
            // its placeholder newline. The first commit replaces it. For
            // a real newline allow the normal offset as well. Both cases
            // still require the exact committed suffix.
            alternate_offset = -1;
        }
        let start = end - n;
        let after_enter = s.after_enter.take().map(|t| t.elapsed());
        let mut p = Pending {
            rebase: after_enter.is_some_and(|age| age < Duration::from_millis(200))
                || self.unresolved,
            // A chat box may already be empty while its renderer is still
            // processing Enter. Keep a fast follow-up together without
            // relaxing the normal caret checks on an empty field.
            next_message: after_enter.is_some_and(|age| age < AFTER_ENTER_LIMIT)
                && !RHYTHM.with(Cell::get).is_calm()
                && self.is_empty(),
            confirmed_all: !replacing_all && !self.unresolved && self.all_selected(),
            field: self,
            end,
            start,
            alternate_offset,
            selection,
            replacing_all,
            text,
            since: Instant::now(),
            batch: None,
            selecting: None,
            editor_selection: None,
            editor_commit: None,
            focus_gap: Cell::new(None),
            in_flight: false,
            expected: String::new(),
            from_delete: false,
            before: None,
            silent: false,
            shown: None,
            replaced: None,
            ranged: None,
            widened: false,
            repairs: 0,
            redo: None,
            resumed: false,
            held: None,
            erasing: None,
        };
        if after > 0 {
            // The same acknowledgement code verifies both endpoints
            // before committing the replacement into the selection.
            let Some(to) = end.checked_add(after) else {
                return false;
            };
            if replacing_all
                || p.field.selected
                || p.field.unresolved
                || start < 0
                || !p.field.request(start, to)
            {
                return false;
            }
            p.end = to;
            p.selecting = Some(start);
        } else if n > 0 && !p.field.selected && !p.field.unresolved && !replacing_all && p.erase(s)
        {
        } else if n > 0 {
            p.editor_selection = EditorSelection::capture(&p.field);
            let Some(end) = p.field.select_from(start) else {
                return false;
            };
            p.end = end;
            p.selecting = Some(start);
        } else if (matches!(p.text.as_bytes(), [b'a'..=b'z' | b'A'..=b'Z'])
            || (code_profile() && matches!(p.text.as_str(), "ư" | "Ư")))
            && s.input
                .borrow()
                .prefix()
                .chars()
                .rev()
                .nth(1)
                .map_or(true, |c| !c.is_alphabetic())
            // Only Monaco uses the same short bursts as browser fields.
            // Quick Pick and xterm.js have different focus/commit rules.
            && (!code_profile() || p.field.code_editor())
        {
            p.batch = Some(Instant::now());
        } else {
            p.write(ctx);
        }
        p.schedule(ctx, s);
        true
    }
}
impl Pending {
    // Auto-save can unset FOCUSED for a few frames without a GTK leave.
    // Wait for a real focus acknowledgement, never infer one from the
    // absence of other controls. No tree scan on the timer path.
    unsafe fn wait_for_editor(&self, s: &State) -> bool {
        if s.cached.get() != self.field.obj
            || self.field.obj != self.field.target
            || !self.field.code_editor()
            || object_states(self.field.obj) != Some((false, true))
        {
            return false;
        }
        let since = self.focus_gap.get().unwrap_or_else(Instant::now);
        self.focus_gap.set(Some(since));
        since.elapsed() < Duration::from_millis(400)
    }

    fn can_suspend(&self) -> bool {
        if self.batch.is_some() {
            return self.start == self.end;
        }
        // A first commit can split a word as "d" + "ầu" or "da" + a
        // replacement for the last "a". Only allow edits within that
        // commit. Do not revive a pending Backspace or a selection request.
        (self.selection.is_some() || self.replacing_all)
            && self.selecting.is_none()
            && !self.text.is_empty()
            && !self.expected.is_empty()
            && self.end - self.start <= self.expected.chars().count() as i32
    }

    // An ordinary commit the field has not shown yet, with or without later
    // keys. Chromium can leave and enter the same field while a page loads,
    // and those keys were lost. A real change of field also resets the
    // context, which discards a resumed edit (see reset_batch).
    fn awaiting_echo(&self) -> bool {
        self.batch.is_none()
            && self.selecting.is_none()
            && self.selection.is_none()
            && !self.replacing_all
            && !self.from_delete
            && !self.expected.is_empty()
            && self.end - self.start <= self.expected.chars().count() as i32
    }

    // Our own selection request is on its way. Nothing is written until
    // exactly that range appears in the same focused field.
    fn awaiting_selection(&self) -> bool {
        self.batch.is_none()
            && self.selecting.is_some()
            && self.selection.is_none()
            && !self.replacing_all
            && !self.text.is_empty()
    }

    // A Backspace already applied to the field, waiting only for the
    // renderer's ack. Nothing left to write or replay, so this one case
    // can survive a brief leave/enter around the same object. The flag
    // is set only by deleting() and cleared by write(), so an ordinary
    // commit is never mistaken for a pending deletion ack.
    fn acking_delete(&self) -> bool {
        self.from_delete
            && self.text.is_empty()
            && self.start == self.end
            && self.selecting.is_none()
            && self.selection.is_none()
            && !self.replacing_all
            && !self.expected.is_empty()
    }

    unsafe fn confirmed(&self, current: &Field) -> bool {
        !current.unresolved
            && (self.rebase
                || current.caret == self.end
                || current.caret.checked_sub(self.alternate_offset) == Some(self.end))
            && current.matches(&self.expected)
            && (!current.selected
                || (!self.expected.is_empty()
                    && current.target == self.field.target
                    && current.completion().is_some()))
    }

    /// The page may have completed the word that was just written.
    unsafe fn notice(&self, current: &mut Field) {
        // It may stand in for an earlier suggestion. That one starts before
        // `end`, so the two cannot be mistaken for each other.
        let ours = self.selecting.is_none()
            && self.batch.is_none()
            && current.target == self.field.target
            && current.selected
            && current.range().is_some_and(|(start, _)| start == self.end);
        if ours {
            current.offer(&self.expected);
        }
    }

    // The editor has not shown whether the last replacement went to the
    // right place. A native Backspace would hide what is needed to repair
    // it, so that deletion has to wait in the same edit.
    unsafe fn unproven(&self) -> bool {
        self.replaced.is_some()
            && self.field.code_editor()
            && !check(self.field.obj).is_some_and(|f| self.confirmed(&f))
    }

    // At the start of a line there is no letter to write again (see
    // keep_nonempty). The editor can delete the single letter itself.
    unsafe fn lone_letter(&self) -> bool {
        self.batch.is_none()
            && self.end - self.start == 1
            && self.text.chars().count() == 1
            && self.field.code_editor()
            && check(self.field.obj).is_some_and(|f| f.letter_before(self.start).is_none())
    }

    // Monaco ignores an empty commit, so it cannot delete the selection.
    // Write the letter before it again instead. Never touch a line break.
    unsafe fn keep_nonempty(&mut self, current: &Field) {
        if !self.text.is_empty() || self.start >= self.end || !self.field.code_editor() {
            return;
        }
        if let Some(before) = current.letter_before(self.start) {
            self.text.push(before);
            self.start -= 1;
        }
    }

    // An editor that is still busy can apply a commit to an older selection
    // than the one it reports: "u" became "uữ" instead of "ữ", or the end of
    // the old text stayed behind the caret. The length of the document and
    // the exact old and new text next to each other prove it. Returns where
    // the misplaced text ends.
    unsafe fn misplaced(&self, current: &Field) -> Option<i32> {
        let r = self.replaced.as_ref()?;
        if self.repairs >= MAX_REPAIRS
            || self.selecting.is_some()
            || current.unresolved
            || current.target != self.field.target
        {
            return None;
        }
        let (length, extra) = (r.end - r.start, current.shape().2 - r.total);
        if extra < 0 || extra > length {
            return None;
        }
        let written = self.expected.chars().count() as i32;
        let same = |from, text: &str| {
            text.is_empty()
                || current.read(from, from + text.chars().count() as i32, |t| t == text)
                    == Some(true)
        };
        if current.selected {
            // The caret and the selection are out of date as well.
            let whole = extra == length && current.range() == Some((r.start, r.end));
            return (whole && same(r.start, &r.text) && same(r.end, &self.expected))
                .then_some(r.end + written);
        }
        if extra == 0 {
            // Everything is in place, but the caret stayed before the text.
            return (current.caret == r.start
                && self.since.elapsed() > CARET_WAIT
                && same(r.start, &self.expected))
            .then_some(r.start + written);
        }
        let before = current.caret - written - r.start;
        let (head, tail) = leftovers(&r.text, before, extra)?;
        (same(r.start, head) && same(r.start + before, &self.expected) && same(current.caret, tail))
            .then_some(r.start + written + extra)
    }

    unsafe fn about_to_replace(&self, current: &Field, start: i32) -> Option<Replaced> {
        if !self.field.code_editor() || current.selected != (start < self.end) {
            return None;
        }
        let written = self.text.chars().count() as i32;
        Some(Replaced {
            start,
            end: self.end,
            text: if start < self.end {
                current.read(start, self.end, str::to_owned)?
            } else {
                String::new()
            },
            total: current.shape().2 - (self.end - start) + written,
        })
    }

    // A busy editor still uses its older selection for a moment after the
    // new one is visible. Only then, or after a repair, wait a little more.
    fn settling_range(&mut self) -> bool {
        let first = self.ranged.is_none();
        let shown = *self.ranged.get_or_insert_with(Instant::now);
        if first && self.since.elapsed() > SLOW_RANGE {
            self.widened = true;
        }
        (self.widened || self.repairs > 0)
            && unsafe { self.field.code_editor() }
            && shown.elapsed() < RANGE_PAUSE
    }

    // Select both and write the word once more, with any keys since then.
    fn replace_again(&mut self, caret: i32) {
        let (start, text) = refold(self.end, self.start, &self.expected, &self.text);
        self.start = start;
        self.text = text;
        self.end = caret;
        self.replaced = None;
        self.ranged = None;
        self.repairs += 1;
        self.since = Instant::now();
    }

    // Do not count time in which this process did not run at all.
    fn thaw(&mut self, lost: Duration) {
        let now = Instant::now();
        let later = |t: Option<Instant>| t.map(|t| (t + lost).min(now));
        self.since = (self.since + lost).min(now);
        self.shown = later(self.shown);
        self.ranged = later(self.ranged);
        self.redo = later(self.redo);
        self.batch = later(self.batch);
        self.focus_gap.set(later(self.focus_gap.get()));
    }

    fn queued(&self) -> bool {
        self.redo.is_some()
            || self.erasing.is_some()
            || self.selecting.is_some()
            || self.start < self.end
            || !self.text.is_empty()
    }

    fn previous_message_visible(&self) -> bool {
        self.rebase && !self.field.unresolved && (self.field.caret > 0 || self.field.selected)
    }

    // Sending half a syllable can require a second selection on a
    // renderer still processing Enter. Keep the first burst together.
    fn batch_timing(&self) -> (Duration, Duration) {
        // In Monaco the first two keys can replace the very first
        // character (dd -> đ, wi -> wi after the initial ư). Avoid a
        // selection round trip on that character while the renderer is
        // catching up. Use the normal short delay as soon as it changes.
        if code_profile() && matches!(self.text.as_str(), "d" | "D" | "ư" | "Ư") {
            (EDITOR_PAIR_GAP, BATCH_LIMIT)
        } else if self.next_message || self.previous_message_visible() {
            (AFTER_ENTER_INTER_KEY, AFTER_ENTER_LIMIT)
        } else if self.rebase && !self.field.unresolved {
            (REBASE_INTER_KEY, AFTER_ENTER_LIMIT)
        } else if self.rebase
            || self.replacing_all
            || (self.field.selected && (!self.confirmed_all || code_profile()))
        {
            // Even a matching ATK selection can predate a recent Ctrl+A.
            // Keep the first burst together until the shortcut settles:
            // splitting dd before F8 can leave only the first d.
            (REBASE_INTER_KEY, BATCH_LIMIT)
        } else if code_profile() {
            (INTER_KEY, BATCH_LIMIT)
        } else if RHYTHM.with(Cell::get).is_calm() {
            (CALM_INTER_KEY, TYPING_LIMIT)
        } else {
            (TYPING_GAP, TYPING_LIMIT)
        }
    }

    fn batch_delay(&self) -> Option<u32> {
        let last = self.batch?;
        if self.start != self.end {
            return None;
        }
        let (gap, limit) = self.batch_timing();
        let left = gap
            .checked_sub(last.elapsed())?
            .min(limit.checked_sub(self.since.elapsed())?);
        Some(left.as_millis().max(1) as u32)
    }

    fn next_interval(&self) -> Option<u32> {
        if let Some(ms) = self.batch_delay() {
            return Some(ms);
        }

        let age = self.since.elapsed();
        if self.in_flight && age < ECHO_WAIT {
            return Some(8);
        }
        let limit = if self.queued() {
            QUEUED_LIMIT
        } else if self.silent {
            SILENT_LIMIT
        } else {
            ACK_LIMIT
        };
        if age >= limit {
            return None;
        }
        Some(match age.as_millis() {
            0..=40 => 2,
            41..=200 => 8,
            _ => 20,
        })
    }

    unsafe fn schedule(self, ctx: Ptr, s: &State) {
        let delay = self.batch_delay().unwrap_or(2);
        *s.pending.borrow_mut() = Some(self);
        schedule(ctx, s, delay);
    }
    unsafe fn write(&mut self, ctx: Ptr) {
        self.editor_commit = None;
        self.batch = None;
        self.from_delete = false;
        self.end = self.start + self.text.chars().count() as i32;
        self.start = self.end;
        self.selecting = None;
        self.editor_selection = None;
        self.in_flight = false;
        self.since = Instant::now();
        self.before = check(self.field.obj).map(|f| f.shape());
        self.silent = self.before.is_some();
        self.shown = None;
        self.replaced = None;
        self.ranged = None;
        self.widened = false;
        self.resumed = false;
        self.expected = std::mem::take(&mut self.text);
        if let Ok(text) = CString::new(self.expected.as_bytes()) {
            g_signal_emit_by_name(ctx, cstr!("commit"), text.as_ptr());
        }
    }
    // Write the text right after a replacement that is still to be checked,
    // and check both together.
    unsafe fn append(&mut self, ctx: Ptr) {
        let text = std::mem::take(&mut self.text);
        let n = text.chars().count() as i32;
        if let (Some(r), Ok(new)) = (&mut self.replaced, CString::new(text.as_bytes())) {
            if n > 0 {
                r.total += n;
                self.end += n;
                self.start = self.end;
                self.expected += &text;
                self.since = Instant::now();
                g_signal_emit_by_name(ctx, cstr!("commit"), new.as_ptr());
            }
        }
    }
    fn accepts_batch(&mut self, current: &Field) -> bool {
        // While Ctrl+A propagates, an older internal suffix selection may
        // be visible. Let the browser apply Ctrl+A to the whole first word
        // instead of acknowledging just its first 'd' at the old cursor.
        if self.replacing_all {
            return current.target == self.field.target;
        }
        // Enter may clear a chat box or create a new paragraph while ATK
        // still reports the previous suffix selected. Only move an unsent
        // append to an empty target in the very same focused editor. Two
        // empty snapshots alone are not evidence of a clear.
        if self.previous_message_visible()
            && self.field.obj == current.obj
            && self.start == self.end
            && (current.is_empty()
                || (self.field.target != current.target
                    && current.caret == 0
                    && !current.selected
                    && !current.unresolved
                    && unsafe { current.read(0, 2, |s| s == "\n") == Some(true) }))
        {
            if self.field.target != current.target {
                // Field owns a strong reference to its paragraph.
                unsafe {
                    let old =
                        std::mem::replace(&mut self.field.target, g_object_ref(current.target));
                    g_object_unref(old);
                }
            }
            self.selection = None;
            self.field.selected = false;
            self.field.caret = 0;
            self.start = 0;
            self.end = 0;
            self.rebase = false;
        }
        // An existing selection is replaced by one native commit. A
        // changed selection invalidates the batch even at the same caret.
        if let Some(range) = self.selection {
            return current.target == self.field.target
                && current.selected
                && current.range() == Some(range);
        }
        !current.selected
            && (self.rebase || (current.target == self.field.target && current.caret == self.end))
    }

    unsafe fn advance(&mut self, ctx: Ptr, current: &Field) -> bool {
        self.focus_gap.set(None);
        self.silent = self.before == Some(current.shape());
        if self.erasing.is_some() {
            if state(ctx).erasing.get() == 0 {
                self.erased(ctx);
                return true;
            }
            if self.since.elapsed() < ERASE_LIMIT {
                return true;
            }
            // The keys went to another window.
            state(ctx).astray.set(state(ctx).erasing.take());
            return false;
        }
        if self.in_flight {
            // The text immediately before a commit and immediately after
            // its Backspace can be identical. Do not acknowledge the
            // deletion from the earlier snapshot, then import the stale
            // letter or space on the next key. A renderer may also merge
            // both changes, so do not wait for the first one for long.
            self.in_flight = waiting_for_echo(current.caret, self.end, self.since.elapsed());
            if self.in_flight {
                return true;
            }
        }
        if self.batch.is_some() {
            if !self.accepts_batch(current) {
                return false;
            }
            if self.start == self.end {
                if self.batch_delay().is_some() {
                    return true;
                }
                if self.text.is_empty() {
                    return false;
                }
                self.write_word(ctx);
                return true;
            }
            self.batch = None;
        }
        if let Some(since) = self.redo {
            // The editor drops a selection requested this soon after a
            // commit for good, although it reports the range.
            if since.elapsed() < REDO_PAUSE * u32::from(self.repairs.min(3)) {
                return true;
            }
            self.redo = None;
            self.selecting = Some(self.start);
            self.since = Instant::now();
            return current.request(self.start, self.end);
        }
        if self.selecting.is_some() {
            self.keep_nonempty(current);
        }
        if let Some(pos) = self.selecting {
            if !current.confirms(pos, self.end) {
                self.ranged = None;
                // A suggestion came up before the selection was made. It
                // would stay behind the new text.
                if let Some((from, to)) = current.completion() {
                    if from == self.end && current.target == self.field.target {
                        self.end = to;
                        self.selecting = Some(self.start);
                        self.since = Instant::now();
                        return current.set_range(self.start, to);
                    }
                }
                if (1..MAX_REPAIRS).contains(&self.repairs) && self.since.elapsed() > RANGE_LOST {
                    // The editor can miss the request of a repair. Asking
                    // for the same range again changes no text.
                    self.repairs += 1;
                    self.redo = Some(Instant::now());
                    return true;
                }
                if let Some(snapshot) = &mut self.editor_selection {
                    if current.target == self.field.target && current.obj == self.field.obj {
                        snapshot.retry(current, pos, self.end, self.since.elapsed());
                    }
                }
                return true;
            }
            if pos != self.start {
                self.editor_selection = EditorSelection::capture(current);
                if !current.set_range(self.start, self.end) {
                    return false;
                }
                self.selecting = Some(self.start);
                self.widened = true;
                self.ranged = None;
                self.since = Instant::now();
            } else if self.settling_range() {
                return true;
            } else {
                let rest = self.split_word(ctx);
                let committed = if self.editor_selection.is_some()
                    && self.field.obj == current.obj
                    && self.field.target == current.target
                {
                    EditorCommit::capture(current, pos, self.end, &self.text)
                } else {
                    None
                };
                let replaced = self.about_to_replace(current, pos);
                self.write(ctx);
                self.replaced = replaced;
                self.editor_commit = committed;
                if let Some(rest) = rest {
                    self.text = rest;
                }
            }
        } else {
            let stale = current.selected
                && self.field.obj == current.obj
                && self.field.target == current.target
                && self
                    .editor_commit
                    .as_ref()
                    .is_some_and(|c| c.matches(current, self.end, &self.expected));
            if let Some(end) = self.misplaced(current) {
                self.replace_again(end);
                self.editor_commit = None;
                self.redo = Some(Instant::now());
                return true;
            }
            if stale && !self.queued() {
                // Do not let a subsequent key import the stale selection.
                return true;
            }
            if !stale && !self.confirmed(current) {
                return self.after_clear(ctx, current);
            }
            let next = self.start + current.caret - self.end;
            if !stale && next < current.caret {
                let old = (self.start, self.end);
                (self.start, self.end) = (next, current.caret);
                if !current.selected && self.erase(state(ctx)) {
                    self.rebase = false;
                    self.alternate_offset = 0;
                    return true;
                }
                (self.start, self.end) = old;
            }
            if self.field.has_class_native_edit_context()
                && defer_edit_context_selection(
                    self.since.elapsed(),
                    self.shown.get_or_insert_with(Instant::now).elapsed(),
                    self.selection,
                    self.from_delete,
                    self.start,
                    self.end,
                    &self.text,
                )
            {
                return true;
            }
            self.rebase = false;
            if !stale {
                self.start += current.caret - self.end;
                self.end = current.caret;
            }
            self.alternate_offset = 0;
            // Only a confirmed field tells which letter comes before.
            if !stale {
                self.keep_nonempty(current);
            }
            if self.start < self.end {
                self.editor_selection = EditorSelection::capture(current);
                if stale {
                    // An unchanged old selection cannot acknowledge a
                    // second request for that very same range.
                    if current.range() == Some((self.start, self.end)) {
                        return true;
                    }
                    if !current.set_range(self.start, self.end) {
                        return false;
                    }
                } else {
                    let Some(end) = current.select_from(self.start) else {
                        return false;
                    };
                    self.end = end;
                }
                self.editor_commit = None;
                self.selecting = Some(self.start);
                self.since = Instant::now();
            } else if !self.text.is_empty() {
                let appended = self.about_to_replace(current, self.end);
                self.write_word(ctx);
                if self.text.is_empty() {
                    self.replaced = appended;
                }
            } else {
                if current.selected {
                    state(ctx).completion.set(current.range());
                }
                return false;
            }
        }
        true
    }
}

const ERASE_LIMIT: Duration = Duration::from_millis(1000);

impl Pending {
    /// Delete the old letters with BackSpace keys. The editor of VS Code
    /// ignores a selection made up to 100 ms after it last drew itself, but
    /// takes keys and text strictly in their order.
    unsafe fn erase(&mut self, s: &State) -> bool {
        let n = usize::try_from(self.end - self.start).unwrap_or(0);
        if n == 0 || !self.field.code_editor() || s.erasing.get() > 0 {
            return false;
        }
        let Some(code) = x11::key_code(0xff08) else {
            return false;
        };
        s.erasing.set(n as i32);
        if !x11::press(&vec![(code, 0); n]) {
            s.erasing.set(0);
            return false;
        }
        self.erasing = Some(self.start);
        self.selecting = None;
        self.editor_commit = None;
        self.since = Instant::now();
        true
    }

    /// All of the old letters are gone.
    unsafe fn erased(&mut self, ctx: Ptr) {
        let Some(from) = self.erasing.take() else {
            return;
        };
        self.end = from;
        // Later keys can have changed letters before these.
        if self.start < from && self.erase(state(ctx)) {
            return;
        }
        if self.start < from || self.text.is_empty() {
            self.expected.clear();
            self.since = Instant::now();
        } else {
            self.write(ctx);
        }
    }
}

/// The last of our BackSpace keys has been passed on.
pub(super) unsafe fn resume_erased(ctx: Ptr) {
    unsafe extern "C" fn resume(ctx: Ptr) -> i32 {
        let s = state(ctx);
        if s.busy.get() {
            return 1;
        }
        let Some(mut p) = s.pending.take() else {
            return 0;
        };
        p.erased(ctx);
        *s.pending.borrow_mut() = Some(p);
        0
    }
    // Behind the key itself, but before the next one.
    g_timeout_add_full(-100, 0, resume, g_object_ref(ctx), g_object_unref);
}

/// Whether old letters in the editor are still to be deleted with keys, or the
/// text behind them has not gone out.
pub(super) unsafe fn erasing(s: &State) -> bool {
    s.erasing.get() > 0
        || s.pending.borrow().as_ref().is_some_and(|p| {
            p.erasing.is_some() || p.start < p.end && p.batch.is_none() && p.field.code_editor()
        })
}

/// Other keys may not overtake such an edit.
pub(super) unsafe fn behind_erasing(s: &State, sym: u32, flags: u32) -> bool {
    !(0xffe1..=0xffee).contains(&sym)
        && !matches!(Key::from_sym(sym, flags), Key::Char(_) | Key::Backspace)
        && erasing(s)
}

impl Pending {
    // A page can take a commit and clear its field in the same input
    // event, e.g. a typing test that scores each word on Space. That
    // commit is never acknowledged, and waiting for it held every later
    // key for QUEUED_LIMIT. Write an unsent append into the empty field
    // instead. Only a commit after existing text proves the clear. From
    // an empty field the renderer may simply not have shown it yet, so
    // alternate_offset keeps the caret after every such commit as well.
    // Returns false when nothing is left to wait for.
    unsafe fn after_clear(&mut self, ctx: Ptr, current: &Field) -> bool {
        let written = self.expected.chars().count() as i32;
        if written == 0
            || self.selecting.is_some()
            || self.start != self.end
            || self.rebase
            || self.replacing_all
            || code_profile()
            || current.target != self.field.target
            || !current.is_empty()
        {
            return true;
        }
        let cleared = self.end > written;
        if self.text.is_empty() {
            if cleared {
                State::track(&state(ctx).splits, self.field.obj);
                state(ctx).input.borrow_mut().clear();
            }
            return !cleared;
        }
        // Without a Space the renderer has most likely not shown the
        // commit yet. Writing after it then needs its acknowledgement.
        if !cleared && !self.expected.ends_with(' ') {
            return true;
        }
        State::track(&state(ctx).splits, self.field.obj);
        // The field now shows only what is still queued, which holds the
        // whole current word. Backspace must not expect the old words.
        let mut input = state(ctx).input.borrow_mut();
        if !input.retain_suffix(&self.text) {
            input.sync_partial(&self.text, false);
        }
        drop(input);
        self.alternate_offset = if cleared {
            0
        } else {
            self.alternate_offset + self.end
        };
        self.start = 0;
        self.end = 0;
        self.write_word(ctx);
        true
    }

    // Without an IM a browser reports every key as its own input event.
    // A field that cleared itself after a Space, like a typing test that
    // scores each word, must not get a Space and the next word in one
    // commit. Return what follows the first such Space, to stay queued.
    // Other fields keep a burst together: a page can move focus on the
    // first word, and the rest must never go to the next field.
    unsafe fn split_word(&mut self, ctx: Ptr) -> Option<String> {
        if state(ctx).splits.get() != self.field.obj {
            return None;
        }
        let at = self.text.find(' ')? + 1;
        (at < self.text.len()).then(|| self.text.split_off(at))
    }

    unsafe fn write_word(&mut self, ctx: Ptr) {
        let rest = self.split_word(ctx);
        self.write(ctx);
        if let Some(rest) = rest {
            self.text = rest;
        }
    }
}

const ECHO_WAIT: Duration = Duration::from_millis(160);

// A commit replaced only a part of `old` and `extra` characters of it are
// left, `before` of them in front of the new text. Return both pieces.
fn leftovers(old: &str, before: i32, extra: i32) -> Option<(&str, &str)> {
    let after = usize::try_from(extra - before).ok()?;
    let at = |n: usize| old.char_indices().map(|(i, _)| i).chain([old.len()]).nth(n);
    let head = at(usize::try_from(before).ok()?)?;
    let tail = at(old.chars().count().checked_sub(after)?)?;
    (head <= tail).then(|| (&old[..head], &old[tail..]))
}

// The commit `expected` ended at `end`. `text` was going to replace what
// follows `start`. Return the edit that covers the commit as well.
fn refold(end: i32, start: i32, expected: &str, text: &str) -> (i32, String) {
    let origin = end - expected.chars().count() as i32;
    let kept = usize::try_from(start - origin).unwrap_or(0);
    let mut all: String = expected.chars().take(kept).collect();
    all.push_str(text);
    (start.min(origin), all)
}

fn waiting_for_echo(caret: i32, deleted_end: i32, elapsed: Duration) -> bool {
    caret == deleted_end && elapsed < ECHO_WAIT
}

// Hold off re-selecting a just-inserted append in a native EditContext
// target for a brief window after the commit, but never past a delete
// ack, an already-selected range, or an append that is already queued.
fn defer_edit_context_selection(
    since: Duration,
    shown: Duration,
    selection: Option<(i32, i32)>,
    from_delete: bool,
    start: i32,
    end: i32,
    text: &str,
) -> bool {
    (since < EDIT_CONTEXT_SELECTION_GAP || shown < EDIT_CONTEXT_SHOWN_GAP)
        && selection.is_none()
        && !from_delete
        && (start < end || text.is_empty())
}

// ATK can still report the deleted character when the next key arrives.
// Track the expected caret and prefix, but forward the physical Backspace
// for native undo. Do not predict how many scalars the browser will remove
// for combining marks, emoji or line boundaries.
pub unsafe fn deleting(ctx: Ptr, s: &State) -> bool {
    let (field, old_end, in_flight) = if let Some(p) = s.pending.take() {
        let queued = p.selecting.is_some() || !p.text.is_empty() || p.start != p.end;
        if queued && !p.lone_letter() || p.unproven() {
            *s.pending.borrow_mut() = Some(p);
            return false;
        }
        // The text being deleted may not be on the screen yet. Until it
        // is, the field looks as if the deletion had already happened.
        let unseen = p.in_flight
            || !p.expected.is_empty() && !check(p.field.obj).is_some_and(|f| p.confirmed(&f));
        let space = p.expected == " " && p.field.code_editor();
        (p.field, p.end, unseen || space)
    } else {
        let Some(f) = focused(s) else { return false };
        if f.selected || f.caret < 1 || f.code_terminal() {
            return false;
        }
        f.sync(s, None);
        let end = f.caret;
        (f, end, false)
    };
    let expected = {
        let mut session = s.input.borrow_mut();
        if old_end < 1
            || !matches!(
                session.prefix().chars().next_back(),
                Some(' '..='~' | '\u{a0}' | 'À'..='ư' | 'Ạ'..='ỹ')
            )
        {
            return false;
        }
        session.press(Key::Backspace);
        let left = session.prefix();
        let start = left.char_indices().rev().nth(7).map_or(0, |(i, _)| i);
        left[start..].to_owned()
    };
    let end = old_end - 1;
    Pending {
        field,
        start: end,
        end,
        alternate_offset: 0,
        selection: None,
        replacing_all: false,
        confirmed_all: false,
        rebase: false,
        next_message: false,
        selecting: None,
        editor_selection: None,
        editor_commit: None,
        focus_gap: Cell::new(None),
        in_flight,
        since: Instant::now(),
        batch: None,
        text: String::new(),
        expected,
        from_delete: true,
        before: None,
        silent: false,
        shown: None,
        replaced: None,
        ranged: None,
        widened: false,
        repairs: 0,
        redo: None,
        resumed: false,
        held: None,
        erasing: None,
    }
    .schedule(ctx, s);
    true
}

pub unsafe fn extend(ctx: Ptr, s: &State, key: Key, save: bool) -> bool {
    let Some(mut p) = s.pending.take() else {
        return false;
    };
    // With an earlier deletion still queued this one has to join it.
    let undo = s.input.borrow().undoable();
    if key == Key::Backspace && !undo && !p.queued() && !p.unproven() {
        return false;
    }
    // The timer also checks this before writing. A word separator or
    // Enter can arrive first, after a mouse click moved the caret.
    if s.cached.get() != p.field.obj && (p.batch.is_some() || p.field.code_editor()) {
        s.input.borrow_mut().clear();
        return false;
    }
    let mut waiting = false;
    if p.batch.is_some() {
        match check(p.field.obj) {
            Some(current) if p.accepts_batch(&current) => {}
            None if p.wait_for_editor(s) => waiting = true,
            _ => {
                s.input.borrow_mut().clear();
                return false;
            }
        }
    }
    if matches!(key, Key::Char(_) | Key::Backspace | Key::Break) {
        let edit = s.input.borrow_mut().press(key);
        let mut n = edit.remove + usize::from(key == Key::Backspace && edit.forward);
        while n > 0 && p.text.pop().is_some() {
            n -= 1;
        }
        p.start = (p.start - n as i32).max(0);
        p.text.push_str(&edit.text);
        if let Key::Char(c) = key {
            if edit.forward {
                p.text.push(c);
            }
        }
    }
    // Do not emit a commit inside Ctrl+A. Chromium would consume the
    // shortcut and append the replacement to the previous word.
    if key == Key::Select && s.select_all_until.get().is_some() && p.batch.is_some() {
        *s.pending.borrow_mut() = Some(p);
        return false;
    }
    if matches!(key, Key::Char(_) | Key::Backspace) {
        if p.batch.is_some() {
            p.batch = Some(Instant::now());
            // Keep a fast Space + Backspace in the same edit. Committing
            // on Space lets a native deletion race the first word, and can
            // expose an intermediate caret between words in the omnibox.
            if (matches!(key, Key::Char(c) if !c.is_ascii_alphabetic() && c != ' ')
                || p.since.elapsed() >= p.batch_timing().1)
                && !waiting
                && p.start == p.end
                && !p.text.is_empty()
            {
                p.write_word(ctx);
            }
        }
        *s.pending.borrow_mut() = Some(p);
        return true;
    }
    // The application will dispatch Enter or Tab immediately after
    // this callback. A pending append can be committed directly in the
    // same event, before GLib gets a chance to process a later Enter.
    // Ctrl+S can reach Monaco while it is still selecting the suffix.
    // Flush that edit before forwarding Save, without ending the word.
    let boundary = key == Key::Break || (save && p.field.code_editor());
    if save && waiting {
        *s.pending.borrow_mut() = Some(p);
        return false;
    }
    if (boundary || p.batch.is_some()) && p.selecting.is_none() && p.start == p.end {
        // The editor may have put the last replacement in the wrong place,
        // and only its answer tells. Saving must not end that check.
        let unproven = save && s.cached.get() == p.field.obj && p.unproven();
        if unproven {
            p.append(ctx);
            p.schedule(ctx, s);
            return false;
        }
        if !p.text.is_empty() && s.cached.get() == p.field.obj {
            if check(p.field.obj).is_some() {
                p.write(ctx);
            } else if save && p.wait_for_editor(s) {
                // Monaco's auto-save can drop FOCUSED for a few frames.
                // Keep the unwritten suffix for the timer instead of
                // discarding it here; wait_for_editor still requires the
                // same cached object before any later commit.
                p.schedule(ctx, s);
                return false;
            }
        }
        return false;
    }
    // A boundary key can move focus before the next timer tick. Process
    // the renderer's reply in this dispatch, only while the original
    // editable object remains active. Never commit on an unconfirmed
    // selection. Normal character input remains fully asynchronous.
    if boundary {
        extern "C" {
            fn g_main_context_iteration(context: Ptr, may_block: i32) -> i32;
        }
        p.batch = None;
        let deadline = Instant::now() + BOUNDARY_LIMIT;
        while p.queued() {
            if s.cached.get() != p.field.obj
                || !ENABLED.load(Relaxed)
                || sensitive(ctx, s.widget.get())
            {
                break;
            }
            let Some(mut current) = check(p.field.obj) else {
                if save && p.wait_for_editor(s) {
                    p.schedule(ctx, s);
                }
                return false;
            };
            p.notice(&mut current);
            if !p.advance(ctx, &current) || !p.queued() {
                break;
            }
            if Instant::now() >= deadline {
                // Saving leaves the insertion point in place. If the
                // renderer is still blocked, keep the normal timer alive
                // to finish the edit, but never synthesize another Save.
                if save {
                    p.schedule(ctx, s);
                }
                return false;
            }
            if g_main_context_iteration(nil(), 0) == 0 {
                let pause = if deadline.saturating_duration_since(Instant::now())
                    < BOUNDARY_LIMIT - Duration::from_millis(20)
                {
                    1000
                } else {
                    200
                };
                std::thread::sleep(Duration::from_micros(pause));
            }
        }
        if save && !p.queued() && s.cached.get() == p.field.obj && p.unproven() {
            p.schedule(ctx, s);
        }
        return false;
    }
    if !p.text.is_empty() || p.selecting.is_some() {
        *s.pending.borrow_mut() = Some(p);
    }
    false
}

pub(super) unsafe fn schedule(ctx: Ptr, s: &State, delay: u32) {
    if s.timer_ms.get() == 0 {
        s.timer_ms.set(delay);
        s.ticked.set(Some(Instant::now()));
        g_timeout_add_full(0, delay, tick, g_object_ref(ctx), g_object_unref);
    }
}

unsafe extern "C" fn tick(ctx: Ptr) -> i32 {
    let s = state(ctx);
    s.suspended.set(None);
    if s.busy.get() {
        return 1;
    }
    let previous_ms = s.timer_ms.replace(0);
    let gap = s.ticked.replace(None).map(|t| t.elapsed());
    let Some(mut p) = s.pending.take() else {
        s.startup.tick(ctx, s);
        return 0;
    };
    if !ENABLED.load(Relaxed) || sensitive(ctx, s.widget.get()) {
        return 0;
    }
    if s.cached.get() != p.field.obj && (p.batch.is_some() || p.field.code_editor()) {
        s.input.borrow_mut().clear();
        return 0;
    }
    if let Some(gap) = gap {
        p.thaw(held_up(gap, Duration::from_millis(previous_ms.into())));
    }
    let age = p.held.map_or(Duration::ZERO, |t| t.elapsed());
    if p.queued() && settling(s.swallowed.get().map(|t| t.elapsed()), age) {
        p.held.get_or_insert_with(Instant::now);
        *s.pending.borrow_mut() = Some(p);
        schedule(ctx, s, SETTLE.as_millis() as u32);
        return 0;
    }
    p.held = None;
    if let Some(mut current) = check(p.field.obj) {
        p.notice(&mut current);
        if !p.advance(ctx, &current) {
            return 0;
        }
        if let Some(interval) = p.next_interval() {
            *s.pending.borrow_mut() = Some(p);
            s.timer_ms.set(interval);
            s.ticked.set(Some(Instant::now()));
            if interval == previous_ms {
                return 1;
            }
            // Pin the context for the new source before dropping this one.
            g_timeout_add_full(0, interval, tick, g_object_ref(ctx), g_object_unref);
            return 0;
        }
        // If a page rewrites the committed prefix, preserve later input
        // without deleting anything at an unconfirmed cursor.
        if !p.text.is_empty()
            && !current.selected
            && !p.field.selected
            && s.cached.get() == p.field.obj
        {
            p.write(ctx);
        }
    } else if p.wait_for_editor(s) {
        *s.pending.borrow_mut() = Some(p);
        schedule(ctx, s, 12);
        return 0;
    }
    s.input.borrow_mut().clear();
    0
}

// GLib may dispatch the next key while the browser is acknowledging the
// previous word. Wait until Enter or Save has returned to the client before
// committing these printable keys. Never replay into a different field.
pub unsafe fn resume_after_boundary(ctx: Ptr) {
    unsafe extern "C" fn resume(ctx: Ptr) -> i32 {
        let s = state(ctx);
        if s.busy.get() {
            return 1;
        }
        s.busy.set(true);
        drain_chars(ctx, s);
        s.busy.set(false);
        0
    }
    g_timeout_add_full(0, 1, resume, g_object_ref(ctx), g_object_unref);
}

// The same for letters that wait for the field to show what is before them.
pub unsafe fn resume_when_shown(ctx: Ptr) {
    unsafe extern "C" fn resume(ctx: Ptr) -> i32 {
        let s = state(ctx);
        if s.busy.get() {
            return 1;
        }
        if s.deferred.borrow().is_empty() {
            return 0;
        }
        s.busy.set(true);
        let wait = s.startup.unseen(s);
        if !wait {
            drain_chars(ctx, s);
        }
        s.busy.set(false);
        i32::from(wait)
    }
    g_timeout_add_full(0, 4, resume, g_object_ref(ctx), g_object_unref);
}

#[repr(C)]
struct Attribute {
    name: Str,
    value: Str,
}
#[repr(C)]
struct List {
    data: *const Attribute,
    next: *const List,
}
impl Field {
    pub(super) unsafe fn code_editor(&self) -> bool {
        code_profile()
            && (Self::has_class(self.obj, "inputarea")
                || Self::has_class(self.obj, "native-edit-context"))
    }

    /// An editor that takes keys but never tells what it holds. Without its
    /// screen reader mode the one of VS Code is empty for everybody else, and
    /// says so in its name.
    pub(super) unsafe fn mute(&self) -> bool {
        if !self.code_editor() {
            return false;
        }
        let Some(name) = symbol!("atk_object_get_name", unsafe extern "C" fn(Ptr) -> Str) else {
            return false;
        };
        let name = name(self.obj);
        !name.is_null() && says_mute(&CStr::from_ptr(name).to_string_lossy())
    }

    pub(super) unsafe fn has_class_native_edit_context(&self) -> bool {
        code_profile() && Self::has_class(self.obj, "native-edit-context")
    }

    pub unsafe fn code_terminal(&self) -> bool {
        // The editor and find box are ordinary text fields.
        code_profile() && Self::has_class(self.obj, "xterm-helper-textarea")
    }
    unsafe fn has_class(obj: Ptr, class: &str) -> bool {
        Self::attribute(obj, "class", |classes| {
            classes.split_ascii_whitespace().any(|c| c == class)
        })
    }
    unsafe fn attribute(obj: Ptr, name: &str, test: impl FnOnce(&str) -> bool) -> bool {
        let (Some(attrs), Some(free)) = (
            symbol!(
                "atk_object_get_attributes",
                unsafe extern "C" fn(Ptr) -> *const List
            ),
            symbol!("atk_attribute_set_free", unsafe extern "C" fn(*const List)),
        ) else {
            return false;
        };
        let list = attrs(obj);
        let mut cur = list;
        let mut matched = false;
        while let Some(node) = cur.as_ref() {
            if let Some(attr) = node.data.as_ref() {
                if !attr.name.is_null()
                    && !attr.value.is_null()
                    && CStr::from_ptr(attr.name).to_bytes() == name.as_bytes()
                {
                    matched = test(&CStr::from_ptr(attr.value).to_string_lossy());
                    break;
                }
            }
            cur = node.next;
        }
        if !list.is_null() {
            free(list);
        }
        matched
    }
}

/// Chromium moves the focus some milliseconds after Tab, and only then says
/// so. A letter typed in between was handled in the old field, as part of a
/// word there: a password could end up in plain sight. The page itself takes
/// Tab and the letters in their order, so they are passed on as they are.
/// Once the next field shows them, they become the word they stand for.
pub(super) struct Crossing {
    since: Instant,
    /// The old field, only to compare.
    from: Ptr,
    /// The context lost the focus and did not get it back.
    left: bool,
    /// Letters that came before Tab could go out. They follow it at once.
    early: String,
    /// What was passed on since Tab.
    keys: String,
    /// When the next field was found. Later letters wait in `State::deferred`.
    found: Option<Instant>,
}
/// Longer than any page takes that is not frozen.
const CROSSING_LIMIT: Duration = Duration::from_millis(300);

impl Crossing {
    /// Some if the focus is where it will be, with the field if NBoard may
    /// write there.
    unsafe fn landed(&self, s: &State) -> Option<Option<Field>> {
        if self.left {
            // A password, or something that takes no text.
            return Some(None);
        }
        let field = focused(s);
        let tab = |f: &Field| {
            let start = f.caret - self.keys.chars().count() as i32;
            start > 0 && f.read(start - 1, start, |c| c == "\t") == Some(true)
        };
        if field.as_ref().is_some_and(|f| f.obj != self.from || tab(f)) {
            return Some(field);
        }
        (self.since.elapsed() >= CROSSING_LIMIT).then_some(field)
    }
    unsafe fn pass(&mut self, ctx: Ptr, more: Option<char>) {
        self.early.extend(more);
        let text = std::mem::take(&mut self.early);
        self.keys.push_str(&text);
        if let Ok(text) = CString::new(text) {
            if !text.as_bytes().is_empty() {
                g_signal_emit_by_name(ctx, cstr!("commit"), text.as_ptr());
            }
        }
    }
}

/// The context got or lost the focus. Returns whether letters are waiting.
pub(super) fn crossed(s: &State, entered: bool) -> bool {
    let mut crossing = s.crossing.borrow_mut();
    if let Some(c) = crossing.as_mut() {
        c.left = !entered;
    }
    crossing.is_some()
}

/// Tab has just been passed on.
pub(super) unsafe fn set_out(ctx: Ptr, s: &State) {
    unsafe extern "C" fn look(ctx: Ptr) -> i32 {
        let s = state(ctx);
        if s.busy.replace(true) {
            return 1;
        }
        let done = advance_crossing(ctx, s);
        s.busy.set(false);
        i32::from(!done)
    }
    let waiting = s.crossing.replace(Some(Crossing {
        since: Instant::now(),
        from: s.cached.get(),
        left: false,
        early: s.deferred.take(),
        keys: String::new(),
        found: None,
    }));
    if waiting.is_none() {
        // Before the next event, so before the browser hears of the focus.
        g_timeout_add_full(-100, 0, first, g_object_ref(ctx), g_object_unref);
    }
    unsafe extern "C" fn first(ctx: Ptr) -> i32 {
        let s = state(ctx);
        let c = s.crossing.take();
        if let Some(mut c) = c {
            c.pass(ctx, None);
            s.crossing.replace(Some(c));
            g_timeout_add_full(0, 2, look, g_object_ref(ctx), g_object_unref);
        }
        0
    }
}

/// Returns whether the focus has arrived and the letters are taken care of.
unsafe fn advance_crossing(ctx: Ptr, s: &State) -> bool {
    let Some(mut c) = s.crossing.take() else {
        return true;
    };
    let Some(field) = c.landed(s) else {
        s.crossing.replace(Some(c));
        return false;
    };
    let Some(field) = field.filter(|_| !sensitive(ctx, nil()) && ENABLED.load(Relaxed)) else {
        // As they were typed if it may be for a password.
        if let Ok(text) = CString::new(s.deferred.take()) {
            if !text.as_bytes().is_empty() {
                g_signal_emit_by_name(ctx, cstr!("commit"), text.as_ptr());
            }
        }
        return true;
    };
    let found = *c.found.get_or_insert_with(Instant::now);
    if !c.keys.is_empty() && !field.shows(&c.keys) && found.elapsed() < CROSSING_LIMIT {
        s.crossing.replace(Some(c));
        return false;
    }
    if !c.keys.is_empty() && field.shows(&c.keys) && !field.code_terminal() {
        field.retype(ctx, s, &c.keys);
    }
    drain_chars(ctx, s);
    true
}

/// A key while the focus is on its way. Returns whether it is taken care of.
pub(super) unsafe fn cross(ctx: Ptr, s: &State, sym: u32, flags: u32) -> bool {
    if (0xffe1..=0xffee).contains(&sym) || advance_crossing(ctx, s) {
        return false;
    }
    let Some(mut c) = s.crossing.take() else {
        return false;
    };
    let taken = match Key::from_sym(sym, flags) {
        Key::Char(key) if c.found.is_some() => {
            s.deferred.borrow_mut().push(key);
            true
        }
        Key::Char(key) => {
            c.pass(ctx, Some(key));
            true
        }
        Key::Backspace if s.deferred.borrow_mut().pop().is_some() => true,
        Key::Backspace if c.found.is_none() => {
            c.pass(ctx, None);
            c.keys.pop();
            s.crossing.replace(Some(c));
            // Not a letter of the old field.
            return false;
        }
        _ => {
            c.pass(ctx, None);
            return false;
        }
    };
    s.crossing.replace(Some(c));
    taken
}

impl Field {
    /// These keys stand before the caret as they were typed. Write what they
    /// would have written here.
    unsafe fn retype(self, ctx: Ptr, s: &State, keys: &str) {
        let mut raw = String::new();
        let start = (self.caret - 64).max(0);
        self.read(start, self.caret, |text| text.clone_into(&mut raw));
        let Some(before) = raw.strip_suffix(keys) else {
            return;
        };
        let mut input = nboard::Session::default();
        input.sync(before, "", false);
        for c in keys.chars() {
            input.press(Key::Char(c));
        }
        let text = input.prefix();
        let same = |(a, b): &(char, char)| a == b;
        let kept = raw.chars().zip(text.chars()).take_while(same).count();
        let (old, new) = (
            raw.chars().count() - kept,
            text.chars().skip(kept).collect(),
        );
        s.input.replace(input);
        if old > 0 {
            self.submit(ctx, s, old as i32, 0, new, false);
        }
    }
}

pub unsafe fn drain_chars(ctx: Ptr, s: &State) {
    let chars = s.deferred.take();
    let field = s.cached.get();
    if chars.is_empty()
        || field.is_null()
        || check(field).is_none()
        || !s.widget.get().is_null()
        || sensitive(ctx, nil())
        || !ENABLED.load(Relaxed)
    {
        return;
    }

    for ch in chars.chars() {
        if s.cached.get() != field || !process(ctx, nil(), s, ch as u32, 0, &mut false) {
            break;
        }
    }
}

/// True for VS Code and its common rebrands/variants, recognized from the
/// running executable's own name so the direct ATK path applies to a plain
/// `code`, `code-oss`, `code-insiders` or `codium` launch with no dedicated
/// profile. NBOARD_CODE_PROFILE, if set, still forces this on for any exe.
pub fn code_profile() -> bool {
    static PROFILE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PROFILE.get_or_init(|| {
        std::env::var_os("NBOARD_CODE_PROFILE").is_some()
            || std::env::current_exe().is_ok_and(|p| {
                p.file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(is_code_executable)
            })
    })
}

// While IntelliSense is open, Monaco points aria-activedescendant at the
// selected suggestion. Chromium then marks that row FOCUSED instead of the
// editor, which still receives every key. The editor announces this state
// as autocomplete=list and returns to autocomplete=both when the list
// closes, including on blur. Treat only that editor as still focused.
unsafe fn suggesting(obj: Ptr) -> bool {
    code_profile()
        && (Field::has_class(obj, "native-edit-context") || Field::has_class(obj, "inputarea"))
        && Field::attribute(obj, "autocomplete", |value| value == "list")
}

// Every translation keeps the shortcut that turns the mode on. With the mode
// on, the name is that of the file.
fn says_mute(name: &str) -> bool {
    name.starts_with("The editor is not accessible at this time.")
        || name.contains(" Shift+Alt+F") && !name.contains('/')
}

fn is_code_executable(name: &str) -> bool {
    matches!(name, "code" | "code-oss" | "code-insiders" | "codium")
}

#[path = "terminal.rs"]
mod terminal;
pub(super) use terminal::{code_terminal, Terminal, SUGGESTION};

// A combo box with aria-activedescendant exposes focus on the selected
// suggestion while its entry still receives the keystrokes: VS Code's
// Quick Pick, search boxes and mention pickers. Check the entry's own
// aria-controls relationship and require a focused descendant of that
// exact list on every edit.
#[repr(C)]
struct Targets {
    data: *const Ptr,
    len: u32,
}

unsafe fn controls_focused_option(entry: Ptr) -> bool {
    let (Some(relations), Some(by_type), Some(targets), Some(parent)) = (
        symbol!(
            "atk_object_ref_relation_set",
            unsafe extern "C" fn(Ptr) -> Ptr
        ),
        symbol!(
            "atk_relation_set_get_relation_by_type",
            unsafe extern "C" fn(Ptr, i32) -> Ptr
        ),
        symbol!(
            "atk_relation_get_target",
            unsafe extern "C" fn(Ptr) -> *const Targets
        ),
        symbol!("atk_object_get_parent", unsafe extern "C" fn(Ptr) -> Ptr),
    ) else {
        return false;
    };
    let set = relations(entry);
    if set.is_null() {
        return false;
    }
    let relation = by_type(set, 2); // ATK_RELATION_CONTROLLER_FOR
    let mut found = false;
    if !relation.is_null() {
        if let Some(array) = targets(relation).as_ref() {
            for i in 0..array.len.min(4) as usize {
                if array.data.is_null() {
                    break;
                }
                let list = *array.data.add(i);
                if list.is_null() {
                    continue;
                }
                let container = parent(list);
                let quick_pick = code_profile();
                if quick_pick
                    && (array.len != 1
                        || container.is_null()
                        || !Field::has_class(container, "quick-input-list"))
                {
                    continue;
                }
                found = focused_option(list, 4, &mut 128, quick_pick);
                if found {
                    break;
                }
            }
        }
    }
    g_object_unref(set);
    found
}

unsafe fn focused_option(obj: Ptr, depth: u8, remaining: &mut i32, quick_pick: bool) -> bool {
    let (Some(count), Some(child)) = (
        symbol!(
            "atk_object_get_n_accessible_children",
            unsafe extern "C" fn(Ptr) -> i32
        ),
        symbol!(
            "atk_object_ref_accessible_child",
            unsafe extern "C" fn(Ptr, i32) -> Ptr
        ),
    ) else {
        return false;
    };
    if matches!(object_states(obj), Some((true, false))) {
        return !quick_pick || Field::has_class(obj, "monaco-list-row");
    }
    if depth == 0 {
        return false;
    }
    for i in 0..count(obj) {
        if *remaining <= 0 {
            break;
        }
        *remaining -= 1;
        let node = child(obj, i);
        if !node.is_null() {
            let found = focused_option(node, depth - 1, remaining, quick_pick);
            g_object_unref(node);
            if found {
                return true;
            }
        }
    }
    false
}
#[cfg(test)]
mod tests {
    use super::{
        defer_edit_context_selection, held_up, is_code_executable, leftovers, refold, settling,
        uppercased, waiting_for_echo, Duration, ACK_LIMIT, ECHO_WAIT, EDITOR_PAIR_GAP,
        EDIT_CONTEXT_SELECTION_GAP, EDIT_CONTEXT_SHOWN_GAP, QUEUED_LIMIT, SETTLE, SETTLE_LIMIT,
        SILENT_LIMIT,
    };

    #[test]
    fn a_misplaced_replacement_is_written_again_with_later_keys() {
        // "chu" + w became "chuư"; then x and Space arrived.
        assert_eq!(refold(3, 3, "ư", ""), (2, "ư".into()));
        assert_eq!(refold(3, 2, "ư", "ữ "), (2, "ữ ".into()));
        assert_eq!(refold(6, 6, "ữ mô", "t"), (2, "ữ môt".into()));
        // Backspaces reached text before the commit.
        assert_eq!(refold(3, 1, "ư", "x"), (1, "x".into()));
    }

    #[test]
    fn leftovers_of_a_misplaced_commit_are_found_on_both_sides() {
        assert_eq!(leftovers("êt", 2, 2), Some(("êt", "")));
        assert_eq!(leftovers("eệt mu", 0, 5), Some(("", "ệt mu")));
        assert_eq!(leftovers("ệt mệt m", 4, 8), Some(("ệt m", "ệt m")));
        assert_eq!(leftovers("ti", 1, 1), Some(("t", "")));
        assert_eq!(leftovers("ti", 3, 2), None);
        assert_eq!(leftovers("ti", -1, 1), None);
        assert_eq!(leftovers("ti", 0, 3), None);
    }

    #[test]
    fn a_commit_never_follows_a_swallowed_key_at_once() {
        let ms = Duration::from_millis;
        assert!(settling(Some(ms(0)), ms(0)));
        assert!(!settling(Some(SETTLE), ms(0)));
        assert!(!settling(None, ms(0)));
        // Keys arriving without a pause cannot hold the text back forever.
        assert!(!settling(Some(ms(0)), SETTLE_LIMIT));
    }

    #[test]
    fn a_frozen_process_does_not_use_up_the_reply_time() {
        let ms = Duration::from_millis;
        assert_eq!(held_up(ms(20), ms(20)), ms(0));
        assert_eq!(held_up(ms(70), ms(20)), ms(0));
        assert_eq!(held_up(ms(720), ms(20)), ms(640));
    }

    #[test]
    fn defers_a_fresh_native_edit_context_append_only_briefly() {
        assert!(defer_edit_context_selection(
            Duration::from_millis(0),
            EDIT_CONTEXT_SHOWN_GAP,
            None,
            false,
            0,
            1,
            "",
        ));
        assert!(defer_edit_context_selection(
            Duration::from_millis(57),
            EDIT_CONTEXT_SHOWN_GAP,
            None,
            false,
            0,
            1,
            "",
        ));
        assert!(!defer_edit_context_selection(
            Duration::from_millis(58),
            EDIT_CONTEXT_SHOWN_GAP,
            None,
            false,
            0,
            1,
            "",
        ));
        assert_eq!(EDIT_CONTEXT_SELECTION_GAP, Duration::from_millis(58));
        // A stalled renderer showed the text just now, long after the commit.
        for (shown, wait) in [(0, true), (41, true), (42, false)] {
            assert_eq!(
                defer_edit_context_selection(
                    Duration::from_millis(700),
                    Duration::from_millis(shown),
                    None,
                    false,
                    0,
                    1,
                    "",
                ),
                wait
            );
        }
    }

    #[test]
    fn appends_can_proceed_while_replacements_wait() {
        let defer = |start, text| {
            let zero = Duration::ZERO;
            defer_edit_context_selection(zero, zero, None, false, start, 1, text)
        };
        assert!(!defer(1, "x"));
        assert!(defer(1, ""));
        assert!(defer(0, "ấ"));
    }

    #[test]
    fn never_defers_after_a_delete_or_with_an_existing_selection() {
        assert!(!defer_edit_context_selection(
            Duration::from_millis(0),
            EDIT_CONTEXT_SHOWN_GAP,
            None,
            true,
            0,
            1,
            "",
        ));
        assert!(!defer_edit_context_selection(
            Duration::from_millis(0),
            EDIT_CONTEXT_SHOWN_GAP,
            Some((0, 1)),
            false,
            0,
            1,
            "",
        ));
    }

    #[test]
    fn a_silent_renderer_gets_more_time_than_a_changed_field() {
        // The first d/u pair gap must stay well under one typical key
        // interval, while a word outlives a renderer stalled for a second.
        assert!(EDITOR_PAIR_GAP < Duration::from_millis(40));
        assert!(ACK_LIMIT < SILENT_LIMIT && SILENT_LIMIT < QUEUED_LIMIT);
        assert!(SILENT_LIMIT > Duration::from_secs(1));
    }

    #[test]
    fn recognizes_vs_code_and_its_variants_by_executable_name_only() {
        for name in ["code", "code-oss", "code-insiders", "codium"] {
            assert!(is_code_executable(name), "{name}");
        }
        for name in ["Code", "code.exe", "vscode", "xed", ""] {
            assert!(!is_code_executable(name), "{name}");
        }
    }

    #[test]
    fn editor_space_and_backspace_can_have_the_same_caret() {
        // dầu -> dầu<space> -> dầu. A coalesced update must not hang.
        assert!(waiting_for_echo(3, 3, Duration::from_millis(10)));
        assert!(!waiting_for_echo(4, 3, Duration::from_millis(30)));
        assert!(!waiting_for_echo(3, 3, ECHO_WAIT));
        assert!(!waiting_for_echo(1, 3, Duration::from_millis(10)));
    }

    #[test]
    fn accept_only_the_same_uppercase_prefix() {
        assert!(uppercased("ưin", "ƯIN"));
        assert!(uppercased("🙂 windows trường", "🙂 WINDOWS TRƯỜNG"));
        assert!(uppercased("đầu tiếng", "ĐẦU\u{a0}TIẾNG"));
        assert!(!uppercased("tiếng", "TIÊNG"));
        assert!(!uppercased("a", "Ab"));
        assert!(!uppercased("ab", "A"));
        assert!(!uppercased("ß", "SS"));
        assert!(!uppercased("ß", "S"));
    }
}
