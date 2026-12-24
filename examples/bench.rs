use nboard::{Key, Session};
use std::{hint::black_box, time::Instant};
fn main() {
    let input = "Tooi yeeu tieengs Vieetj. daauf \x08d thuow \x08r windows, Charlottesville! ";
    let keys: Vec<_> = input
        .chars()
        .map(|c| {
            if c == '\x08' {
                Key::Backspace
            } else {
                Key::Char(c)
            }
        })
        .collect();
    let mut s = Session::default();
    let n = 20_000;
    let start = Instant::now();
    for _ in 0..n {
        for &key in &keys {
            black_box(s.press(black_box(key)));
        }
    }
    let elapsed = start.elapsed();
    println!(
        "{} keys in {:.3}s, {} ns/key (core only)",
        keys.len() * n,
        elapsed.as_secs_f64(),
        elapsed.as_nanos() / (keys.len() * n) as u128
    );
}
