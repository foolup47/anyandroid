//! The throw path in this example is POSIX-only - it loads the C++ catch object with dlopen - so a Windows build of it
//! compiles with the unused items allowed rather than failing the lint row; the row itself skips on Windows with its
//! reason (docs/DECISIONS.md entry 436).
#![cfg_attr(not(unix), allow(dead_code, unused_imports, unused_variables))]

//! Does a throw cross the thunk, and which frame catches it?
//!
//! Item 8's other half: the hazard the stage is defined around is a guest that unwinds across a thunk. The host calls a
//! C++ function compiled with exceptions, which calls the guest; the guest raises through libgcc's unwinder; the unwinder
//! walks the guest's frame using the table the row registers, then the frames between, until the C++ personality accepts
//! and its landing pad runs. The row names the frame that caught it (docs/DECISIONS.md entry 436).
//!
//! usage: thunk_throw <guest.so> <catch.so>

use anyandroid_native::{register_host_module, shim, Image};
use std::ffi::{c_int, c_void, CString};

// libgcc's raise is a Unix symbol here: a Windows build must not reference it, or the link fails with LNK2019. So the
// whole throw lives behind cfg(unix) and the Windows build is a stub that prints the reason (docs/DECISIONS.md entry 437).
#[cfg(unix)]
extern "C" {
    /// Raises an exception through libgcc's unwinder; the guest calls this address rather than importing it.
    fn _Unwind_RaiseException(exception: *mut c_void) -> c_int;
}

/// The C++ catch object is loaded with `dlopen`, which is POSIX-only, so these are inside a `cfg(unix)` module and a
/// Windows build does not link them (docs/DECISIONS.md entry 436).
#[cfg(unix)]
mod dl {
    use std::ffi::{c_char, c_int, c_void};
    extern "C" {
        pub fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
        pub fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }
}

const RTLD_NOW: c_int = 2;

static mut RAISE_ADDRESS: usize = 0;
static mut GUEST_RAISE: usize = 0;

/// The call the C++ frame makes: it enters the guest, which raises. Nothing here catches, so the exception has to travel
/// back through this frame to the C++ one.
extern "C" fn call_guest(_arg: *mut c_void) {
    unsafe {
        let raise: unsafe extern "sysv64" fn(usize) -> c_int =
            std::mem::transmute::<usize, unsafe extern "sysv64" fn(usize) -> c_int>(GUEST_RAISE);
        raise(RAISE_ADDRESS);
    }
}

#[cfg(unix)]
fn eh_frame_range(data: &[u8], base: usize) -> Option<(usize, usize)> {
    let shoff = u64::from_le_bytes(data.get(0x28..0x30)?.try_into().ok()?) as usize;
    let shentsize = u16::from_le_bytes(data.get(0x3a..0x3c)?.try_into().ok()?) as usize;
    let shnum = u16::from_le_bytes(data.get(0x3c..0x3e)?.try_into().ok()?) as usize;
    let shstrndx = u16::from_le_bytes(data.get(0x3e..0x40)?.try_into().ok()?) as usize;
    let strtab_at = shoff + shstrndx * shentsize;
    let strtab = u64::from_le_bytes(
        data.get(strtab_at + 0x18..strtab_at + 0x20)?
            .try_into()
            .ok()?,
    ) as usize;
    for index in 0..shnum {
        let at = shoff + index * shentsize;
        let name_at = u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize;
        let mut end = strtab + name_at;
        let mut name = String::new();
        while *data.get(end)? != 0 {
            name.push(*data.get(end)? as char);
            end += 1;
        }
        if name == ".eh_frame" {
            let addr =
                u64::from_le_bytes(data.get(at + 0x10..at + 0x18)?.try_into().ok()?) as usize;
            let size =
                u64::from_le_bytes(data.get(at + 0x20..at + 0x28)?.try_into().ok()?) as usize;
            return Some((base + addr, size));
        }
    }
    None
}

#[cfg(unix)]
mod frame_info {
    extern "C" {
        /// Registers a frame table with libgcc; `object` is libgcc's bookkeeping, five pointers the caller owns.
        pub fn __register_frame_info(begin: *const u8, object: *mut u8);
    }
    pub static mut OBJECT: [usize; 5] = [0; 5];
}

#[cfg(unix)]
fn main() {
    let mut args = std::env::args().skip(1);
    let guest_path = match args.next() {
        Some(path) => path,
        None => {
            eprintln!("thunk-throw: usage: thunk_throw <guest.so> <catch.so>");
            std::process::exit(2);
        }
    };
    let catch_path = match args.next() {
        Some(path) => path,
        None => {
            eprintln!("thunk-throw: usage: thunk_throw <guest.so> <catch.so>");
            std::process::exit(2);
        }
    };
    println!("thunk-throw: host {}", std::env::consts::OS);
    let data = match std::fs::read(&guest_path) {
        Ok(data) => data,
        Err(e) => {
            println!("thunk-throw: the guest {guest_path} could not be read: {e}");
            std::process::exit(2);
        }
    };
    let facts = match anyandroid_native::inspect(&data) {
        Ok(facts) => facts,
        Err(e) => {
            println!("thunk-throw: the guest is not an ELF object this loader reads: {e}");
            std::process::exit(2);
        }
    };
    for name in &facts.needed {
        register_host_module(name);
    }
    let image = match Image::load_with(&guest_path, data.clone(), &shim::table()) {
        Ok(image) => image,
        Err(e) => {
            println!("thunk-throw: the guest did not load: {e}");
            std::process::exit(2);
        }
    };
    let guest_raise = match image.symbol("guest_raise") {
        Ok(address) => address.0,
        Err(e) => {
            println!("thunk-throw: guest_raise is not in the guest: {e}");
            std::process::exit(2);
        }
    };
    unsafe {
        GUEST_RAISE = guest_raise;
        RAISE_ADDRESS = _Unwind_RaiseException as *const () as usize;
    }
    // The guest's own frame table is registered first, because the unwinder has to walk the guest's frame to get anywhere.
    // THUNK_THROW_NO_REGISTER is the negative control: without the table the catch must not happen
    // (docs/DECISIONS.md entry 436).
    let _registering = std::env::var("THUNK_THROW_NO_REGISTER").is_err();
    #[cfg(unix)]
    unsafe {
        #[cfg(unix)]
        let registering = _registering;
        if !registering {
            println!("thunk-throw: the guest's frame table is deliberately not registered, which the catch must not survive");
        }
        if registering {
            match eh_frame_range(&data, image.base) {
                Some((start, length)) => {
                    frame_info::__register_frame_info(
                        start as *const u8,
                        std::ptr::addr_of_mut!(frame_info::OBJECT) as *mut u8,
                    );
                    println!("thunk-throw: registered the guest's own .eh_frame at {start:#x}, {length} byte(s)");
                }
                None => println!(
                    "thunk-throw: the guest carries no .eh_frame section this probe could find"
                ),
            }
        }
    }
    // The catch object is loaded with dlopen, so the whole throw runs on a host that has it; a Windows build compiles
    // this example and prints why it cannot measure (docs/DECISIONS.md entry 436).
    #[cfg(unix)]
    {
        // The C++ catch object, and the frame that will have to accept the exception.
        let catch_path_c = match CString::new(catch_path.clone()) {
            Ok(value) => value,
            Err(_) => {
                println!("thunk-throw: the catch object path has a nul byte");
                std::process::exit(2);
            }
        };
        let handle = unsafe { dl::dlopen(catch_path_c.as_ptr(), RTLD_NOW) };
        if handle.is_null() {
            println!("thunk-throw: the catch object {catch_path} did not load");
            std::process::exit(2);
        }
        let symbol = CString::new("catch_around").expect("no nul");
        let catch_around = unsafe { dl::dlsym(handle, symbol.as_ptr()) };
        if catch_around.is_null() {
            println!("thunk-throw: the catch object exports no catch_around");
            std::process::exit(2);
        }
        let catch_around: extern "C" fn(extern "C" fn(*mut c_void), *mut c_void) -> c_int =
            unsafe { std::mem::transmute(catch_around) };
        println!(
        "thunk-throw: the catch frame is catch_around at {:#x}, compiled by the C++ compiler with exceptions, so its FDE carries a personality pointer and a landing pad",
        catch_around as *const () as usize
    );
        let caught = catch_around(call_guest, std::ptr::null_mut());
        println!("thunk-throw: catch_around returned {caught}, and 1 means the C++ frame caught the guest's exception");
        if caught != 1 {
            println!("thunk-throw: FAILED: the exception did not reach the C++ catch frame, so it did not cross the thunk");
            std::process::exit(1);
        }
        println!("thunk-throw: the exception crossed the guest's frame and the frames between, and the C++ frame caught it");
    }
    #[cfg(not(unix))]
    println!("thunk-throw: this probe loads its catch object with dlopen, which this host does not have, so nothing was measured");
}

/// A Windows build of this example is a stub: the throw needs libgcc's raise and dlopen, and a reference to either would
/// fail to link there. It says so and exits 0, which is what the row would have printed
/// (docs/DECISIONS.md entry 437).
#[cfg(not(unix))]
fn main() {
    println!(
        "thunk-throw: this host has no libgcc raise and no dlopen, so the throw was not measured"
    );
}
