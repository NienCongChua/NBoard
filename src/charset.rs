//! Text written with the old Vietnamese fonts, which reuse Latin letters:
//! TCVN3 (.VnTime) and VNI-Windows (VNI-Times). Such a file or a copied
//! paragraph reads "ViÖt Nam" or "Vieät Nam" in any other font.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charset {
    Unicode,
    Tcvn3,
    Vni,
}
use Charset::*;

impl Charset {
    pub fn named(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "unicode" | "utf8" | "utf-8" => Unicode,
            "tcvn3" | "abc" | "vntime" => Tcvn3,
            "vni" | "vni-windows" | "vni-times" => Vni,
            _ => return None,
        })
    }
}

// Every letter with a mark, in the order of both tables below.
const LETTERS: &str = "àảãáạăằẳẵắặâầẩẫấậèẻẽéẹêềểễếệìỉĩíịòỏõóọôồổỗốộơờởỡớợùủũúụưừửữứựỳỷỹýỵđ";
const TCVN3: &str = "µ¶·¸¹¨»¼½¾Æ©ÇÈÉÊËÌÎÏÐÑªÒÓÔÕÖ×ØÜÝÞßáâãä«åæçèé¬êëìíîïñòóô\u{ad}õö÷øùúûüýþ®";
// Capitals share the codes of small letters, except those without a tone.
const TCVN3_CAPITALS: [(char, char); 7] = [
    ('Ă', '¡'),
    ('Â', '¢'),
    ('Ê', '£'),
    ('Ô', '¤'),
    ('Ơ', '¥'),
    ('Ư', '¦'),
    ('Đ', '§'),
];
const VNI: &str =
    "aø aû aõ aù aï aê aè aú aü aé aë aâ aà aå aã aá aä eø eû eõ eù eï eâ eà eå eã eá eä \
    ì æ ó í ò oø oû oõ où oï oâ oà oå oã oá oä ô ôø ôû ôõ ôù ôï uø uû uõ uù uï ö öø öû öõ öù öï \
    yø yû yõ yù î ñ";

fn capital(text: &str) -> String {
    text.chars().flat_map(char::to_uppercase).collect()
}

fn pairs(charset: Charset) -> Vec<(char, String)> {
    let small: Vec<(char, String)> = match charset {
        Unicode => return Vec::new(),
        Tcvn3 => LETTERS
            .chars()
            .zip(TCVN3.chars().map(String::from))
            .collect(),
        Vni => LETTERS
            .chars()
            .zip(VNI.split_whitespace().map(str::to_owned))
            .collect(),
    };
    let mut all = small.clone();
    for (letter, code) in small {
        let upper = letter.to_uppercase().next().unwrap_or(letter);
        if charset == Vni {
            all.push((upper, capital(&code)));
            // "Aø" with only the letter in capitals is common too.
            if code.chars().count() == 2 {
                let mut mixed = code.chars();
                let first = mixed.next().map(|c| c.to_uppercase().to_string());
                all.push((upper, first.unwrap_or_default() + mixed.as_str()));
            }
        } else if let Some((_, code)) = TCVN3_CAPITALS.iter().find(|(l, _)| *l == upper) {
            all.push((upper, code.to_string()));
        } else {
            all.push((upper, code));
        }
    }
    all
}

/// Change the encoding of `text`. TCVN3 keeps capitals with a tone in a font
/// of their own, so they come back as small letters.
pub fn change(text: &str, from: Charset, to: Charset) -> String {
    let unicode = if from == Unicode {
        compose(text)
    } else {
        let table = pairs(from);
        let find = |code: &str| table.iter().find(|(_, c)| c == code).map(|(l, _)| *l);
        let chars: Vec<char> = text.chars().collect();
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        while at < chars.len() {
            let two: String = chars[at..].iter().take(2).collect();
            let one: String = chars[at].into();
            let (letter, used) = match (find(&two), find(&one)) {
                (Some(letter), _) if two != one => (letter, 2),
                (_, Some(letter)) => (letter, 1),
                _ => (chars[at], 1),
            };
            out.push(letter);
            at += used;
        }
        out
    };
    if to == Unicode {
        return unicode;
    }
    let table = pairs(to);
    let mut out = String::with_capacity(unicode.len());
    for c in unicode.chars() {
        match table.iter().find(|(letter, _)| *letter == c) {
            Some((_, code)) => out += code,
            None => out.push(c),
        }
    }
    out
}

/// Combining marks, as some documents and macOS file names have them, joined
/// with their letter.
pub(crate) fn compose(text: &str) -> String {
    const ROWS: [&str; 12] = [
        "aàảãáạ",
        "ăằẳẵắặ",
        "âầẩẫấậ",
        "eèẻẽéẹ",
        "êềểễếệ",
        "iìỉĩíị",
        "oòỏõóọ",
        "ôồổỗốộ",
        "ơờởỡớợ",
        "uùủũúụ",
        "ưừửữứự",
        "yỳỷỹýỵ",
    ];
    const SHAPES: [(char, char, char); 7] = [
        ('a', '\u{306}', 'ă'),
        ('a', '\u{302}', 'â'),
        ('e', '\u{302}', 'ê'),
        ('o', '\u{302}', 'ô'),
        ('o', '\u{31b}', 'ơ'),
        ('u', '\u{31b}', 'ư'),
        ('d', '\u{335}', 'đ'),
    ];
    let mut out: Vec<char> = Vec::with_capacity(text.len());
    for c in text.chars() {
        let joined = out.last().and_then(|&last| {
            let small = last.to_lowercase().next()?;
            let row = ROWS.iter().find(|r| r.contains(small));
            let new = if let Some(tone) = "\u{300}\u{309}\u{303}\u{301}\u{323}"
                .chars()
                .position(|t| t == c)
            {
                row.filter(|r| r.starts_with(small))?
                    .chars()
                    .nth(tone + 1)?
            } else {
                // A tone may come before the shape: a, dot below, circumflex.
                let tone = row
                    .and_then(|r| r.chars().position(|l| l == small))
                    .unwrap_or(0);
                let base = row.and_then(|r| r.chars().next()).unwrap_or(small);
                let (.., shaped) = SHAPES
                    .iter()
                    .find(|(b, mark, _)| *b == base && *mark == c)?;
                match ROWS.iter().find(|r| r.starts_with(*shaped)) {
                    Some(row) => row.chars().nth(tone)?,
                    None => *shaped,
                }
            };
            Some(if small == last {
                new
            } else {
                new.to_uppercase().next()?
            })
        });
        match joined {
            Some(new) => {
                out.pop();
                out.push(new);
            }
            None => out.push(c),
        }
    }
    out.into_iter().collect()
}

/// Old text files hold one byte per letter.
pub fn decode(bytes: Vec<u8>) -> String {
    const HIGH: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
    String::from_utf8(bytes).unwrap_or_else(|e| {
        e.into_bytes()
            .into_iter()
            .map(|b| match b {
                0x80..=0x9f => HIGH.chars().nth(usize::from(b) - 0x80).unwrap_or(' '),
                _ => b.into(),
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_words() {
        for (word, tcvn3, vni) in [
            ("Việt Nam", "ViÖt Nam", "Vieät Nam"),
            (
                "Cộng hòa xã hội chủ nghĩa",
                "Céng hßa x· héi chñ nghÜa",
                "Coäng hoøa xaõ hoäi chuû nghóa",
            ),
            ("Đường", "§\u{ad}êng", "Ñöôøng"),
            ("trường", "tr\u{ad}êng", "tröôøng"),
            ("kỳ lạ quý", "kú l¹ quý", "kyø laï quyù"),
        ] {
            assert_eq!(change(word, Unicode, Tcvn3), tcvn3);
            assert_eq!(change(word, Unicode, Vni), vni);
            assert_eq!(change(tcvn3, Tcvn3, Unicode), word);
            assert_eq!(change(vni, Vni, Unicode), word);
            assert_eq!(change(tcvn3, Tcvn3, Vni), vni);
        }
        assert_eq!(change("VIEÄT NAM ÑAÏI", Vni, Unicode), "VIỆT NAM ĐẠI");
    }

    #[test]
    fn every_letter_survives() {
        assert_eq!(LETTERS.chars().count(), 67);
        assert_eq!(TCVN3.chars().count(), 67);
        assert_eq!(VNI.split_whitespace().count(), 67);
        let upper = capital(LETTERS);
        for text in [LETTERS, &upper] {
            assert_eq!(change(&change(text, Unicode, Vni), Vni, Unicode), text);
        }
        assert_eq!(
            change(&change(LETTERS, Unicode, Tcvn3), Tcvn3, Unicode),
            LETTERS
        );
    }

    #[test]
    fn combining_marks_and_bytes() {
        let split =
            "Vie\u{323}\u{302}t Vie\u{302}\u{323}t \u{110}u\u{31b}o\u{31b}\u{300}ng e\u{301}";
        assert_eq!(change(split, Unicode, Unicode), "Việt Việt Đường é");
        assert_eq!(change(&decode(b"Vi\xd6t".to_vec()), Tcvn3, Unicode), "Việt");
        assert_eq!(decode("Việt".into()), "Việt");
    }
}
