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
static mut GUEST_SIZE: usize = 0;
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
    let guest_size = image.symbol_size("guest_walk").unwrap_or(0);
    println!(
        "thunk-cfi: guest_walk is {guest_size} byte(s) by the object's own symbol table, at {guest_pc:#x}"
    );
    unsafe {
        GUEST_RANGE = (guest_pc, guest_pc + guest_size);
        GUEST_SIZE = guest_size;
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
        let total = (seen as usize).min(32);
        for index in 0..total {
            let ip = *frames.add(index);
            // The guest's extent is the object's own st_size, which is a fact about the guest. Our two functions have no
            // symbol table this probe can read, so each frame outside the guest is named by the nearer of the two
            // addresses, with both distances printed: frame 0 is the walk itself and frame 1 is its caller, which is the
            // thunk (docs/DECISIONS.md entry 433).
            let (guest_lo, guest_hi) = GUEST_RANGE;
            let to_thunk = ip.wrapping_sub(THUNK_PC);
            let to_walk = ip.wrapping_sub(WALK_PC);
            if ip >= guest_lo && ip < guest_hi {
                named_guest = true;
                let size = GUEST_SIZE;
                println!("thunk-cfi: frame {index}: ip {ip:#x} is the guest's own frame, inside guest_walk's {size} bytes");
                continue;
            }
            if to_thunk == to_walk {
                println!("thunk-cfi: FAILED: frame {index} at {ip:#x} is the same distance from the thunk and the host function");
                std::process::exit(1);
            }
            let nearer_thunk = to_thunk < to_walk;
            if index == 0 && !nearer_thunk {
                named_walk = true;
                println!("thunk-cfi: frame {index}: ip {ip:#x} is the host function on the far side (+{to_walk} from it, +{to_thunk} from the thunk)");
            } else if index == 1 && nearer_thunk {
                named_thunk = true;
                println!("thunk-cfi: frame {index}: ip {ip:#x} is the thunk (+{to_thunk} from it, +{to_walk} from the host function)");
            } else {
                println!("thunk-cfi: frame {index}: ip {ip:#x} is a frame this probe cannot name (+{to_thunk} from the thunk, +{to_walk} from the host function)");
            }
        }
    }
    if !named_guest || !named_thunk || !named_walk {
        println!(
            "thunk-cfi: FAILED: the walk did not cross the thunk - guest frame named: {named_guest}, thunk frame named: {named_thunk}, host function named: {named_walk}"
        );
        std::process::exit(1);
    }
    println!(
        "thunk-cfi: the walk crossed the thunk and named the guest frame, the thunk and the host function on the far side"
    );
}
