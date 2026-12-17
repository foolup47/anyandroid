//! The pinned object's own value, computed by this tree's own loader on whatever host this is built for.
//!
//! Why it exists: A5's step 5 proves the value on Linux through `dlopen` and the shim's shared object, which is a Linux
//! mechanism. The claim A5 makes is about the platform this project exists for, so the same call has to be made through
//! the loader that runs there. This example is the host half: it loads the object with `Image::load_with` - the same call
//! `windows_guest` makes for its fixture - resolves the object's imports from the shim's tables, calls the object's own
//! SHA-1 over the object's own `.text` as it is mapped, and prints the digest together with the host that did it.
//!
//! It runs on any host, and the row that drives it prints which host loaded the object, which host ran the call and which
//! host computed the oracle, so a log never leaves a reader guessing (docs/DECISIONS.md entry 493).

use anyandroid_native::{inspect, register_host_module, shim, Image};

fn main() {
    let mut args = std::env::args().skip(1);
    let (object, vaddr, size) = match (args.next(), args.next(), args.next()) {
        (Some(object), Some(vaddr), Some(size)) => (object, vaddr, size),
        _ => {
            eprintln!("luanti-value: usage: luanti_value <object> <text vaddr> <text size>");
            std::process::exit(2);
        }
    };
    let vaddr = match u64::from_str_radix(vaddr.trim_start_matches("0x"), 16) {
        Ok(value) => value as usize,
        Err(e) => {
            println!("luanti-value: the section address is not a hex number: {e}");
            std::process::exit(2);
        }
    };
    let size: usize = match size.parse() {
        Ok(value) => value,
        Err(e) => {
            println!("luanti-value: the section size is not a number: {e}");
            std::process::exit(2);
        }
    };
    println!("luanti-value: host {}", std::env::consts::OS);
    let data = match std::fs::read(&object) {
        Ok(data) => data,
        Err(e) => {
            println!("luanti-value: the object {object} could not be read: {e}");
            std::process::exit(2);
        }
    };
    let facts = match inspect(&data) {
        Ok(facts) => facts,
        Err(e) => {
            println!("luanti-value: the object is not an ELF object this loader reads: {e}");
            std::process::exit(2);
        }
    };
    for name in &facts.needed {
        register_host_module(name);
    }
    // The shim's own shared object as a module, before the guest (docs/DECISIONS.md entry 502): one implementation of the
    // shim surface, registered in the resolution scope, instead of a second registry kept in step with the object the
    // system loader would have used. `ANYANDROID_SHIM` names the file; without it this is the 501 behaviour.
    if let Ok(shim_path) = std::env::var("ANYANDROID_SHIM") {
        let shim_data = match std::fs::read(&shim_path) {
            Ok(bytes) => bytes,
            Err(e) => {
                println!("luanti-value: the shim module {shim_path} could not be read: {e}");
                std::process::exit(2);
            }
        };
        // The shim's own `DT_NEEDED` entries are the host's libraries - libc, libm, libgcc_s - and a name with no module
        // behind it is a refusal in this loader, so they are declared the host's exactly as the guest's are.
        match inspect(&shim_data) {
            Ok(shim_facts) => {
                for name in &shim_facts.needed {
                    register_host_module(name);
                }
            }
            Err(e) => {
                println!("luanti-value: the shim module {shim_path} is not an ELF object this loader reads: {e}");
                std::process::exit(2);
            }
        }
        match Image::load_with(&shim_path, shim_data, &shim::table()) {
            Ok(module) => println!(
                "luanti-value: the shim module loaded as module {}, {} bytes, base {:#x}",
                module.info.id, module.size, module.base
            ),
            Err(e) => {
                println!("luanti-value: the shim module {shim_path} did not load: {e}");
                std::process::exit(2);
            }
        }
    }
    let image = match Image::load_with(&object, data, &shim::table()) {
        Ok(image) => image,
        Err(e) => {
            println!("luanti-value: the object did not load: {e}");
            std::process::exit(2);
        }
    };
    println!(
        "luanti-value: the object loaded on this host, {} bytes, base {:#x}, {} symbols resolved",
        image.size,
        image.base,
        image.resolutions.len()
    );
    let ctor = match image.symbol("_ZN4SHA1C1Ev") {
        Ok(symbol) => symbol.0,
        Err(e) => {
            println!("luanti-value: the object does not export _ZN4SHA1C1Ev: {e}");
            std::process::exit(3);
        }
    };
    let add_bytes = match image.symbol("_ZN4SHA18addBytesEPKcj") {
        Ok(symbol) => symbol.0,
        Err(e) => {
            println!("luanti-value: the object does not export _ZN4SHA18addBytesEPKcj: {e}");
            std::process::exit(3);
        }
    };
    let get_digest = match image.symbol("_ZN4SHA19getDigestEPh") {
        Ok(symbol) => symbol.0,
        Err(e) => {
            println!("luanti-value: the object does not export _ZN4SHA19getDigestEPh: {e}");
            std::process::exit(3);
        }
    };

    // The object's own bytes, where the loader put them.
    let start = image.base + vaddr;
    println!(
        "luanti-value: hashing {size} bytes at {start:#x} = base {:#x} + {vaddr:#x}",
        image.base
    );
    let ctor: unsafe extern "sysv64" fn(*mut u8) = unsafe { std::mem::transmute(ctor) };
    let add_bytes: unsafe extern "sysv64" fn(*mut u8, *const u8, u32) =
        unsafe { std::mem::transmute(add_bytes) };
    let get_digest: unsafe extern "sysv64" fn(*mut u8, *mut u8) =
        unsafe { std::mem::transmute(get_digest) };
    let mut context = [0u8; 512];
    let mut digest = [0u8; 20];
    unsafe {
        ctor(context.as_mut_ptr());
        let mut offset = 0usize;
        while offset < size {
            let chunk = std::cmp::min(1_000_000, size - offset);
            add_bytes(
                context.as_mut_ptr(),
                (start + offset) as *const u8,
                chunk as u32,
            );
            offset += chunk;
        }
        get_digest(context.as_mut_ptr(), digest.as_mut_ptr());
    }
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    println!("luanti-value: host {} computed {hex}", std::env::consts::OS);
}
