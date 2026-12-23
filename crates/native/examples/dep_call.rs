//! Load an ELF object and call one exported function that takes no arguments, printing what it returns.
//!
//! Why it exists: a guest that imports a name from an image beside it is the case entry 494 is about, and the row that
//! measures it needs to call the guest's own entry point and read the number back. `windows_guest` calls two fixed
//! fixture functions and checks their values; this one takes the symbol from its command line, so the same binary can
//! drive a guest whose dependency is present, one whose dependency defines nothing, and one whose dependency is absent.

use anyandroid_native::{inspect, register_host_module, shim, Image};

fn main() {
    let mut args = std::env::args().skip(1);
    let (object, symbol) = match (args.next(), args.next()) {
        (Some(object), Some(symbol)) => (object, symbol),
        _ => {
            eprintln!("dep-call: usage: dep_call <object> <symbol>");
            std::process::exit(2);
        }
    };
    let data = match std::fs::read(&object) {
        Ok(data) => data,
        Err(e) => {
            println!("dep-call: the object {object} could not be read: {e}");
            std::process::exit(2);
        }
    };
    let facts = match inspect(&data) {
        Ok(facts) => facts,
        Err(e) => {
            println!("dep-call: the object is not an ELF object this loader reads: {e}");
            std::process::exit(2);
        }
    };
    for name in &facts.needed {
        register_host_module(name);
    }
    let image = match Image::load_with(&object, data, &shim::table()) {
        Ok(image) => image,
        Err(e) => {
            println!("dep-call: the object did not load: {e}");
            std::process::exit(2);
        }
    };
    println!(
        "dep-call: the object loaded, {} bytes, {} symbols resolved",
        image.size,
        image.resolutions.len()
    );
    // The arrays the object's own start-up code is called from, printed so a row can tell an empty array from a filled one
    // (docs/DECISIONS.md entry 719).
    println!(
        "dep-call: the object's start-up array holds {} entr(ies), its shutdown array {}",
        image.init_array.len(),
        image.fini_array.len()
    );
    let entry = match image.symbol(&symbol) {
        Ok(symbol) => symbol.0,
        Err(e) => {
            println!("dep-call: the object does not export {symbol}: {e}");
            std::process::exit(3);
        }
    };
    let call: unsafe extern "sysv64" fn() -> i32 = unsafe { std::mem::transmute(entry) };
    let returned = unsafe { call() };
    println!("dep-call: {symbol}() returned {returned}");
}
