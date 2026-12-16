//! Does the guest's own unwinder cross a thunk we inserted?
//!
//! Item 10 of A4. The guest carries its own unwinder - it is linked against a static libstdc++ and libgcc - and the thunk
//! between System V and the Windows convention is emitted here as bytes with no compiler table of its own, so the only
//! description of its frame is the CIE and FDE this module writes and registers through the guest's own
//! `__register_frame_info`. The throw is raised by the guest's own `__cxa_throw`, so the walk that has to cross the thunk
//! is the guest's own (docs/DECISIONS.md entry 459).
//!
//! usage: thunk_raise <guest.so>
mod raise {
    use anyandroid_native::unwind::{register, translate};
    use anyandroid_native::{register_host_module, shim, Image};
    use std::sync::atomic::{AtomicUsize, Ordering};

    // The thunk: System V in, because the guest calls it, and Windows out, because what it calls is the guest's own
    // `guest_far`, which is compiled with the Microsoft convention. It is written here as bytes with no `.cfi`
    // directives on purpose: a compiler table would describe this frame, and then the row could not tell the FDE it
    // registered from a table the compiler had already written (docs/DECISIONS.md entry 459).
    //
    // The allocation is 0x28: thirty-two bytes of shadow space and eight to keep rsp 16-byte aligned at the call, which
    // is what the Windows convention requires of the caller.
    //
    // The two blocks are the same instructions; the difference is `.type` and `.size`, which are ELF directives that name
    // the symbol's type and extent for ELF tooling. COFF has no such directives - the MSVC assembler refuses `.type`
    // with "expected absolute expression" and `.size` with "unknown directive" - so they are written for ELF and omitted
    // for Windows, where the symbol's extent comes from the FDE this probe emits and registers
    // (docs/DECISIONS.md entry 462).
    #[cfg(not(target_os = "windows"))]
    core::arch::global_asm!(
        ".text",
        ".globl our_thunk",
        ".type our_thunk,@function",
        "our_thunk:",
        "sub $0x28, %rsp",
        "mov OUR_THUNK_TARGET(%rip), %rax",
        "call *%rax",
        "add $0x28, %rsp",
        "ret",
        ".size our_thunk, .-our_thunk",
        options(att_syntax)
    );
    #[cfg(target_os = "windows")]
    core::arch::global_asm!(
        ".text",
        ".globl our_thunk",
        "our_thunk:",
        "sub $0x28, %rsp",
        "mov OUR_THUNK_TARGET(%rip), %rax",
        "call *%rax",
        "add $0x28, %rsp",
        "ret",
        options(att_syntax)
    );

    /// The address the thunk calls, which the run sets to the guest's own Windows-convention entry point.
    #[no_mangle]
    pub static OUR_THUNK_TARGET: AtomicUsize = AtomicUsize::new(0);

    /// How many lines the guest wrote through this probe rather than through its own write syscall, counted so the row can
    /// show the writer was used rather than assume it (docs/DECISIONS.md entry 476).
    pub static GUEST_LINES: AtomicUsize = AtomicUsize::new(0);

    /// The writer this probe installs in the guest: the guest hands over the bytes and this writes them, so no syscall of
    /// the guest's is on the path a host may not service.
    unsafe extern "sysv64" fn guest_writer(text: *const u8, length: usize) {
        GUEST_LINES.fetch_add(1, Ordering::SeqCst);
        let bytes = unsafe { std::slice::from_raw_parts(text, length) };
        use std::io::Write;
        let mut err = std::io::stderr();
        let _ = err.write_all(bytes);
        let _ = err.flush();
    }

    extern "C" {
        fn our_thunk();
    }

    /// The bookkeeping libgcc keeps for one registered table: five pointers on this ABI, and the caller owns them, so
    /// they outlive the call.
    static mut GUEST_OBJECT: [usize; 8] = [0; 8];
    static mut THUNK_OBJECT: [usize; 8] = [0; 8];

    /// A header: version 1, `prolog` bytes of prologue, `count` codes, no frame register, then the codes.
    fn header(prolog: u8, codes: &[u16]) -> Vec<u8> {
        let mut bytes = vec![0x01, prolog, codes.len() as u8, 0x00];
        for code in codes {
            bytes.extend_from_slice(&code.to_le_bytes());
        }
        bytes
    }

    /// A code word: offset, operation, info.
    fn code(offset: u8, operation: u8, info: u8) -> u16 {
        u16::from(offset) | (u16::from(operation) << 8) | (u16::from(info) << 12)
    }

    /// Find `.eh_frame` in the file's section headers and return its address in the loaded image and its length.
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

    /// The guest's own mapped range: the lowest and highest address of the segments the loader mapped it with.
    ///
    /// Why: a frame above the thunk has to be shown to be outside the guest's mapping, not merely to carry a tag the guest
    /// could not place. A tag is the guest's opinion about its own code; the mapping is where the loader put the bytes
    /// (docs/DECISIONS.md entry 481).
    fn mapped_range(image: &Image) -> Option<(usize, usize)> {
        let mut lowest = usize::MAX;
        let mut highest = 0usize;
        for segment in &image.segments {
            if segment.memsz == 0 {
                continue;
            }
            lowest = lowest.min(segment.mapped_at);
            highest = highest.max(segment.mapped_at + segment.memsz as usize);
        }
        if lowest == usize::MAX {
            None
        } else {
            Some((lowest, highest))
        }
    }

    fn symbol<T>(image: &Image, name: &str) -> Result<T, String> {
        match image.symbol(name) {
            Ok(address) => Ok(unsafe { std::mem::transmute_copy(&address.0) }),
            Err(e) => Err(format!("{name} is not in the guest: {e}")),
        }
    }

    pub fn run() -> i32 {
        let object = match std::env::args().nth(1) {
            Some(path) => path,
            None => {
                eprintln!("thunk-raise: usage: thunk_raise <guest.so>");
                return 2;
            }
        };
        println!("thunk-raise: host {}", std::env::consts::OS);
        let data = match std::fs::read(&object) {
            Ok(data) => data,
            Err(e) => {
                println!("thunk-raise: the guest {object} could not be read: {e}");
                return 2;
            }
        };
        let facts = match anyandroid_native::inspect(&data) {
            Ok(facts) => facts,
            Err(e) => {
                println!("thunk-raise: the guest is not an ELF object this loader reads: {e}");
                return 2;
            }
        };
        for name in &facts.needed {
            register_host_module(name);
        }
        let image = match Image::load_with(&object, data.clone(), &shim::table()) {
            Ok(image) => image,
            Err(e) => {
                println!("thunk-raise: the guest did not load: {e}");
                return 2;
            }
        };
        let guest_register_frame: unsafe extern "sysv64" fn(*const u8, *mut u8) -> i32 =
            match symbol(&image, "guest_register_frame") {
                Ok(value) => value,
                Err(e) => {
                    println!("thunk-raise: {e}");
                    return 2;
                }
            };
        let guest_throw_across: unsafe extern "sysv64" fn(usize) -> i32 =
            match symbol(&image, "guest_throw_across") {
                Ok(value) => value,
                Err(e) => {
                    println!("thunk-raise: {e}");
                    return 2;
                }
            };
        let guest_walk_here: unsafe extern "sysv64" fn(i32) =
            match symbol(&image, "guest_walk_here") {
                Ok(value) => value,
                Err(e) => {
                    println!("thunk-raise: {e}");
                    return 2;
                }
            };
        let guest_far: usize = match symbol(&image, "guest_far") {
            Ok(value) => value,
            Err(e) => {
                println!("thunk-raise: {e}");
                return 2;
            }
        };
        // The writer, before anything the guest writes: a host that services no write syscall for a guest still sees
        // every line the guest reports, because the guest calls this probe instead (docs/DECISIONS.md entry 476).
        if std::env::var("THUNK_RAISE_NO_WRITER").is_ok() {
            println!("thunk-raise: no writer is installed, so the guest's lines go through its own write syscall");
        } else if let Ok(set_writer) =
            symbol::<unsafe extern "sysv64" fn(usize)>(&image, "guest_set_writer")
        {
            unsafe { set_writer(guest_writer as *const () as usize) };
            println!("thunk-raise: the guest's writer is installed, so every line it writes comes through this probe");
        } else {
            println!("thunk-raise: the guest exports no guest_set_writer, so its lines go through its own write syscall");
        }
        // The syscall probe, when the row asks for it: one line through the guest's own write(2) and nothing else, so the
        // row can tell a host that services that syscall from one that does not. It is asked for separately from the throw
        // so a run that measures unwinding is not changed by it (docs/DECISIONS.md entry 478).
        if std::env::var("THUNK_RAISE_SYSCALL_PROBE").is_ok() {
            match symbol::<unsafe extern "sysv64" fn(usize)>(&image, "guest_write_via_syscall") {
                Ok(probe) => {
                    let line =
                        b"unwind-guest: syscall probe: a line through the guest's own write(2)\n\0";
                    unsafe { probe(line.as_ptr() as usize) };
                    println!("thunk-raise: the syscall probe was called, so the guest wrote one line through its own write(2)");
                }
                Err(e) => {
                    println!("thunk-raise: the syscall probe did not run, because {e}");
                    return 3;
                }
            }
        }
        OUR_THUNK_TARGET.store(guest_far, Ordering::SeqCst);
        let thunk = our_thunk as *const () as usize;
        println!(
            "thunk-raise: the thunk is at {thunk:#x}, emitted by this probe with no table of its own, and it calls the guest's Windows frame at {guest_far:#x}"
        );
        // The guest's own table, registered through the guest's own wrapper: a table registered with the host's libgcc
        // would be invisible to the walker that runs inside the guest.
        let skip_guest_table = std::env::var("THUNK_RAISE_NO_GUEST_TABLE").is_ok();
        match eh_frame_range(&data, image.base) {
            Some((start, length)) if skip_guest_table => {
                println!("thunk-raise: the guest's own .eh_frame at {start:#x}, {length} byte(s), is deliberately left unregistered, so the guest's frames come from the loader's dl_iterate_phdr");
            }
            Some((start, length)) => {
                let registered = unsafe {
                    guest_register_frame(
                        start as *const u8,
                        std::ptr::addr_of_mut!(GUEST_OBJECT) as *mut u8,
                    )
                };
                println!(
                    "thunk-raise: registered the guest's own .eh_frame at {start:#x}, {length} byte(s), through the guest's own __register_frame_info ({registered})"
                );
            }
            None => {
                println!(
                    "thunk-raise: the guest carries no .eh_frame section this probe could find"
                );
                return 2;
            }
        }
        // Our FDE for the thunk: `sub rsp,0x28` at prologue offset 4, so the CFA is rsp+0x30 from that point on.
        let translated = match translate(&header(0x04, &[code(4, 0x2, 4)])) {
            Ok(translated) => translated,
            Err(e) => {
                println!("thunk-raise: the thunk's header did not translate: {e}");
                return 2;
            }
        };
        let encoded = match translated.encode(thunk as u64, 0x20) {
            Ok(encoded) => encoded,
            Err(e) => {
                println!("thunk-raise: the thunk's frame did not encode: {e}");
                return 2;
            }
        };
        let (table, fde) = register::table(&encoded);
        if std::env::var("THUNK_RAISE_NO_REGISTER").is_ok() {
            println!(
                "thunk-raise: the thunk's FDE at {fde:#x} is deliberately not registered, which the catch must not survive"
            );
        } else {
            let registered = unsafe {
                guest_register_frame(
                    table.as_ptr(),
                    std::ptr::addr_of_mut!(THUNK_OBJECT) as *mut u8,
                )
            };
            println!(
                "thunk-raise: registered the thunk's FDE at {fde:#x}, {table_len} byte(s) of table, through the guest's own __register_frame_info ({registered})",
                table_len = table.len()
            );
        }
        // The rows the walker will read for the thunk's frame, printed before the throw so a walk that goes wrong can
        // be compared with what it was told (docs/DECISIONS.md entry 460).
        println!(
            "thunk-raise: the thunk's frame is {:#x}..{:#x} and its rows are {:?}",
            thunk,
            thunk + 0x20,
            translated.rules
        );
        // What the guest's own lookup answers for the thunk's frame and for a byte past it: the bounded instrument that
        // says whether the walker was ever handed our FDE (docs/DECISIONS.md entry 460).
        if let Ok(guest_find_fde) =
            symbol::<unsafe extern "sysv64" fn(usize) -> usize>(&image, "guest_find_fde")
        {
            for at in [thunk + 0x0d, thunk, thunk + 0x20] {
                let found = unsafe { guest_find_fde(at) };
                println!(
                    "thunk-raise: the guest's own _Unwind_Find_FDE for {at:#x} answered {found:#x}"
                );
            }
        }
        if std::env::var("THUNK_RAISE_WALK_BELOW").is_ok() {
            unsafe { guest_walk_here(1) };
            println!("thunk-raise: the guest will walk its own frames from below the thunk before it raises");
        }
        // The backtrace row's mode: the guest's own walker, run from the guest's frame on the far side of the thunk, with
        // every frame it can see named by the guest itself. The host supplies only the thunk's own range, which the guest
        // cannot know, and reads back what the guest collected (docs/DECISIONS.md entry 480).
        if std::env::var("THUNK_RAISE_WALK").is_ok() {
            let arm: unsafe extern "sysv64" fn(*mut u64, *mut i32, i32, u64, u64) =
                match symbol(&image, "guest_arm_walk") {
                    Ok(value) => value,
                    Err(e) => {
                        println!("thunk-raise: {e}");
                        return 2;
                    }
                };
            let only: unsafe extern "sysv64" fn(i32) = match symbol(&image, "guest_walk_only") {
                Ok(value) => value,
                Err(e) => {
                    println!("thunk-raise: {e}");
                    return 2;
                }
            };
            let count: unsafe extern "sysv64" fn() -> i32 = match symbol(&image, "guest_walk_count")
            {
                Ok(value) => value,
                Err(e) => {
                    println!("thunk-raise: {e}");
                    return 2;
                }
            };
            if std::env::var("THUNK_RAISE_WALK_ONLY").is_ok() {
                unsafe { only(1) };
                println!("thunk-raise: the far-side frame will return after walking instead of raising, so the walk can be read on its own");
            }
            let mut ips = [0u64; 64];
            let mut tags = [0i32; 64];
            unsafe {
                arm(
                    ips.as_mut_ptr(),
                    tags.as_mut_ptr(),
                    64,
                    thunk as u64,
                    thunk as u64 + 0x20,
                )
            };
            let caught = unsafe { guest_throw_across(thunk) };
            let reported = unsafe { count() }.clamp(0, 64) as usize;
            println!(
                "thunk-raise: the guest's own walker reported {reported} frame(s), and each tag below is the guest's own name for it"
            );
            let (guest_lo, guest_hi) = match mapped_range(&image) {
                Some(range) => range,
                None => {
                    println!("thunk-raise: the loader mapped no segment for the guest, so no frame can be placed against its mapping");
                    return 2;
                }
            };
            println!(
                "thunk-raise: the guest's own mapping is {guest_lo:#x}..{guest_hi:#x}, read from the segments the loader mapped it with"
            );
            let mutate = std::env::var("THUNK_RAISE_WALK_MUTATE").is_ok();
            for index in 0..reported {
                let name = match tags[index] {
                    1 => "guest_far",
                    2 => "guest_backtrace",
                    3 => "guest_throw_across",
                    4 => "the thunk",
                    _ => "above the thunk, outside the guest",
                };
                let ip = ips[index] as usize;
                let inside = ip >= guest_lo && ip < guest_hi;
                // The mutation keeps the top frame's tag and IP and forces the mapping test to say inside: the old defect,
                // where "above the thunk, outside the guest" was the default bucket rather than a measurement
                // (docs/DECISIONS.md entry 481).
                let inside = inside || (mutate && index + 1 == reported);
                let where_it_is = if inside {
                    "inside the guest's mapping"
                } else {
                    "outside the guest's mapping"
                };
                println!(
                    "thunk-raise: guest frame {index} ip {ip:#x} in {name}, and its address is {where_it_is}"
                );
            }

            println!("thunk-raise: guest_throw_across returned {caught}");
            return 0;
        }
        println!("thunk-raise: raising through the guest's own unwinder, across the thunk");
        let caught = unsafe { guest_throw_across(thunk) };
        println!("thunk-raise: guest_throw_across returned {caught}");
        println!(
            "thunk-raise: the guest wrote {} line(s) through the writer this probe installed",
            GUEST_LINES.load(Ordering::SeqCst)
        );
        if caught != 4242 {
            println!("thunk-raise: FAILED: the value that crossed is {caught}, not the 4242 the guest raised");
            return 1;
        }
        0
    }
}

fn main() {
    std::process::exit(raise::run());
}
