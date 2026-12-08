//! A1's acceptance lines, printed by a program rather than asserted in a test: a `.so` we build with a known
//! data layout loads, its constructors run in order, a function in it returns a value only it could produce, and
//! the RELRO page reports what the loader intended, what the hardware holds and the widening between them
//! (docs/PLAN-M6.md's A1, docs/DECISIONS.md entry 121).
//!
//! Why a program and not a test: the rows in `scripts/gate.sh` and in the native-loader workflow read this
//! output, so the lines have to be printed by something that runs on both the Linux job and the Windows job with
//! the same text. A test would be run by cargo with its own harness, and a passing test's output is captured.
//!
//! The fixture is built by `scripts/loader-fixture.sh` and takes no imports, so the resolver here answers
//! nothing: a fixture that needed one would be a different measurement.

use anyandroid_loader::elf::Object;
use anyandroid_loader::map::{load, Memory};
use anyandroid_loader::platform::Pages;
use anyandroid_loader::protect::{self, Protect};

/// The address of an exported symbol once the object is placed at `base`.
fn symbol(object: &Object, base: u64, name: &str) -> u64 {
    object
        .symbols
        .iter()
        .find(|symbol| symbol.defined && symbol.name == name)
        .map(|symbol| base + symbol.value)
        .unwrap_or_else(|| {
            eprintln!("a1: the fixture does not export {name}");
            std::process::exit(2)
        })
}

/// A widening with every address stated as an offset from the load bias, so the line is the same on every run
/// and on both platforms while still naming the region, both protections and both pages that produced them.
fn relative(widening: &protect::Widening, base: u64) -> String {
    format!(
        "region +0x{:x} widened to {}: page +0x{:x} asked for {} and page +0x{:x} asked for {}",
        widening.region - base,
        widening.protect,
        widening.left.0 - base,
        widening.left.1,
        widening.right.0 - base,
        widening.right.1
    )
}

/// What a protection the platform reported means in the loader's own terms, so the hardware's answer can be
/// compared with the union the tracker computed. Unix reports `rwxp`-shaped permissions from `/proc/self/maps`
/// and Windows reports a name from `VirtualQuery`, and both are accepted here rather than one being assumed.
fn held(reported: &str) -> Option<Protect> {
    let reported = reported.trim();
    if reported.len() == 4 {
        let bytes = reported.as_bytes();
        return Some(
            match (bytes[0] == b'r', bytes[1] == b'w', bytes[2] == b'x') {
                (false, _, _) => Protect::NoAccess,
                (true, false, false) => Protect::ReadOnly,
                (true, true, false) => Protect::ReadWrite,
                (true, false, true) => Protect::ExecuteRead,
                (true, true, true) => Protect::ExecuteReadWrite,
            },
        );
    }
    Some(match reported.split_whitespace().next()? {
        "no-access" => Protect::NoAccess,
        "read-only" => Protect::ReadOnly,
        "read-write" => Protect::ReadWrite,
        "read-execute" => Protect::ExecuteRead,
        "read-write-execute" => Protect::ExecuteReadWrite,
        _ => return None,
    })
}

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("usage: a1 <fixture.so>");
        std::process::exit(2)
    });
    let object = Object::parse(std::fs::read(&path).expect("the fixture is readable"))
        .expect("the fixture parses");
    let mut pages = Pages::new();
    let loaded = load(&object, &mut pages, &|_| None).expect("the fixture loads");

    // Every address below is printed as an offset from the load bias, because the reservation's base is the
    // provider's choice and a row that quotes it would differ on every run. The bias itself is printed once, on
    // its own line, so a reader can reconstruct any of them.
    println!(
        "a1: loaded at bias 0x{:x} with a1_data at +0x{:x} and a1_value at +0x{:x}",
        loaded.base,
        symbol(&object, loaded.base, "a1_data") - loaded.base,
        symbol(&object, loaded.base, "a1_value") - loaded.base
    );

    // Every widening the load made, printed from the load's own return value rather than asked for afterwards.
    for widening in &loaded.widenings {
        println!("a1 widening: {}", relative(widening, loaded.base));
    }

    // The known data layout, read back through the reservation the loader wrote into.
    let mut data = [0u8; 32];
    pages
        .read(symbol(&object, loaded.base, "a1_data"), &mut data)
        .expect("the data segment is readable");
    let words: Vec<u64> = data
        .as_chunks::<8>()
        .0
        .iter()
        .map(|word| u64::from_le_bytes(*word))
        .collect();
    let expected = [0x5aa1_c0de_u64, 0x1122_3344, 0x5566_7788, 0x99aa_bbcc];
    if words != expected {
        eprintln!(
            "a1: the data segment holds {:08x?} and the fixture put {:08x?} there",
            words, expected
        );
        std::process::exit(1);
    }
    println!(
        "a1: known data reads {:08x} {:08x} {:08x} {:08x}",
        words[0], words[1], words[2], words[3]
    );

    // The constructors, in the order the loader put them, called by this probe the way a loader calls them.
    for entry in &loaded.init_array {
        let constructor: extern "C" fn() = unsafe { std::mem::transmute(*entry) };
        constructor();
    }
    let mut order = [0u8; 16];
    pages
        .read(symbol(&object, loaded.base, "a1_order"), &mut order)
        .expect("the order array is readable");
    let order: Vec<u64> = order
        .as_chunks::<8>()
        .0
        .iter()
        .map(|word| u64::from_le_bytes(*word))
        .collect();
    println!(
        "a1: {} constructors ran in order: {} {}",
        loaded.init_array.len(),
        order[0],
        order[1]
    );

    // A function in the object, returning a value only it could produce.
    let value: extern "C" fn() -> u64 =
        unsafe { std::mem::transmute(symbol(&object, loaded.base, "a1_value")) };
    println!("a1: a1_value returned 0x{:x}", value());

    // The RELRO row: three separate things, said separately, because a row that reports one of them as if it
    // were another is the failure A1 names.
    let relro = object.relro().expect("the fixture carries PT_GNU_RELRO");
    let page = (loaded.base + relro.vaddr) / protect::PAGE * protect::PAGE;
    let region = page / protect::GRANULARITY * protect::GRANULARITY;
    let intent = loaded
        .protections
        .intended(page)
        .expect("the relro page was named by the load");
    let union = loaded
        .protections
        .hardware(page)
        .expect("the relro page's region was protected");
    println!(
        "a1 relro: the loader intended {} for page +0x{:x}",
        intent,
        page - loaded.base
    );
    println!(
        "a1 relro: the region +0x{:x} holds {} as the union of its pages",
        region - loaded.base,
        union
    );
    let widening = loaded
        .widenings
        .iter()
        .find(|widening| widening.region == region);
    println!(
        "a1 relro: the widening that produced it is {}",
        match widening {
            Some(widening) => relative(widening, loaded.base),
            None => "none: the region holds what its pages asked for".to_string(),
        }
    );
    let reported = match pages.hardware(page) {
        Some(reported) => reported,
        None => {
            eprintln!(
                "a1 relro: the hardware reported nothing for page 0x{:x}",
                page
            );
            std::process::exit(1);
        }
    };
    println!(
        "a1 relro: the hardware holds {} at page +0x{:x}",
        reported,
        page - loaded.base
    );
    match held(&reported) {
        Some(actual) if actual == union => println!("a1 relro: the hardware holds the union"),
        Some(actual) => {
            eprintln!(
                "a1 relro: the hardware holds {} and the union says {}",
                actual, union
            );
            std::process::exit(1);
        }
        None => {
            eprintln!(
                "a1 relro: the hardware's answer {reported:?} is not a protection this probe knows"
            );
            std::process::exit(1);
        }
    }
}
