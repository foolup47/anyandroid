//! Resolve a released object's imports against the host's own libraries (A2's first row).
//!
//!     resolve_real <object>
//!
//! The resolver in `relocate.rs` answers every import with an address this probe chose, which is enough to check the
//! loader's arithmetic and nothing else: it cannot tell a right answer from a wrong one. This probe asks the platform
//! instead. Every import is looked up with `dlsym(RTLD_DEFAULT, name)`, and the object is then loaded through the real
//! `map::load` with a resolver that returns the platform's address when it has one and a synthetic one when it does
//! not, so the slots that name a libc, libm or libdl symbol are checked against the address the host itself would give.
//!
//! The classes are printed separately and the total last, because the number that matters is not "348 imports" but how
//! many of them are answered by the platform, how many are synthetic, and which names look resolved but are not the
//! same function the guest asked for.

use anyandroid_loader::elf::{Object, Relocation};
use anyandroid_loader::map::{load, Memory};
use anyandroid_loader::platform::Pages;
use std::collections::BTreeMap;
use std::ffi::CString;

const SYNTHETIC_BASE: u64 = 0x7f00_0000_0000;

/// The platform's answer for a name, or None when it has none.
///
/// On unix this is `dlsym(RTLD_DEFAULT, name)`: a null handle, which searches every library loaded into the process.
/// On Windows the same idea is a module walk, because `GetProcAddress` takes one module rather than a search order -
/// the main module first, then the C runtime and the system libraries a guest's imports would name. The two are not
/// the same scope, and the row prints its class counts per host rather than pretending they are.
#[cfg(unix)]
fn platform(name: &str) -> Option<u64> {
    use std::ffi::{c_char, c_void};

    extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }

    let text = CString::new(name).ok()?;
    let found = unsafe { dlsym(std::ptr::null_mut(), text.as_ptr()) };
    (!found.is_null()).then_some(found as u64)
}

#[cfg(windows)]
fn platform(name: &str) -> Option<u64> {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleA(name: *const u8) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    }

    let text = CString::new(name).ok()?;
    // The main module, then the libraries whose exports a guest's libc and libm imports would come from.
    let modules: [*const u8; 5] = [
        std::ptr::null(),
        c"ucrtbase.dll".as_ptr() as *const u8,
        c"msvcrt.dll".as_ptr() as *const u8,
        c"kernel32.dll".as_ptr() as *const u8,
        c"ntdll.dll".as_ptr() as *const u8,
    ];
    for module in modules {
        let handle = unsafe { GetModuleHandleA(module) };
        if handle.is_null() {
            continue;
        }
        let found = unsafe { GetProcAddress(handle, text.as_ptr() as *const u8) };
        if !found.is_null() {
            return Some(found as u64);
        }
    }
    None
}

/// Names this object may import under a bionic spelling that the host spells differently. The alias is what the host
/// would answer to; an empty alias means the host has no equivalent and the name has to be implemented rather than
/// forwarded. This is the family the census names, kept here so the row prints it rather than the entry claiming it.
fn alias(name: &str) -> Option<&'static str> {
    Some(match name {
        "__errno" => "__errno_location",
        "__ctype_get_mb_cur_max" => "__ctype_get_mb_cur_max",
        "__xstat" | "__xstat64" => "__xstat",
        "__lxstat" | "__lxstat64" => "__lxstat",
        "__fxstat" | "__fxstat64" => "__fxstat",
        "__sF" => "",
        "strlcpy" | "strlcat" => "",
        "arc4random" | "arc4random_buf" | "arc4random_uniform" => "",
        "__cxa_thread_atexit_impl" => "__cxa_thread_atexit_impl",
        _ => return None,
    })
}

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("usage: resolve_real <object>");
        std::process::exit(2)
    });
    let data = std::fs::read(&path).expect("the object is readable");
    let object = Object::parse(data).expect("the object parses");

    let imports = object.imports();
    let mut addresses: BTreeMap<String, u64> = BTreeMap::new();
    let mut on_platform = 0usize;
    let mut synthetic = 0usize;
    for (index, name) in imports.iter().enumerate() {
        match platform(name) {
            Some(address) => {
                on_platform += 1;
                addresses.insert(name.clone(), address);
            }
            None => {
                synthetic += 1;
                addresses.insert(name.clone(), SYNTHETIC_BASE + 16 * (index as u64 + 1));
            }
        }
    }
    println!(
        "resolve_real: {} import(s): {} answered by the platform, {} synthetic",
        imports.len(),
        on_platform,
        synthetic
    );

    let resolve = |name: &str| addresses.get(name).copied();
    let mut pages = Pages::new();
    let loaded = match load(&object, &mut pages, &resolve) {
        Ok(loaded) => loaded,
        Err(error) => {
            println!("resolve_real: the load failed: {}", error);
            std::process::exit(1);
        }
    };

    let mut checked: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut mismatched = 0usize;
    for relocation in &object.relocations {
        let at = match loaded.base.checked_add(relocation.at()) {
            Some(at) => at,
            None => {
                println!(
                    "resolve_real: the slot at 0x{:x} is past the end of the address space",
                    relocation.at()
                );
                std::process::exit(1);
            }
        };
        let (kind, expected) = match relocation {
            Relocation::Relative { addend, .. } => ("RELATIVE", loaded.base.wrapping_add(*addend)),
            Relocation::Absolute { name, addend, .. } => {
                let symbol = symbol_address(&object, &loaded.base, &resolve, name);
                let class = if platform(name).is_some() {
                    "R_X86_64_64/platform"
                } else {
                    "R_X86_64_64/synthetic"
                };
                (class, symbol.wrapping_add(*addend as u64))
            }
            Relocation::Symbol { name, .. } => {
                let class = if platform(name).is_some() {
                    "GLOB_DAT/JUMP_SLOT/platform"
                } else {
                    "GLOB_DAT/JUMP_SLOT/synthetic"
                };
                (class, symbol_address(&object, &loaded.base, &resolve, name))
            }
            Relocation::ModuleId { .. } => ("DTPMOD64", 1),
            Relocation::ModuleOffset { name, addend, .. } => (
                "DTPOFF64",
                object
                    .symbol(name)
                    .map(|symbol| symbol.value.wrapping_add(*addend as u64))
                    .unwrap_or(0),
            ),
            Relocation::ThreadPointerOffset { .. } | Relocation::Descriptor { .. } => continue,
        };
        let mut word = [0u8; 8];
        if let Err(error) = pages.read(at, &mut word) {
            println!(
                "resolve_real: the slot at 0x{:x} could not be read back: {}",
                at, error
            );
            std::process::exit(1);
        }
        let got = u64::from_le_bytes(word);
        if got != expected {
            mismatched += 1;
            if mismatched <= 5 {
                println!(
                    "resolve_real: the {} slot at 0x{:x} holds 0x{:x}, and the platform's answer says 0x{:x}",
                    kind, at, got, expected
                );
            }
        }
        *checked.entry(kind).or_insert(0) += 1;
    }

    for (kind, count) in &checked {
        println!("resolve_real: {} {} slot(s) checked", kind, count);
    }
    println!(
        "resolve_real: {} slot(s) checked, {} mismatched",
        checked.values().sum::<usize>(),
        mismatched
    );

    // The names that look resolved and are not the same function, printed whether or not this object imports them.
    let mut seen_alias = 0usize;
    for name in &imports {
        let Some(alias) = alias(name) else { continue };
        seen_alias += 1;
        if alias.is_empty() {
            println!(
                "resolve_real: {} is imported and the host has no equivalent; it has to be implemented, not forwarded",
                name
            );
        } else {
            match platform(alias) {
                Some(_) => println!(
                    "resolve_real: {} is imported; the host's spelling is {}",
                    name, alias
                ),
                None => println!(
                    "resolve_real: {} is imported; the host has neither it nor {}",
                    name, alias
                ),
            }
        }
    }
    if seen_alias == 0 {
        println!("resolve_real: none of the alias-family names is imported by this object");
    }

    if mismatched > 0 {
        std::process::exit(1);
    }
}

fn symbol_address(
    object: &Object,
    base: &u64,
    resolve: &dyn Fn(&str) -> Option<u64>,
    name: &str,
) -> u64 {
    match object.symbol(name) {
        Some(symbol) => base.wrapping_add(symbol.value),
        None => resolve(name).unwrap_or(0),
    }
}
