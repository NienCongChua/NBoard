use nboard::settings::{Method, Settings};
use nboard::{convert, convert_with, Key, Session};
use std::sync::Arc;

fn all(cases: &[(&str, &str)], settings: Settings) {
    let settings = Arc::new(settings);
    for (keys, want) in cases {
        let got = convert_with(Session::with(settings.clone()), keys);
        assert_eq!(&got, want, "{keys:?}");
    }
}

#[test]
fn english_in_a_vietnamese_sentence() {
    all(
        &[
            (
                "toois nay hocj React hooks owr nhaf ",
                "tối nay học React hooks ở nhà ",
            ),
            ("queue bij ddaayf ", "queue bị đầy "),
            (
                "hamf nayf trar veef list roongx ",
                "hàm này trả về list rỗng ",
            ),
            ("tooi mua 5 list xawng ", "tôi mua 5 lít xăng "),
            ("test case nayf fail rooif ", "test case này fail rồi "),
            ("mangj Wi-Fi mowis ", "mạng Wi-Fi mới "),
            ("I have a car ", "I have a car "),
            // The same keys are Vietnamese after Vietnamese words or a name.
            ("car nhaf ddi vawngs ", "cả nhà đi vắng "),
            ("Firefox sex mowr ", "Firefox sẽ mở "),
            ("server teen gif ", "server tên gì "),
            ("asm arnh vaf u asm ", "ám ảnh và u ám "),
            ("thay loops xe ", "thay lốp xe "),
            ("cho con bus ", "cho con bú "),
            ("ddi xe bus ", "đi xe bus "),
            ("awn banhs test ", "ăn bánh tét "),
        ],
        Settings::default(),
    );
}

#[test]
fn code_is_left_alone() {
    all(
        &[
            (
                "https://github.com/user/repos ",
                "https://github.com/user/repos ",
            ),
            ("cd /usr/share/docs ", "cd /usr/share/docs "),
            ("getUserById useEffect ", "getUserById useEffect "),
            ("nguyen.vans@example.com ", "nguyen.vans@example.com "),
            ("192.168.0.1 main.ts ", "192.168.0.1 main.ts "),
            ("git push --force ", "git push --force "),
            ("SELECT * FROM users ", "SELECT * FROM users "),
            ("vaf/hoawcj ", "và/hoặc "),
            // Small mark keys in a word written with Shift.
            ("SUwAr DDOOrI ", "SỬA ĐỔI "),
        ],
        Settings::default(),
    );
}

#[test]
fn english_sentences_stay_english() {
    let same = [
        "I didn't see it, and he doesn't either. ",
        "It isn't here, so I wasn't sure. ",
        "Tom did his homework. ",
        "How did they find us? ",
        "Why is it too late? ",
        "I have been here before. ",
        "She was last in line. ",
        "At last we are home. ",
        "She owns two cars. ",
    ];
    let same: Vec<_> = same.iter().map(|s| (*s, *s)).collect();
    all(&same, Settings::default());
    all(
        &[
            // The same keys in Vietnamese.
            ("bee owr ddaau ", "bê ở đâu "),
            ("ho lao, bij lao ", "ho lao, bị lao "),
            ("Tom ddi did ", "Tom đi đi "),
            ("ddi tung toes ", "đi tung tóe "),
            ("Krong Pawcs vaf Krông Noo ", "Krong Pắc và Krông Nô "),
            ("Kroong Pawcs ", "Krông Pắc "),
        ],
        Settings::default(),
    );
}

#[test]
fn a_second_key_takes_back_the_mark_of_an_english_word() {
    all(
        &[
            ("carr xong ", "car xong "),
            ("carrs ", "cars "),
            ("tesst ", "test "),
            ("losst ", "lost "),
            // The names, and words that go on from them.
            ("carrr ", "carr "),
            ("carry carrots barrow ", "carry carrots barrow "),
            (
                "pass passwords glasses classes ",
                "pass passwords glasses classes ",
            ),
        ],
        Settings::default(),
    );
}

#[test]
fn a_missing_space_after_a_marked_vowel_is_repaired() {
    all(
        &[
            ("vowjtooi ", "vợ tôi "),
            ("lamfmootj vieecj ", "làm một việc "),
            ("tooiyeeu ", "tôi yêu "),
            ("bijooms ", "bị ốm "),
            // English, names and code of the same shape.
            (
                "harvest carpet airport hotspot ",
                "harvest carpet airport hotspot ",
            ),
            ("Parsetree Hanoi Marseille ", "Parsetree Hanoi Marseille "),
        ],
        Settings::default(),
    );
}

#[test]
fn a_key_hit_twice_is_repaired_when_asked_for() {
    let typo = Settings {
        typo: true,
        ..Settings::default()
    };
    all(
        &[
            ("ttieens thanhhf hooiij ", "tiến thành hội "),
            (
                "hello butter tennis running ",
                "hello butter tennis running ",
            ),
        ],
        typo,
    );
}

#[test]
fn signs_of_code_keep_the_word_before_them() {
    let same = [
        "max(price) ",
        "max_retries = 3 ",
        "MAX_BUFFER_SIZE ",
        "vans_count ",
        "vans.com ",
        "vans.txt ",
        "```rust\n",
        "wss://example.com ",
        "ps aux ",
        "ORDER BY id DESC ",
    ];
    let same: Vec<_> = same.iter().map(|s| (*s, *s)).collect();
    all(&same, Settings::default());
    all(
        &[
            // A sentence that goes on without a space is no file or site.
            ("vans.tooi ", "ván.tôi "),
            ("ddi hocj.Com ", "đi học.Com "),
            ("vaf (max) ", "và (mã) "),
            ("mucj tieeu(mowis) ", "mục tiêu(mới) "),
        ],
        Settings::default(),
    );
}

#[test]
fn addresses_keep_the_name_as_typed() {
    let same = |keys: &str, settings: &Settings| {
        let mut table = Vec::new();
        for (before, after) in [("", " "), ("toi (", ") "), ("Email:", "\n")] {
            table.push((
                format!("{before}{keys}{after}"),
                format!("{before}{keys}{after}"),
            ));
        }
        let table: Vec<_> = table
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        all(&table, settings.clone());
    };
    let telex = Settings::default();
    for keys in [
        "vans@example.com",
        "vans@vieetj.com",
        "VANS@example.com",
        "tieengs@example.com",
        "ddawng.nhaapj@example.com",
        "test+vans@example.com",
        "vans_tooi-yeeu@vieetj.vn",
        "vans2026@example.com",
        "nguyeenx.vawn.vieetj@example.com",
    ] {
        same(keys, &telex);
    }
    let vni = Settings {
        method: Method::Vni,
        ..Settings::default()
    };
    same("van1@viet65.com", &vni);
    same("ngan2025@example.com", &vni);
    all(
        &[
            // What the user made of it stays, and so do other words.
            ("cofffee@example.com ", "coffee@example.com "),
            ("vanss@example.com ", "vans@example.com "),
            (
                "tooi vaf vans@example.com nhes ",
                "tôi và vans@example.com nhé ",
            ),
            ("vaf/hoawcj vans.tooi ", "và/hoặc ván.tôi "),
            ("vans\u{8}s@example.com ", "vas@example.com "),
            ("vans@\u{8}\u{8}s ", "ván "),
        ],
        telex,
    );
    let off = Settings {
        code: false,
        ..Settings::default()
    };
    all(&[("vans@example.com ", "ván@example.com ")], off);
}

#[test]
fn names_from_the_highlands_end_in_k() {
    let table = [
        ("DDawks Lawks ", "Đắk Lắk "),
        ("DDawsk Lawsk ", "Đắk Lắk "),
        ("DDawk Noong ddakws ", "Đăk Nông đắk "),
        ("DDak DDoa ", "Đak Đoa "),
        ("DDAWKS LAWKS ", "ĐẮK LẮK "),
        // English stays.
        (
            "hawks lake talk lawyer park bank ",
            "hawks lake talk lawyer park bank ",
        ),
        ("squawk dark leaks paws ", "squawk dark leaks paws "),
    ];
    all(&table, Settings::default());
    let vni = Settings {
        method: Method::Vni,
        ..Settings::default()
    };
    all(&[("D9a81k La81k D9ak81 ", "Đắk Lắk Đắk ")], vni);
}

#[test]
fn slips_are_repaired_at_the_end_of_a_word() {
    all(
        &[
            ("dduowjcd ", "được "),
            ("nhuwg ", "nhưng "),
            ("coongty ", "công ty "),
            ("banana ", "banana "),
        ],
        Settings::default(),
    );
}

#[test]
fn vni_digits_and_numbers() {
    let vni = Settings {
        method: Method::Vni,
        ..Settings::default()
    };
    all(
        &[
            ("Tieng61 Viet65 ", "Tiếng Việt "),
            ("d9uong72 tru7o7ng2 ", "đường trường "),
            ("nam8 2026, 100 d9ong62 ", "năm 2026, 100 đồng "),
            ("windows js test ", "windows js test "),
        ],
        vni,
    );
}

#[test]
fn macros_keep_the_case() {
    let table = [("vn", "Việt Nam"), ("ko", "không")];
    let settings = Settings {
        table: table.map(|(k, v)| (k.into(), v.into())).into(),
        ..Settings::default()
    };
    all(
        &[("vn ko Ko KO, vnd ", "Việt Nam không Không KHÔNG, vnd ")],
        settings.clone(),
    );
    let off = Settings {
        macros: false,
        ..settings
    };
    all(&[("vn ", "vn ")], off);
}

#[test]
fn tone_position_follows_the_setting() {
    assert_eq!(convert("hoaf thuys khoer quys "), "hòa thúy khỏe quý ");
    let modern = Settings {
        modern_tone: true,
        ..Settings::default()
    };
    all(
        &[("hoaf thuys khoer quys toans ", "hoà thuý khoẻ quý toán ")],
        modern,
    );
}

#[test]
fn vim_commands_pass_until_insert_mode() {
    let mut s = Session::with(Arc::new(Settings {
        vim: true,
        ..Settings::default()
    }));
    assert!(!s.vim_command(Key::Char('d')));
    assert!(!s.vim_command(Key::Escape));
    for c in "ddjf:".chars() {
        assert!(s.vim_command(Key::Char(c)), "{c}");
    }
    assert!(s.vim_command(Key::Char('w')));
    assert!(!s.vim_command(Key::Break));
    assert!(s.vim_command(Key::Char('i')));
    assert!(!s.vim_command(Key::Char('d')));
    assert!(!Session::default().vim_command(Key::Escape));
}

fn typed(settings: Settings, keys: &str) -> String {
    convert_with(Session::with(Arc::new(settings)), keys)
}

#[test]
fn backspace_gives_the_keys_back() {
    let table = [("vn".to_owned(), "Việt Nam".to_owned())].into();
    let set = Settings {
        table,
        ..Settings::default()
    };
    for (keys, want) in [
        ("coongty \x08", "coongty"),
        ("dduowjcd \x08 ", "dduowjcd "),
        ("vn \x08", "vn"),
        ("vn \x08\x08", "v"),
        ("vn a\x08\x08", "Việt Nam"),
        // An ordinary word keeps the old behaviour.
        ("daauf \x08d", "đầu"),
    ] {
        assert_eq!(typed(set.clone(), keys), want, "{keys:?}");
    }
}

#[test]
fn optional_shorthand_and_symbols() {
    let set = Settings {
        latex: true,
        chat: true,
        short: true,
        typo: true,
        ..Settings::default()
    };
    all(
        &[
            ("\\alpha \\leq \\Omega, \\foo ", "α ≤ Ω, \\foo "),
            ("Ko dc dau ", "Không được dau "),
            ("log khoog zuowcj nhah fari ", "long không được nhanh phải "),
            ("xem phmi ", "xem phim "),
            ("windows html ", "windows html "),
        ],
        set,
    );
    all(
        &[("\\alpha ko log phmi ", "\\alpha ko log phmi ")],
        Settings::default(),
    );
}

#[test]
fn marks_are_guessed_when_asked() {
    let set = Settings {
        guess: true,
        ..Settings::default()
    };
    all(
        &[
            ("toi di hoc ", "tôi đi học "),
            ("Hom nay toi khong di lam ", "Hôm nay tôi không đi làm "),
            ("hoc sinh ", "học sinh "),
            ("cam on ban ", "cảm ơn bạn "),
            ("toi thichs ", "tôi thích "),
            ("windows ", "windows "),
        ],
        set.clone(),
    );
    assert_eq!(typed(set, "toi di \x08"), "tôi di");
}

#[test]
fn words_typed_before_switching_on_are_rescued() {
    let rescue = |text: &str| {
        let mut s = Session::with(Arc::new(Settings::default()));
        for c in text.chars() {
            s.observe(Key::Char(c));
        }
        let mut field = text.to_owned();
        let edit = s.rescue();
        for _ in 0..edit.remove {
            field.pop();
        }
        field += &edit.text;
        assert!(!edit.forward || edit.remove == 0);
        assert_eq!(field, s.prefix());
        field
    };
    for (before, after) in [
        ("tieengs vieetj", "tiếng việt"),
        ("tieengs vieetj ", "tiếng việt "),
        ("đi tieengs", "đi tiếng"),
        ("đã ở vieetj ", "đã ở việt "),
        ("🙂 tieengs vieetj ", "🙂 tiếng việt "),
        ("open file tooi ddi hocj", "open file tôi đi học"),
        ("I have a car", "I have a car"),
        ("git push origin main", "git push origin main"),
        ("the windows", "the windows"),
        ("https://nhaf.vn/toois", "https://nhaf.vn/toois"),
        ("", ""),
    ] {
        assert_eq!(rescue(before), after, "{before:?}");
    }
}

#[test]
fn rescue_preserves_unicode_context_and_limits_undo_to_the_last_twelve_words() {
    for (method, keys) in [(Method::Telex, "vieetj"), (Method::Vni, "viet65")] {
        let rules = Arc::new(Settings {
            method,
            ..Settings::default()
        });
        for prefix in ["đi ", "đã ở ", "🙂 ", "a\u{301}  "] {
            for count in 1..=13 {
                let mut s = Session::with(rules.clone());
                let raw = format!("{keys} ");
                let original = format!("{prefix}{}", raw.repeat(count));
                s.sync(&original, "sau", false);
                let edit = s.rescue();
                let changed = count.min(12);
                let untouched = format!("{prefix}{}", raw.repeat(count - changed));
                let expected = format!("{untouched}{}", "việt ".repeat(changed));
                assert_eq!(s.prefix(), expected);
                assert!(edit.remove <= changed * raw.len());
                assert!(!edit.forward);
                let undo = s.press(Key::Backspace);
                assert!(!undo.forward);
                assert_eq!(s.prefix(), original);
                assert_eq!(s.suffix(), "sau");
            }
        }
    }
}

#[test]
fn a_rescue_can_be_taken_back() {
    let mut s = Session::with(Arc::new(Settings::default()));
    for c in "tieengs vieetj".chars() {
        s.observe(Key::Char(c));
    }
    s.rescue();
    assert!(s.undoable());
    let edit = s.press(Key::Backspace);
    assert!(!edit.forward);
    assert_eq!(s.prefix(), "tieengs vieetj");
    // Navigation makes the place unknown.
    s.observe(Key::Left);
    assert_eq!(s.rescue(), nboard::Edit::PASS);
}

#[test]
fn options_leave_english_and_marked_text_alone() {
    let set = Settings {
        short: true,
        typo: true,
        ..Settings::default()
    };
    all(
        &[("for just also Wi-Fi M3U ", "for just also Wi-Fi M3U ")],
        set,
    );
    let set = Settings {
        guess: true,
        ..Settings::default()
    };
    // Whoever types marks means the words without them.
    all(&[("Coongj hoaf Lieen bang ", "Cộng hòa Liên bang ")], set);
}

#[test]
fn selected_word_starts_like_an_empty_field() {
    for (method, want) in [
        (Method::Telex, "ứng"),
        (Method::Simple, "wngs"),
        (Method::Vni, "wngs"),
    ] {
        let mut s = Session::with(Arc::new(Settings {
            method,
            ..Settings::default()
        }));
        s.sync("old", "text", true);
        for key in "wngs".chars() {
            let e = s.press(Key::Char(key));
            if s.prefix().chars().count() == 1 {
                assert_eq!(e.remove, 0);
            }
        }
        assert_eq!(s.prefix(), want);
    }
}

#[test]
fn keypad_digits_are_vni_keys_only_when_they_mean_digits() {
    for base in [0x30, 0xffb0] {
        let mut s = Session::with(Arc::new(Settings {
            method: Method::Vni,
            ..Settings::default()
        }));
        for c in "tieng61 viet65 2026".chars() {
            let sym = c.to_digit(10).map_or(c as u32, |n| base + n);
            s.press(Key::from_sym(sym, 16));
        }
        assert_eq!(s.prefix(), "tiếng việt 2026");
    }
    assert_eq!(Key::from_sym(0xff96, 0), Key::Left);
    assert_eq!(Key::from_sym(0xffb1, 4), Key::Cancel);
}

#[test]
fn corrections_use_original_scalar_positions_and_keep_neighbors() {
    for (left, right, key, want, n) in [
        ("da\u{302}\u{300}u", "", 'd', "đầu", 0),
        ("đa\u{302}y", "", 'f', "đầy", 0),
        ("Vie\u{323}\u{302}t", "", 'z', "Viêt", 0),
        ("to\u{302}i", "", 's', "tối", 0),
        ("ca\u{300}", "", 's', "cá", 0),
        ("ba\u{323}n", "", 's', "bán", 0),
        ("ti", "ếng", 'f', "tiềng", 1),
        ("ti", "e\u{302}\u{301}ng", 'f', "tiềng", 3),
        ("ho", "àn", 's', "hoán", 1),
        ("đư", "ờng", 's', "đướng", 1),
    ] {
        let mut s = Session::default();
        let prefix = format!("🙂 {left}");
        let suffix = format!("{right} kia");
        s.sync(&prefix, &suffix, false);
        let (edit, after) = s.press_range(Key::Char(key));
        assert!(!edit.forward);
        assert_eq!(after, n);
        let start = prefix.chars().count() - edit.remove;
        let actual = prefix
            .chars()
            .take(start)
            .chain(edit.text.chars())
            .chain(suffix.chars().skip(after))
            .collect::<String>();
        assert_eq!(actual, format!("🙂 {want} kia"));
        assert_eq!(actual, format!("{}{}", s.prefix(), s.suffix()));
    }
    let mut s = Session::default();
    s.sync("da\u{302}\u{300}u ", "", false);
    s.press(Key::Backspace);
    assert_eq!(s.press(Key::Char('d')).text, "đầu");
    s.sync("ti", "ếng", false);
    assert_eq!(s.press(Key::Char('f')), nboard::Edit::PASS);
    s.sync("🙂 da\u{302}\u{300}u", "", false);
    assert_eq!(s.press_backspace_client(Key::Char('d')), nboard::Edit::PASS);
    s.sync("ti", "ếng", true);
    assert_eq!(s.press_range(Key::Char('f')).1, 0);
}

#[test]
fn tab_and_language_switch_respect_locks_and_shortcuts() {
    // Bits 13 and 14 are the keyboard group: a second or third layout.
    for locks in [0, 2, 16, 18, 32, 1 << 13, 1 << 14 | 2] {
        assert!(nboard::is_toggle(32, 4 | locks));
        for modifier in [1, 8, 64, 128, 1 << 26, 1 << 27, 1 << 28] {
            assert!(!nboard::is_toggle(32, 4 | locks | modifier));
        }
        for sym in [0xff09, 0xfe20, 0xff89] {
            for shift in [0, 1] {
                let state = locks | shift;
                assert!(nboard::turn::is_tab((sym, state)));
                assert_eq!(Key::from_sym(sym, state), Key::Break);
                for modifier in [4, 8, 64, 128] {
                    assert!(!nboard::turn::is_tab((sym, state | modifier)));
                    assert_eq!(Key::from_sym(sym, state | modifier), Key::Cancel);
                }
            }
        }
    }
}

/// Two words without a Space between them, and a key hit twice, are repaired.
/// Neither may cost an English word that only looks like such a slip.
#[test]
fn slips_are_repaired_but_english_words_are_not() {
    let slips = [
        ("cungfbanj ", "cùng bạn "),
        ("lucstooi ", "lúc tôi "),
        ("lamfmootj ", "làm một "),
        ("coongty ", "công ty "),
    ];
    let words = "after benefits cartoon cartoons banshee confirm confirms career \
        therefore transfer sixteen thirteen reflex vortex software defense unfair \
        injury inflow marquee trustee restroom letters apps llama gamma better \
        setters keepers didn't isn't doesn't ";
    let english: Vec<String> = words.split_whitespace().map(|w| format!("{w} ")).collect();
    let english: Vec<_> = english.iter().map(|w| (w.as_str(), w.as_str())).collect();
    all(&slips, Settings::default());
    all(&english, Settings::default());
    let typo = Settings::parse("typo = on", "");
    all(&slips, typo.clone());
    all(&english, typo.clone());
    all(&[("ttieens ", "tiến "), ("vvieetj ", "việt ")], typo);
}
