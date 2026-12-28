//! X11 XIM v1 frames for local clients with the same byte order. We advertise
//! only direct input styles. No nested preedit or status callbacks are needed.
use super::probe::{Probe, Stage};
use super::Display;
use nboard::{Edit, Key, Session};
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

// A client that never answers one of our synchronous frames would hold
// every later key of that client. Give up on the reply at its next request.
const REPLY_LIMIT: Duration = Duration::from_millis(750);

fn word(data: &[u8], at: usize) -> u16 {
    data.get(at..at + 2)
        .map_or(0, |v| u16::from_ne_bytes([v[0], v[1]]))
}
fn word_at(data: &[u8], at: usize) -> u32 {
    word(data, at).into()
}
fn pad(buf: &mut Vec<u8>) {
    buf.resize((buf.len() + 3) & !3, 0);
}
fn words(data: &[u16]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(data.len() * 2);
    for value in data {
        bytes.extend_from_slice(&value.to_ne_bytes());
    }
    bytes
}
fn frame(op: u8, body: impl AsRef<[u8]>) -> Vec<u8> {
    let body = body.as_ref();
    let len = (body.len() + 3) & !3;
    let mut result = Vec::with_capacity(4 + len);
    result.extend_from_slice(&[op, 0]);
    result.extend_from_slice(&((len / 4) as u16).to_ne_bytes());
    result.extend_from_slice(body);
    result.resize(4 + len, 0);
    result
}
fn descriptors(list: &[(u16, u16, &str)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (id, t, name) in list {
        out.extend(words(&[*id, *t, name.len() as u16]));
        out.extend_from_slice(name.as_bytes());
        pad(&mut out);
    }
    out
}
fn open() -> Vec<u8> {
    let im = descriptors(&[(1, 10, "queryInputStyle")]);
    let ic = descriptors(&[
        (2, 3, "inputStyle"),
        (3, 5, "clientWindow"),
        (4, 5, "focusWindow"),
        (5, 3, "filterEvents"),
        (6, 0, "separatorofNestedList"),
    ]);
    let mut body = words(&[1, im.len() as u16]);
    body.extend(im);
    body.extend(words(&[ic.len() as u16, 0]));
    body.extend(ic);
    body
}
// COMPOUND_TEXT keeps a character outside the ISO 8859 sets, such as
// "ế", in a UTF-8 segment (ESC % G ... ESC % @). Zed's decoder drops
// whatever follows that segment, e.g. "ng" in "ếng". Xlib returns several
// commits in reverse order, so the text must stay in one commit. Put all
// of it in a single UTF-8 segment at the end instead.
fn compound(text: &str, encode: impl Fn(&str) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    const UTF8: &[u8] = b"\x1b%G";
    let whole = encode(text)?;
    if !whole.windows(UTF8.len()).any(|w| w == UTF8) {
        return Some(whole);
    }
    let mut out = UTF8.to_vec();
    out.extend_from_slice(text.as_bytes());
    out.extend_from_slice(b"\x1b%@");
    Some(out)
}

#[derive(Default)]
struct Context {
    session: Session,
    attrs: [u32; 7],
    key_window: usize,
    disabled: bool,
    app: Option<String>,
    // The caret moved to text we have not seen.
    lost: bool,
}
impl Context {
    fn identify(&mut self, d: &Display) {
        if self.app.is_some() {
            return;
        }
        let window = self.attrs[3].max(self.attrs[4]) as usize;
        let app = d.program(self.key_window).or_else(|| d.program(window));
        let app = app.unwrap_or_default();
        self.session.set_app(&app);
        self.disabled = !nboard::settings::starts_vietnamese(&app);
        self.app = Some(app);
    }
    fn forget(&mut self) {
        self.session.clear();
        self.lost = true;
    }
    fn set(&mut self, d: &Display, mut values: &[u8]) {
        while values.len() >= 4 {
            let id = word(values, 0) as usize;
            let size = word(values, 2) as usize;
            if size == 4 && (2..=4).contains(&id) && values.len() >= 8 {
                let value = u32::from_ne_bytes(values[4..8].try_into().unwrap());
                if id != 2 && self.attrs[id] != value {
                    self.forget();
                    d.watch_input(value as usize);
                    d.serves(value as usize);
                }
                self.attrs[id] = value;
            }
            let Some(rest) = values.get(4 + ((size + 3) & !3)..) else {
                break;
            };
            values = rest;
        }
        self.attrs[5] = 1;
    }
    fn get(&self, ic: u16, ids: &[u8]) -> Vec<u8> {
        let mut result = Vec::new();
        for pair in ids.chunks_exact(2) {
            let id = word(pair, 0);
            if (2..=5).contains(&id) {
                result.extend(words(&[id, 4]));
                result.extend(self.attrs[id as usize].to_ne_bytes());
            }
        }
        let mut body = words(&[1, ic, result.len() as u16, 0]);
        body.extend(result);
        body
    }
}

#[derive(Default)]
pub struct Client {
    pub window: usize,
    next: u16,
    contexts: HashMap<u16, Context>,
    output: VecDeque<Vec<u8>>,
    waiting: Option<u16>,
    since: Option<Instant>,
    pub incoming: Vec<u8>,
    pub property: usize,
    // The application selected text since the last click or caret key.
    selected: bool,
    probe: Option<Probe>,
    held: VecDeque<(u16, Vec<u8>)>,
}
impl Client {
    pub fn new(window: usize) -> Self {
        Self {
            window,
            ..Self::default()
        }
    }
    pub fn clicked(&mut self, window: usize) {
        for c in self.contexts.values_mut() {
            if c.key_window == window || c.attrs[3..=4].contains(&(window as u32)) {
                c.forget();
                self.selected = false;
            }
        }
    }
    pub fn probing(&self) -> bool {
        self.probe.is_some()
    }
    /// Some application took the primary selection.
    pub fn selection_changed(&mut self, d: &Display) {
        match &mut self.probe {
            Some(p) if matches!(p.stage, Stage::Sent) => p.selected = true,
            Some(p) if matches!(p.stage, Stage::Answered(_)) => {
                p.selected = true;
                p.stage = Stage::Reading(Instant::now());
                d.read_selection();
            }
            Some(_) => {}
            None => self.selected = true,
        }
    }
    pub fn selection_text(&mut self, d: &Display, text: Option<String>) -> Vec<Vec<u8>> {
        if !matches!(&self.probe, Some(p) if matches!(p.stage, Stage::Reading(_))) {
            return Vec::new();
        }
        self.finish(d, text);
        self.drain(Vec::new())
    }
    /// Give up on an application that did not select or tell anything.
    pub fn tick(&mut self, d: &Display) -> Vec<Vec<u8>> {
        if !self.probe.as_ref().is_some_and(Probe::expired) {
            return Vec::new();
        }
        self.finish(d, None);
        self.drain(Vec::new())
    }
    // The word before the caret is known now, or stays unknown. A selection
    // is replaced by the corrected word or removed before the key goes on.
    fn finish(&mut self, d: &Display, text: Option<String>) {
        let Some(p) = self.probe.take() else { return };
        if matches!(p.stage, Stage::Sent) {
            self.waiting = None;
        }
        let Some(c) = self.contexts.get_mut(&p.ic) else {
            self.held.clear();
            return;
        };
        c.session.clear();
        let word = text.filter(|t| nboard::correction_prefix(t) == t && t.chars().count() <= 16);
        if let Some(word) = &word {
            c.session.sync_partial(word, false);
        }
        let flags = word_at(&p.event, 36);
        let edit = c
            .session
            .press(Key::from_sym(d.symbol(p.event[9], flags), flags));
        let replaced = word
            .filter(|_| p.selected)
            .and_then(|w| p.replace(&w, &edit));
        match replaced.and_then(|t| compound(&t, |t| d.compound(t))) {
            Some(text) => self.commit(p.ic, text),
            None => {
                if p.selected {
                    self.output.push_back(frame(60, p.key(d.right, 0)));
                }
                self.output.push_back(frame(60, p.event));
            }
        }
        while self.probe.is_none() {
            let Some((ic, data)) = self.held.pop_front() else {
                break;
            };
            self.key(d, ic, &data);
        }
    }
    fn commit(&mut self, ic: u16, text: Vec<u8>) {
        // Some clients, e.g. Zed, insert a synchronous commit but never
        // answer it, which stalled every later key. Send the text
        // asynchronously and then XIM_SYNC, which Xlib and other
        // clients answer only after the commit before it.
        let mut commit = words(&[1, ic, 2, text.len() as u16]);
        commit.extend(text);
        self.output.push_back(frame(63, commit));
        self.output.push_back(frame(61, words(&[1, ic])));
    }
    /// Returns false, sending nothing, if the text cannot be encoded.
    fn replace(&mut self, display: &Display, ic: u16, event: &[u8], edit: &Edit) -> bool {
        if edit.remove == 0 && edit.text.is_empty() {
            return true;
        }
        let Some(compound) = compound(&edit.text, |text| display.compound(text)) else {
            if let Some(c) = self.contexts.get_mut(&ic) {
                c.session.clear();
            }
            return false;
        };
        // Each output event waits for the corresponding XIM_SYNC_REPLY,
        // while the main dispatch loop continues to answer IC requests.
        let mut back = event.to_vec();
        back[9] = display.backspace;
        back[36..38].fill(0);
        for _ in 0..edit.remove {
            self.output.push_back(frame(60, &back));
        }
        self.commit(ic, compound);
        true
    }
    fn key(&mut self, display: &Display, ic: u16, data: &[u8]) {
        if data.len() < 40 {
            return;
        }
        if self.probe.is_some() && data[8] & 127 == 2 {
            self.held.push_back((ic, data.to_vec()));
            return;
        }
        let Some(c) = self.contexts.get_mut(&ic) else {
            return;
        };
        let mut event = data[..40].to_vec();
        event[4..6].copy_from_slice(&1u16.to_ne_bytes());
        let window = u32::from_ne_bytes(event[20..24].try_into().unwrap()) as usize;
        if window != c.key_window {
            c.forget();
            c.key_window = window;
            display.watch(window);
        }
        c.identify(display);
        let flags = word(&event, 36) as u32;
        let sym = display.symbol(event[9], flags);
        // Xlib does not recognize a modifier press that we forward back
        // as already filtered. GTK and other Xlib clients send it again,
        // forever, and stop taking input. Every later key still carries
        // the modifier in its state, which is all that text input needs.
        if event[8] & 127 == 2 && (0xffe1..=0xffee).contains(&sym) {
            return;
        }
        if event[8] & 127 != 2 {
            self.output.push_back(frame(60, event));
            return;
        }
        let clicked = display
            .context
            .as_ref()
            .and_then(|channel| channel.prefix(&event));
        if clicked.is_some() {
            // Invalidate the old spelling even while input is disabled
            // and when this very key is the shortcut to re-enable it.
            c.session.clear();
        }
        if nboard::is_toggle(sym, flags) {
            c.disabled = !c.disabled;
            nboard::settings::toggled(c.app.as_deref().unwrap_or(""), !c.disabled);
            let edit = if c.disabled {
                Edit::PASS
            } else {
                c.session.rescue()
            };
            if edit.remove == 0 {
                c.forget();
            } else {
                c.lost = false;
                self.replace(display, ic, &event, &edit);
            }
            return;
        }
        if c.disabled {
            c.session.observe(Key::from_sym(sym, flags));
            self.output.push_back(frame(60, event));
            return;
        }
        if let Some(left) = clicked {
            c.session.sync_partial(&left, false);
        }
        let pressed = Key::from_sym(sym, flags);
        if c.session.vim_command(pressed) {
            self.output.push_back(frame(60, event));
            return;
        }
        match pressed {
            Key::Char(letter) if std::mem::take(&mut c.lost) => {
                if (letter.is_ascii_alphabetic()
                    || letter.is_ascii_digit()
                        && nboard::settings::current().method == nboard::settings::Method::Vni)
                    && !std::mem::take(&mut self.selected)
                    && display.can_probe(window)
                {
                    let probe = Probe::new(ic, event);
                    self.output
                        .push_back(frame(60, probe.key(display.chord, super::probe::CHORD)));
                    self.probe = Some(probe);
                    return;
                }
            }
            Key::Char(_) | Key::Backspace | Key::Delete => {}
            Key::Select => c.lost = false,
            _ => self.selected = false,
        }
        let edit = c.session.press_backspace_client(pressed);
        // Known text keeps working without asking the application.
        if !matches!(
            pressed,
            Key::Char(_) | Key::Backspace | Key::Delete | Key::Select
        ) && c.session.prefix().is_empty()
        {
            c.lost = true;
        }
        if !self.replace(display, ic, &event, &edit) {
            self.output.push_back(frame(60, event));
            return;
        }
        if edit.forward {
            self.output.push_back(frame(60, event));
        }
    }
    pub fn receive(&mut self, d: &Display, packet: &[u8]) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        if packet.len() < 4 {
            return out;
        }
        let len = word(packet, 2) as usize * 4;
        let Some(b) = packet.get(4..4 + len) else {
            return out;
        };
        let ic = word(b, 2);
        let op = packet[0];
        if self.waiting.is_some()
            && self.probe.is_none()
            && self.since.is_some_and(|t| t.elapsed() >= REPLY_LIMIT)
        {
            self.waiting = None;
        }
        let mut reply = |code, body| out.push(frame(code, body));
        match op {
            1 => reply(2, words(&[1, 0])),
            3 => reply(4, vec![]),
            30 => reply(31, open()),
            32 => {
                self.contexts.clear();
                self.output.clear();
                self.waiting = None;
                self.probe = None;
                self.held.clear();
                reply(33, words(&[1, 0]));
            }
            38 => {
                let mut index = 0;
                let mut offset = 4;
                while offset < 4 + ic as usize && offset < b.len() {
                    let n = b[offset] as usize;
                    if b.get(offset + 1..offset + 1 + n) == Some(b"COMPOUND_TEXT") {
                        break;
                    }
                    offset += n + 1;
                    index += 1;
                }
                reply(39, words(&[1, 0, index, 0]));
            }
            40 => reply(41, words(&[1, 0])),
            42 => reply(43, words(&[1, 0])),
            44 => {
                let mut styles = words(&[1, 24, 1, 20, 4, 0]);
                for value in [0x408u32, 0x810, 0x808, 0x410] {
                    styles.extend(value.to_ne_bytes());
                }
                reply(45, styles);
            }
            50 => {
                self.next = self.next.wrapping_add(1).max(1);
                let id = self.next;
                let mut c = Context::default();
                c.set(d, b.get(4..).unwrap_or_default());
                self.contexts.insert(id, c);
                reply(51, words(&[1, id]));
                let mut mask = words(&[1, id]);
                mask.extend(1u32.to_ne_bytes());
                // Ask the client to synchronize incoming presses too. This
                // keeps Xlib from moving past an unprocessed repeat while
                // synthetic backspaces are in flight.
                mask.extend(1u32.to_ne_bytes());
                reply(37, mask);
            }
            52 => {
                self.contexts.remove(&ic);
                self.output.retain(|f| word(f, 6) != ic);
                self.held.retain(|(id, _)| *id != ic);
                if self.probe.as_ref().is_some_and(|p| p.ic == ic) {
                    self.probe = None;
                }
                if self.waiting == Some(ic) {
                    self.waiting = None;
                }
                reply(53, words(&[1, ic]));
            }
            54 => {
                if let Some(c) = self.contexts.get_mut(&ic) {
                    c.set(d, b.get(8..).unwrap_or_default());
                }
                reply(55, words(&[1, ic]));
            }
            56 => {
                let ids = b.get(6..6 + word(b, 4) as usize).unwrap_or_default();
                let value = self
                    .contexts
                    .get(&ic)
                    .map_or_else(|| words(&[1, ic, 0, 0]), |c| c.get(ic, ids));
                reply(57, value);
            }
            58 => {}
            59 => {
                if let Some(c) = self.contexts.get_mut(&ic) {
                    c.forget();
                }
            }
            60 => {
                self.key(d, ic, b);
                if word(b, 4) & 1 != 0 {
                    reply(62, words(&[1, ic]));
                }
            }
            61 => reply(62, words(&[1, ic])),
            62 => {
                if self.waiting == Some(ic) {
                    self.waiting = None;
                    if let Some(p) = &mut self.probe {
                        // Every earlier frame was answered as well.
                        if self.output.is_empty() && matches!(p.stage, Stage::Sent) {
                            p.stage = if p.selected {
                                d.read_selection();
                                Stage::Reading(Instant::now())
                            } else {
                                Stage::Answered(Instant::now())
                            };
                        }
                    }
                }
            }
            64 => {
                if let Some(c) = self.contexts.get_mut(&ic) {
                    c.forget();
                }
                reply(65, words(&[1, ic, 0, 0]));
            }
            _ => {}
        }
        self.drain(out)
    }
    fn drain(&mut self, mut out: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
        while self.waiting.is_none() {
            let Some(msg) = self.output.pop_front() else {
                break;
            };
            // Only an asynchronous commit gets no XIM_SYNC_REPLY.
            if msg[0] != 63 || word(&msg, 8) & 1 != 0 {
                self.waiting = Some(word(&msg, 6));
                self.since = Some(Instant::now());
            }
            out.push(msg);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::{compound, frame, word, words, Client};

    #[test]
    fn frames_are_padded_without_changing_the_key_or_reply_order() {
        for size in 0..=1000 {
            let data = vec![7; size];
            let packet = frame(60, &data);
            assert_eq!(packet[0..2], [60, 0]);
            assert_eq!(word(&packet, 2) as usize * 4 + 4, packet.len());
            assert_eq!(&packet[4..4 + size], data);
            assert!(packet[4 + size..].len() < 4);
            assert!(packet[4 + size..].iter().all(|&b| b == 0));
        }
        let mut client = Client::new(1);
        let reply = frame(62, words(&[1, 7]));
        client.commit(7, b"abc".to_vec());
        client.output.push_back(frame(60, words(&[1, 7])));
        let sent = client.drain(vec![reply]);
        assert_eq!(sent.iter().map(|p| p[0]).collect::<Vec<_>>(), [62, 63, 61]);
        assert_eq!(client.waiting, Some(7));
        assert_eq!(client.output.len(), 1);
    }

    // Like Xlib: Latin-1 bytes, anything else in a UTF-8 segment.
    fn encode(text: &str) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let mut wide = false;
        for c in text.chars() {
            if (c as u32) < 0x100 {
                if wide {
                    out.extend_from_slice(b"\x1b%@");
                    wide = false;
                }
                out.push(c as u8);
            } else {
                if !wide {
                    out.extend_from_slice(b"\x1b%G");
                    wide = true;
                }
                out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
            }
        }
        if wide {
            out.extend_from_slice(b"\x1b%@");
        }
        Some(out)
    }

    #[test]
    fn nothing_follows_the_utf8_segment() {
        assert_eq!(compound("át", encode).unwrap(), b"\xe1t");
        for text in ["ếng", "ệt ", "aội", "ườ", "Ưở,"] {
            let mut want = b"\x1b%G".to_vec();
            want.extend_from_slice(text.as_bytes());
            want.extend_from_slice(b"\x1b%@");
            assert_eq!(compound(text, encode).unwrap(), want, "{text}");
        }
        assert_eq!(compound("x", |_| None), None);
    }
}
