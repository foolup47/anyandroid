//! Map a shared object's loadable segments and apply the relocations this loader implements.
//!
//! usage: elfload <file>
//!
//! This maps and relocates; it does not execute. What it prints is the image it built and the three slots the
//! AArch64 fixture's relocations write, so a run can be checked against what the fixture asked for.

use anyandroid_loader::elf::Object;
use anyandroid_loader::image::Image;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: elfload <file>");
        return ExitCode::from(2);
    }
    let bytes = match std::fs::read(&args[1]) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("elfload: cannot read {}: {e}", args[1]);
            return ExitCode::from(1);
        }
    };
    let object = match Object::parse_any(bytes) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("elfload: {} was refused: {e:?}", args[1]);
            return ExitCode::from(1);
        }
    };
    let mut image = Image::map(&object);
    println!(
        "mapped {} bytes at base {:#x}",
        image.bytes.len(),
        image.base
    );
    let outcome = image.apply(&object);
    println!(
        "relocations relative {} absolute {} deferred {}",
        outcome.relative, outcome.absolute, outcome.deferred
    );
    for at in [0x2000u64, 0x2008, 0x2010] {
        match image.read64(at) {
            Some(value) => println!("slot {at:#x} = {value:#018x}"),
            None => println!("slot {at:#x} = outside the image"),
        }
    }
    // The first two words of the text segment: the fixture's `answer` function, unmapped and unexecuted.
    for (i, at) in [0u64, 4].iter().enumerate() {
        match image.read64(*at) {
            Some(value) => println!("word {i} at {at:#x} = {:#010x}", value as u32),
            None => println!("word {i} at {at:#x} = outside the image"),
        }
    }
    ExitCode::SUCCESS
}
