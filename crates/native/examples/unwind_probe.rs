//! What a guest sees today when it unwinds across a boundary we inserted.
//!
//! A4 puts thunks between System V and Windows calling conventions, and the hazard named in the plan is a guest that
//! unwinds across one. Before a thunk exists, this probe measures the answer we already have: it loads
//! `fixtures/thunk/unwind-guest.cpp` - a guest whose exported function raises a C++ exception - and calls it from a Rust
//! frame, so the throw has to cross the boundary this tree's loader inserted. Whatever happens is the current answer,
//! and the row that runs it prints it as a frontier line rather than as a pass or a fail
//! (docs/DECISIONS.md entry 399).

use anyandroid_native::{inspect, register_host_module, shim, Image, SysV2};

fn main() {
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
    let frames = unsafe { walk() };
    println!("unwind-probe: the guest's walk reported {frames} frame(s)");
    let throwing: SysV2 = unsafe {
        std::mem::transmute::<usize, SysV2>(image.symbol("guest_throws").expect("guest_throws").0)
    };
    println!("unwind-probe: calling guest_throws from a Rust frame");
    let returned = unsafe { throwing(1, 0) };
    println!("unwind-probe: guest_throws returned {returned}, so the exception did not leave it");
}
