//! What a guest sees today when it unwinds across a boundary we inserted.
//!
//! A4 puts thunks between System V and Windows calling conventions, and the hazard named in the plan is a guest that
//! unwinds across one. Before a thunk exists, this probe measures the answer we already have: it loads
//! `fixtures/thunk/unwind-guest.cpp` - a guest whose exported function raises a C++ exception - and calls it from a Rust
//! frame, so the throw has to cross the boundary this tree's loader inserted. Whatever happens is the current answer,
//! and the row that runs it prints it as a frontier line rather than as a pass or a fail
//! (docs/DECISIONS.md entry 399).

use anyandroid_native::{inspect, register_host_module, shim, Image, SysV2};
use std::io::Write;

fn main() {
    // Line buffered on every path: the probe's own lines are what a reader has when the run dies in a call, and a block
    // buffer would hold them until a flush that a killed process never reaches (docs/DECISIONS.md entry 410).
    let _ = std::io::stdout().flush();
    let object = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "target/thunk/unwind-guest.so".to_string());
    let data = std::fs::read(&object).unwrap_or_else(|e| {
        eprintln!("unwind-probe: {object} could not be read: {e}");
        std::process::exit(2);
    });
    let facts = inspect(&data).expect("the guest's headers");
    for name in &facts.needed {
        register_host_module(name);
    }
    let host = shim::table();
    let image = match Image::load_with(&object, data, &host) {
        Ok(image) => image,
        Err(e) => {
            println!("unwind-probe: the guest did not load: {e}");
            std::process::exit(2);
        }
    };
    println!(
        "unwind-probe: {object} loaded, {} bytes, {} symbols resolved",
        image.size,
        image.resolutions.len()
    );
    // Every resolution line, so a record this loader keeps can be read in a log: `version not honoured` is one of
    // them, and a record nobody can see is the same as no record (docs/DECISIONS.md entry 402).
    for resolution in &image.resolutions {
        println!("unwind-probe: resolution {resolution}");
    }
    // The frames this guest can see, printed before anything throws: the caller's own address is printed here so the
    // walk can be compared with it rather than believed (docs/DECISIONS.md entry 406).
    #[inline(never)]
    fn caller_marker() -> usize {
        caller_marker as *const () as usize
    }
    let walk: unsafe extern "sysv64" fn() -> i64 = unsafe {
        std::mem::transmute::<usize, unsafe extern "sysv64" fn() -> i64>(
            image.symbol("guest_backtrace").expect("guest_backtrace").0,
        )
    };
    let guest_base = anyandroid_native::phdr_modules()
        .last()
        .map(|(base, _, _, _)| *base)
        .unwrap_or(0);
    println!(
        "unwind-probe: the guest is mapped at {guest_base:#x} for {} bytes",
        image.size
    );
    let marker = caller_marker();
    println!("unwind-probe: the caller's frame is in the function at {marker:#x}");
    // A stack deeper than two, because two frames agree by luck (docs/DECISIONS.md entry 407). Each level prints its
    // own address so the walk's frames can be compared with frames whose address is known.
    #[inline(never)]
    fn level_three(walk: unsafe extern "sysv64" fn() -> i64) -> i64 {
        println!(
            "unwind-probe: level_three is at {:#x}",
            level_three as *const () as usize
        );
        unsafe { walk() }
    }
    #[inline(never)]
    fn level_two(walk: unsafe extern "sysv64" fn() -> i64) -> i64 {
        println!(
            "unwind-probe: level_two is at {:#x}",
            level_two as *const () as usize
        );
        level_three(walk)
    }
    #[inline(never)]
    fn level_one(walk: unsafe extern "sysv64" fn() -> i64) -> i64 {
        println!(
            "unwind-probe: level_one is at {:#x}",
            level_one as *const () as usize
        );
        level_two(walk)
    }
    let frames = level_one(walk);
    println!("unwind-probe: the guest's walk reported {frames} frame(s)");
    // The guest's own catch, which needs nothing from this tree's frames: if this fails, the unwinder is not healthy and
    // the boundary measurement below says nothing (docs/DECISIONS.md entry 407).
    let caught: unsafe extern "sysv64" fn(i64) -> i64 = unsafe {
        std::mem::transmute::<usize, unsafe extern "sysv64" fn(i64) -> i64>(
            image
                .symbol("guest_throws_caught")
                .expect("guest_throws_caught")
                .0,
        )
    };
    let value = unsafe { caught(3) };
    println!("unwind-probe: a throw caught inside the guest returned {value}");
    let throwing: SysV2 = unsafe {
        std::mem::transmute::<usize, SysV2>(image.symbol("guest_throws").expect("guest_throws").0)
    };
    println!("unwind-probe: calling guest_throws from a Rust frame");
    let returned = unsafe { throwing(1, 0) };
    println!("unwind-probe: guest_throws returned {returned}, so the exception did not leave it");
}
