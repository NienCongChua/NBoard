//! `nboard set`, `macro` and `charset`: the same files the window edits.
use nboard::{charset, guess, settings};
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::{env, fs};

fn invalid(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg.into())
}

pub fn dispatch(action: &str, args: &[OsString]) -> io::Result<()> {
    let args: Vec<&str> = args
        .iter()
        .map(|a| a.to_str().ok_or_else(|| invalid("Use UTF-8 arguments")))
        .collect::<Result<_, _>>()?;
    match action {
        "set" => set(&args),
        "macro" => macros(&args),
        "learn" => learn(&args),
        _ => convert(&args),
    }
}

fn learn(args: &[&str]) -> io::Result<()> {
    match args {
        [] => Err(invalid("Usage: nboard learn FILE... | --forget")),
        ["--forget"] => guess::forget(),
        files => {
            for file in files {
                let kept = guess::learn(&text(fs::read(file)?))?;
                println!("{file}: {kept} cặp từ được giữ");
            }
            println!("Mở lại ứng dụng để dùng. Bật bằng: nboard set guess on");
            Ok(())
        }
    }
}

fn set(args: &[&str]) -> io::Result<()> {
    let (key, value, app) = match args {
        [] => {
            let now = settings::load();
            for (key, values, about) in settings::KEYS {
                let on = now.get(key).unwrap_or_default();
                println!("{key:<11} {on:<6} {values:<17} {about}");
            }
            let mut apps: Vec<_> = now.apps.iter().collect();
            apps.sort_by_key(|(name, _)| *name);
            for (name, app) in apps {
                println!("[{name}] {}", app.describe());
            }
            return Ok(());
        }
        [key, value] => (*key, *value, None),
        [key, value, app] => (*key, *value, Some(*app)),
        _ => return Err(invalid("Usage: nboard set [KEY VALUE|default [PROGRAM]]")),
    };
    settings::change(app, key, (value != "default").then_some(value))
}

/// UniKey saves UTF-8, or UTF-16 after a trip through Notepad.
fn text(bytes: Vec<u8>) -> String {
    match bytes.strip_prefix(b"\xff\xfe") {
        Some(wide) => {
            let units: Vec<u16> = wide
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        }
        None => String::from_utf8_lossy(&bytes).into_owned(),
    }
}

fn macros(args: &[&str]) -> io::Result<()> {
    let mut all = settings::macros()?;
    let put = |all: &mut Vec<(String, String)>, key: String, value: String| {
        all.retain(|(k, _)| *k != key);
        all.push((key, value));
    };
    match args {
        [] | ["list"] => {
            for (key, value) in all {
                println!("{key}:{value}");
            }
            return Ok(());
        }
        ["add", key, value] => {
            let key = key.to_lowercase();
            if !settings::macro_key(&key) || value.trim().is_empty() || value.contains('\n') {
                return Err(invalid(
                    "Từ gõ tắt chỉ gồm chữ cái không dấu, nội dung một dòng",
                ));
            }
            put(&mut all, key, (*value).to_owned());
        }
        ["remove", key] => {
            let before = all.len();
            all.retain(|(k, _)| *k != key.to_lowercase());
            if all.len() == before {
                return Err(invalid(format!("Không có gõ tắt {key}")));
            }
        }
        ["import", file] => {
            let source = text(fs::read(file)?);
            let lines = source
                .trim_start_matches('\u{feff}')
                .lines()
                .filter(|l| !l.trim().is_empty() && !l.starts_with([';', '#']))
                .count();
            let found = settings::parse_macros(&source);
            println!(
                "Đã nhập {} mục, bỏ qua {}",
                found.len(),
                lines - found.len()
            );
            for (key, value) in found {
                put(&mut all, key, value);
            }
        }
        _ => {
            return Err(invalid(
                "Usage: nboard macro [list | add KEY TEXT | remove KEY | import FILE]",
            ))
        }
    }
    all.sort();
    settings::save_macros(&all)
}

fn convert(args: &[&str]) -> io::Result<()> {
    let usage = || invalid("Usage: nboard charset unicode|tcvn3|vni unicode|tcvn3|vni [FILE]");
    let [from, to, file @ ..] = args else {
        return Err(usage());
    };
    let from = charset::Charset::named(from).ok_or_else(usage)?;
    let to = charset::Charset::named(to).ok_or_else(usage)?;
    let mut bytes = Vec::new();
    match file {
        [] => {
            io::stdin().read_to_end(&mut bytes)?;
        }
        [file] => bytes = fs::read(env::current_dir()?.join(file))?,
        _ => return Err(usage()),
    }
    let out = charset::change(&charset::decode(bytes), from, to);
    io::stdout().write_all(out.as_bytes())
}
