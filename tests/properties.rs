//! What must hold for every input, not for examples. Finite domains, such as
//! all syllables or all characters, are checked completely. The rest is random
//! with fixed seeds, so that a failure comes back the same.
use nboard::charset::{self, Charset};
use nboard::compose::Composer;
use nboard::patience::{Patience, Rhythm};
use nboard::settings::{Method, Settings};
use nboard::{convert_with, correction_prefix, is_syllable, Key, Session};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Random(u64);
impl Random {
    fn next(&mut self) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize
    }
    fn below(&mut self, n: usize) -> usize {
        self.next() % n
    }
    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())]
    }
    fn settings(&mut self) -> Settings {
        let bits = self.next();
        let on = |bit: usize| bits >> bit & 1 == 1;
        Settings {
            method: self.pick(&[Method::Telex, Method::Simple, Method::Vni]),
            modern_tone: on(0),
            english: on(1),
            code: on(2),
            repair: on(3),
            macros: on(4),
            latex: on(5),
            chat: on(6),
            short: on(7),
            typo: on(8),
            guess: on(9),
            rescue: on(10),
            table: [("vn", "Việt Nam"), ("a", ""), ("dc", "được 🙂")]
                .map(|(a, b)| (a.to_owned(), b.to_owned()))
                .into(),
            ..Settings::default()
        }
    }
}

/// Words that reach the lists, repairs and undo as well as single letters.
const PIECES: &[&str] = &[
    "tieengs",
    "vieetj",
    "nhuwg",
    "coongty",
    "dduowjcd",
    "password",
    "test",
    "bus",
    "www",
    "too",
    "xoong",
    "ddieenj",
    "tie61ng",
    "d9ie65n",
    "toi",
    "hoc",
    "phmi",
    "log",
    "ko",
    "vn",
    "dc",
    "a",
    "\\alpha",
    "github.com/",
    "getUserById",
    "HDDQT",
    "maaas",
    "asss",
    " ",
    " ",
    " ",
    ".",
    "🙂",
    "điện",
    "\u{a0}",
    "s",
    "f",
    "w",
    "d",
    "o",
    "A",
    "D",
    "1",
    "6",
];

/// A single line that does what a correct application would do.
#[derive(Default)]
struct Field {
    left: String,
    right: Vec<char>,
    all: bool,
}
impl Field {
    fn press(&mut self, session: &mut Session, key: Key) {
        let edit = session.press(key);
        self.apply(&edit, key);
        self.check(session, key);
    }
    fn apply(&mut self, edit: &nboard::Edit, key: Key) {
        for _ in 0..edit.remove {
            assert!(self.left.pop().is_some(), "deletes past the start: {key:?}");
        }
        if self.all && !edit.text.is_empty() {
            // Text that is written takes the place of the selection.
            self.all = false;
            self.left.clear();
            self.right.clear();
        }
        self.left.push_str(&edit.text);
        if !edit.forward {
            return;
        }
        if std::mem::take(&mut self.all) {
            match key {
                Key::Char(_) | Key::Backspace | Key::Delete => {
                    self.left.clear();
                    self.right.clear();
                }
                Key::Left | Key::Home => {
                    self.right
                        .extend(std::mem::take(&mut self.left).chars().rev());
                    return;
                }
                Key::Right | Key::End => {
                    self.left
                        .extend(std::mem::take(&mut self.right).iter().rev());
                    return;
                }
                _ => {}
            }
            if !matches!(key, Key::Char(_) | Key::Select) {
                return;
            }
        }
        match key {
            Key::Char(c) => self.left.push(c),
            Key::Backspace => drop(self.left.pop()),
            Key::Delete => drop(self.right.pop()),
            Key::Left => self.right.extend(self.left.pop()),
            Key::Right => self.left.extend(self.right.pop()),
            Key::Home => self
                .right
                .extend(std::mem::take(&mut self.left).chars().rev()),
            Key::End => self.left.extend(self.right.drain(..).rev()),
            Key::Select => self.all = true,
            Key::Break | Key::Cancel | Key::Escape => {}
        }
    }
    fn after(&self) -> String {
        self.right.iter().rev().collect()
    }
    fn check(&self, session: &Session, key: Key) {
        assert!(
            self.left.ends_with(session.prefix()),
            "{key:?}: the field has {:?}, the session {:?}",
            self.left,
            session.prefix()
        );
        assert!(self.after().starts_with(&session.suffix()), "{key:?}");
        assert!(session.prefix().len() <= 512 && session.suffix().chars().count() <= 512);
        if session.whole_line() {
            assert_eq!(
                (&*self.left, self.after()),
                (session.prefix(), session.suffix())
            );
        }
    }
}

/// "deletes unrelated text", "a wrong prefix", "ddầu instead of đầu": whatever
/// the settings and keys, the session knows exactly what the field shows.
#[test]
fn the_session_always_knows_the_field() {
    let mut random = Random(0x5eed);
    for _ in 0..3_000 {
        let mut session = Session::with(Arc::new(random.settings()));
        let mut field = Field::default();
        for _ in 0..random.below(14) + 1 {
            match random.below(20) {
                0..=11 => {
                    for c in random.pick(PIECES).chars() {
                        field.press(&mut session, Key::Char(c));
                    }
                }
                12..=15 => field.press(&mut session, Key::Backspace),
                16 => {
                    let left = field.left.clone();
                    if !field.all {
                        session.sync(&left, &field.after(), false);
                    }
                }
                17 if !field.all => {
                    let edit = session.rescue();
                    field.apply(&edit, Key::Cancel);
                    field.check(&session, Key::Cancel);
                }
                _ => {
                    let key = random.pick(&[
                        Key::Left,
                        Key::Right,
                        Key::Home,
                        Key::End,
                        Key::Delete,
                        Key::Select,
                        Key::Cancel,
                        Key::Break,
                    ]);
                    field.press(&mut session, key);
                }
            }
        }
    }
}

/// "Letters on their way", "correction survives per-key surrounding text": a
/// report that says what is known already changes no later edit.
#[test]
fn a_true_report_changes_nothing() {
    let mut random = Random(0xec40);
    for _ in 0..3_000 {
        let settings = Arc::new(random.settings());
        let mut silent = Session::with(settings.clone());
        let mut reported = Session::with(settings);
        silent.sync("", "", false);
        reported.sync("", "", false);
        let mut keys = String::new();
        for _ in 0..random.below(8) + 1 {
            keys += random.pick(PIECES);
            keys.push_str(random.pick(&["", "", "\x08", "\x08\x08"]));
        }
        for c in keys.chars() {
            let key = if c == '\x08' {
                Key::Backspace
            } else {
                Key::Char(c)
            };
            assert_eq!(silent.press(key), reported.press(key), "{keys:?}");
            let text = reported.prefix().to_owned();
            // Right after Backspace a report may end the memory of a slip.
            if key != Key::Backspace {
                reported.sync(&text, "", false);
            }
            assert_eq!(silent.prefix(), reported.prefix(), "{keys:?}");
        }
    }
}

const ONSETS: &[&str] = &[
    "", "b", "c", "ch", "d", "đ", "g", "gh", "gi", "h", "k", "kh", "l", "m", "n", "ng", "ngh",
    "nh", "ph", "qu", "r", "s", "t", "th", "tr", "v", "x",
];
const NUCLEI: &[&str] = &[
    "a", "ă", "â", "e", "ê", "i", "o", "ô", "ơ", "u", "ư", "y", "ai", "ao", "au", "ay", "âu", "ây",
    "eo", "êu", "ia", "iu", "iê", "iêu", "oa", "oă", "oai", "oao", "oay", "oe", "oeo", "oi", "oo",
    "ôi", "ơi", "ua", "uâ", "uê", "ui", "uô", "uơ", "uôi", "uy", "uya", "uyu", "uyê", "uây", "uay",
    "ưa", "ưi", "ưu", "ươ", "ươi", "ươu", "yê", "yêu",
];
const CODAS: &[&str] = &["", "c", "ch", "m", "n", "ng", "nh", "p", "t"];

fn bare(modern: bool, method: Method) -> Arc<Settings> {
    Arc::new(Settings {
        method,
        modern_tone: modern,
        english: false,
        code: false,
        repair: false,
        ..Settings::default()
    })
}
/// The keys for letters without a tone.
fn keys(plain: &str, vni: bool) -> String {
    let horns = plain.contains("ươ");
    let mut out = String::new();
    for c in plain.chars() {
        out += match (c, vni) {
            ('ư', _) if horns => "u",
            ('ă', false) => "aw",
            ('â', false) => "aa",
            ('ê', false) => "ee",
            ('ô', false) => "oo",
            ('ơ', false) => "ow",
            ('ư', false) => "uw",
            ('đ', false) => "dd",
            ('ă', true) => "a8",
            ('â', true) => "a6",
            ('ê', true) => "e6",
            ('ô', true) => "o6",
            ('ơ', true) => "o7",
            ('ư', true) => "u7",
            ('đ', true) => "d9",
            _ => {
                out.push(c);
                continue;
            }
        };
    }
    out
}
/// Calls `check` with every toneless syllable, in letters.
fn syllables(mut check: impl FnMut(&str)) {
    for onset in ONSETS {
        for nucleus in NUCLEI {
            for coda in CODAS {
                check(&format!("{onset}{nucleus}{coda}"));
            }
        }
    }
}

/// Every syllable of Vietnamese can be typed, in both methods and both styles
/// of tone, and is left alone by Space. "oo" needs a third key and is apart.
#[test]
fn every_syllable_can_be_typed() {
    let mut seen = 0;
    for modern in [false, true] {
        for (method, tones) in [(Method::Telex, "sfrxj"), (Method::Vni, "12345")] {
            let settings = bare(modern, method);
            let vni = method == Method::Vni;
            syllables(|plain| {
                // "uơ" before a consonant is how "ươ" begins.
                if plain.contains("oo")
                    || plain.contains("uơ") && !plain.ends_with('ơ')
                    || plain.ends_with("ươ")
                {
                    return;
                }
                let keys = keys(plain, vni);
                for tone in tones.chars().map(Some).chain([None]) {
                    let typed: String = keys.chars().chain(tone).collect();
                    let mut session = Session::with(settings.clone());
                    for c in typed.chars() {
                        session.press(Key::Char(c));
                    }
                    let word = session.prefix().to_owned();
                    if !is_syllable(&word) {
                        continue;
                    }
                    seen += 1;
                    let letters: String = word.chars().map(toneless).collect();
                    assert_eq!(letters, plain, "{typed}");
                    assert_eq!(word != plain, tone.is_some(), "{typed}");
                    session.press(Key::Char(' '));
                    assert_eq!(session.prefix(), word + " ", "{typed}");
                    // Capitals differ in nothing else.
                    assert_eq!(
                        convert_with(Session::with(settings.clone()), &typed.to_uppercase()),
                        letters_upper(&settings, &typed),
                        "{typed}"
                    );
                }
            });
        }
    }
    // A syllable that comes out as something else would only be skipped.
    assert_eq!(seen, 67_040);
}
fn letters_upper(settings: &Arc<Settings>, typed: &str) -> String {
    convert_with(Session::with(settings.clone()), typed).to_uppercase()
}
fn toneless(c: char) -> char {
    [
        "aáàảãạ",
        "ăắằẳẵặ",
        "âấầẩẫậ",
        "eéèẻẽẹ",
        "êếềểễệ",
        "iíìỉĩị",
        "oóòỏõọ",
        "ôốồổỗộ",
        "ơớờởỡợ",
        "uúùủũụ",
        "ưứừửữự",
        "yýỳỷỹỵ",
    ]
    .iter()
    .find(|row| row.contains(c))
    .map_or(c, |row| row.chars().next().unwrap())
}

/// The tone key may come at any place after the vowel.
#[test]
fn the_tone_may_be_typed_anywhere_after_the_vowel() {
    let settings = bare(false, Method::Telex);
    syllables(|plain| {
        if plain.contains("oo") {
            return;
        }
        let keys = keys(plain, false);
        for tone in "sfrxj".chars() {
            let last = format!("{keys}{tone}");
            let want = convert_with(Session::with(settings.clone()), &last);
            if !is_syllable(&want) {
                continue;
            }
            let end = keys.rfind(|c| "aeiouyw".contains(c)).unwrap() + 1;
            for at in end..keys.len() {
                let early = format!("{}{tone}{}", &keys[..at], &keys[at..]);
                let got = convert_with(Session::with(settings.clone()), &early);
                assert_eq!(got, want, "{early} and {last}");
            }
        }
    });
}

/// Without a rule to break, keys and Backspace leave nothing behind.
#[test]
fn deleting_every_character_empties_the_field() {
    let mut random = Random(0xde1);
    for _ in 0..3_000 {
        let mut session = Session::with(Arc::new(random.settings()));
        let mut field = Field::default();
        for _ in 0..random.below(4) + 1 {
            for c in random.pick(PIECES).chars() {
                field.press(&mut session, Key::Char(c));
            }
        }
        // Giving keys back can make the text longer, but only once.
        for _ in 0..300 {
            if field.left.is_empty() {
                break;
            }
            field.press(&mut session, Key::Backspace);
        }
        assert_eq!(field.left, "");
    }
}

/// "Compose words where a program ignores deletions": what is composed and
/// committed equals what direct edits would have written.
#[test]
fn composing_writes_the_same_as_editing() {
    let mut random = Random(0xc0de);
    for _ in 0..3_000 {
        let mut text = String::new();
        for _ in 0..random.below(5) + 1 {
            text += random.pick(&PIECES[..32]);
            text.push_str(random.pick(&[" ", " ", ". ", ""]));
        }
        let mut composer = Composer::default();
        let mut out = String::new();
        for c in text.chars() {
            let step = composer.key(Key::Char(c));
            assert!(step.consumed);
            assert_eq!(composer.idle(), step.show.is_empty());
            out += &step.commit;
        }
        out += &composer.take();
        assert!(composer.idle());
        assert_eq!(out, convert_with(Session::default(), &text), "{text:?}");
    }
}

/// Only a word and its spaces are ever asked for.
#[test]
fn a_correction_prefix_is_one_word_at_the_end() {
    let mut random = Random(0xf00);
    for _ in 0..20_000 {
        let text: String = (0..random.below(6)).map(|_| random.pick(PIECES)).collect();
        let word = correction_prefix(&text);
        assert!(text.ends_with(word));
        let letters = word.trim_end_matches([' ', '\u{a0}']);
        assert!(letters.chars().all(char::is_alphabetic), "{word:?}");
    }
}

#[test]
fn charsets_round_trip_for_every_syllable() {
    let settings = bare(false, Method::Telex);
    syllables(|plain| {
        for tone in ["", "s", "f", "r", "x", "j"] {
            let keys = format!("{}{tone}", keys(plain, false));
            let word = convert_with(Session::with(settings.clone()), &keys);
            for name in ["tcvn3", "vni"] {
                let other = Charset::named(name).unwrap();
                let there = charset::change(&word, Charset::Unicode, other);
                let back = charset::change(&there, other, Charset::Unicode);
                assert_eq!(back, word, "{name} {there:?}");
            }
        }
    });
}

/// "A fixed delay is too long for most": the wait stays within its limits, and
/// silence never makes it shorter.
#[test]
fn patience_stays_within_its_limits() {
    let mut random = Random(0x9a7);
    let ms = |n: usize| Duration::from_millis(n as u64);
    for _ in 0..2_000 {
        let mut p = Patience::default();
        for _ in 0..random.below(60) {
            let (least, most) = (ms(random.below(50)), ms(random.below(2_000)));
            let before = p.limit(least, most);
            if random.below(3) == 0 {
                p.missed();
                let after = p.limit(least, most);
                assert!(after >= before, "{after:?} after {before:?}");
            } else {
                let scale = random.pick(&[10, 1_000, 10_000_000]);
                p.answered(ms(random.below(scale)));
            }
            let limit = p.limit(least, most);
            assert!(limit >= least && limit <= most.max(least), "{limit:?}");
        }
    }
}

#[test]
fn a_rhythm_is_calm_only_without_a_recent_burst() {
    let mut random = Random(0x3171);
    let mut rhythm = Rhythm::default();
    let mut now = Instant::now();
    let mut since = 0;
    rhythm.key(now);
    for _ in 0..50_000 {
        let gap = random.pick(&[1, 44, 45, 46, 100, 500, 45, 200, 90, 80, 70, 60]);
        now += Duration::from_millis(gap);
        rhythm.key(now);
        since = if gap < 45 { 0 } else { since + 1 };
        assert_eq!(rhythm.is_calm(), since >= 6);
    }
}

/// "password", "Brave", "terms": every word of the list stays English, both
/// while it is typed and after Space.
#[test]
fn every_listed_english_word_stays_as_typed() {
    for word in include_str!("../src/english.txt").lines() {
        let mut session = Session::with(Arc::new(Settings::default()));
        word.chars().for_each(|c| drop(session.press(Key::Char(c))));
        session.press(Key::Char(' '));
        assert_eq!(session.prefix(), format!("{word} "));
    }
}

/// Repeating the tone key takes the tone away and leaves one key, for every
/// syllable: "tiếng" and s give "tiêngs".
#[test]
fn repeating_the_tone_key_shows_it() {
    let settings = bare(false, Method::Telex);
    syllables(|plain| {
        if plain.contains("oo") {
            return;
        }
        for tone in "sfrxj".chars() {
            let once = format!("{}{tone}", keys(plain, false));
            let word = convert_with(Session::with(settings.clone()), &once);
            if !is_syllable(&word) || word.is_ascii() {
                continue;
            }
            let mut session = Session::with(settings.clone());
            once.chars().for_each(|c| drop(session.press(Key::Char(c))));
            session.press(Key::Char(tone));
            let want: String = word.chars().map(toneless).chain([tone]).collect();
            assert_eq!(session.prefix(), want, "{once}{tone}");
        }
    });
}

/// "bật tiếng Việt muộn vẫn kịp": switching on late gives what switching on
/// in time would have given, for every syllable, and Backspace takes it back.
#[test]
fn rescuing_a_word_equals_typing_it() {
    for (method, tones) in [(Method::Telex, "sfrxj"), (Method::Vni, "12345")] {
        let settings = bare(false, method);
        syllables(|plain| {
            for tone in tones.chars() {
                let typed = format!("{}{tone}", keys(plain, method == Method::Vni));
                let word = convert_with(Session::with(settings.clone()), &typed);
                if !is_syllable(&word) || word == typed {
                    continue;
                }
                let mut late = Session::with(settings.clone());
                typed.chars().for_each(|c| late.observe(Key::Char(c)));
                late.rescue();
                assert_eq!(late.prefix(), word, "{typed}");
                late.press(Key::Backspace);
                assert_eq!(late.prefix(), typed);
            }
        });
    }
}

/// "A web page can clear its field after each word", "Recover a mistyped key
/// in lines longer than the text an application reports": losing text before
/// the current word changes no later edit.
#[test]
fn losing_the_text_before_a_word_changes_no_later_edit() {
    let mut random = Random(0x105e);
    let words = &[
        "tieengs", "vieetj", "dduowngf", "xoong", "maays", "nguwowif", "hocj",
    ];
    for _ in 0..6_000 {
        let settings = bare(random.below(2) == 1, Method::Telex);
        let mut whole = Session::with(settings.clone());
        let mut cut = Session::with(settings);
        for c in "Đây là ".chars() {
            whole.press(Key::Char(c));
            cut.press(Key::Char(c));
        }
        let word = random.pick(words);
        let at = random.below(word.len());
        for (i, c) in word.chars().enumerate() {
            assert_eq!(whole.press(Key::Char(c)), cut.press(Key::Char(c)));
            if i == at {
                let kept = correction_prefix(cut.prefix()).to_owned();
                if random.below(2) == 0 {
                    assert!(cut.retain_suffix(&kept));
                } else {
                    cut.sync_partial(&kept, false);
                }
            }
        }
        assert_eq!(whole.press(Key::Backspace), cut.press(Key::Backspace));
        let next = Key::Char(random.pick(&['s', 'f', 'j', 'n', 'd', 'w', ' ']));
        assert_eq!(whole.press(next), cut.press(next), "{word} {at}");
    }
}

/// A Vim command is not text, so it must leave the session empty-handed.
#[test]
fn no_vim_command_is_ever_composed() {
    let mut random = Random(0x71);
    let settings = Arc::new(Settings {
        vim: true,
        ..Settings::default()
    });
    for _ in 0..4_000 {
        let mut session = Session::with(settings.clone());
        for _ in 0..random.below(30) {
            let key = match random.below(8) {
                0 => Key::Escape,
                1 => Key::Break,
                _ => Key::Char((b' ' + random.below(95) as u8) as char),
            };
            let command = session.vim_command(key);
            if command {
                assert_eq!(session.prefix(), "");
                assert!(matches!(key, Key::Char(_)));
            } else {
                session.press(key);
            }
            if key == Key::Escape {
                // Only a command such as "i" can follow Escape.
                assert!(session.vim_command(Key::Char('h')));
            }
        }
    }
}

/// The tone stands on the vowel that the spelling rules name, for every
/// syllable and both styles.
#[test]
fn the_tone_stands_where_the_rules_say() {
    for modern in [false, true] {
        let settings = bare(modern, Method::Telex);
        syllables(|plain| {
            let word = format!("{}s", keys(plain, false));
            let word = convert_with(Session::with(settings.clone()), &word);
            if plain.contains("oo") || !is_syllable(&word) {
                return;
            }
            // "qu" and "gi" before a vowel are consonants.
            let vowel = |c: &char| "aăâeêioôơuưy".contains(*c);
            let letters: Vec<char> = plain.chars().collect();
            let glide = (plain.starts_with("qu") || plain.starts_with("gi"))
                && letters.get(2).is_some_and(vowel);
            let start = if glide {
                2
            } else {
                letters.iter().position(vowel).unwrap()
            };
            let count = letters[start..].iter().take_while(|c| vowel(c)).count();
            let nucleus = &letters[start..start + count];
            let closed = start + count < letters.len();
            let shaped = nucleus.iter().rposition(|c| "ăâêôơ".contains(*c));
            let new = modern && matches!(nucleus, ['o', 'a' | 'e'] | ['u', 'y']);
            let place = shaped.unwrap_or(match count {
                3 => 1,
                2 if closed || new => 1,
                _ => 0,
            });
            let found = word.chars().position(|c| toneless(c) != c);
            assert_eq!(found, Some(start + place), "{word}");
        });
    }
}

/// "Backspace gives the keys back": for a repair, a shorthand or a macro it
/// shows what was typed, and a second one deletes as usual.
#[test]
fn backspace_after_a_change_gives_the_keys_back() {
    let mut random = Random(0xbac);
    let words = &[
        "nhuwg", "coongty", "dduowjcd", "khoog", "ko", "vn", "dc", "phmi", "nhah",
    ];
    let mut undone = 0;
    for _ in 0..3_000 {
        let settings = Settings {
            english: random.below(2) == 1,
            chat: true,
            short: true,
            typo: true,
            guess: false,
            method: Method::Telex,
            macros: true,
            ..random.settings()
        };
        let mut session = Session::with(Arc::new(settings));
        let word = random.pick(words);
        for c in format!("xin {word} ").chars() {
            session.press(Key::Char(c));
        }
        if session.undoable() {
            session.press(Key::Backspace);
            assert_eq!(session.prefix(), format!("xin {word}"));
            assert!(!session.undoable());
            undone += 1;
        } else {
            assert_eq!(session.press(Key::Backspace).text, "");
        }
    }
    assert!(undone > 1_500, "{undone}");
}

/// Found by the first test above: Shift and an arrow twice made the session
/// forget the selection, and "tieengs" typed over it stayed as it was.
#[test]
fn selecting_more_keeps_the_selection() {
    for (before, keys, want) in [("k", "tieengs", "ktiếng"), ("d", "daauf", "ddầu")] {
        for selects in 1..4 {
            let mut session = Session::default();
            session.sync(&format!("{before}xx"), "", false);
            for _ in 0..selects {
                session.press(Key::Select);
            }
            let mut field = before.to_owned();
            for c in keys.chars() {
                let edit = session.press(Key::Char(c));
                for _ in 0..edit.remove {
                    field.pop();
                }
                field += &edit.text;
                if edit.forward {
                    field.push(c);
                }
                session.sync(&field, "", false);
            }
            assert_eq!(field, want, "{selects}");
        }
    }
}

/// Letters followed by their marks, as macOS and some web pages write them.
fn decomposed(text: &str) -> String {
    const SHAPES: [(char, &str); 7] = [
        ('ă', "a\u{306}"),
        ('â', "a\u{302}"),
        ('ê', "e\u{302}"),
        ('ô', "o\u{302}"),
        ('ơ', "o\u{31b}"),
        ('ư', "u\u{31b}"),
        ('đ', "đ"),
    ];
    let mut out = String::new();
    for c in text.chars() {
        let base = toneless(c);
        match SHAPES.iter().find(|(shape, _)| *shape == base) {
            Some((_, parts)) => out += parts,
            None => out.push(base),
        }
        let tone = (0..5).find(|n| {
            let marks = ['\u{301}', '\u{300}', '\u{309}', '\u{303}', '\u{323}'];
            c != base && composed(&format!("{base}{}", marks[*n])) == c.to_string()
        });
        out.extend(tone.map(|n| ['\u{301}', '\u{300}', '\u{309}', '\u{303}', '\u{323}'][n]));
    }
    out
}
fn composed(text: &str) -> String {
    charset::change(text, Charset::Unicode, Charset::Unicode)
}
/// Old text around a caret, and one key that may delete on both sides of it.
fn press_between(session: &mut Session, left: &mut String, right: &mut String, key: Key) {
    let (edit, after) = session.press_range(key);
    let count = right.chars().count();
    assert!(after <= count, "{left:?}|{right:?} {key:?} deletes {after}");
    for _ in 0..edit.remove {
        assert!(left.pop().is_some(), "{key:?} deletes past the start");
    }
    *left += &edit.text;
    *right = right.chars().skip(after).collect();
    if edit.forward {
        match key {
            Key::Char(c) => left.push(c),
            Key::Backspace => drop(left.pop()),
            _ => {}
        }
    }
    assert!(left.ends_with(session.prefix()), "{left:?} {key:?}");
    assert!(right.starts_with(&session.suffix()), "{right:?} {key:?}");
}

/// Wherever the caret stands in a syllable with a tone, a tone key between
/// its vowels gives what it gives at the end, and leaves the neighbours alone.
#[test]
fn a_tone_between_the_vowels_is_the_same_as_at_the_end() {
    let settings = bare(false, Method::Telex);
    let vowel = |c: char| "aăâeêioôơuưy".contains(toneless(c));
    let mut seen = 0;
    syllables(|plain| {
        if plain.contains("oo") {
            return;
        }
        let word = convert_with(
            Session::with(settings.clone()),
            &format!("{}s", keys(plain, false)),
        );
        if !is_syllable(&word) {
            return;
        }
        for key in "fjz".chars() {
            let mut end = Session::with(settings.clone());
            end.sync(&word, "", false);
            end.press(Key::Char(key));
            let want = end.prefix().to_owned();
            for text in [word.clone(), decomposed(&word)] {
                assert_eq!(composed(&text), word);
                for (at, _) in text.char_indices().skip(1) {
                    let (a, b) = text.split_at(at);
                    let inside = a.chars().next_back().is_some_and(vowel)
                        && b.chars().next().is_some_and(vowel);
                    if !inside || a.starts_with("qu") && at == 2 || a == "gi" {
                        continue;
                    }
                    let (mut left, mut right) = (format!("🙂 {a}"), format!("{b} kia"));
                    let mut session = Session::with(settings.clone());
                    session.sync(&left, &right, false);
                    press_between(&mut session, &mut left, &mut right, Key::Char(key));
                    let got = composed(&(left + &right));
                    assert_eq!(got, format!("🙂 {want} kia"), "{a}|{b} {key}");
                    seen += 1;
                }
            }
        }
    });
    assert!(seen > 10_000, "{seen}");
}

/// Text with marks of its own, any caret, any keys and settings.
#[test]
fn editing_on_both_sides_never_touches_the_neighbours() {
    let mut random = Random(0x2510e);
    let words = &[
        "tiếng",
        "đường",
        "hoàn",
        "khuỷu",
        "Việt",
        "read",
        "ẩn",
        "quý",
        "🙂",
        "a/b",
    ];
    for _ in 0..8_000 {
        let mut text = String::new();
        for _ in 0..random.below(4) + 1 {
            let word = random.pick(words);
            text += &if random.below(2) == 0 {
                decomposed(word)
            } else {
                word.to_owned()
            };
            text.push(' ');
        }
        let at = random.below(text.chars().count() + 1);
        let mut left: String = text.chars().take(at).collect();
        let mut right: String = text.chars().skip(at).collect();
        let edge = |t: &str, last: bool| {
            let mut words = t.split(' ');
            let near = if last {
                words.next_back()
            } else {
                words.next()
            };
            t.len() - near.unwrap_or("").len()
        };
        let before = left[..edge(&left, true)].to_owned();
        let behind = right[right.len() - edge(&right, false)..].to_owned();
        let mut session = Session::with(Arc::new(random.settings()));
        session.sync(&left, &right, false);
        for _ in 0..random.below(5) + 1 {
            let c = random.pick(&[
                's', 'f', 'z', 'd', 'w', 'a', 'o', 'e', 'n', 'g', '1', '6', '9',
            ]);
            press_between(&mut session, &mut left, &mut right, Key::Char(c));
            assert!(left.starts_with(&before), "{before:?} became {left:?}");
            assert!(right.ends_with(&behind), "{behind:?} became {right:?}");
            if random.below(2) == 0 {
                session.sync(&left, &right, false);
            }
        }
    }
}

/// However long a run without a space gets, no composed letter is lost.
#[test]
fn a_long_composition_loses_nothing() {
    let mut random = Random(0x10f6);
    let mut composer = Composer::default();
    for _ in 0..60 {
        let mut want = String::new();
        let mut out = String::new();
        let mut shown = String::new();
        let mut session = Session::default();
        for _ in 0..random.below(900) + 400 {
            let c = random.pick(&['b', 'a', 's', 'o', 'w', 'd', 'x', 'e', 'n', 'u']);
            let edit = session.press(Key::Char(c));
            for _ in 0..edit.remove {
                want.pop();
            }
            want += &edit.text;
            if edit.forward {
                want.push(c);
            }
            let step = composer.key(Key::Char(c));
            out += &step.commit;
            shown = step.show;
            assert!(shown.len() <= 512);
        }
        assert_eq!(out.clone() + &shown, want);
        composer.forget();
    }
}
