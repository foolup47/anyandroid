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

    /// `STD_OUTPUT_HANDLE`, which is -11 as the unsigned argument `GetStdHandle` takes.
    const STD_OUTPUT_HANDLE: u32 = 0xffff_fff5;
    const EXCEPTION_CONTINUE_SEARCH: i32 = 0;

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
        );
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
        use anyandroid_native::{sys, tcb};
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
        unsafe {
            core::arch::asm!("wrfsbase {}", in(reg) block, options(nostack, nomem));
        }
    }
    #[cfg(not(windows))]
    {
        let _ = block;
    }
}

/// A call into the object with `%fs` written as late as the instruction sequence allows: the write, the
/// read-back into a variable, the call, and only then the line naming it (entry 153).
pub fn with_guest_fs<T>(block: usize, what: &str, call: impl FnOnce() -> T) -> T {
    #[cfg(windows)]
    {
        if block != 0 {
            rewrite(block);
        }
        let read_back = fs_base();
        let out = call();
        println!(
            "%fs re-written with wrfsbase immediately before {what}: asked for 0x{block:x}, read back 0x{read_back:x}"
        );
        out
    }
    #[cfg(not(windows))]
    {
        let _ = (block, what);
        call()
    }
}
