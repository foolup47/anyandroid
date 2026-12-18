//! What the memory says about the object's `.text`, and where a read of it first faults.
//!
//! The run on Windows died inside the hash with the first and last bytes of the range both readable, so the range has a hole
//! in it rather than a short tail (docs/DECISIONS.md entry 547). This module asks the platform for the state of every 4 KB page
//! in the range and prints each run that is not committed and readable, then reads one byte of every page so a page the walk
//! called readable but that faults is named by the fault handler rather than killing the process silently.

#[cfg(windows)]
mod imp {
    use core::ffi::c_void;

    #[repr(C)]
    struct MemoryBasicInformation {
        base: *mut c_void,
        allocation_base: *mut c_void,
        allocation_protect: u32,
        partition_id: u16,
        _pad: u16,
        region_size: usize,
        state: u32,
        protect: u32,
        kind: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn VirtualQuery(
            address: *const c_void,
            buffer: *mut MemoryBasicInformation,
            length: usize,
        ) -> usize;
    }

    fn state_of(address: usize) -> (u32, u32, usize) {
        let mut info = MemoryBasicInformation {
            base: core::ptr::null_mut(),
            allocation_base: core::ptr::null_mut(),
            allocation_protect: 0,
            partition_id: 0,
            _pad: 0,
            region_size: 0,
            state: 0,
            protect: 0,
            kind: 0,
        };
        let wrote = unsafe {
            VirtualQuery(
                address as *const c_void,
                &mut info,
                core::mem::size_of::<MemoryBasicInformation>(),
            )
        };
        if wrote == 0 {
            return (0, 0, 0);
        }
        (info.state, info.protect, info.region_size)
    }

    /// The classification is `anyandroid_native::page_state::classify`'s, so the constants live in one place and a test holds
    /// them rather than a comment (docs/DECISIONS.md entry 549).
    pub fn page_state(address: usize) -> (bool, String) {
        let (state, protect, _) = state_of(address);
        anyandroid_native::page_state::classify(state, protect)
    }
}

#[cfg(unix)]
mod imp {
    pub fn page_state(address: usize) -> (bool, String) {
        let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
        for line in maps.lines() {
            let mut fields = line.split_whitespace();
            let Some(range) = fields.next() else { continue };
            let Some(perms) = fields.next() else { continue };
            let Some((low, high)) = range.split_once('-') else {
                continue;
            };
            let (Ok(low), Ok(high)) = (
                usize::from_str_radix(low, 16),
                usize::from_str_radix(high, 16),
            ) else {
                continue;
            };
            if address >= low && address < high {
                let readable = perms.starts_with('r');
                return (
                    readable,
                    format!(
                        "mapping {low:#x}..{high:#x} perms {perms} ({})",
                        if readable { "readable" } else { "NOT readable" }
                    ),
                );
            }
        }
        (false, "no mapping covers this address".to_string())
    }
}

/// Every run of pages in `start..start + size` that is not readable, then one byte read from every page.
pub fn report(start: usize, size: usize) {
    const PAGE: usize = 4096;
    let end = start + size;
    let mut run_start: Option<usize> = None;
    let mut run_state = String::new();
    let mut runs = 0usize;
    let mut page = start;
    while page < end {
        let (readable, state) = imp::page_state(page);
        if !readable && run_start.is_none() {
            run_start = Some(page);
            run_state = state.clone();
        } else if readable {
            if let Some(began) = run_start.take() {
                println!(
                    "luanti-value: unreadable run at offset {:#x} from the .text start, {:#x} byte(s): {}",
                    began - start,
                    page - began,
                    run_state
                );
                runs += 1;
            }
        }
        page += PAGE;
    }
    if let Some(began) = run_start.take() {
        println!(
            "luanti-value: unreadable run at offset {:#x} from the .text start, {:#x} byte(s): {}",
            began - start,
            end - began,
            run_state
        );
        runs += 1;
    }
    println!(
        "luanti-value: {runs} unreadable run(s) in the range {start:#x}..{end:#x} ({size} byte(s)), and the page-by-page read is next"
    );
    install_fault_report(start);
    let mut skipped = 0usize;
    let mut page = start;
    while page < end {
        // A page the walk called unreadable is reported rather than read: the point of asking the memory is not to die in the
        // answer. A page the walk called readable is read, so a fault there is a fault the walk missed, and the handler names
        // it instead of the process dying silently (docs/DECISIONS.md entry 547).
        let (readable, _) = imp::page_state(page);
        if !readable {
            skipped += 1;
            page += PAGE;
            continue;
        }
        // The offset is printed before the read, so the last line in a log names the page that faulted rather than leaving it to
        // be inferred from a death (docs/DECISIONS.md entry 549).
        println!("luanti-value: reading page at offset {:#x}", page - start);
        let byte = unsafe { std::ptr::read_volatile(page as *const u8) };
        std::hint::black_box(byte);
        page += PAGE;
    }
    println!(
        "luanti-value: every readable page of the range was read one byte at a time without a fault, and {skipped} page(s) the walk called unreadable were skipped"
    );
}

/// The fault handler: on a host where the memory is readable according to the platform and faults anyway, the address is
/// printed rather than the process dying with nothing to say. Installed on unix with `signal`; on Windows the walk's own
/// `VirtualQuery` state is the authority and no read is attempted on a page it does not call committed and readable, so there
/// is nothing for a handler to add there (docs/DECISIONS.md entry 547).
#[cfg(unix)]
fn install_fault_report(text_start: usize) {
    use core::sync::atomic::{AtomicUsize, Ordering};
    static START: AtomicUsize = AtomicUsize::new(0);
    START.store(text_start, Ordering::Relaxed);
    extern "C" {
        fn signal(signum: i32, handler: usize) -> usize;
        #[link_name = "write"]
        fn sys_write(fd: i32, bytes: *const core::ffi::c_void, count: usize) -> isize;
        fn _exit(code: i32) -> !;
    }
    extern "C" fn on_fault(sig: i32, info: *mut u8, _context: *mut u8) {
        // `siginfo_t`'s `si_addr` is the third machine word on x86_64 Linux, after the signal number and errno.
        let address = if info.is_null() {
            0
        } else {
            unsafe { *((info as *const usize).add(2)) }
        };
        let start = START.load(Ordering::Relaxed);
        let line = format!(
            "luanti-value: fault: signal {sig}, address 0x{address:x}, which is offset {:#x} from the .text start at 0x{start:x}\n",
            address.wrapping_sub(start)
        );
        unsafe {
            sys_write(2, line.as_ptr().cast(), line.len());
            _exit(3);
        }
    }
    unsafe {
        signal(11, on_fault as *const () as usize);
    }
}

#[cfg(not(unix))]
fn install_fault_report(_text_start: usize) {}

/// On Windows, a fault inside the hash is reported rather than becoming exit 139: a vectored handler writes the address, the
/// exception code and the chunk the read belonged to, then returns "continue search" so the process ends exactly as it would
/// have. It writes through `WriteFile` from a fixed buffer, because the faulting thread may hold the standard library's stdout
/// lock (docs/DECISIONS.md entries 551 and 150).
#[cfg(windows)]
pub mod win_fault {
    use core::ffi::c_void;
    use core::sync::atomic::{AtomicUsize, Ordering};

    #[repr(C)]
    struct ExceptionRecord {
        code: u32,
        flags: u32,
        record: *mut ExceptionRecord,
        address: *mut c_void,
        number_parameters: u32,
        information: [usize; 15],
    }

    #[repr(C)]
    struct ExceptionPointers {
        record: *mut ExceptionRecord,
        context: *mut c_void,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(which: u32) -> *mut c_void;
        fn WriteFile(
            file: *mut c_void,
            bytes: *const u8,
            count: u32,
            written: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
        fn AddVectoredExceptionHandler(
            first: u32,
            handler: unsafe extern "system" fn(*mut ExceptionPointers) -> i32,
        ) -> *mut c_void;
    }

    const STD_OUTPUT_HANDLE: u32 = 0xffff_fff5;
    const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
    const ACCESS_VIOLATION: u32 = 0xc000_0005;

    /// Where the hash had reached when the fault happened, recorded before each chunk so the handler can name it.
    static AT: AtomicUsize = AtomicUsize::new(0);
    static CHUNK: AtomicUsize = AtomicUsize::new(0);

    pub fn record(at: usize, chunk: usize) {
        AT.store(at, Ordering::Relaxed);
        CHUNK.store(chunk, Ordering::Relaxed);
    }

    unsafe extern "system" fn on_fault(pointers: *mut ExceptionPointers) -> i32 {
        if pointers.is_null() || (*pointers).record.is_null() {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        let record = &*(*pointers).record;
        if record.code != ACCESS_VIOLATION {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        let touched = if record.number_parameters >= 2 {
            record.information[1]
        } else {
            0
        };
        let text = format!(
            "luanti-value: fault: exception 0x{:x} at instruction 0x{:x}, {} of address 0x{:x}, while chunk {} was reading at offset 0x{:x}\n",
            record.code,
            record.address as usize,
            match record.information.first().copied().unwrap_or(255) {
                0 => "read",
                1 => "write",
                8 => "execute",
                _ => "an access",
            },
            touched,
            CHUNK.load(Ordering::Relaxed),
            AT.load(Ordering::Relaxed)
        );
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut written = 0u32;
        WriteFile(
            handle,
            text.as_ptr(),
            text.len() as u32,
            &mut written,
            core::ptr::null_mut(),
        );
        EXCEPTION_CONTINUE_SEARCH
    }

    pub fn install() {
        unsafe {
            AddVectoredExceptionHandler(1, on_fault);
        }
    }
}

#[cfg(not(windows))]
pub mod win_fault {
    pub fn record(_at: usize, _chunk: usize) {}
    pub fn install() {}
}
