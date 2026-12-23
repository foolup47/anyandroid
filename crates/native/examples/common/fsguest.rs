//! The guest's `%fs` base, for the rows that call into an object (docs/DECISIONS.md entries 151 to 155).
//!
//! On Windows a process starts with no `%fs` base, and the guard a Bionic object reads at `%fs:0x28` is
//! therefore at address 0x28, which is not mapped. A row that calls into such an object builds the block
//! Bionic would have built, points `%fs` at it, and writes the base again immediately before every call,
//! because a yield takes the base away (entry 153). On a host whose C library owns `%fs` every function here
//! is the call and nothing else, so the same row runs on both hosts and only the readings differ.
//!
//! The handler is the one entry 150 measured on a real Windows run: it writes one line through `WriteFile`
//! from a fixed buffer, because the code that prints it runs in a vectored exception handler and the thread
//! may have faulted holding the standard library's stdout lock.

#[cfg(windows)]
mod handler {
    use anyandroid_native::fault::{self, Buffer, ACCESS_VIOLATION};
    use core::ffi::c_void;
    use core::fmt::Write as _;
    use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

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
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    }

    /// `STD_OUTPUT_HANDLE` and `STD_ERROR_HANDLE`, which are -11 and -12 as the unsigned argument `GetStdHandle` takes.
    const STD_OUTPUT_HANDLE: u32 = 0xffff_fff5;
    const STD_ERROR_HANDLE: u32 = 0xffff_fff4;
    const EXCEPTION_CONTINUE_SEARCH: i32 = 0;

    /// A value no write has recorded, so the handler can tell "no write yet" from a write that read back zero.
    const NOT_RECORDED: u64 = u64::MAX;

    /// The write the call was made under, the object's load base, and the address of the fixture's phase word,
    /// kept so the handler can print them: a call that faults cannot print its own re-written line, because that
    /// line is printed after the call returns (entry 153). Each child is its own process, so these never carry
    /// one child's write into another's, and the handler runs on the faulting thread, which is the thread that
    /// made these stores (entries 157, 158).
    static LAST_BLOCK: AtomicU64 = AtomicU64::new(0);
    static LAST_READ_BACK: AtomicU64 = AtomicU64::new(NOT_RECORDED);
    static LAST_WHAT: AtomicUsize = AtomicUsize::new(0);
    static LAST_WHAT_LEN: AtomicUsize = AtomicUsize::new(0);
    static OBJECT_BASE: AtomicUsize = AtomicUsize::new(0);
    static PHASE_AT: AtomicUsize = AtomicUsize::new(0);

    /// Record the write a call is about to be made under, before the call. The read-back is stored last, and its
    /// being set is what tells the handler there is a write to report.
    pub fn record_write(block: u64, read_back: u64, what: &'static str) {
        LAST_WHAT_LEN.store(what.len(), Ordering::Relaxed);
        LAST_WHAT.store(what.as_ptr() as usize, Ordering::Relaxed);
        LAST_BLOCK.store(block, Ordering::Relaxed);
        LAST_READ_BACK.store(read_back, Ordering::Relaxed);
    }

    /// Where the object was mapped and where the fixture's phase word lives, so a fault can be placed.
    pub fn set_placement(base: usize, phase_at: usize) {
        PHASE_AT.store(phase_at, Ordering::Relaxed);
        OBJECT_BASE.store(base, Ordering::Relaxed);
    }

    /// `EXCEPTION_RECORD` on x64. `repr(C)` supplies the padding after `number_parameters`.
    #[repr(C)]
    pub struct ExceptionRecord {
        code: u32,
        flags: u32,
        record: *mut ExceptionRecord,
        address: *mut c_void,
        number_parameters: u32,
        information: [usize; 15],
    }

    /// `EXCEPTION_POINTERS`: the record, and a context this handler does not read.
    #[repr(C)]
    pub struct ExceptionPointers {
        record: *mut ExceptionRecord,
        context: *mut c_void,
    }

    /// On an access violation, one line naming the faulting instruction, the kind of access, the address it
    /// touched and the `%fs` base as the handler sees it. Any other exception is passed on without a line.
    unsafe extern "system" fn on_fault(pointers: *mut ExceptionPointers) -> i32 {
        if pointers.is_null() || (*pointers).record.is_null() {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        let record = &*(*pointers).record;
        // Every exception, fatal or not, and the %fs base read twice: at the handler's entry and again immediately
        // before it returns. A continuable exception that reaches this handler and leaves the guest running with a base
        // this handler did not preserve is the shape of the race (docs/DECISIONS.md entry 563). Written to stderr with
        // WriteFile, which neither allocates nor buffers.
        let entry_base = super::fs_base();
        let thread = fault::thread_id();
        let mut seen = Buffer::new();
        fault::exception_line(
            &mut seen,
            record.code,
            record.address as usize,
            entry_base,
            super::fs_base(),
            thread,
        );
        write_stderr(seen.as_bytes());
        if record.code != ACCESS_VIOLATION {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        let mut buffer = Buffer::new();
        fault::fault_line(
            &mut buffer,
            record.code,
            record.address as usize,
            record.number_parameters,
            &record.information,
            super::fs_base(),
            fault::thread_id(),
        );
        // The write the call was made under. Evidence and not a check: it is printed on the run that faults, and
        // nothing the row asserts reads it (entries 157, 158).
        let read_back = LAST_READ_BACK.load(Ordering::Relaxed);
        if read_back != NOT_RECORDED {
            let name = LAST_WHAT.load(Ordering::Relaxed);
            let len = LAST_WHAT_LEN.load(Ordering::Relaxed);
            let what = if name == 0 {
                "a call this row did not name"
            } else {
                core::str::from_utf8(unsafe { core::slice::from_raw_parts(name as *const u8, len) })
                    .unwrap_or("a call this row did not name")
            };
            let _ = writeln!(
                buffer,
                "fsguest: the write the last call was made under, for {what}: asked for 0x{:x}, read back 0x{:x}",
                LAST_BLOCK.load(Ordering::Relaxed),
                read_back
            );
        }
        // Where the fault is: the instruction's offset into the object, and how far the fixture had got. Phase 0
        // is the prologue's canary read, so the body never ran; 2 is the epilogue's, so the body ran to its end.
        let base = OBJECT_BASE.load(Ordering::Relaxed);
        if base != 0 {
            let offset = (record.address as usize).wrapping_sub(base);
            let phase_at = PHASE_AT.load(Ordering::Relaxed);
            let phase = if phase_at == 0 {
                u64::MAX
            } else {
                unsafe { *(phase_at as *const u64) }
            };
            let (text, meaning) = match phase {
                0 => ("0", "the prologue's canary read, so the body never ran"),
                1 => ("1", "inside the body, after the prologue's canary read"),
                2 => (
                    "2",
                    "the epilogue's canary read, so the body ran to its end",
                ),
                _ => ("unread", "this row did not read the fixture's phase"),
            };
            let _ = writeln!(
                buffer,
                "fsguest: the faulting instruction is 0x{offset:x} into the object loaded at 0x{base:x}, and the fixture's phase is {text}: {meaning}"
            );
        }
        let bytes = buffer.as_bytes();
        let mut written = 0u32;
        WriteFile(
            GetStdHandle(STD_OUTPUT_HANDLE),
            bytes.as_ptr(),
            bytes.len() as u32,
            &mut written,
            std::ptr::null_mut(),
        );
        EXCEPTION_CONTINUE_SEARCH
    }

    /// Write a handler's line to stderr, with `WriteFile`: no allocation, no lock, no buffer to flush.
    unsafe fn write_stderr(bytes: &[u8]) {
        let mut written = 0u32;
        WriteFile(
            GetStdHandle(STD_ERROR_HANDLE),
            bytes.as_ptr(),
            bytes.len() as u32,
            &mut written,
            std::ptr::null_mut(),
        );
    }

    /// Install the handler first in the chain. Says whether it took.
    pub fn install() -> bool {
        !unsafe { AddVectoredExceptionHandler(1, on_fault) }.is_null()
    }

    /// This module's base, so a faulting instruction can be placed inside the row rather than inside the object.
    pub fn module_base() -> usize {
        unsafe { GetModuleHandleW(std::ptr::null()) as usize }
    }
}

/// Install the fault handler, first in the chain, before any object is loaded. False on a host with no such
/// handler, and the row says so rather than leaving a missing line unexplained.
pub fn install_handler() -> bool {
    #[cfg(windows)]
    {
        handler::install()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Tell the handler where the object was mapped and where the fixture's phase word lives. Does nothing on a
/// host with no such handler.
pub fn set_placement(base: usize, phase_at: usize) {
    #[cfg(windows)]
    {
        handler::set_placement(base, phase_at);
    }
    #[cfg(not(windows))]
    {
        let _ = (base, phase_at);
    }
}

/// The `%fs` base, read with `rdfsbase` so the read does not depend on the base being valid. Zero on a host
/// where the C library owns the register, because the row does not read it there.
#[allow(dead_code)]
pub fn fs_base() -> u64 {
    #[cfg(windows)]
    {
        let base: u64;
        unsafe {
            core::arch::asm!("rdfsbase {}", out(reg) base, options(nostack, nomem));
        }
        base
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// This row's own module base, for placing a faulting instruction inside the row.
#[allow(dead_code)]
pub fn module_base() -> usize {
    #[cfg(windows)]
    {
        handler::module_base()
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// A zeroed page shaped the way Bionic's `__init_tcb` shapes it, with `%fs` pointed at it. None on a host that
/// owns the register itself.
pub fn build_block() -> Option<usize> {
    #[cfg(windows)]
    {
        // The loader establishes the block before it runs an object's start-up code (docs/DECISIONS.md entry 722), so this
        // call is the same call: it returns what is already there rather than building a second one and writing `%fs` twice.
        use anyandroid_native::{sys, tcb};
        if let anyandroid_native::guest_tcb::Tcb::Already(at) =
            anyandroid_native::guest_tcb::ensure()
        {
            println!("the guest's thread control block was already established by the loader at 0x{at:x}");
            return Some(at);
        }
        let block = match sys::alloc(4096) {
            Ok(b) => b,
            Err(e) => {
                println!("the guest's thread control block could not be allocated: {e}");
                return None;
            }
        };
        let dtv = match sys::alloc(4096) {
            Ok(b) => b,
            Err(e) => {
                println!("the guest's thread control block's dtv could not be allocated: {e}");
                return None;
            }
        };
        tcb::init(block, dtv);
        rewrite(block);
        println!(
            "the guest's thread control block: 0x{block:x}, {} slots of {} bytes, the stack guard 0x{:x} at slot {} (0x{:x}), the empty dtv 0x{dtv:x}, read back 0x{:x}",
            tcb::SLOTS,
            tcb::SLOT_SIZE,
            tcb::GUARD,
            tcb::TLS_SLOT_STACK_GUARD,
            tcb::STACK_GUARD_OFFSET,
            fs_base()
        );
        Some(block)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Write `%fs` with `wrfsbase`. Does nothing on a host that owns the register itself.
#[allow(dead_code)]
pub fn rewrite(block: usize) {
    #[cfg(windows)]
    {
        // Through the loader's own writer, not inline here: `sys::write_fs_base` is the one function both this row and
        // the boundary write `%fs` through, so a trace of that function is a trace of every write either of them makes.
        // Writing with inline asm here is what made the first version of the trace a choke point that nothing in this
        // row passed through (docs/DECISIONS.md entry 564).
        anyandroid_native::sys::write_fs_base(block as u64);
    }
    #[cfg(not(windows))]
    {
        let _ = block;
    }
}

/// A call into the object with `%fs` written as late as the instruction sequence allows: the write, the
/// read-back into a variable, the call, and only then the line naming it (entry 153).
pub fn with_guest_fs<T>(block: usize, what: &'static str, call: impl FnOnce() -> T) -> T {
    #[cfg(windows)]
    {
        if block != 0 {
            rewrite(block);
        }
        let read_back = fs_base();
        handler::record_write(block as u64, read_back, what);
        // Printed BEFORE the call and on stderr. The line used to be printed after the call returned, which is
        // why it vanished from the run that faulted: a write made after the call is lost when the call faults,
        // and a lost line reads as though it never existed (docs/DECISIONS.md entry 559). stderr is unbuffered
        // here, so it also survives a crash in the call that follows it.
        eprintln!(
            "%fs re-written with wrfsbase immediately before {what}: asked for 0x{block:x}, read back 0x{read_back:x}, on thread {}",
            anyandroid_native::fault::thread_id()
        );
        call()
    }
    #[cfg(not(windows))]
    {
        let _ = (block, what);
        call()
    }
}
