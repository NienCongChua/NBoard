//! Writes `src/english.txt`: the English words whose Telex keys do not come
//! out as typed and do not spell a Vietnamese syllable either.
//!
//!     cargo run --example lexicon -- /usr/share/dict/american-english > /tmp/words
//!     mv /tmp/words src/english.txt
//!
//! The words come from SCOWL (see THIRD-PARTY.md) and `tech-words.txt`.
//! With `--kept` it writes `src/kept.txt`, the words that the options for short
//! typing and swapped keys must leave alone (empty that file first).
//! With `--collisions` it prints the words that do spell a syllable, which
//! `src/english.rs` sorts by hand.
use nboard::{convert_with, is_syllable, settings::Settings, Key, Session};
use std::collections::BTreeSet;
use std::sync::Arc;

fn main() -> std::io::Result<()> {
    let bare = Arc::new(Settings {
        english: false,
        code: false,
        repair: false,
        ..Settings::default()
    });
    let repairing = Arc::new(Settings {
        repair: true,
        ..(*bare).clone()
    });
    let (mut collisions, mut kept) = (false, false);
    let mut words: BTreeSet<String> = include_str!("tech-words.txt")
        .split_ascii_whitespace()
        .map(str::to_owned)
        .collect();
    for arg in std::env::args().skip(1) {
        if arg == "--kept" {
            kept = true;
            continue;
        }
        if arg == "--collisions" {
            collisions = true;
            continue;
        }
        words.extend(
            std::fs::read_to_string(arg)?
                .lines()
                .filter(|w| w.len() > 1 && w.bytes().all(|b| b.is_ascii_alphabetic()))
                .map(str::to_ascii_lowercase),
        );
    }
    // Letters of the alphabet, and "as" or "is" typed with the second key
    // that keeps its s. "carr" is how one writes "car" after "cả", and rarely
    // the name.
    for spelled in [
        "aa", "aaa", "aw", "ee", "oo", "ow", "wa", "ass", "iss", "hiss", "buss", "iff", "pee",
        "kiloo", "barr", "carr",
    ] {
        words.remove(spelled);
    }
    // A doubled w is a plain w.
    words.retain(|w| !w.starts_with("ww"));
    if kept {
        let option = |short, typo| {
            Arc::new(Settings {
                short,
                typo,
                ..Settings::default()
            })
        };
        let (plain, short, typo) = (
            option(false, false),
            option(true, false),
            option(false, true),
        );
        for word in words {
            let write = |set: &Arc<Settings>| convert_with(Session::with(set.clone()), &word);
            let usual = write(&plain);
            if write(&typo) != usual || word.starts_with(['f', 'j', 'z']) && write(&short) != usual
            {
                println!("{word}");
            }
        }
        return Ok(());
    }
    for word in words {
        let mut session = Session::with(bare.clone());
        for c in word.chars() {
            session.press(Key::Char(c));
        }
        let shown = session.prefix().to_owned();
        let ended = convert_with(Session::with(repairing.clone()), &word);
        let syllable = is_syllable(&shown);
        if collisions {
            if syllable && ended != word && usual_order(&shown, &word) {
                println!("{shown} {word}");
            }
        } else if (!syllable || !usual_order(&shown, &word))
            && (ended != word || shown != word && !marks_wait(&shown))
        {
            println!("{word}");
        }
    }
    Ok(())
}

/// Whether anybody types the syllable `shown` with these keys: every mark next
/// to its letter or after the word. "cars" gives cá too, but that is "cas".
fn usual_order(shown: &str, keys: &str) -> bool {
    const LETTERS: &str =
        "aáàảãạăắằẳẵặâấầẩẫậeéèẻẽẹêếềểễệiíìỉĩịoóòỏõọôốồổỗộơớờởỡợuúùủũụưứừửữựyýỳỷỹỵ";
    const BASE: [(char, &str); 12] = [
        ('a', ""),
        ('a', "w"),
        ('a', "a"),
        ('e', ""),
        ('e', "e"),
        ('i', ""),
        ('o', ""),
        ('o', "o"),
        ('o', "w"),
        ('u', ""),
        ('u', "w"),
        ('y', ""),
    ];
    // Tone at the letter or at the end, shape at the letter or at the end.
    (0..16).any(|way| {
        let (mut out, mut shape_end, mut tone_end) = (String::new(), String::new(), "");
        for c in shown.chars() {
            if c == 'đ' {
                out.push('d');
                if way & 1 == 0 {
                    out.push('d');
                } else {
                    shape_end.push('d');
                }
                continue;
            }
            let Some(at) = LETTERS.chars().position(|l| l == c) else {
                out.push(c);
                continue;
            };
            let (base, shape) = BASE[at / 6];
            out.push(base);
            if way & 8 != 0 && "ưứừửữự".contains(c) {
                // A lone w writes ư.
                out.pop();
                out.push('w');
            } else if way & 1 == 0 {
                out.push_str(shape);
            } else {
                shape_end.push_str(shape);
            }
            let tone = ["", "s", "f", "r", "x", "j"][at % 6];
            if way & 2 == 0 {
                out.push_str(tone);
            } else if at % 6 != 0 {
                tone_end = tone;
            }
        }
        out += &if way & 4 == 0 {
            shape_end + tone_end
        } else {
            tone_end.to_owned() + &shape_end
        };
        out == keys
    })
}

/// Letters with a circumflex or horn but no tone yet: still being typed, and
/// the bare rules restore them at the end.
fn marks_wait(shown: &str) -> bool {
    !shown.is_ascii()
        && shown
            .chars()
            .all(|c| c.is_ascii() || "ăâêôơưđĂÂÊÔƠƯĐ".contains(c))
}
