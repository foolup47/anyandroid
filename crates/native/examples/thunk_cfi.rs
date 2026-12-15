//! Does a stack walk cross the thunk, and can it name the frames on both sides?
//!
//! Item 8 of A4: a thunk between two conventions has to leave frames an unwinder can walk, and the hazard the stage was
//! defined around is a walk that stops at the thunk. Here the host calls the guest, the guest calls back through the
//! thunk, and the walk runs in the host function on the far side - so the frames below it are the thunk and the guest.
//! The walk resolves every address it reports against the objects it knows, and the row fails if the guest frame or the
//! thunk frame is missing from the walk (docs/DECISIONS.md entry 432).
//!
//! usage: thunk_cfi <object>

use anyandroid_native::{register_host_module, shim, Image};

#[cfg(unix)]
mod walk {
    extern "C" {
        pub fn _Unwind_Backtrace(cb: extern "C" fn(*mut u8, *mut u8) -> i32, arg: *mut u8) -> i32;
        pub fn _Unwind_GetIP(ctx: *mut u8) -> usize;
    }
}

static mut FRAMES: [usize; 32] = [0; 32];
static mut FRAME_COUNT: usize = 0;

#[cfg(unix)]
extern "C" fn record(_ctx: *mut u8, _arg: *mut u8) -> i32 {
    unsafe {
        let ip = walk::_Unwind_GetIP(_ctx);
        if FRAME_COUNT < 32 {
            FRAMES[FRAME_COUNT] = ip;
            FRAME_COUNT += 1;
        }
    }
    0
}

static mut GUEST_RANGE: (usize, usize) = (0, 0);
static mut THUNK_PC: usize = 0;
static mut WALK_PC: usize = 0;

/// The far side of the thunk: a host function the guest calls back into, which walks the stack while the guest's frame
/// and the thunk's frame are both below it.
unsafe extern "win64" fn host_walk() -> u64 {
    unsafe {
        FRAME_COUNT = 0;
        #[cfg(unix)]
        walk::_Unwind_Backtrace(record, std::ptr::null_mut());
        FRAME_COUNT as u64
    }
}

/// The thunk: entered with the guest's System V convention and entering the host's Windows function.
unsafe extern "sysv64" fn thunk() -> u64 {
    host_walk()
}

fn main() {
    let object = match std::env::args().nth(1) {
        Some(path) => path,
        None => {
            eprintln!("thunk-cfi: usage: thunk_cfi <object>");
            std::process::exit(2);
        }
    };
    println!("thunk-cfi: host {}", std::env::consts::OS);
    let data = match std::fs::read(&object) {
        Ok(data) => data,
        Err(e) => {
            println!("thunk-cfi: the guest {object} could not be read: {e}");
            std::process::exit(2);
        }
    };
    let facts = match anyandroid_native::inspect(&data) {
        Ok(facts) => facts,
        Err(e) => {
            println!("thunk-cfi: the guest is not an ELF object this loader reads: {e}");
            std::process::exit(2);
        }
    };
    for name in &facts.needed {
        register_host_module(name);
    }
    let image = match Image::load_with(&object, data, &shim::table()) {
        Ok(image) => image,
        Err(e) => {
            println!("thunk-cfi: the guest did not load: {e}");
            std::process::exit(2);
        }
    };
    let guest_walk: unsafe extern "sysv64" fn(usize) -> u64 = match image.symbol("guest_walk") {
        Ok(address) => unsafe {
            std::mem::transmute::<usize, unsafe extern "sysv64" fn(usize) -> u64>(address.0)
        },
        Err(e) => {
            println!("thunk-cfi: guest_walk is not in the guest: {e}");
            std::process::exit(2);
        }
    };
    let guest_pc = image.symbol("guest_walk").map(|a| a.0).unwrap_or(0);
    unsafe {
        GUEST_RANGE = (guest_pc, guest_pc + 4096);
        THUNK_PC = thunk as *const () as usize;
        WALK_PC = host_walk as *const () as usize;
    }
    let seen = unsafe { guest_walk(thunk as *const () as usize) };
    println!("thunk-cfi: the walk reported {seen} frame(s) from inside the guest's call back through the thunk");
    let mut named_guest = false;
    let mut named_thunk = false;
    let mut named_walk = false;
    unsafe {
        let frames = std::ptr::addr_of!(FRAMES) as *const usize;
        for index in 0..(seen as usize).min(32) {
            let ip = *frames.add(index);
            let (guest, thunk, walk) = (GUEST_RANGE.0, THUNK_PC, WALK_PC);
            let name = if ip >= guest && ip < GUEST_RANGE.1 {
                named_guest = true;
                "the guest's own frame"
            } else if ip == thunk || (ip > thunk && ip < thunk + 256) {
                named_thunk = true;
                "the thunk"
            } else if ip == walk || (ip > walk && ip < walk + 512) {
                named_walk = true;
                "the host function on the far side"
            } else {
                "a frame this probe cannot name"
            };
            println!("thunk-cfi: frame {index}: ip {ip:#x} is {name}");
        }
    }
    if !named_guest || !named_thunk {
        println!(
            "thunk-cfi: FAILED: the walk did not cross the thunk - guest frame named: {named_guest}, thunk frame named: {named_thunk}"
        );
        std::process::exit(1);
    }
    println!(
        "thunk-cfi: the walk crossed the thunk and named the guest frame, the thunk and the host function on the far side (host function named: {named_walk})"
    );
}
