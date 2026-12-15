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

/// The frame information the guest carries, and its registration with the host's libgcc. Registering it is a loader act:
/// what a real guest would get is its own table made visible to the unwinder, so the row prints the address, the length
/// and the symbol range it describes before it walks (docs/DECISIONS.md entry 434).
#[cfg(unix)]
mod frame_info {
    extern "C" {
        /// Removes a frame table again, so a run can show the walk falling back to what it was before registration.
        pub fn __deregister_frame_info(begin: *const u8) -> *mut u8;
        /// Registers a frame table with libgcc. `begin` is the table, and `object` is libgcc's own bookkeeping for it,
        /// five pointers of storage the caller owns; libgcc keeps the address, so both outlive the call.
        pub fn __register_frame_info(begin: *const u8, object: *mut u8);
    }
    /// The object libgcc keeps for a registered table: five pointers on this ABI. Zeroed, which is what a fresh one is.
    pub static mut OBJECT: [usize; 5] = [0; 5];
}

/// Find `.eh_frame` in the file's section headers and return its address in the loaded image and its length.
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
    // The control, in one process and one run: walk before registering, register the guest's own table, walk again,
    // deregister, walk a third time. Three counts in order are what separates "the walk used this table" from "any
    // registration changes the walk" (docs/DECISIONS.md entry 435).
    let first = unsafe { guest_walk(thunk as *const () as usize) };
    println!("thunk-cfi: walk 1, nothing registered: {first} frame(s)");
    #[cfg(unix)]
    let mut registered: Option<usize> = None;
    #[cfg(unix)]
    unsafe {
        match eh_frame_range(&std::fs::read(&object).unwrap_or_default(), image.base) {
            Some((start, length)) => {
                frame_info::__register_frame_info(start as *const u8, std::ptr::addr_of_mut!(frame_info::OBJECT) as *mut u8);
                registered = Some(start);
                println!(
                    "thunk-cfi: registered the guest's own .eh_frame at {start:#x}, {length} byte(s), which describes the guest's code including guest_walk's {guest_size} bytes at {guest_pc:#x}"
                );
            }
            None => println!("thunk-cfi: the guest carries no .eh_frame section this probe could find, so nothing was registered"),
        }
    }
    // The tolerance is exercised by this flag: the expected addresses are moved by the amount given, so a shift larger
    // than the tolerance has to fail the row rather than being a number no run can violate
    // (docs/DECISIONS.md entry 435).
    let shift: isize = std::env::var("THUNK_CFI_SHIFT_EXPECTED")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    if shift != 0 {
        unsafe {
            THUNK_PC = (THUNK_PC as isize + shift) as usize;
            WALK_PC = (WALK_PC as isize + shift) as usize;
        }
        println!("thunk-cfi: the expected addresses are shifted by {shift} bytes, which the tolerance must reject");
    }
    let seen = unsafe { guest_walk(thunk as *const () as usize) };
    println!("thunk-cfi: walk 2, the guest's table registered: {seen} frame(s)");
    #[cfg(unix)]
    if let Some(start) = registered {
        unsafe { frame_info::__deregister_frame_info(start as *const u8) };
        let third = unsafe { guest_walk(thunk as *const () as usize) };
        println!("thunk-cfi: walk 3, after deregistering the guest's table: {third} frame(s)");
        if third != first {
            println!(
                "thunk-cfi: FAILED: the walk after deregistration reported {third} frames and before registration {first}, so the registration is not what moved the count"
            );
            std::process::exit(1);
        }
        if seen <= first {
            println!(
                "thunk-cfi: FAILED: registering the guest's table did not lengthen the walk ({first} before, {seen} after), so it is not the table the unwinder used"
            );
            std::process::exit(1);
        }
        println!("thunk-cfi: the three counts are {first}, {seen}, {third}: the guest's table is what the walk used");
    }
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
                let size = guest_size;
                println!("thunk-cfi: frame {index}: ip {ip:#x} is the guest's own frame, inside guest_walk's {size} bytes");
                continue;
            }
            // The probe's own binary carries no dynamic symbol table this loader reads, so the two host functions have no
            // extent to test against. The names are positional - frame 0 is the walk itself and frame 1 is its caller -
            // and what validates them is that each is the nearer of the two addresses and within the tolerance printed
            // (docs/DECISIONS.md entry 434).
            let nearer_thunk = (to_thunk as isize).abs() < (to_walk as isize).abs();
            let signed_thunk = ip as isize - THUNK_PC as isize;
            let signed_walk = ip as isize - WALK_PC as isize;
            let tolerance = 4096isize;
            if index == 0 && !nearer_thunk {
                named_walk = true;
                if signed_walk.abs() > tolerance {
                    println!("thunk-cfi: FAILED: frame {index} at {ip:#x} is {signed_walk} from the host function, outside the {tolerance} byte tolerance");
                    std::process::exit(1);
                }
                println!("thunk-cfi: frame {index}: ip {ip:#x} is the host function on the far side ({signed_walk} from it, {signed_thunk} from the thunk; named by position, validated by distance, no symbol size available)");
            } else if index == 1 && nearer_thunk {
                named_thunk = true;
                if signed_thunk.abs() > tolerance {
                    println!("thunk-cfi: FAILED: frame {index} at {ip:#x} is {signed_thunk} from the thunk, outside the {tolerance} byte tolerance");
                    std::process::exit(1);
                }
                println!("thunk-cfi: frame {index}: ip {ip:#x} is the thunk ({signed_thunk} from it, {signed_walk} from the host function; named by position, validated by distance, no symbol size available)");
            } else {
                println!("thunk-cfi: frame {index}: ip {ip:#x} is a frame this probe cannot name ({signed_thunk} from the thunk, {signed_walk} from the host function)");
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
