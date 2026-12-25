//! Guess the marks of a word typed without any: "toi di hoc". The counts come
//! from `phrases.txt`, written for NBoard, and from files the user hands to
//! `nboard learn`. Nothing that is typed is ever recorded.
use crate::telex;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::{env, fs, io};

static PHRASES: &str = include_str!("phrases.txt");
const LIMIT: usize = 16 << 20;
/// Pairs kept from the user's files.
const KEPT: usize = 60_000;

#[derive(Default)]
pub struct Model {
    // The marked forms of each plain word, and how often each was seen.
    forms: HashMap<String, Vec<(String, u32)>>,
    pairs: HashMap<String, u32>,
}

pub(crate) fn plain(word: &str) -> String {
    word.chars().map(telex::unmarked).collect()
}
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !telex::letter(c))
        .filter(|w| !w.is_empty())
}

impl Model {
    fn word(&mut self, word: &str, n: u32) {
        let forms = self.forms.entry(plain(word)).or_default();
        match forms.iter_mut().find(|(w, _)| w == word) {
            Some((_, count)) => *count = count.saturating_add(n),
            None => forms.push((word.to_owned(), n)),
        }
    }
    fn pair(&mut self, a: &str, b: &str, n: u32) {
        let count = self.pairs.entry(format!("{a} {b}")).or_default();
        *count = count.saturating_add(n);
    }
    fn text(&mut self, text: &str, n: u32) {
        for part in text.split(['.', ',', ';', ':', '!', '?', '(', ')', '"', '\n']) {
            let part = part.to_lowercase();
            let mut last: Option<&str> = None;
            for word in words(&part) {
                if !telex::native(word) {
                    last = None;
                    continue;
                }
                self.word(word, n);
                if let Some(last) = last {
                    self.pair(last, word, n);
                }
                last = Some(word);
            }
        }
    }
    /// `count word` and `count word word` lines, as `learn` writes them.
    fn learned(&mut self, text: &str) {
        for line in text.lines() {
            let mut parts = line.split(' ');
            let Some(n) = parts.next().and_then(|n| n.parse::<u32>().ok()) else {
                continue;
            };
            match (parts.next(), parts.next()) {
                (Some(a), None) => self.word(a, n),
                (Some(a), Some(b)) => self.pair(a, b, n),
                _ => {}
            }
        }
    }
    fn load() -> Self {
        let mut all = Self::default();
        all.text(PHRASES, 3);
        if let Some(text) = file().and_then(|f| fs::read(f).ok()) {
            if text.len() <= LIMIT {
                all.learned(&String::from_utf8_lossy(&text));
            }
        }
        all
    }
    fn count(&self, word: &str) -> u32 {
        let forms = self.forms.get(&plain(word));
        let form = forms.and_then(|f| f.iter().find(|(w, _)| w == word));
        form.map_or(0, |(_, n)| *n)
    }
    // How well `b` follows `a`: the share of `a` that goes on with `b`, or
    // failing that the share of `b` among its forms.
    fn follows(&self, a: &str, b: &str) -> f64 {
        let forms = self.forms.get(&plain(b));
        let total: u32 = forms.map_or(0, |f| f.iter().map(|(_, n)| n).sum());
        let share = f64::from(self.count(b)) / f64::from(total.max(1));
        let pair = self.pairs.get(&format!("{a} {b}")).copied().unwrap_or(0);
        let pair = f64::from(pair) / (f64::from(self.count(a)) + 2.0);
        (0.9 * pair + 0.1 * share * 0.05 + 1e-6).ln()
    }
    fn forms(&self, word: &str) -> Vec<&str> {
        self.forms
            .get(word)
            .map_or_else(Vec::new, |f| f.iter().map(|(w, _)| w.as_str()).collect())
    }
    /// The marked forms of `word` and, when it was guessed itself, of the word
    /// before it. `before` is what comes ahead of both.
    pub(crate) fn guess(
        &self,
        before: Option<&str>,
        last: Option<&str>,
        word: &str,
    ) -> Option<(Option<String>, String)> {
        let now = self.forms(word);
        let mut best: Option<(f64, Option<&str>, &str)> = None;
        let lasts = match last {
            Some(last) => self.forms(last).into_iter().map(Some).collect(),
            None => vec![None],
        };
        for a in lasts {
            let head = a.map_or(0.0, |a| self.follows(before.unwrap_or(""), a));
            for b in &now {
                let score = head + self.follows(a.or(before).unwrap_or(""), b);
                if best.map_or(true, |(s, ..)| score > s) {
                    best = Some((score, a, b));
                }
            }
        }
        best.map(|(_, a, b)| (a.map(str::to_owned), b.to_owned()))
    }
}

pub(crate) fn model() -> &'static Model {
    static MODEL: OnceLock<Model> = OnceLock::new();
    MODEL.get_or_init(Model::load)
}

fn file() -> Option<PathBuf> {
    let absolute = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    absolute("XDG_DATA_HOME")
        .or_else(|| absolute("HOME").map(|h| h.join(".local/share")))
        .map(|d| d.join("nboard/phrases"))
}

/// Count the words and pairs of `text` and add them to those of earlier
/// files. Returns how many different pairs are kept.
pub fn learn(text: &str) -> io::Result<usize> {
    let path = file().ok_or_else(|| io::Error::other("HOME is not set"))?;
    let mut all = Model::default();
    if let Ok(old) = fs::read_to_string(&path) {
        all.learned(&old);
    }
    all.text(text, 1);
    let mut pairs: Vec<_> = all.pairs.iter().collect();
    pairs.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    pairs.truncate(KEPT);
    let mut single: Vec<_> = all.forms.values().flatten().collect();
    single.sort();
    let mut out = String::new();
    for (word, n) in single {
        out += &format!("{n} {word}\n");
    }
    for (pair, n) in &pairs {
        out += &format!("{n} {pair}\n");
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let new = path.with_extension(format!("new{}", std::process::id()));
    fs::write(&new, out)?;
    fs::rename(new, path)?;
    Ok(pairs.len())
}
pub fn forget() -> io::Result<()> {
    match file().map(fs::remove_file) {
        Some(Err(e)) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrases_are_syllables() {
        for word in words(PHRASES) {
            assert!(telex::native(&word.to_lowercase()), "{word}");
        }
    }

    #[test]
    fn later_words_settle_earlier_ones() {
        let mut m = Model::default();
        m.text(PHRASES, 3);
        assert_eq!(m.guess(None, None, "khong").unwrap().1, "không");
        let (last, word) = m.guess(None, Some("hoc"), "sinh").unwrap();
        assert_eq!((last.as_deref(), word.as_str()), (Some("học"), "sinh"));
        assert!(m.guess(None, None, "xyz").is_none());
    }
}
