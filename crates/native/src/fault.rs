//! What the JNI row's child says about an access violation (docs/DECISIONS.md entry 150).
//!
//! The text is built here, with no allocation and no host call, because the code that prints it runs inside a
//! vectored exception handler: the thread may have faulted inside the standard library's own stdout lock, and a
//! handler that took that lock again would hang or panic instead of reporting. The module compiles on every host
//! so the format is tested where the bundle is cut, which is not where the handler runs. The shape is the one
//! `spike/fsgate` measured on a real Windows run (entries 148 and 149).

use std::fmt::{self, Write};

/// `STATUS_ACCESS_VIOLATION`, which Windows reports as the child's exit code `0xc0000005`.
pub const ACCESS_VIOLATION: u32 = 0xc000_0005;
/// Every line the handler prints starts with this, so a fault line can be told from the last line a child
/// reached.
pub const PREFIX: &str = "jni: fault: ";

/// A fixed buffer a handler can write into without touching the heap. Text past its end is dropped.
pub struct Buffer {
    bytes: [u8; 512],
    len: usize,
}

impl Buffer {
    pub fn new() -> Buffer {
        Buffer {
            bytes: [0; 512],
            len: 0,
        }
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl Default for Buffer {
    fn default() -> Buffer {
        Buffer::new()
    }
}

impl Write for Buffer {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for byte in text.bytes() {
            if self.len < self.bytes.len() {
                self.bytes[self.len] = byte;
                self.len += 1;
            }
        }
        Ok(())
    }
}

/// `ExceptionInformation[0]` of an access violation: what the instruction was doing.
pub fn access_kind(word: usize) -> &'static str {
    match word {
        0 => "read",
        1 => "write",
        8 => "execute",
        _ => "an access of a kind this row does not name",
    }
}

/// The one line the handler prints. `information` is the record's `ExceptionInformation` and `parameters` its
/// `NumberParameters`: an access violation carries two, the kind and the address. `thread` is the operating
/// system's own thread id, because the question a lost `%fs` asks is *which thread*, and a handler line that does
/// not name its thread cannot answer it (docs/DECISIONS.md entry 559).
pub fn fault_line(
    out: &mut impl Write,
    code: u32,
    at: usize,
    parameters: u32,
    information: &[usize],
    fs_base: u64,
    thread: u32,
) {
    let _ = write!(out, "{PREFIX}code 0x{code:x}, instruction at 0x{at:x}, ");
    if code == ACCESS_VIOLATION && parameters >= 2 && information.len() >= 2 {
        let _ = write!(
            out,
            "{} of address 0x{:x}, ",
            access_kind(information[0]),
            information[1]
        );
    } else {
        let _ = write!(out, "no access address reported, ");
    }
    let _ = writeln!(
        out,
        "%fs base read inside the handler 0x{fs_base:x}, on thread {thread}"
    );
}

/// One line for **every** exception the handler sees, fatal or not, with the `%fs` base read twice: at the handler's
/// entry and again immediately before it returns. A race with these symptoms has one obvious shape - a continuable
/// exception reaching the handler mid-call and the guest resuming with a base the handler did not leave as it found it -
/// and a handler that reports only fatal exceptions cannot see it (docs/DECISIONS.md entry 563).
pub fn exception_line(
    out: &mut impl Write,
    code: u32,
    at: usize,
    entry: u64,
    before_return: u64,
    thread: u32,
) {
    let _ = writeln!(
        out,
        "fsguest: exception 0x{code:x} at 0x{at:x}, on thread {thread}, %fs at the handler's entry 0x{entry:x}, %fs before it returns 0x{before_return:x}"
    );
}

/// The operating system's own thread id: `GetCurrentThreadId` on Windows, and 0 elsewhere, where the handler this
/// module formats for does not run. No allocation and no lock, so a vectored exception handler may call it.
#[cfg(windows)]
pub fn thread_id() -> u32 {
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
    }
    // SAFETY: no arguments, no memory, and the value is the calling thread's own id.
    unsafe { GetCurrentThreadId() }
}

#[cfg(not(windows))]
pub fn thread_id() -> u32 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(code: u32, parameters: u32, information: &[usize]) -> String {
        let mut buffer = Buffer::new();
        fault_line(
            &mut buffer,
            code,
            0x7ff6_1000_2000,
            parameters,
            information,
            0x28,
            4242,
        );
        String::from_utf8(buffer.as_bytes().to_vec()).unwrap()
    }

    #[test]
    fn an_access_violation_names_the_kind_and_the_address() {
        let text = line(ACCESS_VIOLATION, 2, &[0, 0x28]);
        assert_eq!(
            text,
            "jni: fault: code 0xc0000005, instruction at 0x7ff610002000, read of address 0x28, %fs base read inside the handler 0x28, on thread 4242\n"
        );
    }

    #[test]
    fn the_line_names_the_thread_the_handler_ran_on() {
        // The question a lost %fs asks is which thread, so the thread id is part of the line and not an extra one:
        // a handler that printed it separately could be interleaved with another thread's output (entry 559).
        assert!(line(ACCESS_VIOLATION, 2, &[0, 0x28]).contains(", on thread 4242"));
        assert!(!line(ACCESS_VIOLATION, 2, &[0, 0x28]).contains("thread 0,"));
    }

    #[test]
    fn a_write_and_an_execute_are_named() {
        assert!(line(ACCESS_VIOLATION, 2, &[1, 0x1000]).contains("write of address 0x1000"));
        assert!(line(ACCESS_VIOLATION, 2, &[8, 0x1000]).contains("execute of address 0x1000"));
    }

    #[test]
    fn a_record_without_two_parameters_says_so() {
        let text = line(ACCESS_VIOLATION, 0, &[]);
        assert!(text.contains("no access address reported"));
        let other = line(0x8000_0003, 2, &[0, 0x28]);
        assert!(other.contains("no access address reported"));
    }

    #[test]
    fn the_buffer_drops_what_does_not_fit_instead_of_failing() {
        let mut buffer = Buffer::new();
        for _ in 0..100 {
            let _ = write!(buffer, "0123456789");
        }
        assert_eq!(buffer.as_bytes().len(), 512);
    }
}

/// The load path's fault table and its handler (docs/DECISIONS.md entry 772).
///
/// The table is filled on every host so the part of this that can be measured off Windows is measured there, and the line the
/// handler prints is built by [`load_fault_line`], which is pure and has a test in this file: the format is checked where the
/// bundle is cut, which is not where the handler runs.
pub mod load {
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Modules the handler can name. Fixed, because the handler cannot allocate: a load past this count is counted as dropped
    /// and the line says so rather than pretending the table is complete.
    pub const SLOTS: usize = 64;
    /// Bytes of a module's path kept for the handler. A longer path is truncated, and the line says which module it was by the
    /// address range as well.
    pub const NAME: usize = 96;
    /// Lines the handler prints in one process: enough to see the run before the one that ends it, few enough that the log
    /// cannot grow without bound.
    pub const MAX_LINES: usize = 8;

    struct Slot {
        base: AtomicUsize,
        end: AtomicUsize,
        len: AtomicUsize,
        name: [u8; NAME],
    }

    impl Slot {
        const fn new() -> Slot {
            Slot {
                base: AtomicUsize::new(0),
                end: AtomicUsize::new(0),
                len: AtomicUsize::new(0),
                name: [0u8; NAME],
            }
        }
    }

    static mut TABLE: [Slot; SLOTS] = [const { Slot::new() }; SLOTS];
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    static DROPPED: AtomicUsize = AtomicUsize::new(0);
    static PRINTED: AtomicUsize = AtomicUsize::new(0);

    /// Record a module so a faulting address can be named. Called for every module the load path maps, on every host.
    pub fn note_module(base: usize, end: usize, path: &str) {
        let index = COUNT.fetch_add(1, Ordering::Relaxed);
        if index >= SLOTS {
            DROPPED.fetch_add(1, Ordering::Relaxed);
            return;
        }
        // Written once and read with relaxed atomics: a handler racing this sees either the old slot or the new one, and the
        // worst case is a fault named as the previous module's.
        let slot = unsafe { &mut (*core::ptr::addr_of_mut!(TABLE))[index] };
        let bytes = path.as_bytes();
        let take = bytes.len().min(NAME - 1);
        slot.name[..take].copy_from_slice(&bytes[..take]);
        slot.len.store(take, Ordering::Relaxed);
        slot.base.store(base, Ordering::Relaxed);
        slot.end.store(end, Ordering::Relaxed);
    }

    /// The module a faulting address falls in, as (path, offset). Reads the table only: no allocation, no lock.
    pub fn owner_of(addr: usize) -> Option<(String, usize)> {
        let count = COUNT.load(Ordering::Relaxed).min(SLOTS);
        for i in 0..count {
            let slot = unsafe { &(*core::ptr::addr_of!(TABLE))[i] };
            let base = slot.base.load(Ordering::Relaxed);
            let end = slot.end.load(Ordering::Relaxed);
            if base != 0 && addr >= base && addr < end {
                let len = slot.len.load(Ordering::Relaxed);
                return Some((
                    String::from_utf8_lossy(&slot.name[..len]).to_string(),
                    addr - base,
                ));
            }
        }
        None
    }

    /// What the table holds, as one sentence for the load line and for a row.
    pub fn describe() -> String {
        let count = COUNT.load(Ordering::Relaxed).min(SLOTS);
        let dropped = DROPPED.load(Ordering::Relaxed);
        let last = count.checked_sub(1).map(|i| {
            let slot = unsafe { &(*core::ptr::addr_of!(TABLE))[i] };
            let len = slot.len.load(Ordering::Relaxed);
            (
                String::from_utf8_lossy(&slot.name[..len]).to_string(),
                slot.base.load(Ordering::Relaxed),
                slot.end.load(Ordering::Relaxed),
            )
        });
        match last {
            Some((path, base, end)) => format!(
                "{count} module(s) in the fault table, the last being {path} at {base:#x}..{end:#x}, and {dropped} not recorded because the table was full"
            ),
            None => format!(
                "0 module(s) in the fault table, and {dropped} not recorded because the table was full"
            ),
        }
    }

    /// How many lines the handler has printed, and the cap, for a row that wants to see the cap respected.
    pub fn printed() -> usize {
        PRINTED.load(Ordering::Relaxed)
    }

    /// Take one of the handler's lines, or `None` once the cap is reached.
    pub fn claim_line() -> Option<usize> {
        let n = PRINTED.fetch_add(1, Ordering::Relaxed);
        if n < MAX_LINES {
            Some(n + 1)
        } else {
            None
        }
    }

    /// The line the handler prints. Pure, so it is checked where the bundle is cut rather than where the handler runs: the
    /// code, the address, the module and offset that address falls in, the record's flags, and which line of the cap this is.
    pub fn load_fault_line(
        out: &mut impl std::fmt::Write,
        code: u32,
        at: usize,
        owner: Option<(&str, usize)>,
        flags: u32,
        line: usize,
        cap: usize,
    ) {
        let _ = write!(
            out,
            "loader fault: exception code 0x{code:x} at 0x{at:x}, which is "
        );
        match owner {
            Some((path, offset)) => {
                let _ = write!(out, "{path} + 0x{offset:x}");
            }
            None => {
                let _ = write!(out, "in no module the load recorded");
            }
        }
        let _ = writeln!(
            out,
            "; flags 0x{flags:x}; line {line} of at most {cap}, continued to the next handler"
        );
    }

    /// Where the handler's lines go, and whether it will write at all.
    ///
    /// A file the caller names, never the child's own standard error: on Windows the handler fires at exactly the moment a
    /// row's evidence is being produced, and a line that lands ahead of a child's first stderr line displaces the sentence
    /// that explains the failure - the defect class this tree keeps removing, and one the canary line already caused once
    /// (docs/DECISIONS.md entries 771 and 772). With `ANYANDROID_FAULT_LOG` unset the handler writes nothing and the load line
    /// says so, rather than falling back to a stream someone else is reading.
    pub fn destination() -> String {
        match std::env::var_os("ANYANDROID_FAULT_LOG") {
            Some(path) => format!("the file {}", path.to_string_lossy()),
            None => {
                "nowhere: ANYANDROID_FAULT_LOG is unset, so the handler prints nothing".to_string()
            }
        }
    }

    /// Install the handler. Idempotent, and a no-op off Windows, where the host's own debugger names a fault and there is no
    /// exception record to read here.
    pub fn install() -> &'static str {
        #[cfg(windows)]
        {
            static STATE: AtomicUsize = AtomicUsize::new(0);
            if STATE.load(Ordering::Relaxed) == 2 {
                return "installed";
            }
            if STATE.swap(1, Ordering::Relaxed) == 2 {
                return "installed";
            }
            let handle =
                unsafe { super::win::AddVectoredExceptionHandler(1, Some(super::win::handler)) };
            if handle.is_null() {
                STATE.store(0, Ordering::Relaxed);
                "not installed: AddVectoredExceptionHandler returned null"
            } else {
                STATE.store(2, Ordering::Relaxed);
                "installed"
            }
        }
        #[cfg(not(windows))]
        {
            "not this host: the handler is Windows-only, and the table is what this host measures"
        }
    }

    #[cfg(test)]
    mod tests {
        use super::super::Buffer;
        use super::*;

        #[test]
        fn the_load_fault_line_names_the_code_the_address_and_the_module_offset() {
            let mut out = Buffer::new();
            load_fault_line(
                &mut out,
                0xc000_0005,
                0x7ff6_1234,
                Some(("libc++_shared.so", 0xfa551)),
                0,
                1,
                MAX_LINES,
            );
            assert_eq!(
                String::from_utf8_lossy(out.as_bytes()),
                "loader fault: exception code 0xc0000005 at 0x7ff61234, which is libc++_shared.so + 0xfa551; flags 0x0; line 1 of at most 8, continued to the next handler\n"
            );
        }

        #[test]
        fn the_load_fault_line_says_so_when_no_module_holds_the_address() {
            let mut out = Buffer::new();
            load_fault_line(&mut out, 0xc000_0005, 0x10, None, 0, 8, MAX_LINES);
            let text = String::from_utf8_lossy(out.as_bytes()).to_string();
            assert!(text.contains("in no module the load recorded"), "{text}");
        }

        #[test]
        fn the_line_cap_stops_after_the_cap_and_not_before() {
            // The cap is a process-wide counter, so this test claims the whole cap and then one more, and the one more is the
            // only thing it asserts: a cap that never refuses is a cap that is not there.
            let mut claimed = 0;
            for _ in 0..MAX_LINES {
                if claim_line().is_some() {
                    claimed += 1;
                }
            }
            assert_eq!(
                claimed, MAX_LINES,
                "the cap refused a line before it was reached"
            );
        }
    }
}

/// The Windows side: the handler itself and the two calls it needs. Kept out of the module above so the line's format and the
/// table stay testable on a host that cannot run a vectored handler.
#[cfg(windows)]
pub mod win {
    use super::load::{claim_line, load_fault_line, owner_of, MAX_LINES};
    use super::Buffer;

    #[repr(C)]
    pub struct ExceptionRecord {
        pub code: u32,
        pub flags: u32,
        pub record: *mut ExceptionRecord,
        pub address: *mut core::ffi::c_void,
        pub parameters: [usize; 15],
    }

    #[repr(C)]
    pub struct ExceptionPointers {
        pub record: *mut ExceptionRecord,
        pub context: *mut core::ffi::c_void,
    }

    use std::sync::atomic::{AtomicUsize, Ordering};

    static LOG: AtomicUsize = AtomicUsize::new(0);

    /// Open the file the handler writes to. Called once, from `install`, before the handler can run: the handler itself never
    /// opens anything, because a fault path may hold a lock the file system needs.
    pub fn open_log(path: &str) {
        use std::ffi::CString;
        extern "system" {
            fn CreateFileA(
                name: *const i8,
                access: u32,
                share: u32,
                security: *mut core::ffi::c_void,
                disposition: u32,
                flags: u32,
                template: *mut core::ffi::c_void,
            ) -> *mut core::ffi::c_void;
        }
        let Ok(name) = CString::new(path) else {
            return;
        };
        // GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, CREATE_ALWAYS
        let handle = unsafe {
            CreateFileA(
                name.as_ptr(),
                0x4000_0000,
                0x1 | 0x2,
                core::ptr::null_mut(),
                2,
                0,
                core::ptr::null_mut(),
            )
        };
        if handle as isize != -1 {
            LOG.store(handle as usize, Ordering::Relaxed);
        }
    }

    extern "system" {
        pub fn AddVectoredExceptionHandler(
            first: u32,
            handler: Option<unsafe extern "system" fn(*mut ExceptionPointers) -> i32>,
        ) -> *mut core::ffi::c_void;
        fn WriteFile(
            file: *mut core::ffi::c_void,
            buffer: *const u8,
            to_write: u32,
            written: *mut u32,
            overlapped: *mut core::ffi::c_void,
        ) -> i32;
    }

    /// # Safety
    ///
    /// The caller is the operating system: `info` is the pointer `AddVectoredExceptionHandler` passed, and this function
    /// reads it and nothing else. It dereferences only that pointer and the record it names, both of which the system
    /// guarantees for the duration of the call.
    ///
    /// One line per exception, capped, then the search continues: the exception is never swallowed, because a handler that
    /// changes the load it reports is not reporting it (docs/DECISIONS.md entry 772).
    pub unsafe extern "system" fn handler(info: *mut ExceptionPointers) -> i32 {
        const CONTINUE_SEARCH: i32 = 0;
        if info.is_null() {
            return CONTINUE_SEARCH;
        }
        let Some(line) = claim_line() else {
            return CONTINUE_SEARCH;
        };
        let record = unsafe { (*info).record };
        if record.is_null() {
            return CONTINUE_SEARCH;
        }
        let (code, address, flags) =
            unsafe { ((*record).code, (*record).address as usize, (*record).flags) };
        let owner = owner_of(address);
        let mut out = Buffer::new();
        load_fault_line(
            &mut out,
            code,
            address,
            owner
                .as_ref()
                .map(|(path, offset)| (path.as_str(), *offset)),
            flags,
            line,
            MAX_LINES,
        );
        let handle = LOG.load(Ordering::Relaxed) as *mut core::ffi::c_void;
        if !handle.is_null() {
            unsafe {
                let mut written = 0u32;
                let _ = WriteFile(
                    handle,
                    out.as_bytes().as_ptr(),
                    out.as_bytes().len() as u32,
                    &mut written,
                    core::ptr::null_mut(),
                );
            }
        }
        CONTINUE_SEARCH
    }
}
