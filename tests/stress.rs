use nboard::{convert_with, settings::Settings, Key, Session};
use std::sync::Arc;

// The matrices below cover the typing rules alone, not the word lists.
fn convert(text: &str) -> String {
    thread_local!(static BARE: Arc<Settings> = Arc::new(Settings {
        english: false,
        code: false,
        repair: false,
        ..Settings::default()
    }));
    convert_with(Session::with(BARE.with(Arc::clone)), text)
}

#[test]
fn multi_key_sequences() {
    let mut seed = 1007u32;
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed >> 8
    };
    let alphabet: Vec<char> = "ddaaeeoouwzsfrxjgnhtquiy abcdAzđơạễ🙂.\u{0301}\x08"
        .chars()
        .collect();
    let mut s = Session::default();
    let mut field = String::new();
    for _ in 0..120_000 {
        field.clear();
        s.clear();
        for _ in 0..(next() % 32 + 1) {
            let c = alphabet[next() as usize % alphabet.len()];
            let key = if c == '\x08' {
                Key::Backspace
            } else {
                Key::Char(c)
            };
            let edit = s.press(key);
            for _ in 0..edit.remove {
                assert!(field.pop().is_some());
            }
            field.push_str(&edit.text);
            if edit.forward {
                if key == Key::Backspace {
                    field.pop();
                } else {
                    field.push(c);
                }
            }
            assert_eq!(field, s.prefix());
        }
    }
}

#[test]
fn bounded_contexts_and_focus() {
    let mut s = Session::default();
    let long = "🙂điện".repeat(2000);
    for _ in 0..6000 {
        s.sync(&long, &long, false);
        assert!(s.prefix().len() <= 512);
        s.press(Key::Char('s'));
        assert!(s.prefix().ends_with("điến"));
        s.clear();
        assert_eq!(s.press(Key::Char('s')).remove, 0);
    }
    s.clear();
    for c in "aabcs ".repeat(2000).chars() {
        s.press(Key::Char(c));
        assert!(s.prefix().len() <= 512);
    }
}

#[test]
fn tone_placement() {
    // Independent expectations for vowels, diphthongs and glide consonants.
    let mut count = 0;
    for (telex, word, position, row) in [
        ("ban", "ban", 1, "áàảãạ"),
        ("bawn", "băn", 1, "ắằẳẵặ"),
        ("baan", "bân", 1, "ấầẩẫậ"),
        ("me", "me", 1, "éèẻẽẹ"),
        ("ddeem", "đêm", 1, "ếềểễệ"),
        ("minh", "minh", 1, "íìỉĩị"),
        ("con", "con", 1, "óòỏõọ"),
        ("soong", "sông", 1, "ốồổỗộ"),
        ("thow", "thơ", 2, "ớờởỡợ"),
        ("bu", "bu", 1, "úùủũụ"),
        ("tuw", "tư", 1, "ứừửữự"),
        ("ly", "ly", 1, "ýỳỷỹỵ"),
        ("thuow", "thuơ", 3, "ớờởỡợ"),
        ("xuaan", "xuân", 2, "ấầẩẫậ"),
        ("kieem", "kiêm", 2, "ếềểễệ"),
        ("ddawng", "đăng", 1, "ắằẳẵặ"),
        ("truowng", "trương", 3, "ớờởỡợ"),
        ("gioi", "gioi", 2, "óòỏõọ"),
        ("gian", "gian", 2, "áàảãạ"),
        ("qua", "qua", 2, "áàảãạ"),
        ("quyeen", "quyên", 3, "ếềểễệ"),
        ("tieeng", "tiêng", 2, "ếềểễệ"),
        ("yeeu", "yêu", 1, "ếềểễệ"),
        ("huyeen", "huyên", 3, "ếềểễệ"),
        ("hoa", "hoa", 1, "óòỏõọ"),
        ("hoang", "hoang", 2, "áàảãạ"),
        ("nguwowi", "ngươi", 3, "ớờởỡợ"),
    ] {
        for (tone, marked) in "sfrxj".chars().zip(row.chars()) {
            let want: String = word
                .chars()
                .enumerate()
                .map(|(i, c)| if i == position { marked } else { c })
                .collect();
            for gaps in ["", " \x08", "  \x08\x08"] {
                let input = format!("{telex}{gaps}{tone}");
                assert_eq!(convert(&input), want, "{input:?}");
                assert_eq!(convert(&input.to_uppercase()), want.to_uppercase());
                count += 2;
            }
        }
    }
    assert_eq!(count, 810);
}

#[test]
fn generated_order_and_case_matrix() {
    // Mechanical combinations, not a word list. Use a separate specification
    // of the expected marked nucleus for each case and order of composition.
    let mut total = 0;
    for onset in [
        "", "b", "c", "ch", "d", "h", "k", "kh", "l", "m", "n", "ng", "nh", "ph", "r", "s", "t",
        "th", "tr", "v", "x",
    ] {
        for (letters, shape, glide, marks) in [
            ("a", "", "", "aáàảãạ"),
            ("a", "w", "", "ăắằẳẵặ"),
            ("a", "a", "", "âấầẩẫậ"),
            ("e", "", "", "eéèẻẽẹ"),
            ("e", "e", "", "êếềểễệ"),
            ("i", "", "", "iíìỉĩị"),
            ("o", "", "", "oóòỏõọ"),
            ("o", "o", "", "ôốồổỗộ"),
            ("o", "w", "", "ơớờởỡợ"),
            ("u", "", "", "uúùủũụ"),
            ("u", "w", "", "ưứừửữự"),
            ("ie", "e", "i", "êếềểễệ"),
            ("uo", "o", "u", "ôốồổỗộ"),
            ("uo", "w", "ư", "ơớờởỡợ"),
            ("ua", "a", "u", "âấầẩẫậ"),
            ("oa", "", "o", "aáàảãạ"),
            ("oa", "w", "o", "ăắằẳẵặ"),
            ("uye", "e", "uy", "êếềểễệ"),
        ] {
            for ending in ["n", "m", "ng", "c", "t", "p"] {
                for (tone, value) in ["", "s", "f", "r", "x", "j"].into_iter().zip(marks.chars()) {
                    if matches!(ending, "c" | "t" | "p") && !matches!(tone, "s" | "j") {
                        continue;
                    }
                    let want = format!("{onset}{glide}{value}{ending}");
                    for keys in [
                        format!("{onset}{letters}{shape}{ending}{tone}"),
                        format!("{onset}{letters}{shape}{tone}{ending}"),
                        format!("{onset}{letters}{ending}{tone}{shape}"),
                    ] {
                        for mode in 0..3 {
                            let apply = |text: &str| match mode {
                                0 => text.to_owned(),
                                1 => text.to_uppercase(),
                                _ => {
                                    let mut chars = text.chars();
                                    format!(
                                        "{}{}",
                                        chars.next().unwrap().to_uppercase(),
                                        chars.as_str()
                                    )
                                }
                            };
                            let input = apply(&keys);
                            assert_eq!(convert(&input), apply(&want), "{input:?}");
                            total += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(total, 81_648);
}
