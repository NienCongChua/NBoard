//! Telex spelled in terms of Vietnamese letters, nuclei and final consonants.
//! Table columns are unmarked, acute, grave, hook, tilde and dot below.
const VOWELS: [[char; 6]; 12] = [
    ['a', 'á', 'à', 'ả', 'ã', 'ạ'],
    ['ă', 'ắ', 'ằ', 'ẳ', 'ẵ', 'ặ'],
    ['â', 'ấ', 'ầ', 'ẩ', 'ẫ', 'ậ'],
    ['e', 'é', 'è', 'ẻ', 'ẽ', 'ẹ'],
    ['ê', 'ế', 'ề', 'ể', 'ễ', 'ệ'],
    ['i', 'í', 'ì', 'ỉ', 'ĩ', 'ị'],
    ['o', 'ó', 'ò', 'ỏ', 'õ', 'ọ'],
    ['ô', 'ố', 'ồ', 'ổ', 'ỗ', 'ộ'],
    ['ơ', 'ớ', 'ờ', 'ở', 'ỡ', 'ợ'],
    ['u', 'ú', 'ù', 'ủ', 'ũ', 'ụ'],
    ['ư', 'ứ', 'ừ', 'ử', 'ữ', 'ự'],
    ['y', 'ý', 'ỳ', 'ỷ', 'ỹ', 'ỵ'],
];
pub(super) const LIMIT: usize = 12;

// A vowel's spelling and tone share a single byte. Only the Latin blocks
// through ư and the Vietnamese part of Latin Extended Additional are needed.
// Derive both directions from VOWELS so the two tables can't disagree.
const LATIN: usize = 'ư' as usize + 1;
const EXT: usize = 'Ạ' as usize;
const SLOTS: usize = LATIN + ('ỹ' as usize - EXT + 1);
const fn vowel_slot(c: char) -> usize {
    match c {
        '\0'..='ư' => c as usize,
        'Ạ'..='ỹ' => LATIN + (c as usize - EXT),
        _ => 0,
    }
}
// Capitals stand 32 before their small letter in ASCII and Latin-1, and right
// before it elsewhere. A test compares this with the standard library.
const fn capital_slot(c: char) -> usize {
    vowel_slot(c) - if (c as usize) < 0x100 { 32 } else { 1 }
}
const fn vowel_lookup() -> [u8; SLOTS] {
    let mut slots = [0; SLOTS];
    let mut row = 0;
    while row < VOWELS.len() {
        let mut tone = 0;
        while tone < VOWELS[row].len() {
            let slot = vowel_slot(VOWELS[row][tone]);
            assert!(slot != 0 && slots[slot] == 0);
            slots[slot] = ((row + 1) * 8 + tone) as u8;
            slots[capital_slot(VOWELS[row][tone])] = slots[slot];
            tone += 1;
        }
        row += 1;
    }
    // The Turkish İ is a capital i as well.
    slots['İ' as usize] = slots['i' as usize];
    slots
}
static LOOKUP: [u8; SLOTS] = vowel_lookup();

fn lower(ch: char) -> char {
    if ch.is_ascii() {
        ch.to_ascii_lowercase()
    } else {
        ch.to_lowercase().next().unwrap_or(ch)
    }
}

fn case(ch: char, example: char) -> char {
    if example.is_uppercase() {
        ch.to_uppercase().next().unwrap_or(ch)
    } else {
        ch
    }
}

fn vowel(ch: char) -> Option<(char, usize)> {
    let value = LOOKUP[vowel_slot(ch)] as usize;
    if value == 0 {
        return None;
    }
    Some((VOWELS[(value >> 3) - 1][0], value & 7))
}

/// The bare letter: "ệ" gives "e", "đ" gives "d".
pub(crate) fn unmarked(c: char) -> char {
    let base = match vowel(c) {
        Some(('ă' | 'â', _)) => 'a',
        Some(('ê', _)) => 'e',
        Some(('ô' | 'ơ', _)) => 'o',
        Some(('ư', _)) => 'u',
        Some((base, _)) => base,
        None if lower(c) == 'đ' => 'd',
        None => return c,
    };
    case(base, c)
}

pub(super) fn is_vowel(c: char) -> bool {
    vowel(c).is_some()
}

pub(crate) fn letter(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c, 'đ' | 'Đ') || vowel(c).is_some()
}

fn plain(c: char) -> char {
    vowel(c).map_or_else(|| lower(c), |(v, _)| v)
}

fn marked(base: char, tone: usize, original: char) -> char {
    let row = (LOOKUP[vowel_slot(base)] >> 3) as usize;
    case(VOWELS[row - 1][tone], original)
}

// A syllable is short. Keep the hot path on the stack, including the
// unaccented spelling used for validation and tone placement.
struct Syllable {
    chars: [char; LIMIT + 1],
    len: usize,
    start: usize,
    end: usize,
    tone: usize,
    // "hoà, khoẻ, thuỷ" instead of "hòa, khỏe, thủy".
    modern: bool,
}

impl Syllable {
    fn parse(word: &str) -> Option<Self> {
        let mut s = Self {
            chars: ['\0'; LIMIT + 1],
            len: 0,
            start: 0,
            end: 0,
            tone: 0,
            modern: false,
        };
        for c in word.chars() {
            if s.len == LIMIT {
                return None;
            }
            if let Some((_, t)) = vowel(c) {
                if t > 0 {
                    if s.tone > 0 {
                        return None;
                    }
                    s.tone = t;
                }
            }
            s.chars[s.len] = c;
            s.len += 1;
        }
        s.locate();
        Some(s)
    }

    fn locate(&mut self) {
        let mut i = 0;
        while i < self.len && vowel(self.chars[i]).is_none() {
            i += 1
        }
        if i == 1
            && self.len > 2
            && vowel(self.chars[2]).is_some()
            && matches!(
                (lower(self.chars[0]), plain(self.chars[1])),
                ('q', 'u') | ('g', 'i')
            )
        {
            i += 1;
        }
        self.start = i;
        while i < self.len && vowel(self.chars[i]).is_some() {
            i += 1
        }
        self.end = i;
    }

    fn at(&self, i: usize) -> char {
        plain(self.chars[i])
    }
    fn onset_ok(&self) -> bool {
        match self.start {
            0 => true,
            1 => matches!(
                self.at(0),
                'b' | 'c'
                    | 'd'
                    | 'đ'
                    | 'g'
                    | 'h'
                    | 'k'
                    | 'l'
                    | 'm'
                    | 'n'
                    | 'p'
                    | 'q'
                    | 'r'
                    | 's'
                    | 't'
                    | 'v'
                    | 'x'
            ),
            2 => {
                matches!(
                    (self.at(0), self.at(1)),
                    ('c' | 'g' | 'k' | 'n' | 'p' | 't', 'h')
                        | ('g', 'i')
                        | ('n', 'g')
                        | ('q', 'u')
                        | ('t', 'r')
                ) || self.river()
            }
            3 => self.at(0) == 'n' && self.at(1) == 'g' && self.at(2) == 'h',
            _ => false,
        }
    }
    /// Đắk Lắk, Đak Đoa, Pắk: names from the Central Highlands. Others in k
    /// are English, such as "hawk".
    fn place(&self) -> bool {
        self.at(self.end) == 'k'
            && (self.start, self.end) == (1, 2)
            && matches!(
                (self.at(0), self.at(1)),
                ('đ', 'a' | 'ă') | ('l' | 'p', 'ă')
            )
    }
    /// Krông Pắc, Krông Nô: the word for a river there, and nothing else
    /// starts with these two consonants.
    fn river(&self) -> bool {
        (self.at(0), self.at(1)) == ('k', 'r')
            && (self.start, self.end) == (2, 3)
            && matches!(self.at(2), 'o' | 'ô')
            && (self.len < 4 || self.at(3) == 'n')
            && (self.len < 5 || self.at(4) == 'g')
            && self.len < 6
    }
    fn coda_ok(&self) -> bool {
        match self.len - self.end {
            0 => true,
            1 => matches!(self.at(self.end), 'c' | 'm' | 'n' | 'p' | 't') || self.place(),
            2 => matches!(
                (self.at(self.end), self.at(self.end + 1)),
                ('c', 'h') | ('n', 'g' | 'h')
            ),
            _ => false,
        }
    }
    fn plausible(&self) -> bool {
        self.start < self.end && self.end - self.start <= 3 && self.onset_ok() && self.coda_ok()
    }

    fn tone_index(&self) -> usize {
        // In "ướ", "thuở" and "huyền", the last modified vowel carries
        // the mark. A three-vowel sequence without a diacritic uses the middle.
        for i in (self.start..self.end).rev() {
            if matches!(self.at(i), 'ê' | 'ơ' | 'ă' | 'â' | 'ô') {
                return i;
            }
        }
        match self.end - self.start {
            3 => self.start + 1,
            2 if self.end < self.len
                || self.modern
                    && matches!(
                        (self.at(self.start), self.at(self.start + 1)),
                        ('o', 'a' | 'e') | ('u', 'y')
                    ) =>
            {
                self.start + 1
            }
            _ => self.start,
        }
    }

    fn render(&mut self) -> String {
        let target = self.tone_index();
        for i in 0..self.len {
            if let Some((c, _)) = vowel(self.chars[i]) {
                self.chars[i] = marked(c, if i == target { self.tone } else { 0 }, self.chars[i]);
            }
        }
        let mut result = String::with_capacity(self.len + 6);
        result.extend(&self.chars[..self.len]);
        result
    }
    fn set(&mut self, i: usize, c: char) {
        self.chars[i] = case(c, self.chars[i]);
    }
    fn pair(&self) -> bool {
        self.end >= self.start + 2
            && matches!(self.at(self.start), 'u' | 'ư')
            && matches!(self.at(self.start + 1), 'o' | 'ơ')
    }
    fn complete_horns(&mut self) {
        if self.pair()
            && self.len > self.start + 2
            && (self.at(self.start) == 'ư' || self.at(self.start + 1) == 'ơ')
        {
            self.set(self.start, 'ư');
            self.set(self.start + 1, 'ơ');
        }
    }
    fn literal(&mut self, key: char) -> Change {
        let mut text = self.render();
        text.push(key);
        Change::Literal(text)
    }
}

/// A letter that never modifies the word, as every letter in VNI.
pub(crate) fn append_letter(word: &str, key: char, modern: bool) -> Change {
    if word.is_ascii() {
        return Change::Append;
    }
    match Syllable::parse(word) {
        Some(mut s) if s.plausible() => {
            s.modern = modern;
            reposition(s, word, key)
        }
        _ => Change::Append,
    }
}

/// A VNI digit, spelled as the Telex key that makes the same mark. `None`
/// means that the digit is only a digit here.
pub(crate) fn type_digit(word: &str, digit: char, modern: bool) -> Option<Change> {
    let s = Syllable::parse(word)?;
    let upper = word.chars().all(char::is_uppercase);
    let last = |wanted: &[char]| {
        (s.start..s.end)
            .rev()
            .map(|i| s.at(i))
            .find(|c| wanted.contains(c))
    };
    let key = match digit {
        '1' => 's',
        '2' => 'f',
        '3' => 'r',
        '4' => 'x',
        '5' => 'j',
        '0' => 'z',
        '6' => match last(&['a', 'ă', 'â', 'e', 'ê', 'o', 'ô', 'ơ'])? {
            'e' | 'ê' => 'e',
            'o' | 'ô' | 'ơ' => 'o',
            _ => 'a',
        },
        '7' => {
            last(&['u', 'ư', 'o', 'ô', 'ơ'])?;
            'w'
        }
        '8' => {
            last(&['a', 'ă', 'â'])?;
            'w'
        }
        '9' if upper => 'D',
        '9' => 'd',
        _ => return None,
    };
    let breve = |text: &str| text.chars().any(|c| plain(c) == 'ă');
    let literal = |text: &str| {
        let mut text = text.to_owned();
        text.pop();
        text.push(digit);
        Change::Literal(text)
    };
    match type_letter(word, key, modern) {
        Change::Append => None,
        // The breve belongs to 8 and the horn to 7.
        Change::Replace(text) if digit == '7' && breve(&text) && !breve(word) => None,
        Change::Replace(text) if digit == '8' && !breve(&text) => None,
        Change::Replace(text) => Some(Change::Replace(text)),
        Change::Literal(text) | Change::DoubleO(text) => Some(literal(&text)),
    }
}

pub(crate) enum Change {
    Append,
    Replace(String),
    Literal(String),
    DoubleO(String),
}

pub(crate) fn type_letter(word: &str, key: char, modern: bool) -> Change {
    let k = lower(key);
    // Plain ASCII cannot contain a tone or a horn to reposition. Only
    // Telex modifiers need to inspect the syllable in this case.
    if !matches!(k, 'a' | 'd' | 'e' | 'o' | 'w' | 's' | 'f' | 'r' | 'x' | 'j') && word.is_ascii() {
        return Change::Append;
    }
    let Some(mut s) = Syllable::parse(word) else {
        return Change::Append;
    };
    s.modern = modern;
    if key == 'D'
        && word.len() > 1
        && word.ends_with('D')
        && word.chars().all(|c| c.is_uppercase() && vowel(c).is_none())
    {
        let mut text = word[..word.len() - 1].to_owned();
        text.push('Đ');
        return Change::Replace(text);
    }
    if k == 'd' && matches!(s.at(0), 'd' | 'đ') && (s.len == 1 || s.plausible()) {
        if s.at(0) == 'đ' {
            s.set(0, 'd');
            return s.literal(key);
        }
        s.set(0, 'đ');
        return Change::Replace(s.render());
    }
    if k == 'w' && s.start == s.len && s.onset_ok() {
        let mut result = word.to_owned();
        result.push(case('ư', key));
        return Change::Replace(result);
    }
    if !s.plausible() {
        return Change::Append;
    }
    if let Some(tone) = "zsfrxj".find(k) {
        if tone == 0 && s.tone == 0 {
            return Change::Append;
        }
        if tone == s.tone {
            s.tone = 0;
            return s.literal(key);
        }
        s.tone = tone;
        return Change::Replace(s.render());
    }
    if k == 'w' && s.pair() {
        let i = s.start;
        if s.at(i + 1) == 'ơ' {
            s.set(i, 'u');
            s.set(i + 1, 'o');
            return s.literal(key);
        }
        s.set(i + 1, 'ơ');
        s.complete_horns();
        return Change::Replace(s.render());
    }
    // The horn in "mưa" and "lưu" belongs to the first u. The u
    // belonging to the onset "qu" was excluded by locate().
    if k == 'w'
        && s.end == s.start + 2
        && s.at(s.start) == 'u'
        && matches!(s.at(s.start + 1), 'a' | 'u')
    {
        s.set(s.start, 'ư');
        return Change::Replace(s.render());
    }
    if k == 'o'
        && s.len == s.start + 2
        && s.at(s.start) == 'o'
        && matches!(s.at(s.start + 1), 'e' | 'a')
    {
        // oeo and oao are complete three-vowel nuclei, as in "khoèo".
        s.chars[s.len] = key;
        s.len += 1;
        s.end += 1;
        return Change::Replace(s.render());
    }
    if k == 'o' && s.len == s.start + 2 && s.at(s.start) == 'o' && s.at(s.start + 1) == 'o' {
        return s.literal(key);
    }
    if matches!(k, 'a' | 'e' | 'o' | 'w') {
        for i in (s.start..s.end).rev() {
            let (c, undo) = match (k, s.at(i)) {
                ('a', 'a' | 'ă') => ('â', false),
                ('a', 'â') => ('a', true),
                ('e', 'e') => ('ê', false),
                ('e', 'ê') => ('e', true),
                ('o', 'o' | 'ơ') => ('ô', false),
                ('o', 'ô') => ('o', true),
                ('w', 'a' | 'â') => ('ă', false),
                ('w', 'ă') => ('a', true),
                ('w', 'o' | 'ô') => ('ơ', false),
                ('w', 'ơ') => ('o', true),
                ('w', 'u') => ('ư', false),
                ('w', 'ư') => ('u', true),
                _ => continue,
            };
            s.set(i, c);
            if undo {
                // "ooo" spells the Vietnamese double vowel in "xoong".
                // Keep the syllable editable for its final consonant/tone.
                if k == 'o' && s.start == i && i + 1 == s.len {
                    s.chars[s.len] = key;
                    s.len += 1;
                    s.end += 1;
                    return Change::DoubleO(s.render());
                }
                return s.literal(key);
            }
            return Change::Replace(s.render());
        }
    }
    reposition(s, word, key)
}

/// A following vowel or final consonant may move an existing tone.
fn reposition(mut s: Syllable, word: &str, key: char) -> Change {
    if s.tone != 0 || s.pair() {
        s.chars[s.len] = key;
        s.len += 1;
        s.locate();
        if s.plausible() {
            s.complete_horns();
            let result = s.render();
            if result.strip_suffix(key) != Some(word) {
                return Change::Replace(result);
            }
        }
    }
    Change::Append
}

pub(crate) fn valid(word: &str) -> bool {
    if matches!(word, "đ" | "Đ" | "ă" | "Ă" | "â" | "Â") {
        return true;
    }
    let Some(s) = Syllable::parse(word) else {
        return false;
    };
    if s.start == s.len
        && (word.contains('Đ') && word.chars().all(char::is_uppercase)
            || s.len == 2 && s.at(0) == 'đ' && matches!(s.at(1), 'c' | 't' | 'h'))
    {
        return true;
    }
    if !s.plausible() {
        return false;
    }
    if s.start == 2 && (s.at(0), s.at(1)) == ('k', 'r') {
        return s.at(2) == 'ô' && s.len == 5 && s.tone == 0;
    }
    let closed = s.end != s.len;
    if closed && matches!(s.at(s.end), 'c' | 'p' | 't') && !matches!(s.tone, 1 | 5) {
        return false;
    }
    // plausible() permits up to three vowels, each at most four UTF-8 bytes.
    let mut bytes = [0; 3 * 4];
    let mut len = 0;
    for i in s.start..s.end {
        len += s.at(i).encode_utf8(&mut bytes[len..]).len();
    }
    let nucleus = std::str::from_utf8(&bytes[..len]).expect("encoded vowels");
    if !closed {
        matches!(
            nucleus,
            "a" | "ai"
                | "ao"
                | "au"
                | "ay"
                | "âu"
                | "ây"
                | "e"
                | "eo"
                | "ê"
                | "êu"
                | "i"
                | "ia"
                | "iu"
                | "iêu"
                | "o"
                | "oa"
                | "oai"
                | "oao"
                | "oay"
                | "oe"
                | "oeo"
                | "oi"
                | "oo"
                | "ô"
                | "ôi"
                | "ơ"
                | "ơi"
                | "u"
                | "ua"
                | "uâ"
                | "uê"
                | "ui"
                | "uơ"
                | "uôi"
                | "uy"
                | "uya"
                | "uyu"
                | "uây"
                | "uay"
                | "ư"
                | "ưa"
                | "ưi"
                | "ưu"
                | "ươi"
                | "ươu"
                | "y"
                | "yêu"
        )
    } else {
        matches!(
            nucleus,
            "a" | "ă"
                | "â"
                | "e"
                | "ê"
                | "i"
                | "iê"
                | "o"
                | "oo"
                | "oa"
                | "oă"
                | "oe"
                | "ô"
                | "ôô"
                | "ơ"
                | "u"
                | "uâ"
                | "uê"
                | "uô"
                | "uy"
                | "uyê"
                | "ư"
                | "ươ"
                | "y"
                | "yê"
        )
    }
}

/// A syllable that Vietnamese spelling really uses. `valid` accepts any
/// possible combination; this also knows which rhymes exist and which
/// consonants go with them, so that "terms" is not taken for "tém".
pub(crate) fn native(word: &str) -> bool {
    const CLOSED: &str = " ac ach am an ang anh ap at ăc ăm ăn ăng ăp ăt âc âm ân âng âp ât \
        ec em en eng ep et êch êm ên ênh êp êt ich im in inh ip it \
        iêc iêm iên iêng iêp iêt yêm yên yêng yêt oc om on ong op ot ooc oong \
        ôc ôm ôn ông ôp ôt ơm ơn ơp ơt uc um un ung up ut ưc ưng ưt \
        ươc ươm ươn ương ươp ươt uôc uôm uôn uông uôt \
        oac oach oam oan oang oanh oap oat oăc oăm oăn oăng oăt oen oet \
        uân uâng uât uêch uênh uych uynh uyt uyên uyêt ";
    if !valid(word) {
        return false;
    }
    let Some(s) = Syllable::parse(word) else {
        return false;
    };
    if s.start == s.len || s.len == s.end + 1 && s.place() {
        return true;
    }
    let onset: String = (0..s.start).map(|i| s.at(i)).collect();
    let rhyme: String = (s.start..s.len).map(|i| s.at(i)).collect();
    let front = matches!(s.at(s.start), 'e' | 'ê' | 'i' | 'y');
    let spelling = match onset.as_str() {
        "p" | "q" => false,
        "c" | "ng" => !front,
        "g" => !front || matches!(rhyme.as_str(), "i" | "in"),
        "k" | "gh" | "ngh" => front,
        _ => true,
    };
    // Lip consonants do not take a rounded glide.
    let glide = matches!(onset.as_str(), "b" | "m" | "ph" | "v")
        && ["oa", "oe", "oă", "uê", "uâ"]
            .iter()
            .any(|g| rhyme.starts_with(g));
    if !spelling || glide {
        return false;
    }
    if s.end == s.len {
        return match rhyme.as_str() {
            "ă" | "â" | "oo" | "uâ" => false,
            "oe" => matches!(
                onset.as_str(),
                "" | "h" | "kh" | "l" | "t" | "x" | "ng" | "ch" | "nh" | "qu"
            ),
            _ => true,
        };
    }
    match onset.as_str() {
        "qu" if matches!(rhyme.as_str(), "yt" | "ynh" | "ych" | "yên" | "yêt") => return true,
        "gi" if rhyme == "êng" => return true,
        _ => {}
    }
    CLOSED.split_ascii_whitespace().any(|r| r == rhyme)
}

// A tone mark (acute, grave, hook, tilde or dot below) was already baked
// into the rendered text, as opposed to a plain base vowel.
pub(crate) fn has_tone(word: &str) -> bool {
    word.chars()
        .any(|c| vowel(c).is_some_and(|(_, tone)| tone != 0))
}

/// A circumflex, breve, horn or đ.
pub(crate) fn shaped(word: &str) -> bool {
    word.chars()
        .any(|c| matches!(plain(c), 'ă' | 'â' | 'ê' | 'ô' | 'ơ' | 'ư' | 'đ'))
}

pub(crate) fn invalid_onset(word: &str) -> bool {
    Syllable::parse(word).is_some_and(|s| !s.onset_ok())
}

// Once a vowel has been followed by an impossible consonant cluster,
// subsequent tone and shape keys cannot turn it into a Vietnamese syllable.
// This also restores English before a client handles the Return key.
pub(crate) fn impossible(word: &str) -> bool {
    Syllable::parse(word).map_or(true, |s| s.start < s.len && !s.plausible())
}

#[test]
fn vowel_table_agrees_with_unicode_for_every_character() {
    for c in '\0'..=char::MAX {
        let small = lower(c);
        let found = VOWELS.iter().find_map(|row| {
            let tone = row.iter().position(|v| *v == small)?;
            Some((row[0], tone))
        });
        assert_eq!(vowel(c), found, "{c:?}");
    }
}

#[test]
fn vowel_table_round_trips_and_rejects_unrelated_characters() {
    for row in VOWELS {
        for (tone, ch) in row.into_iter().enumerate() {
            for spelling in [ch, ch.to_uppercase().next().unwrap()] {
                assert_eq!(vowel(spelling), Some((row[0], tone)));
                assert_eq!(marked(row[0], tone, spelling), spelling);
            }
        }
    }
    for ch in [
        '\0',
        'đ',
        'Đ',
        'z',
        'Ʊ',
        '\u{0301}',
        'ẟ',
        'Ỻ',
        '🙂',
        char::MAX,
    ] {
        assert_eq!(vowel(ch), None, "{ch:?}");
    }
}
