//! Which arm accepts a word, asked of the translator rather than read out of the source (docs/DECISIONS.md entry 677).
//!
//! A grep can tell that a pattern appears in `translate()`; it cannot tell that an arm exists, which arm accepts a given
//! word, or whether a declared arm is ever reached. So each accepting branch records its own name as it accepts, `build()`
//! carries the name out on the block, and this example counts them over a word list.
//!
//! usage: arm_census <words>
//!
//! `words` is one `0x<word> <count>` pair per line, the same file `translator_census` reads.

use anyandroid_arm64::block::build;
use std::io::{BufRead, Write};

const CODE: u64 = 0x1000;

fn main() -> std::process::ExitCode {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: arm_census <words>");
        return std::process::ExitCode::from(2);
    };
    let file = match std::fs::File::open(&path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("arm_census: cannot read {path}: {e}");
            return std::process::ExitCode::from(1);
        }
    };
    let mut out = std::io::stdout();
    let mut counts: std::collections::BTreeMap<&'static str, u64> =
        std::collections::BTreeMap::new();
    let mut unnamed = 0u64;
    for line in std::io::BufReader::new(file).lines() {
        let Ok(line) = line else { continue };
        let mut fields = line.split_whitespace();
        let (Some(word), Some(count)) = (fields.next(), fields.next()) else {
            continue;
        };
        let Ok(word) = u32::from_str_radix(word.trim_start_matches("0x"), 16) else {
            continue;
        };
        let count: u64 = count.parse().unwrap_or(1);
        let mut mem = vec![0u8; 0x2000];
        mem[CODE as usize..CODE as usize + 4].copy_from_slice(&word.to_le_bytes());
        mem[CODE as usize + 4..CODE as usize + 8].copy_from_slice(&0xd65f_03c0u32.to_le_bytes()); // ret
        if let Ok(block) = build(&mem, CODE, 2) {
            match block.arm {
                Some(name) => *counts.entry(name).or_default() += count,
                None => unnamed += count,
            }
        }
    }
    for (name, count) in &counts {
        let _ = writeln!(out, "arm {name} {count}");
    }
    eprintln!(
        "arm_census: {} arm(s) observed, {unnamed} accepted word(s) with no arm named",
        counts.len()
    );
    std::process::ExitCode::SUCCESS
}
