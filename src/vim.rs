//! Which keys Vim, or an editor with Vim keys, takes as text. Everything
//! else must reach it exactly as typed. Only used where the user asks for it.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Vim {
    /// Where every field starts, and all other programs stay.
    #[default]
    Insert,
    Normal,
    Visual,
    /// `:`, `/` and `?` lines end with Enter or Escape.
    Line,
    /// `d`, `y`, `>` and the like wait for a motion.
    Operator,
    /// `c` waits for a motion and then inserts.
    Change,
    /// `g` decides with the next key.
    Prefix,
    /// One argument key, then the state after it.
    Normal1,
    Visual1,
    Change1,
}
use Vim::*;

impl Vim {
    /// Takes one key and says whether it is text for the editor.
    pub fn text(&mut self, key: char) -> bool {
        if *self == Insert {
            return true;
        }
        *self = match *self {
            Normal => match key {
                'i' | 'I' | 'a' | 'A' | 'o' | 'O' | 's' | 'S' | 'C' | 'R' => Insert,
                'c' => Change,
                'v' | 'V' => Visual,
                ':' | '/' | '?' => Line,
                'd' | 'y' | '<' | '>' | '=' | '!' | 'z' | 'Z' => Operator,
                'g' => Prefix,
                'r' | 'f' | 'F' | 't' | 'T' | 'm' | 'q' | '"' | '\'' | '`' | '@' | '[' | ']' => {
                    Normal1
                }
                _ => Normal,
            },
            Visual => match key {
                'c' | 's' | 'C' | 'S' | 'R' | 'I' | 'A' => Insert,
                'i' | 'a' | 'f' | 'F' | 't' | 'T' | 'g' | '"' | '\'' | '`' => Visual1,
                'r' => Normal1,
                ':' => Line,
                'v' | 'V' | 'd' | 'x' | 'X' | 'D' | 'y' | 'Y' | 'p' | 'P' | 'u' | 'U' | '~'
                | '<' | '>' | '=' | 'J' => Normal,
                _ => Visual,
            },
            Line => Line,
            Operator if key.is_ascii_digit() && key != '0' => Operator,
            Operator if "iafFtTg'`".contains(key) => Normal1,
            Operator => Normal,
            Change if key.is_ascii_digit() && key != '0' => Change,
            Change if "iafFtTg'`".contains(key) => Change1,
            Change | Change1 => Insert,
            Prefix => match key {
                'i' | 'I' => Insert,
                'u' | 'U' | '~' | 'q' | 'w' | 'c' | '?' => Operator,
                _ => Normal,
            },
            Normal1 => Normal,
            Visual1 => Visual,
            Insert => Insert,
        };
        false
    }
    pub fn escape(&mut self) {
        *self = Normal;
    }
    pub fn enter(&mut self) {
        if *self != Insert {
            *self = Normal;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Vim;

    #[test]
    fn only_insert_mode_takes_text() {
        // `|` is Escape and `~` marks where text begins.
        for (keys, text) in [
            ("abc", "abc"),
            ("a|jjwas", "as"),
            ("|ihello|:was\nA!", "hello!"),
            ("|ciwnew", "new"),
            ("|cwnew", "new"),
            ("|c2wnew", "new"),
            ("|ccnew", "new"),
            ("|ct)new", "new"),
            ("|diwdawddyiwaxs", "xs"),
            ("|viwcnew", "new"),
            ("|Vjdwfaosee", "see"),
            ("|rsrawogo", "go"),
            ("|/was\nis", "s"),
            ("|gUiwggginew", "new"),
        ] {
            let mut vim = Vim::default();
            let mut got = String::new();
            for key in keys.chars() {
                match key {
                    '|' => vim.escape(),
                    '\n' => vim.enter(),
                    _ if vim.text(key) => got.push(key),
                    _ => {}
                }
            }
            assert_eq!(got, text, "{keys:?}");
        }
    }
}
