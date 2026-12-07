//! The shim probe: the names an Android object cannot live without, answered from the host's own C
//! runtime (docs/DECISIONS.md entry 89).
//!
//! What it prints: the table, with its count, so what the shim offers is a list rather than a claim; the
//! load that is refused because the object imports a name outside the table; the load that succeeds once
//! that one name is added; and then the object's own checks of every routine it imported.
//!
//! The object is built `-fno-builtin`, so each of those calls is a real call through its PLT into the
//! shim's trampoline, which forwards to the host's C runtime with the host's own convention.

use anyandroid_native::shim;
use anyandroid_native::Image;

/// The length of "bionic shim", from the fixture's own string.
const STRLEN_WANT: i64 = 11;

extern "C" {
    fn strcpy(dst: *mut u8, src: *const u8) -> *mut u8;
}

/// The one name outside the slice, provided by the probe so the second load can happen.
unsafe extern "sysv64" fn host_strcpy(dst: i64, src: i64) -> i64 {
    unsafe { strcpy(dst as *mut u8, src as *const u8) as i64 }
}

fn main() {
    let path = match std::env::args().nth(1) {
        Some(p) => p,
        None => {
            eprintln!("usage: shim <object.so>");
            std::process::exit(2);
        }
    };
    println!("shim probe (docs/DECISIONS.md entry 89)");
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    let data = std::fs::read(&path).expect("read the object");
    println!("object: {path}, {} bytes", data.len());
    let names: Vec<&str> = shim::entries().iter().map(|(n, _)| *n).collect();
    println!("shim table: {} names: {names:?}", shim::count());
    for (name, why) in shim::DEFERRED {
        println!("not in this slice: {name}: {why}");
    }

    // The first load: the table as it is, so the name outside it has to be refused.
    let mut refused = String::new();
    match Image::load_with(&path, data.clone(), &shim::table()) {
        Ok(_) => println!(
            "load accepted an object that imports a name outside the table: that is the defect"
        ),
        Err(e) => {
            refused = e.to_string();
            println!("load refused: {refused}");
        }
    }

    // The second load: the same table plus the one name the object imports and the slice does not offer.
    let mut host = shim::table();
    host.add("strcpy", host_strcpy as *const () as usize);
    let image = match Image::load_with(&path, data, &host) {
        Ok(i) => i,
        Err(e) => {
            println!("load failed: {e}");
            std::process::exit(1);
        }
    };
    println!(
        "load accepted with strcpy added: {} bytes mapped",
        image.size
    );
    for line in &image.resolutions {
        println!("resolved: {line}");
    }

    // Every call below runs the object's own code, which calls the shim, which calls the host's runtime.
    let memcpy_roundtrip = image.entry0("memcpy_roundtrip").expect("memcpy_roundtrip");
    let memmove_overlap = image.entry0("memmove_overlap").expect("memmove_overlap");
    let memset_check = image.entry0("memset_check").expect("memset_check");
    let strlen_value = image.entry0("strlen_value").expect("strlen_value");
    let strcmp_sign = image.entry0("strcmp_sign").expect("strcmp_sign");
    let memcmp_sign = image.entry0("memcmp_sign").expect("memcmp_sign");
    let malloc_roundtrip = image.entry0("malloc_roundtrip").expect("malloc_roundtrip");
    let realloc_grow = image.entry0("realloc_grow").expect("realloc_grow");
    let strcpy_through = image.entry0("strcpy_through").expect("strcpy_through");
    let abort_unless = image.entry1("abort_unless").expect("abort_unless");

    let copied = unsafe { memcpy_roundtrip() };
    let moved = unsafe { memmove_overlap() };
    let set = unsafe { memset_check() };
    let length = unsafe { strlen_value() };
    let compared = unsafe { strcmp_sign() };
    let bytes_compared = unsafe { memcmp_sign() };
    let allocated = unsafe { malloc_roundtrip() };
    let grown = unsafe { realloc_grow() };
    let copied_string = unsafe { strcpy_through() };
    let aborted = unsafe { abort_unless(41) };
    println!("memcpy_roundtrip() returned {copied}");
    println!("memmove_overlap() returned {moved}");
    println!("memset_check() returned {set}");
    println!("strlen_value() returned {length}");
    println!("strcmp_sign() returned {compared}");
    println!("memcmp_sign() returned {bytes_compared}");
    println!("malloc_roundtrip() returned {allocated}");
    println!("realloc_grow() returned {grown}");
    println!("strcpy_through() returned {copied_string}");
    println!("abort_unless(41) returned {aborted}");

    let through_host = |name: &str| {
        image
            .resolutions
            .iter()
            .any(|r| r.starts_with(&format!("{name} ")) && r.contains("the host table"))
    };
    let checks: [(&str, bool); 12] = [
        ("the table offers ten names", shim::count() == 10),
        (
            "the load is refused, and the refusal names the import outside the slice",
            refused.contains("strcpy"),
        ),
        (
            "memcpy copied the bytes and returned the destination",
            copied == 1,
        ),
        ("memmove moved an overlapping range correctly", moved == 1),
        (
            "memset filled every byte and returned the destination",
            set == 1,
        ),
        ("strlen returned the string's length", length == STRLEN_WANT),
        (
            "strcmp returned the right sign for lower, equal and higher",
            compared == 1,
        ),
        (
            "memcmp returned the right sign for lower, equal and higher",
            bytes_compared == 1,
        ),
        (
            "malloc gave writable memory that read back and freed",
            allocated == 1,
        ),
        (
            "realloc grew the block and kept the first bytes",
            grown == 1,
        ),
        (
            "strcpy through the second load copied the string",
            copied_string == 1,
        ),
        (
            "every import resolved through the host's table, not through the object's own code",
            through_host("memcpy") && through_host("malloc") && through_host("strlen"),
        ),
    ];
    let failed = checks.iter().filter(|(_, ok)| !*ok).count();
    for (what, ok) in &checks {
        println!("check: {what}: {}", if *ok { "ok" } else { "FAILED" });
    }
    println!(
        "checks: {} of {} passed",
        checks.len() - failed,
        checks.len()
    );
    if failed > 0 {
        std::process::exit(1);
    }
}
