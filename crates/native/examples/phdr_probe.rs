//! What a guest's `dl_iterate_phdr` sees, compared with what this loader recorded.
//!
//! An unwinder reads each object's load bias and program headers from `dl_iterate_phdr` to find its frame
//! tables, and a wrong bias unwinds in the wrong place rather than failing. This probe loads
//! `fixtures/thunk/phdr-guest.c`, prints the bias and program-header count this loader recorded for it, and
//! calls the guest's own walk, which prints what the callback was handed and whether the two agree
//! (docs/DECISIONS.md entry 404).

use anyandroid_native::{phdr_modules, register_host_module, shim, Image};

fn main() {
    let object = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "target/thunk/phdr-guest.so".to_string());
    let data = std::fs::read(&object).unwrap_or_else(|e| {
        eprintln!("phdr-probe: {object} could not be read: {e}");
        std::process::exit(2);
    });
    let facts = anyandroid_native::inspect(&data).expect("the guest's headers");
    for name in &facts.needed {
        register_host_module(name);
    }
    let host = shim::table();
    let image = match Image::load_with(&object, data, &host) {
        Ok(image) => image,
        Err(e) => {
            println!("phdr-probe: the guest did not load: {e}");
            std::process::exit(2);
        }
    };
    println!("phdr-probe: {object} loaded, {} bytes", image.size);
    let modules = phdr_modules();
    println!(
        "phdr-probe: the loader recorded {} module(s)",
        modules.len()
    );
    // The registry and the walk are two different questions, and the row reads both: a name the process stands in for is
    // registered and is not a mapped object, so it has no bias and no program headers to hand a callback
    // (docs/DECISIONS.md entry 529).
    println!(
        "phdr-probe: the registry holds {} module(s) and {} of them have program headers",
        anyandroid_native::registered_modules().len(),
        modules.len()
    );
    for (base, name, phdr, phnum) in &modules {
        println!("phdr-probe: recorded {name} bias {base:#x} phdr {phdr:#x} phnum {phnum}");
    }
    let (base, _, _, phnum) = modules
        .last()
        .expect("the guest is registered by the load that just succeeded")
        .clone();
    let walk: unsafe extern "sysv64" fn(usize, usize) -> i64 = unsafe {
        std::mem::transmute::<usize, unsafe extern "sysv64" fn(usize, usize) -> i64>(
            image.symbol("guest_walk_phdr").expect("guest_walk_phdr").0,
        )
    };
    println!("phdr-probe: asking the guest to walk, handing it bias {base:#x} and phnum {phnum}");
    let returned = unsafe { walk(base, phnum) };
    println!("phdr-probe: the guest's walk returned {returned}");
}
