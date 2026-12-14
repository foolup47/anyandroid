//! Load an ELF guest and call into it, on whatever host this is built for.
//!
//! Why it exists: A4 is the System V to Windows thunks, and item 9 is a row that runs a guest on a Windows host. This
//! example is the host half: it loads `fixtures/thunk/windows-guest.c` - an ELF object with no imports - and calls its
//! two exported functions through this tree's loader. On Windows the call is the boundary the stage is about: a System V
//! guest entered from a Windows host. The probe prints which host it is, so a log says which host built the guest, which
//! host loaded it and which host ran each check (docs/DECISIONS.md entry 422).

use anyandroid_native::{register_host_module, shim, Image};

fn main() {
    let object = match std::env::args().nth(1) {
        Some(path) => path,
        None => {
            eprintln!("windows-guest: usage: windows_guest <object>");
            std::process::exit(2);
        }
    };
    println!("windows-guest: host {}", std::env::consts::OS);
    let data = match std::fs::read(&object) {
        Ok(data) => data,
        Err(e) => {
            println!("windows-guest: the guest {object} could not be read: {e}");
            std::process::exit(2);
        }
    };
    let facts = match anyandroid_native::inspect(&data) {
        Ok(facts) => facts,
        Err(e) => {
            println!("windows-guest: the guest is not an ELF object this loader reads: {e}");
            std::process::exit(2);
        }
    };
    for name in &facts.needed {
        register_host_module(name);
    }
    let image = match Image::load_with(&object, data, &shim::table()) {
        Ok(image) => image,
        Err(e) => {
            println!("windows-guest: the guest did not load: {e}");
            std::process::exit(2);
        }
    };
    println!(
        "windows-guest: the guest loaded on this host, {} bytes, {} symbols resolved",
        image.size,
        image.resolutions.len()
    );
    let sum: unsafe extern "sysv64" fn(i32, i32) -> i32 = unsafe {
        std::mem::transmute::<usize, unsafe extern "sysv64" fn(i32, i32) -> i32>(
            image.symbol("guest_sum").expect("guest_sum").0,
        )
    };
    let returned = unsafe { sum(2, 40) };
    println!("windows-guest: guest_sum(2, 40) returned {returned}");
    let value = 7i32;
    let deref: unsafe extern "sysv64" fn(*const i32) -> i32 = unsafe {
        std::mem::transmute::<usize, unsafe extern "sysv64" fn(*const i32) -> i32>(
            image.symbol("guest_deref").expect("guest_deref").0,
        )
    };
    let read = unsafe { deref(&value as *const i32) };
    println!("windows-guest: guest_deref(&7) returned {read}");
    if returned == 42 && read == 7 {
        println!(
            "windows-guest: both calls crossed the boundary and returned what the guest computed"
        );
    } else {
        println!(
            "windows-guest: a call crossed the boundary and did not return what the guest computes"
        );
        std::process::exit(1);
    }
}
