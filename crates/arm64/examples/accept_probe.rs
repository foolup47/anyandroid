//! Ask the arms, one word at a time, whether they accept what a `COVERED` row's mask admits.
//!
//! usage: accept_probe <words>
//!
//! Each line of `words` is one `0x<word>`. The answer is `<word> accept` or `<word> refuse <error>`, printed in the order
//! asked. The probe builds a one-instruction block from an image holding that word at its start, so the verdict is the
//! builder's own: the row's mask is not consulted here, and a row that admits a word its arm refuses shows up as the
//! disagreement it is (docs/DECISIONS.md entry 930).
//!
//! Why a program and not a predicate: the coverage row carried a copy of the arms' inner checks in Python, and a copy is
//! the thing that goes stale - it counted 2,773 words as covered that the arms refused until entry 929 read the arms by
//! hand. The probe asks the arm, and the table it writes is what the coverage row reads.

use anyandroid_arm64::block;
use std::io::{BufRead, Write};

fn main() -> std::process::ExitCode {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: accept_probe <words>");
        return std::process::ExitCode::from(2);
    };
    let file = match std::fs::File::open(&path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("accept_probe: cannot read {path}: {e}");
            return std::process::ExitCode::from(1);
        }
    };
    let mut out = std::io::stdout();
    let mut asked = 0usize;
    // One page of guest image, with the word under test at its start. A literal load reads its target out of this image,
    // so the buffer is a page rather than four bytes: a probe that faulted in the setup would be reporting the setup.
    let mut image = [0u8; 4096];
    for line in std::io::BufReader::new(file).lines() {
        let line = match line {
            Ok(l) => l,
            Err(e) => {
                eprintln!("accept_probe: cannot read {path}: {e}");
                return std::process::ExitCode::from(1);
            }
        };
        let text = line.trim();
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        let text = text.trim_start_matches("0x");
        let word = match u32::from_str_radix(text, 16) {
            Ok(w) => w,
            Err(_) => {
                eprintln!("accept_probe: {text:?} is not a hex word");
                return std::process::ExitCode::from(1);
            }
        };
        image[0..4].copy_from_slice(&word.to_le_bytes());
        asked += 1;
        let verdict = match block::build(&image, 0, 1) {
            Ok(_) => "accept".to_string(),
            Err(e) => format!("refuse {e:?}"),
        };
        if writeln!(out, "0x{word:08x} {verdict}").is_err() {
            return std::process::ExitCode::from(1);
        }
    }
    eprintln!("accept_probe: {asked} word(s) asked");
    std::process::ExitCode::SUCCESS
}
