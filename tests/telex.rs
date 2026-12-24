use nboard::{convert, Edit, Key, Session};
#[test]
fn vietnamese() {
    for (input, want) in [
        ("daauf \x08d", "đầu"),
        ("daauf \x08ds", "đấu"),
        ("Daauf \x08d", "Đầu"),
        ("daauf \x08d \x08s", "đấu"),
        ("dung \x08d", "đung"),
        ("duong \x08w", "dương"),
        ("ban \x08a", "bân"),
        ("ban \x08w", "băn"),
        ("ddaauf \x08s", "đấu"),
        ("ddaauf soong", "đầu sông"),
        ("ddaauf  \x08\x08s", "đấu"),
        ("ddaauf ban\x08\x08\x08\x08s", "đấu"),
        ("ddaauf \x08s \x08f \x08r \x08x \x08j \x08z", "đâu"),
        ("DDAAUF \x08S", "ĐẤU"),
        ("ban \x08j", "bạn"),
        ("ban s", "ban s"),
        ("xin chaof", "xin chào"),
        ("Tooi yeeu Tieengs Vieetj", "Tôi yêu Tiếng Việt"),
        (
            "Ddaay laf ddaif tieengs nois Vieetj Nam, phats thanh tuwf ddaif truyeenf hinhf  Haf Nooij.",
            "Đây là đài tiếng nói Việt Nam, phát thanh từ đài truyền hình  Hà Nội.",
        ),
        ("duwowngf \x08x", "dưỡng"),
        ("dduwowngf \x08z", "đương"),
        ("ddawng ky s", "đăng ky s"),
        ("truowngf", "trường"),
        ("nguwowif", "người"),
        ("tieesng", "tiếng"),
        ("tieengs \x08z", "tiêng"),
        ("hoa \x08s", "hóa"),
        ("hoang \x08f", "hoàng"),
        ("quas", "quá"),
        ("gif", "gì"),
        ("asdf ", "asdf "),
        ("linux ", "linux "),
        ("ass", "as"),
        ("aaa", "aa"),
        ("ddd", "dd"),
        ("ooo", "oo"),
        ("xooong", "xoong"),
        ("booong", "boong"),
        ("xooongs", "xoóng"),
        ("ddaauf, s", "đầu, s"),
        ("thuow \x08r", "thuở"),
        ("thuowr", "thuở"),
        ("thuowng", "thương"),
        ("dduowcj", "được"),
        ("ddawts", "đắt"),
        ("chueenh", "chuênh"),
        ("tieengs Vieetj raats ddepj", "tiếng Việt rất đẹp"),
        ("quyeets ddijnh", "quyết định"),
        ("vaaxn", "vẫn"),
        ("gias", "giá"),
        ("nuowcs", "nước"),
        ("khuya", "khuya"),
        ("vieejc", "việc"),
        ("quow", "quơ"),
        ("dd", "đ"),
        ("aa", "â"),
        ("aw", "ă"),
        ("khoer", "khỏe"),
        ("dduwowjc", "được"),
        ("muaw chuaw dduaw", "mưa chưa đưa"),
        ("luuw huuw cuuws", "lưu hưu cứu"),
        ("ngoeoj khoeof ngoaos", "ngoẹo khoèo ngoáo"),
        ("HDDQT QDD NDD-CP", "HĐQT QĐ NĐ-CP"),
        ("ddc ddt DDH ", "đc đt ĐH "),
        ("vieet \x08j", "việt"),
        ("vieek\x08jc", "việc"),
        ("vieek\x08j ", "vieej "),
        ("dduowv\x08cj", "được"),
        ("ddiw\x08eenj", "điện"),
        ("tieengx\x08s", "tiến"),
        ("tieengb\x08s", "tiếng"),
        ("ddaaufb\x08s", "đấu"),
        ("quawng", "quăng"),
        (
            "Tieengs Vieetj khoong gachj chaan",
            "Tiếng Việt không gạch chân",
        ),
    ] {
        assert_eq!(convert(input), want, "{input:?}");
    }
}
#[test]
fn adjacent_key_recovery() {
    let mut restored = 0;
    let mut corrected = 0;
    let sentence =
        "Ddaay laf ddaif tieengs nois Vieetj Nam phats thanh tuwf ddaif truyeenf hinhf Haf Nooij";
    let words = [
        "ddaauf",
        "ddaaus",
        "tieengs",
        "vieetj",
        "vieejc",
        "tieesng",
        "vieejt",
        "dduwowngf",
        "dduowngf",
        "ddaay",
        "ddaif",
        "nois",
        "phats",
        "tuwf",
        "truyeenf",
        "hinhf",
        "nooij",
        "chaof",
        "chuaw",
        "muaw",
        "luuw",
        "dduaw",
        "huuw",
        "cuuws",
        "ngoeoj",
        "khoeof",
        "ngoaos",
        "thuowr",
        "dduwowjc",
        "dduowcj",
        "truowngf",
        "nguwowif",
        "kieemr",
        "thuwr",
        "quyeets",
        "ddijnh",
        "chuowng",
        "trinhf",
        "mungwf",
        "duowng",
        "khoong",
        "maasy",
        "nhieefu",
        "yeeu",
        "ddoongf",
        "hoaf",
        "xax",
        "hooij",
        "nguyeenx",
        "vaawn",
        "thuwowngf",
        "hufng",
        "nhieejt",
        "ddieenj",
        "coong",
        "nghieepj",
        "ngheej",
        "thuaajt",
        "doof",
        "choowi",
    ];
    for word in words {
        assert_ne!(convert(word), word);
    }
    for word in words.into_iter().chain(sentence.split_ascii_whitespace()) {
        let expected = convert(word);
        for (i, key) in word.char_indices() {
            let key = key.to_ascii_lowercase();
            let row = ["qwertyuiop", "asdfghjkl", "zxcvbnm"]
                .into_iter()
                .find(|r| r.contains(key))
                .unwrap();
            let index = row.find(key).unwrap();
            for (j, other) in row.char_indices().filter(|(j, _)| j.abs_diff(index) == 1) {
                let mut session = Session::default();
                let prefix = &word[..i];
                for c in prefix.chars() {
                    session.press(Key::Char(c));
                }
                let changed = session.prefix() != prefix;
                session.press(Key::Char(other));
                if changed && session.prefix() == format!("{prefix}{other}") {
                    restored += 1;
                }
                let typed = format!("{prefix}{other}\x08{}", &word[i..]);
                // If deleting the only visible letter erased the whole
                // word, subsequent typing must start a new one.
                if typed == "yr\x08eeu" {
                    assert_eq!(convert(&typed), "êu");
                } else {
                    assert_eq!(convert(&typed), expected, "{typed:?} in {row} at {j}");
                    corrected += 1;
                }
            }
        }
    }
    assert!(restored >= 50, "only {restored} raw restorations");
    assert_eq!(corrected, 816);
}

#[test]
fn repeated_key_cancels_tone_then_appends_visibly() {
    let mut session = Session::default();
    for (key, visible) in "asss".chars().zip(["a", "á", "as", "ass"]) {
        session.press(Key::Char(key));
        assert_eq!(session.prefix(), visible);
    }
    for (typed, expected) in [
        ("asss", "ass"),
        ("assi", "asi"),
        ("asssistant", "assistant"),
        ("assistant", "asistant"),
        ("aaaa", "aaa"),
        ("eeee", "eee"),
        ("oooo", "ooo"),
        ("dddd", "ddd"),
        ("awww", "aww"),
        ("ASSS", "ASS"),
        ("asz", "a"),
        ("xooongs", "xoóng"),
        ("asww", "áw"),
        ("ajww", "ạw"),
        ("asaa", "áa"),
    ] {
        assert_eq!(convert(typed), expected, "{typed:?}");
    }
}

#[test]
fn repeated_key_then_space_or_backspace_keeps_visible_escape() {
    for (typed, expected) in [
        ("vieet \x08j", "việt"),
        ("ass \x08i", "asi"),
        ("xooong \x08s", "xoóng"),
        ("asss\x08i", "asi"),
        ("asss ", "ass "),
        ("afff", "aff"),
        ("arrr", "arr"),
        ("axxx", "axx"),
        ("ajjj", "ajj"),
    ] {
        assert_eq!(convert(typed), expected, "{typed:?}");
    }
}

#[test]
fn backspace_respects_visible_deletions_and_context_changes() {
    for (typed, expected) in [
        ("tir\x08", "t"),
        ("tir\x08eengs", "tiếng"),
        ("as\x08a", "a"),
        ("tieengx\x08s", "tiến"),
        ("tieengs\x08", "tiến"),
        ("bans\x08c", "bác"),
        ("vieetj\x08c", "việc"),
        ("tir\x08\x08e", "e"),
        ("tir\x08 e", "t e"),
        ("xin windox\x08ws,", "xin windows,"),
        ("Ad\x08FAIK.", "AFAIK."),
        ("Aae\x08ron,", "Aaron,"),
        ("abcdefghijklmnop\x08k", "abcdefghijklmnok"),
        ("abcdefghijklmnop\x08j", "abcdefghijklmnoj"),
    ] {
        assert_eq!(convert(typed), expected, "{typed:?}");
    }

    let mut s = Session::default();
    for c in "bạn tir".chars() {
        s.press(Key::Char(c));
    }
    s.press(Key::Backspace);
    assert_eq!(s.prefix(), "bạn t");
    s.sync("khác t", "", false);
    s.press(Key::Char('e'));
    assert_eq!(s.prefix(), "khác te");

    // Text read after a mouse click has no physical key history.
    s.clear();
    s.sync("bạn tỉ", " nhé", false);
    s.press(Key::Backspace);
    s.press(Key::Char('e'));
    assert_eq!(s.prefix(), "bạn te");

    s.clear();
    s.sync("mua abcdefghijk", " sau", false);
    s.press(Key::Char('l'));
    s.press(Key::Backspace);
    s.press(Key::Char('k'));
    assert_eq!(s.prefix(), "mua abcdefghijkk");
}

#[test]
fn backspace_then_undo_tone_keeps_only_the_visible_escape() {
    let mut session = Session::default();
    for (key, visible) in "visu\x08su"
        .chars()
        .zip(["v", "vi", "ví", "víu", "ví", "vis", "visu"])
    {
        session.press(if key == '\x08' {
            Key::Backspace
        } else {
            Key::Char(key)
        });
        assert_eq!(session.prefix(), visible);
    }
    session.press(Key::Backspace);
    assert_eq!(session.prefix(), "vis");
    session.press(Key::Char('u'));
    assert_eq!(session.prefix(), "visu");
    for (typed, expected) in [
        ("visu\x08su", "visu"),
        ("Visu\x08sual Studio", "Visual Studio"),
        ("VISU\x08SUAL.", "VISUAL."),
        ("visu\x08su, assistant", "visu, asistant"),
        ("visu\x08su\x08u ", "visu "),
        ("visu\x08su\x08\x08f", "vì"),
        ("vissu", "visu"),
        ("visu\x08fs", "ví"),
        ("vis\x08a", "via"),
        ("ass\x08a", "â"),
        ("ddd\x08s", "ds"),
        ("aww\x08e", "ae"),
        ("VISU\x08S\x08A", "VIA"),
        ("ASS\x08A", "Â"),
        ("visu\x08s\x08a", "via"),
        ("aaa\x08s", "á"),
        ("eee\x08r", "ẻ"),
        ("ooo\x08i", "oi"),
        ("AAA\x08S", "Á"),
        ("EEE\x08R", "Ẻ"),
        ("OOO\x08I", "OI"),
        ("maaa\x08sy", "mấy"),
        ("nooo\x08ij", "nội"),
        ("hooo\x08ij", "hội"),
    ] {
        assert_eq!(convert(typed), expected, "{typed:?}");
    }
}

#[test]
fn correction_survives_per_key_surrounding_text() {
    for (typed, expected) in [
        ("visu\x08su", "visu"),
        ("tir\x08eengs", "tiếng"),
        ("ddaaud\x08s", "đấu"),
        ("Vier\x08etj", "Việt"),
        ("Aae\x08ron,", "Aaron,"),
    ] {
        let mut s = Session::default();
        let mut field = String::from("🙂 ");
        for ch in typed.chars() {
            s.sync(&field, " sau", false);
            let key = if ch == '\x08' {
                Key::Backspace
            } else {
                Key::Char(ch)
            };
            let edit = s.press(key);
            for _ in 0..edit.remove {
                field.pop().unwrap();
            }
            field.push_str(&edit.text);
            if edit.forward {
                if key == Key::Backspace {
                    field.pop().unwrap();
                } else {
                    field.push(ch);
                }
            }
            assert_eq!(field, s.prefix());
        }
        assert_eq!(field, format!("🙂 {expected}"));
    }
}

#[test]
fn cleared_field_keeps_the_current_word() {
    // A typing test clears its field on each Space. The browser IM then
    // keeps only the queued word, at any point while it is being typed.
    fn apply(s: &mut Session, field: &mut String, ch: char) {
        let key = if ch == '\x08' {
            Key::Backspace
        } else {
            Key::Char(ch)
        };
        let edit = s.press(key);
        for _ in 0..edit.remove {
            field.pop().unwrap();
        }
        field.push_str(&edit.text);
        if edit.forward {
            if key == Key::Backspace {
                field.pop();
            } else {
                field.push(ch);
            }
        }
    }
    for (typed, expected) in [
        ("Vier\x08etj", "Việt"),
        ("tir\x08eengs", "tiếng"),
        ("ddaaud\x08s", "đấu"),
        ("visu\x08su", "visu"),
        ("asss", "ass"),
        ("ddaa\x08\x08ddaay", "đây"),
    ] {
        let keys: Vec<char> = typed.chars().collect();
        for cut in 0..=keys.len() {
            let mut s = Session::default();
            let mut field = String::new();
            for ch in "xin chaof ".chars() {
                apply(&mut s, &mut field, ch);
            }
            assert_eq!(field, "xin chào ");
            for &ch in &keys[..cut] {
                apply(&mut s, &mut field, ch);
            }
            let kept = field["xin chào ".len()..].to_owned();
            assert!(s.retain_suffix(&kept), "{typed:?} cut {cut}");
            field = kept;
            assert_eq!(s.prefix(), field);
            for &ch in &keys[cut..] {
                apply(&mut s, &mut field, ch);
                assert_eq!(s.prefix(), field);
            }
            assert_eq!(field, expected, "{typed:?} cleared after {cut} keys");
        }
    }
    // A prefix that does not end with the kept text changes nothing.
    let mut s = Session::default();
    s.sync("abc", "", false);
    assert!(!s.retain_suffix("x"));
    assert_eq!(s.prefix(), "abc");
}

#[test]
fn restore() {
    for word in [
        "windows",
        "Windows",
        "WINDOWS",
        "Charlottesville",
        "buzz",
        "dizzy",
        "aztec",
        "linux",
        "software",
        "Microsoft",
        "working",
        "Firefox",
        "keyboard",
        "Washington",
        "representations",
        "address",
        "Arafat",
        "cheeseburgers",
        "Aurora",
        "Aramaic",
        "Anasazi",
        "deepened",
    ] {
        for end in " ,.!?;:()[]{}<>/\\'\"@-_#012\n\t".chars() {
            let input = format!("{word}{end}");
            assert_eq!(convert(&input), input);
        }
    }
    let long = "windows".repeat(200);
    assert_eq!(convert(&long), long);
}

#[test]
fn repeated_key_undoes_tone_inside_a_double_letter_english_word() {
    for (typed, expected) in [
        ("Massachusetts", "Masachusetts"),
        ("coffee", "cofee"),
        ("differentiation", "diferentiation"),
        ("affair", "afair"),
        ("mirror", "miror"),
    ] {
        for end in " ,.!?;:()[]{}<>/\\'\"@-_#012\n\t".chars() {
            let input = format!("{typed}{end}");
            let output = format!("{expected}{end}");
            assert_eq!(convert(&input), output, "{input:?}");
        }
    }
    for (typed, expected) in [
        ("Masssachusetts", "Massachusetts"),
        ("cofffee", "coffee"),
        ("diffferentiation", "differentiation"),
        ("afffair", "affair"),
        ("mirrror", "mirror"),
        ("deeepened", "deepened"),
        ("asssistant", "assistant"),
    ] {
        assert_eq!(convert(typed), expected, "{typed:?}");
    }
    let long = "Massachusetts".repeat(200);
    let mut expected = String::from("Masachusetts");
    expected.push_str(&"Massachusetts".repeat(199));
    assert_eq!(convert(&long), expected);
}

#[test]
fn partial_word_replacement_survives_delayed_echoes() {
    for (prefix, keys, want) in [
        ("d", "daauf", "ddầu"),
        ("d", "aauf", "dầu"),
        ("t", "ieengs", "tiếng"),
        ("v", "ieetj", "việt"),
        ("x", "ddaauf", "xđầu"),
        ("đ", "daauf", "đdầu"),
    ] {
        for gap in 1..=keys.len() {
            let mut s = Session::default();
            let mut field = format!("🙂 {prefix}");
            s.sync(&field, "12", true);
            for (i, ch) in keys.chars().chain([' ']).enumerate() {
                let edit = s.press(Key::Char(ch));
                for _ in 0..edit.remove {
                    field.pop().unwrap();
                }
                field.push_str(&edit.text);
                if edit.forward {
                    field.push(ch);
                }
                if i + 1 >= gap {
                    s.sync(&field, "", false);
                    assert_eq!(s.prefix(), field);
                }
            }
            assert_eq!(field, format!("🙂 {want} "), "{keys} after {gap}");
            s.sync("mua dầu", " ăn", false);
            s.press(Key::Char('d'));
            assert_eq!(s.prefix(), "mua đầu");
        }
    }
}

#[test]
fn replacing_selected_text_preserves_original_keystrokes() {
    let mut s = Session::default();
    for (word, expected) in [
        ("Massachusetts", "Masachusetts"),
        ("coffee", "cofee"),
        ("windows", "windows"),
        ("differentiation", "diferentiation"),
    ] {
        s.sync("xin dầu", " ăn", true);
        let mut field = String::from("xin ");
        for ch in word.chars().chain([',']) {
            let edit = s.press(Key::Char(ch));
            for _ in 0..edit.remove {
                field.pop().unwrap();
            }
            field.push_str(&edit.text);
            if edit.forward {
                field.push(ch);
            }
            s.sync(&field, " ăn", false);
        }
        assert_eq!(field, format!("xin {expected},"));
    }
}

// Optional comparison with the local word list used by the 0.1.0 report.
// It is never linked, copied into a package, or read by the composer.
#[test]
#[ignore = "requires a local English word list"]
fn word_boundaries() {
    let path = std::env::var_os("NBOARD_WORDS")
        .unwrap_or_else(|| "/usr/share/dict/american-english".into());
    let words = std::fs::read_to_string(path).expect("set NBOARD_WORDS to an English word list");
    let mut total = 0;
    let mut long = 0;
    let mut changed = 0;
    let endings: Vec<_> = (' '..='~')
        .filter(|c| !c.is_ascii_alphabetic())
        .chain(['\t', '\n', '\r'])
        .collect();
    for word in words
        .lines()
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphabetic()))
    {
        total += 1;
        let expected = convert(word);
        changed += usize::from(expected != word);
        if word.len() > 12 {
            long += 1;
            if expected != word {
                let tone_keys = b"sfrxjSFRXJ";
                let bytes = word.as_bytes();
                let matches_a_real_tone_cancellation =
                    bytes.windows(2).enumerate().any(|(i, pair)| {
                        let is_doubled_tone_key =
                            pair[0].eq_ignore_ascii_case(&pair[1]) && tone_keys.contains(&pair[0]);
                        if !is_doubled_tone_key {
                            return false;
                        }
                        let second_key = pair[1] as char;
                        let mut session = Session::default();
                        for c in word[..i + 1].chars() {
                            session.press(Key::Char(c));
                        }
                        let edit = session.press(Key::Char(second_key));
                        if edit.remove == 0 || edit.forward {
                            return false;
                        }
                        let visible = session.prefix();
                        visible.ends_with(second_key)
                            && expected == format!("{visible}{}", &word[i + 2..])
                    });
                assert!(
                    matches_a_real_tone_cancellation,
                    "{word:?} should convert to the visibly typed word after a real tone \
                     cancellation, got {expected:?}"
                );
            }
        }
        let mut input = word.to_owned();
        for &end in &endings {
            input.push(end);
            let result = convert(&input);
            assert_eq!(
                result.strip_suffix(end),
                Some(expected.as_str()),
                "{input:?}"
            );
            input.pop();
        }
    }
    assert!(total > 0 && long > 0);
    println!(
        "{total} words, {long} long, {changed} converted, {} endings",
        endings.len()
    );
}
#[test]
fn cursor() {
    let mut s = Session::default();
    s.sync("🙂 mua dầu", " ăn", false);
    assert_eq!(
        s.press(Key::Char('d')),
        Edit {
            remove: 3,
            text: "đầu".to_owned(),
            forward: false
        }
    );
    assert_eq!(
        s.press(Key::Char('s')),
        Edit {
            remove: 2,
            text: "ấu".to_owned(),
            forward: false
        }
    );
    s.sync("🙂 mua dầu", " ăn", true);
    assert_eq!(s.press(Key::Char('s')), Edit::PASS);
    for sym in [0xff50, 0xff51, 0xff53, 0xff95, 0xff96, 0xff98, 0xff9c] {
        s.sync("mua dầu", "", false);
        s.press(Key::from_sym(sym, 1));
        assert_eq!(s.press(Key::Char('s')), Edit::PASS);
    }
    s.sync("", "", false);
    for c in "daauf cuoi".chars() {
        s.press(Key::Char(c));
    }
    for _ in 0..5 {
        s.press(Key::Left);
    }
    assert_eq!(s.prefix(), "dầu");
    s.press(Key::Char('s'));
    assert_eq!(s.prefix(), "dấu");
    s.press(Key::End);
    assert_eq!(s.prefix(), "dấu cuoi");
    s.press(Key::Home);
    for _ in 0..3 {
        s.press(Key::Right);
    }
    s.press(Key::Char('d'));
    assert_eq!(s.prefix(), "đấu");
}
#[test]
fn unchanged_context_reset() {
    let mut s = Session::default();
    for c in "windows".chars() {
        s.press(Key::Char(c));
        let current = s.prefix().to_string();
        s.sync(&current, "", false);
    }
    s.press(Key::Char(' '));
    assert_eq!(s.prefix(), "windows ");
    s.clear();
    for c in "ban dd".chars() {
        s.press(Key::Char(c));
    }
    assert_eq!(s.prefix(), "ban đ");
    s.clear();
    assert_eq!(s.press(Key::Char('s')), Edit::PASS);
}

// Without a report from the application (plain XIM, a terminal or a word
// read after a click), Home and End can move the caret past text that the
// session has never seen. The next tone key must not edit that text.
#[test]
fn navigation_never_guesses_unknown_text() {
    let mut s = Session::default();
    // Clicked into "xin chao|xyz", typed "ta", then End.
    for c in "ta".chars() {
        s.press(Key::Char(c));
    }
    s.press(Key::End);
    assert_eq!(s.press(Key::Char('s')), Edit::PASS);

    // Home, then Right into text that was there before the session started.
    s.clear();
    for c in "ab".chars() {
        s.press(Key::Char(c));
    }
    s.press(Key::Home);
    s.press(Key::Right);
    assert_eq!(s.press(Key::Char('s')), Edit::PASS);

    // Only the word before the caret is known.
    s.sync_partial("mua dau", false);
    s.press(Key::End);
    assert_eq!(s.press(Key::Char('f')), Edit::PASS);
    s.sync_partial("mua dau", false);
    s.press(Key::Home);
    for _ in 0..4 {
        s.press(Key::Right);
    }
    assert_eq!(s.press(Key::Char('s')), Edit::PASS);

    // Left at the start of a line moves to the previous line.
    s.sync("", "ab", false);
    s.press(Key::Left);
    s.press(Key::Right);
    s.press(Key::Right);
    assert_eq!(s.press(Key::Char('s')), Edit::PASS);

    // Delete at the end of a line joins the next one.
    s.sync("ta", "", false);
    s.press(Key::Delete);
    s.press(Key::Home);
    s.press(Key::End);
    assert_eq!(s.press(Key::Char('s')), Edit::PASS);

    // Backspace at the start of a line joins the previous one.
    s.sync("", "ta", false);
    s.press(Key::Backspace);
    s.press(Key::Home);
    s.press(Key::End);
    assert_eq!(s.press(Key::Char('s')), Edit::PASS);

    // A reported line can still be edited after Home and End.
    s.sync("mua dau", " cuoi", false);
    s.press(Key::End);
    assert_eq!(s.press(Key::Char('s')).text, "ói");
    s.press(Key::Home);
    for _ in 0..7 {
        s.press(Key::Right);
    }
    assert_eq!(s.press(Key::Char('f')).text, "àu");
}

// A client that reports only the text near the caret must not make the
// session forget the keys of the current word, however long the line is.
#[test]
fn a_shortened_report_keeps_the_typo_recovery() {
    let window = |text: &str, chars: usize| -> String {
        let skip = text.chars().count().saturating_sub(chars);
        text.chars().skip(skip).collect()
    };
    for before in ["", "một dòng ngắn ", &"một câu khá dài, ".repeat(60)] {
        for (keys, expected) in [
            ("tir\x08eengs", "tiếng"),
            ("Vier\x08etj", "Việt"),
            ("vieet \x08j", "việt"),
            ("daauf \x08ds", "đấu"),
        ] {
            for (chars, partial) in [(64, true), (usize::MAX, false)] {
                let mut field = before.to_owned();
                let mut session = Session::default();
                for c in keys.chars() {
                    let key = if c == '\x08' {
                        Key::Backspace
                    } else {
                        // The client is asked before every printable key.
                        if partial {
                            session.sync_partial(&window(&field, chars), false);
                        } else {
                            session.sync(&field, "", false);
                        }
                        Key::Char(c)
                    };
                    let edit = session.press(key);
                    for _ in 0..edit.remove + usize::from(key == Key::Backspace) {
                        field.pop();
                    }
                    field.push_str(&edit.text);
                    if edit.forward && key != Key::Backspace {
                        field.push(c);
                    }
                }
                assert_eq!(
                    field.strip_prefix(before),
                    Some(expected),
                    "{keys:?} after {} bytes, partial {partial}",
                    before.len()
                );
            }
        }
    }
}

// The same report after a click must still be believed.
#[test]
fn a_shortened_report_of_other_text_is_not_mistaken_for_ours() {
    let mut session = Session::default();
    session.sync_partial("mua dau", false);
    session.press(Key::Backspace);
    session.sync_partial("ban", false);
    let edit = session.press(Key::Char('s'));
    assert_eq!((edit.remove, edit.text.as_str()), (2, "án"));
}

#[test]
fn a_repeated_lone_w_is_a_plain_w() {
    for (keys, want) in [
        ("w", "ư"),
        ("ww", "w"),
        ("Ww", "W"),
        ("WW", "W"),
        ("tww", "tw"),
        ("thww", "thw"),
        ("ddww", "đw"),
        ("www", "www"),
        ("wwww", "wwww"),
        ("www.google.com ", "www.google.com "),
        ("wwindow ", "window "),
        ("wwifi ", "wifi "),
        ("wf", "ừ"),
        ("wa", "ưa"),
        // A typed u stays.
        ("uw", "ư"),
        ("uww", "uw"),
        ("huww", "huw"),
        ("tuww", "tuw"),
        ("oww", "ow"),
        ("aww", "aw"),
        ("uoww", "uow"),
        // Deleting it starts over.
        ("ww\x08w", "ư"),
        ("ww\x08aa", "â"),
        ("www\x08", "ww"),
        ("mww ww", "mw w"),
    ] {
        assert_eq!(convert(keys), want, "{keys:?}");
    }
}
