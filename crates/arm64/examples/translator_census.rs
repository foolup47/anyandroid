//! Ask the translator, not the table, whether it accepts a word (docs/DECISIONS.md entry 676).
//!
//! `COVERED` is a claim list; `translate()` is the translator. 676 found the two differ - `movz` and `movk` run in both
//! engines while no row names them - so a coverage figure built on the table cannot be the tree's coverage. This example
//! builds a one-instruction block per word and reports accepted or refused, with the count each word carries, so a row can
//! weight the answer by how often the object uses that word.
//!
//! usage: translator_census <words>
//!
//! `words` is one `0x<word> <count>` pair per line.

use anyandroid_arm64::block::{build, BuildError};
use std::io::{BufRead, Write};

const CODE: u64 = 0x1000;

fn main() -> std::process::ExitCode {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: translator_census <words>");
        return std::process::ExitCode::from(2);
    };
    let file = match std::fs::File::open(&path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("translator_census: cannot read {path}: {e}");
            return std::process::ExitCode::from(1);
        }
    };
    let mut out = std::io::stdout();
    let mut accepted = 0u64;
    let mut refused = 0u64;
    for line in std::io::BufReader::new(file).lines() {
        let line = match line {
            Ok(l) => l,
            Err(e) => {
                eprintln!("translator_census: {e}");
                return std::process::ExitCode::from(1);
            }
        };
        let mut fields = line.split_whitespace();
        let (Some(word), Some(count)) = (fields.next(), fields.next()) else {
            continue;
        };
        let word = match u32::from_str_radix(word.trim_start_matches("0x"), 16) {
            Ok(w) => w,
            Err(_) => continue,
        };
        let count: u64 = count.parse().unwrap_or(1);
        let mut mem = vec![0u8; 0x2000];
        mem[CODE as usize..CODE as usize + 4].copy_from_slice(&word.to_le_bytes());
        mem[CODE as usize + 4..CODE as usize + 8].copy_from_slice(&0xd65f_03c0u32.to_le_bytes()); // ret
        match build(&mem, CODE, 2) {
            Ok(_) => {
                accepted += count;
                let _ = writeln!(out, "accepted {count} 0x{word:08x}");
            }
            Err(e) => {
                refused += count;
                let kind = match e {
                    BuildError::Unsupported { .. } => "unsupported",
                    BuildError::StackPointer { .. } => "stack-pointer",
                    BuildError::PastEnd { .. } => "past-end",
                    BuildError::HostFeature { .. } => "host-feature",
                };
                let _ = writeln!(out, "refused {count} 0x{word:08x} {kind}");
            }
        }
    }
    eprintln!("translator_census: accepted {accepted}, refused {refused}");
    std::process::ExitCode::SUCCESS
}
