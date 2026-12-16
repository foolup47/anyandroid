//! A name the table answers by stopping, and saying which name it was (docs/DECISIONS.md entry 497).
//!
//! The shim's shared object already exports a stub for every name `crates/shim/build.rs` traps: a call reaches it, prints
//! the name and stops. Our loader's table did not carry them at all, so an object that imported one was refused at load
//! time instead of loading and telling the caller what it needs - which is strictly worse on Windows, where the app would
//! not start at all rather than start and name its gap.
//!
//! `scripts/shim-traps.py` writes one function per trapped name into `traps_gen.rs`, each calling `name` here with its own
//! name, so the table can carry an address for every one of them and a call says which.

/// Stop, having said which name was called. Standard error and `std::process::abort` rather than a hand-written `write`:
/// this crate already declares the host's `write` and `abort` for other slices, and a second declaration of one symbol
/// with a different pointer type is a compile error rather than a second way to say the same thing.
pub fn name(which: &'static str) -> ! {
    use std::io::Write;
    let mut err = std::io::stderr();
    let _ = err.write_all(b"anyandroid: this object called ");
    let _ = err.write_all(which.as_bytes());
    let _ = err.write_all(b", which this shim does not provide\n");
    let _ = err.flush();
    std::process::abort()
}
