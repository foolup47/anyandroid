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
/// `STATUS_STACK_OVERFLOW`, which Windows reports as the child's exit code `0xc00000fd`.
pub const STACK_OVERFLOW: u32 = 0xc000_00fd;
/// Every line the handler prints starts with this, so a fault line can be told from the last line a child
/// reached.
pub const PREFIX: &str = "jni: fault: ";

/// A fixed buffer a handler can write into without touching the heap. Text past its end is dropped.
///
/// The capacity is 4096, and that is a measurement rather than a round number. The overflow line prints up to
/// `OVERFLOW_FRAMES` frames, each with its owner: a Windows module path is the longest owner there is - a scratch path under
/// a user profile runs past 100 - so 24 frames cost up to 3,700 bytes with their offsets and separators, and the sentence
/// around them about 300. At 512 the line was cut mid-token and the next line was written onto its end, which is what the
/// runner reported as `0x151abcloader fault: ...` (docs/DECISIONS.md entry 875); at 2048 the same cut would have come back at
/// 24 frames. Two bytes are held back so the newline always fits, and the tail is reserved before any frame is written, so
/// the count of unprinted frames survives a line that runs out of room (docs/DECISIONS.md entry 877).
pub const CAPACITY: usize = 4096;
/// The bytes a write leaves free, so the terminating newline always has somewhere to go.
const RESERVED: usize = 2;
pub struct Buffer {
    bytes: [u8; CAPACITY],
    len: usize,
}

impl Buffer {
    pub const fn new() -> Buffer {
        Buffer {
            bytes: [0; CAPACITY],
            len: 0,
        }
    }
    /// The bytes to write, always ending in one newline: a line that is cut is a line the next one joins, and the runner
    /// saw exactly that - `0x151abcloader fault:` - when the overflow line filled the buffer before its own `writeln!`
    /// (docs/DECISIONS.md entry 875).
    /// The bytes a writer may still use without eating the reserved newline. A writer that reserves its tail against this
    /// number writes that tail whatever came before it (docs/DECISIONS.md entry 877).
    pub fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.len + RESERVED)
    }
    pub fn as_bytes(&mut self) -> &[u8] {
        // The reserved bytes are why this cannot run out of room: a buffer full to its last byte would leave the newline
        // out, and the next line would be written onto this one's end.
        if self.len > 0 && self.bytes[self.len - 1] != b'\n' && self.len < self.bytes.len() {
            self.bytes[self.len] = b'\n';
            self.len += 1;
        }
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
            if self.len + RESERVED < self.bytes.len() {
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

/// Whether a page the system reports can be read from inside the handler: committed, not `PAGE_NOACCESS`, not `PAGE_GUARD`.
///
/// A pure predicate on the two numbers `VirtualQuery` returns, and it lives here rather than inside the Windows module
/// because a guard that only the Windows build can test is a guard nothing on the host that cuts the bundle measures. The
/// row that held this one checked the constant's name, and deleting the condition left it green: the constant is declared
/// where the row looked, so a grep for it passes with the logic gone (docs/DECISIONS.md entry 874). The cases below are the
/// four answers this predicate has, and they run on every host.
pub fn readable(state: u32, protect: u32) -> bool {
    const MEM_COMMIT: u32 = 0x1000;
    const PAGE_NOACCESS: u32 = 0x01;
    const PAGE_GUARD: u32 = 0x100;
    state & MEM_COMMIT != 0 && protect & PAGE_NOACCESS == 0 && protect & PAGE_GUARD == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The destination line, in both directions: a page that is there and read-only, and one that is not there at all. The
    /// second is the reading the four Windows reds need and the record could not give (docs/DECISIONS.md entry 819).
    #[test]
    fn the_destination_line_names_the_state_and_the_protection() {
        let mut out = String::new();
        load::load_page_line(
            &mut out,
            0x7ff6dc187800,
            load::Page {
                state: 0x1000,
                protect: 0x02,
                region: 0x1000,
                place: load::Place::Neither,
            },
            4,
            load::MAX_LINES,
        );
        assert_eq!(
            out,
            "loader fault: the destination 0x7ff6dc187800 is committed, PAGE_READONLY (0x2), in a region of 0x1000 byte(s), in neither table; line 4 of at most 24, continued to the next handler\n"
        );
        let mut out = String::new();
        load::load_page_line(
            &mut out,
            0x7ff691cb5800,
            load::Page {
                state: 0x10000,
                protect: 0x01,
                region: 0x1000,
                place: load::Place::Load(0, 0xfbe00),
            },
            4,
            load::MAX_LINES,
        );
        assert_eq!(
            out,
            "loader fault: the destination 0x7ff691cb5800 is free, PAGE_NOACCESS (0x1), in a region of 0x1000 byte(s), in load module 0 at offset 0xfbe00; line 4 of at most 24, continued to the next handler\n"
        );
        // The third answer: the snapshot, when the load table does not hold the address.
        let mut out = String::new();
        load::load_page_line(
            &mut out,
            0x7ff691cb5800,
            load::Page {
                state: 0x1000,
                protect: 0x20,
                region: 0x4e000,
                place: load::Place::Snapshot(0, 0x7800),
            },
            4,
            load::MAX_LINES,
        );
        assert_eq!(
            out,
            "loader fault: the destination 0x7ff691cb5800 is committed, PAGE_EXECUTE_READ (0x20), in a region of 0x4e000 byte(s), in snapshot module 0 at offset 0x7800; line 4 of at most 24, continued to the next handler\n"
        );
    }

    /// A destination the query could not answer for still gets its line, so the numbers a reader groups by are not skipped.
    #[test]
    fn a_destination_that_cannot_be_queried_still_gets_a_line() {
        let mut out = String::new();
        load::load_page_unqueryable_line(&mut out, 0x7ff691cb5800, 4, load::MAX_LINES);
        assert_eq!(
            out,
            "loader fault: the destination 0x7ff691cb5800 was not queryable; line 4 of at most 24, continued to the next handler\n"
        );
    }

    /// A guard page is committed and still faults, so the name says the guard rather than folding it into a protection that
    /// reads as writable.
    #[test]
    fn a_guard_page_is_named_as_a_guard() {
        assert_eq!(
            load::memory_protection(0x104),
            "PAGE_GUARD over a page that would be one of the named protections"
        );
        assert_eq!(load::memory_state(0x2000), "reserved");
        assert_eq!(
            load::memory_state(0x4000),
            "in a state this build does not name"
        );
    }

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
        for _ in 0..1000 {
            let _ = write!(buffer, "0123456789");
        }
        // Full to the reserved bytes, and the line still ends in a newline: a buffer that filled to its last byte would
        // leave the newline out and the next line would be written onto this one's end (docs/DECISIONS.md entry 875).
        let bytes = buffer.as_bytes();
        assert!(bytes.len() <= CAPACITY);
        assert_eq!(*bytes.last().unwrap(), b'\n');
    }
}

/// The load path's fault table and its handler (docs/DECISIONS.md entry 772).
///
/// The table is filled on every host so the part of this that can be measured off Windows is measured there, and the line the
/// handler prints is built by [`load_fault_line`], which is pure and has a test in this file: the format is checked where the
/// bundle is cut, which is not where the handler runs.
pub mod load {
    use super::{access_kind, Buffer, ACCESS_VIOLATION};
    use std::fmt::Write;

    /// The record's facts the line reports, in one value: the code, the address the exception names, and the
    /// `ExceptionInformation` words the record says are valid. Grouped because they are one thing - the record - and because a
    /// line builder that takes nine loose arguments is one nobody reads the call of (docs/DECISIONS.md entry 783).
    #[derive(Clone, Copy)]
    pub struct Record<'a> {
        pub code: u32,
        pub at: usize,
        pub information: &'a [usize],
    }
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::OnceLock;

    /// Modules the handler can name. Fixed, because the handler cannot allocate: a load past this count is counted as dropped
    /// and the line says so rather than pretending the table is complete.
    pub const SLOTS: usize = 64;
    /// Bytes of a module's path kept for the handler. A longer path is truncated, and the line says which module it was by the
    /// address range as well.
    pub const NAME: usize = 96;
    /// Lines the handler prints in one process: enough to see the run before the one that ends it, few enough that the log
    /// cannot grow without bound.
    /// One process's budget for every line the handler writes, for the life of the process: `claim_line` is a `fetch_add` on
    /// a static that nothing resets, so the count is per process and not per fault. It was 8, which is six lines of a fault's
    /// three with two to spare - until a fault began spending four, at which point the third fault in one process was refused
    /// at its own fault line and vanished from the record, where before it had kept its fault line and its stack line and lost
    /// only its registers. 24 covers six faults in one process at four lines each, and a longer record costs nothing a per-row
    /// file does not already pay for, which 815 made true (docs/DECISIONS.md entry 819).
    pub const MAX_LINES: usize = 24;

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
        // A stack array, because the handler cannot allocate: the table is copied into ranges and one function decides what
        // every case means - inside a range, outside all of them, in the gap between two, and below the lowest base
        // (docs/DECISIONS.md entry 776).
        let mut ranges = [(0usize, 0usize); SLOTS];
        for (index, range) in ranges.iter_mut().enumerate().take(count) {
            let slot = unsafe { &(*core::ptr::addr_of!(TABLE))[index] };
            *range = (
                slot.base.load(Ordering::Relaxed),
                slot.end.load(Ordering::Relaxed),
            );
        }
        let (index, offset) = resolve(&ranges[..count], addr)?;
        let slot = unsafe { &(*core::ptr::addr_of!(TABLE))[index] };
        let len = slot.len.load(Ordering::Relaxed);
        Some((
            String::from_utf8_lossy(&slot.name[..len]).to_string(),
            offset,
        ))
    }

    /// The load-table module an address falls in, as (index, offset), with no name and no allocation.
    ///
    /// The page line asks which image a destination is in, and the load table is the half that holds what the load path mapped
    /// itself: an image the loader mapped would be in this table and not in the process snapshot taken at install
    /// (docs/DECISIONS.md entry 827). Same shape as the snapshot resolver, for the same reason.
    pub fn table_of(addr: usize) -> Option<(usize, usize)> {
        let count = COUNT.load(Ordering::Relaxed).min(SLOTS);
        let mut ranges = [(0usize, 0usize); SLOTS];
        for (index, range) in ranges.iter_mut().enumerate().take(count) {
            let slot = unsafe { &(*core::ptr::addr_of!(TABLE))[index] };
            *range = (
                slot.base.load(Ordering::Relaxed),
                slot.end.load(Ordering::Relaxed),
            );
        }
        resolve(&ranges[..count], addr)
    }

    /// Which range an address falls in, as (index, offset). Pure over a table of (base, end) pairs, so the decision the
    /// handler makes is measured on every host against a table this host can build (docs/DECISIONS.md entry 776).
    pub fn resolve(ranges: &[(usize, usize)], addr: usize) -> Option<(usize, usize)> {
        for (index, (base, end)) in ranges.iter().enumerate() {
            if *base != 0 && addr >= *base && addr < *end {
                return Some((index, addr - *base));
            }
        }
        None
    }

    /// Several words off the faulting thread's stack, each resolved and marked.
    ///
    /// A single word is not a caller: the faulting function may have pushed anything, and the one-word form produced
    /// 0x5600000004, which was in none of the eighteen modules and was not a code address at all. Printing four words with
    /// each one marked by whether it falls inside a module is a measurement - a reader sees either a real frame or four
    /// words that are none of them code (docs/DECISIONS.md entry 781).
    pub fn load_stack_line(
        out: &mut impl std::fmt::Write,
        rsp: usize,
        rbp: usize,
        words: &[(usize, Option<(&str, usize)>)],
        line: usize,
        cap: usize,
    ) {
        // Rsp and Rbp as values, not as an interpretation: a release build frequently keeps no frame pointer, so a line that
        // said "the caller is at [Rbp + 8]" would be a plausible sentence about a register that may hold anything. The two
        // values and the words beside them let a reader reconstruct the chain, and the words are enough that the return
        // address is in them whether or not Rbp is a frame pointer (docs/DECISIONS.md entry 801).
        let _ = write!(
            out,
            "loader fault: the stack holds, with Rsp 0x{rsp:x} and Rbp 0x{rbp:x},"
        );
        for (index, (word, owner)) in words.iter().enumerate() {
            let _ = write!(out, "{} 0x{word:x}", if index == 0 { "" } else { "," });
            match owner {
                Some((path, offset)) => {
                    let _ = write!(out, " [in {path} + 0x{offset:x}]");
                }
                None => {
                    let _ = write!(out, " [in no module]");
                }
            }
        }
        let _ = writeln!(
            out,
            "; line {line} of at most {cap}, continued to the next handler"
        );
    }

    /// How many code-naming frames the overflow walk keeps, and how many words it reads to find them. The ten-frame cut put
    /// the translator's own frames in the line and stopped before the guest's: on the runner's two records the walk printed
    /// ntdll, p0_translate.exe and anyandroid_shim.dll with one recurring guest offset between them, and dropped 91 and 77
    /// more, which cannot say whether the guest's frames sit below the translator or the translator is recursing on itself.
    /// Twenty-four frames fit the buffer with their owners, and 4,096 words is 32 kilobytes of stack, which is more than a
    /// recursion of this shape puts between two calls (docs/DECISIONS.md entry 877).
    pub const OVERFLOW_FRAMES: usize = 24;
    pub const OVERFLOW_SCAN: usize = 4096;

    /// What the walk did, as the line needs it: the frames it found, the words it read, and where it stopped. Grouped because
    /// they are one measurement and because a line that takes them apart invites a caller to pass three numbers that do not
    /// describe the same read (docs/DECISIONS.md entry 879).
    #[derive(Clone, Copy, Debug)]
    pub struct Walk {
        pub found: usize,
        pub scanned: usize,
        pub stopped_at: Option<usize>,
    }

    /// The line the handler writes before it reads anything: that it ran, on what, and from where.
    ///
    /// The four Windows reds reported "the handler wrote no line" and no exception code, so nothing in the gate could tell a
    /// stack overflow from an access violation, and nothing could tell a handler that did not run from one that ran and
    /// resolved nothing. Those are different facts and this line is what separates them: if a record does not begin with it,
    /// the handler did not run, whatever the rest of the file says (docs/DECISIONS.md entry 879).
    pub fn load_handler_line(
        out: &mut Buffer,
        code: u32,
        address: usize,
        rsp: Option<usize>,
        line: usize,
        cap: usize,
    ) {
        let _ = write!(
            out,
            "loader fault: the handler ran on exception 0x{code:x} at 0x{address:x}, reading Rsp {}",
            match rsp {
                Some(rsp) => format!("0x{rsp:x}"),
                None => "of no context: the record carried none".to_string(),
            }
        );
        let _ = writeln!(
            out,
            "; line {line} of at most {cap}, continued to the next handler"
        );
    }

    /// Which side of the emulation a module path is on, as far as its name says.
    ///
    /// The guest's own images are the Android shared objects it loads; the host's are the Windows modules that carry them.
    /// A path is all the walk has, so this is a reading of the name rather than of the image, and it says so: a name that is
    /// neither is `Unknown` rather than guessed (docs/DECISIONS.md entry 877).
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Side {
        Guest,
        Host,
        Unknown,
    }

    pub fn side_of(path: &str) -> Side {
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".so") || lower.contains(".so.") {
            Side::Guest
        } else if lower.ends_with(".dll") || lower.ends_with(".exe") {
            Side::Host
        } else {
            Side::Unknown
        }
    }

    /// The line a stack overflow gets: where the stack ran out, and the words above it that name code.
    ///
    /// Why its own line: on 0xc00000fd the ordinary stack line is the one that cannot help. It reads the eight words at Rsp,
    /// and at an overflow Rsp sits at the guard page, so those words are the end of the stack rather than a chain of callers -
    /// the runner's two records carried the exception and the registers and no stack at all. Walking *up* from Rsp reads the
    /// frames that are still there, and this line states which of them name code, so a reader can see the side the descent
    /// was on: guest image, host module, or neither (docs/DECISIONS.md entry 874).
    ///
    /// The frames are capped by the caller, not here, and the count it found comes with them: this function prints what it
    /// was given and subtracts to say how many it did not print. Two numbers beside that one keep the subtraction honest:
    /// how many words the walk read from Rsp, and how many of the printed frames are on the guest's side. A count of dropped
    /// frames that only the walk itself produced is a number nothing else checks, which is how a widening that prints host
    /// frames and calls the line complete would pass (docs/DECISIONS.md entry 877). The subtraction lives here rather than at the call site so
    /// there is one number to get wrong instead of two - a dropped count computed by the caller is a count nothing on a host
    /// without a stack overflow can hold, which is how the first version of this shipped with the branch never run
    /// (docs/DECISIONS.md entry 875).
    pub fn load_overflow_line(
        out: &mut Buffer,
        rsp: usize,
        frames: &[(usize, Option<(&str, usize)>)],
        walk: Walk,
        line: usize,
        cap: usize,
    ) {
        // Each frame is built once, so its length is known before anything is written: the tail below is reserved against
        // the buffer's remaining room rather than hoped into it (docs/DECISIONS.md entry 877).
        let mut pieces: Vec<String> = Vec::with_capacity(frames.len());
        for (index, (word, owner)) in frames.iter().enumerate() {
            let mut piece = String::new();
            let _ = write!(piece, "{} 0x{word:x}", if index == 0 { ":" } else { "," });
            match owner {
                Some((path, offset)) => {
                    let _ = write!(piece, " [in {path} + 0x{offset:x}]");
                }
                None => {
                    let _ = write!(piece, " [in no module]");
                }
            }
            pieces.push(piece);
        }
        // How many frames this line prints, chosen so that the frames and the tail both fit: the tail carries the count of
        // frames the walk found and this line does not print, so a line that dropped frames without saying so reads as the
        // end of the stack (docs/DECISIONS.md entry 877).
        let mut printed = pieces.len();
        let mut tail = String::new();
        let scanned = walk.scanned;
        let found = walk.found;
        // Where the read stopped is part of the line: a walk that stops at the first unreadable page and says so is a
        // measurement, and one that reads past it faults inside the handler and writes nothing at all
        // (docs/DECISIONS.md entry 879).
        let stop = match walk.stopped_at {
            Some(at) => format!("0x{at:x}, a page that is not committed and readable"),
            None => "the end of its range".to_string(),
        };
        loop {
            let guest = frames[..printed]
                .iter()
                .filter(
                    |(_, owner)| matches!(owner, Some((path, _)) if side_of(path) == Side::Guest),
                )
                .count();
            let omitted = found.saturating_sub(printed);
            tail.clear();
            let _ = write!(
                tail,
                "; the walk read {scanned} word(s) from Rsp before it stopped at {stop}, and {found} of them named code, {guest} of the {printed} frame(s) this line prints guest"
            );
            if omitted > 0 {
                let _ = write!(
                    tail,
                    ", and {omitted} more frame(s) this line does not print"
                );
            }
            let _ = writeln!(
                tail,
                "; line {line} of at most {cap}, continued to the next handler"
            );
            // The sentence before the frames is part of what has to fit: the first version of this reserved the frames and
            // the tail and forgot the head, and the line lost its tail instead (docs/DECISIONS.md entry 879).
            let head_len = "loader fault: the stack overflowed at Rsp 0x, and the words above it that name code are".len()
                + 2 * core::mem::size_of::<usize>()
                + " none printed: this line had room for none of them".len();
            let frames_len: usize = pieces[..printed].iter().map(|piece| piece.len()).sum();
            if out.remaining() >= head_len + frames_len + tail.len() || printed == 0 {
                break;
            }
            printed -= 1;
        }
        let _ = write!(
            out,
            "loader fault: the stack overflowed at Rsp 0x{rsp:x}, and the words above it that name code are"
        );
        if frames.is_empty() {
            let _ = write!(
                out,
                " none: every word read there is data, not a return address"
            );
        } else if printed == 0 {
            let _ = write!(out, " none printed: this line had room for none of them");
        }
        for piece in pieces.iter().take(printed) {
            let _ = out.write_str(piece);
        }
        let _ = out.write_str(&tail);
    }

    /// The caller's line: the address the faulting function returns to, resolved the same way the faulting address is.
    /// Naming the caller is what turns "a system DLL faulted" into "this guest function called into a system DLL".
    pub fn load_caller_line(
        out: &mut impl std::fmt::Write,
        at: usize,
        owner: Option<(&str, usize)>,
        line: usize,
        cap: usize,
    ) {
        let _ = write!(out, "loader fault: called from 0x{at:x}, which is ");
        match owner {
            Some((path, offset)) => {
                let _ = write!(out, "{path} + 0x{offset:x}");
            }
            None => {
                let _ = write!(out, "in no module the snapshot holds");
            }
        }
        let _ = writeln!(
            out,
            "; line {line} of at most {cap}, continued to the next handler"
        );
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

    /// What the process snapshot holds. The snapshot is Windows-only, so this host says that rather than reporting zero
    /// modules as if it had looked (docs/DECISIONS.md entry 776).
    pub fn describe_snapshot() -> String {
        #[cfg(windows)]
        {
            super::win::describe_snapshot()
        }
        #[cfg(not(windows))]
        {
            "0 module(s) in the process snapshot, and this host takes no snapshot".to_string()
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

    /// The x64 CONTEXT's argument slots, in the order the line prints them. The register file starts at 0x78 with Rax and each
    /// register is one eight-byte slot after it: Rax 0x78, Rcx 0x80, Rdx 0x88, Rbx 0x90, Rsp 0x98, Rbp 0xa0, Rsi 0xa8, Rdi
    /// 0xb0, R8 0xb8, R9 0xc0. The names and the offsets live here together so that neither can be changed without the other
    /// (docs/DECISIONS.md entry 807).
    pub const ARGUMENT_SLOTS: [(&str, usize); 4] =
        [("RCX", 0x80), ("RDX", 0x88), ("R8", 0xb8), ("R9", 0xc0)];

    /// The bytes of a CONTEXT that have to be readable for [`ARGUMENT_SLOTS`] to be read: the last slot ends at 0xc8.
    pub const CONTEXT_BYTES: usize = 0xc8;

    /// The four argument registers read out of a CONTEXT image. Pure and safe, because the caller owns the bytes: this is the
    /// half of the read that a host with no exception dispatch can still check, and the half that had the wrong offsets
    /// (docs/DECISIONS.md entry 807).
    pub fn arguments_from(context: &[u8]) -> [Option<usize>; 4] {
        let mut args = [None; 4];
        for (index, (_, offset)) in ARGUMENT_SLOTS.iter().enumerate() {
            let slot = context
                .get(*offset..offset + core::mem::size_of::<usize>())
                .and_then(|bytes| bytes.try_into().ok());
            args[index] = slot.map(usize::from_le_bytes);
        }
        args
    }

    /// The line that says what the registers held at the fault. Pure, like the two above it, so the format is checked where the
    /// bundle is cut rather than on the host that has the handler (docs/DECISIONS.md entry 800).
    pub fn load_call_line(
        out: &mut impl std::fmt::Write,
        args: &[Option<usize>; 4],
        at: usize,
        line: usize,
        cap: usize,
    ) {
        let _ = write!(
            out,
            "loader fault: at the fault at 0x{at:x} the registers held"
        );
        for (index, value) in args.iter().enumerate() {
            let name = ARGUMENT_SLOTS[index].0;
            match value {
                Some(value) => {
                    let _ = write!(out, " {name} 0x{value:x}");
                }
                None => {
                    let _ = write!(out, " {name} unreadable");
                }
            }
        }
        let _ = writeln!(
            out,
            "; line {line} of at most {cap}, continued to the next handler"
        );
    }

    /// What `VirtualQuery` said about a destination, and which snapshot module holds it.
    ///
    /// One value rather than four arguments: the page line takes what the query returned and what the snapshot says about the
    /// same address, and the two only mean anything together (docs/DECISIONS.md entry 824).
    pub struct Page {
        pub state: u32,
        pub protect: u32,
        pub region: usize,
        pub place: Place,
    }

    /// Which table answered for the destination, and where: the load table first, because it is the one that holds what the
    /// load path mapped, then the process snapshot, and neither when both come back empty.
    pub enum Place {
        Load(usize, usize),
        Snapshot(usize, usize),
        Neither,
    }

    /// The line that says what the destination page is, from what `VirtualQuery` returned for it.
    ///
    /// Why it exists: the four Windows reds write into two different kinds of address - two inside an image the row maps and
    /// two outside every module the row registers - and a fault inside a committed image is a protection fault while a fault
    /// outside one may be no mapping at all. The record could not tell those apart, because it named the address and nothing
    /// about the page (docs/DECISIONS.md entry 819). Pure, so the wording is checked on the host that cuts the bundle.
    pub fn load_page_line(
        out: &mut impl std::fmt::Write,
        at: usize,
        page: Page,
        line: usize,
        cap: usize,
    ) {
        let Page {
            state,
            protect,
            region,
            place,
        } = page;
        // The module the destination falls in, from the snapshot taken at install: the first direct answer this record has
        // ever given to "which image is this address in", because until now the destination was never resolved at all and
        // the extent printed beside a record belongs to whichever process printed last (docs/DECISIONS.md entry 824).
        // Written in three pieces rather than through a formatted tail, because a `format!` here would build a `String` on the
        // fault path: the one allocation 820 recorded as a hazard is one the page line is not going to add (docs/DECISIONS.md
        // entries 820 and 824).
        let _ = write!(
            out,
            "loader fault: the destination 0x{at:x} is {}, {} (0x{protect:x}), in a region of 0x{region:x} byte(s)",
            memory_state(state),
            memory_protection(protect)
        );
        match place {
            Place::Load(index, offset) => {
                let _ = write!(out, ", in load module {index} at offset 0x{offset:x}");
            }
            Place::Snapshot(index, offset) => {
                let _ = write!(out, ", in snapshot module {index} at offset 0x{offset:x}");
            }
            Place::Neither => {
                let _ = write!(out, ", in neither table");
            }
        }
        let _ = writeln!(
            out,
            "; line {line} of at most {cap}, continued to the next handler"
        );
    }

    /// The line for a destination `VirtualQuery` could not answer for.
    ///
    /// The line is claimed before the query, for the deadlock reason in the handler, so a query that fails would otherwise spend
    /// a line and write nothing - and a reader grouping lines by the fault line would see a fault with three where the handler
    /// took four (docs/DECISIONS.md entry 819).
    pub fn load_page_unqueryable_line(
        out: &mut impl std::fmt::Write,
        at: usize,
        line: usize,
        cap: usize,
    ) {
        let _ = writeln!(
            out,
            "loader fault: the destination 0x{at:x} was not queryable; line {line} of at most {cap}, continued to the next handler"
        );
    }

    /// The `State` field of `MEMORY_BASIC_INFORMATION`, by name, with the number kept so a reader can check the name.
    pub fn memory_state(state: u32) -> &'static str {
        match state {
            0x1000 => "committed",
            0x2000 => "reserved",
            0x10000 => "free",
            _ => "in a state this build does not name",
        }
    }

    /// The `Protect` field, by name. `PAGE_GUARD` and `PAGE_NOCACHE` are modifiers rather than protections, and a page can be
    /// committed, readable and still fault because of the guard, so they are named rather than folded into the base name.
    pub fn memory_protection(protect: u32) -> &'static str {
        let base = protect & !(0x100 | 0x200);
        let name = match base {
            0x01 => "PAGE_NOACCESS",
            0x02 => "PAGE_READONLY",
            0x04 => "PAGE_READWRITE",
            0x08 => "PAGE_WRITECOPY",
            0x10 => "PAGE_EXECUTE",
            0x20 => "PAGE_EXECUTE_READ",
            0x40 => "PAGE_EXECUTE_READWRITE",
            0x80 => "PAGE_EXECUTE_WRITECOPY",
            _ => "a protection this build does not name",
        };
        match (protect & 0x100, protect & 0x200) {
            (0, 0) => name,
            (0x100, 0) => "PAGE_GUARD over a page that would be one of the named protections",
            _ => "a page with PAGE_NOCACHE set",
        }
    }

    /// The line the handler prints. Pure, so it is checked where the bundle is cut rather than where the handler runs: the
    /// code, the address, the module and offset that address falls in, the record's flags, and which line of the cap this is.
    pub fn load_fault_line(
        out: &mut impl std::fmt::Write,
        record: Record<'_>,
        owner: Option<(&str, usize)>,
        flags: u32,
        line: usize,
        cap: usize,
    ) {
        let Record {
            code,
            at,
            information,
        } = record;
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
        // The kind and the access address, after the module clause and before the flags: an access violation carries both, and
        // without them the line names where the fault was and not what it was doing - the one field that separates an
        // unresolved import from a relocation that did not arrive. The position is chosen so that the row's own `sed`, which
        // reads the module and offset out of this line, is unchanged (docs/DECISIONS.md entry 783).
        let kind = if code == ACCESS_VIOLATION && information.len() >= 2 {
            format!(
                ", {} of address 0x{:x}",
                access_kind(information[0]),
                information[1]
            )
        } else {
            ", no access address reported".to_string()
        };
        let _ = writeln!(
            out,
            "{kind}; flags 0x{flags:x}; line {line} of at most {cap}, continued to the next handler"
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
            None => {
                "nowhere: ANYANDROID_FAULT_LOG is unset, so the handler prints nothing".to_string()
            }
            // The state the open actually reached, not the destination it was asked for. Until entry 774 this returned
            // the path whatever had happened to it, so the load line was a claim about a file nothing had opened.
            Some(path) => match OPEN_STATE.get() {
                Some(state) => state.clone(),
                None => format!(
                    "the file {}, not opened: the handler has not been installed on this host",
                    path.to_string_lossy()
                ),
            },
        }
    }

    /// What the open reached, written once by `install` and read by `destination`.
    static OPEN_STATE: OnceLock<String> = OnceLock::new();

    /// Open the file the handler writes to, creating or truncating it.
    ///
    /// Called once by `install`, never by the handler: a fault path may hold a lock the file system needs. It takes a path
    /// and returns the file or the error, which is what lets the wiring be exercised on a host with no handler at all -
    /// every host this bundle is cut on. Before entry 774 the open existed and was called from nowhere, so the handle was
    /// null on every host, the handler's write was skipped on every fault, and the file could not exist.
    pub fn open_file(path: &str) -> std::io::Result<std::fs::File> {
        // Append, not truncate: every process that loads the shim opens this file at install, so a truncating open wipes the
        // record an earlier process wrote. Two Windows gate runs showed a 405-byte record in the log and a 0-byte file in the
        // uploaded artefact, because a later row's load emptied it (docs/DECISIONS.md entry 797).
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    }

    /// Write one line through the handle the handler holds, so the unit test drives the same path and reads the bytes back.
    pub fn write_line(file: &std::fs::File, line: &str) {
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            let handle = file.as_raw_handle();
            unsafe {
                let mut written = 0u32;
                let _ = super::win::WriteFile(
                    handle,
                    line.as_ptr(),
                    line.len() as u32,
                    &mut written,
                    core::ptr::null_mut(),
                );
            }
        }
        #[cfg(not(windows))]
        {
            use std::io::Write;
            let mut handle = file;
            let _ = handle.write_all(line.as_bytes());
        }
    }

    /// Install the handler. Idempotent, and a no-op off Windows, where the host's own debugger names a fault and there is no
    /// exception record to read here.
    pub fn install() -> String {
        #[cfg(windows)]
        {
            static STATE: AtomicUsize = AtomicUsize::new(0);
            if STATE.load(Ordering::Relaxed) == 2 {
                return "installed".to_string();
            }
            if STATE.swap(1, Ordering::Relaxed) == 2 {
                return "installed".to_string();
            }
            let handle =
                unsafe { super::win::AddVectoredExceptionHandler(1, Some(super::win::handler)) };
            if handle.is_null() {
                STATE.store(0, Ordering::Relaxed);
                return "not installed: AddVectoredExceptionHandler returned null".to_string();
            }
            // The process's own modules, taken once, so an address the load never mapped can still be named
            // (docs/DECISIONS.md entry 776).
            super::win::snapshot_modules();
            // The handler is registered, so the file it writes to has to be open before any fault can happen. This is the
            // call entry 772 never made (docs/DECISIONS.md entry 774).
            if let Some(path) = std::env::var_os("ANYANDROID_FAULT_LOG") {
                let path = path.to_string_lossy().into_owned();
                match open_file(&path) {
                    Ok(file) => {
                        use std::os::windows::io::AsRawHandle;
                        super::win::LOG.store(file.as_raw_handle() as usize, Ordering::Relaxed);
                        let _ = super::win::LOG_FILE.set(file);
                        let _ = OPEN_STATE.set(format!("the file {path}, open ok"));
                    }
                    Err(error) => {
                        let _ = OPEN_STATE.set(format!("the file {path}, open failed: {error}"));
                    }
                }
            }
            STATE.store(2, Ordering::Relaxed);
            "installed".to_string()
        }
        #[cfg(not(windows))]
        {
            // Nothing is opened here because there is no handler here, and the load line says that rather than naming a
            // destination this host never touched (docs/DECISIONS.md entry 774).
            if let Some(path) = std::env::var_os("ANYANDROID_FAULT_LOG") {
                let _ = OPEN_STATE.set(format!(
                    "the file {}, not opened because this host has no handler",
                    path.to_string_lossy()
                ));
            }
            "not this host: the handler is Windows-only, and the table is what this host measures"
                .to_string()
        }
    }

    #[cfg(test)]
    mod tests {
        use super::super::Buffer;
        use super::*;

        // The wiring entry 772 was missing, exercised on the host that cuts the bundle: the destination is resolved to a
        // path, opened, written through the handle the handler holds, and read back. A unit test on Linux is the only place
        // this can be measured on every run instead of only on the host where it is hardest to check (entry 774).
        #[test]
        fn the_fault_log_is_opened_written_through_and_read_back() {
            let dir = std::env::temp_dir().join(format!(
                "anyandroid-fault-log-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            std::fs::create_dir_all(&dir).expect("a temp directory for the fault log");
            let path = dir.join("fault.log");
            let path = path.to_str().expect("a utf-8 temp path");
            let file = open_file(path).expect("the fault log opens");
            write_line(
                &file,
                "loader fault: exception code 0xc0000005 at 0x7ff61234\n",
            );
            drop(file);
            let read = std::fs::read_to_string(path).expect("the fault log reads back");
            assert_eq!(
                read, "loader fault: exception code 0xc0000005 at 0x7ff61234\n",
                "the bytes the handler's write path puts in the file are the bytes the row reads"
            );
            // A second process opens the same path at install. Truncating there emptied the record an earlier death left, and
            // the uploaded artefact was 0 bytes while the log showed the record (docs/DECISIONS.md entry 797).
            let second = open_file(path).expect("the second open succeeds");
            write_line(&second, "loader fault: second death\n");
            drop(second);
            let after = std::fs::read_to_string(path)
                .expect("the fault log reads back after the second open");
            assert_eq!(
                after, "loader fault: exception code 0xc0000005 at 0x7ff61234\nloader fault: second death\n",
                "a second open appends, so the record of the first death survives the next process's load"
            );
            std::fs::remove_dir_all(&dir).expect("the temp directory is removed");
        }

        // The failure path has to exist for the load line to be able to report it: an open that cannot happen returns an
        // error, and the load line names that error instead of the path it was given (entry 774).
        #[test]
        fn a_destination_that_cannot_be_opened_returns_the_error() {
            let missing = std::env::temp_dir()
                .join("anyandroid-no-such-directory-774")
                .join("fault.log");
            let error = open_file(missing.to_str().expect("a utf-8 temp path"))
                .expect_err("a path in a directory that does not exist cannot be opened");
            assert!(
                !error.to_string().is_empty(),
                "the error carries a reason, so the load line can print it"
            );
        }

        // The overflow line is the one a stack overflow gets, and its job is the distinction the mutex line already makes:
        // a word that names a module with an offset, and a word that names none with an offset. Both are here, so a reader
        // sees which side a frame is on rather than a list of numbers (docs/DECISIONS.md entry 874).
        // The guard predicate, in four answers, on every host. A guard page is the one that matters: reading it inside the
        // handler that reports the fault would fault again, and the page it reads is exactly the one the overflow left Rsp
        // on (docs/DECISIONS.md entry 874).
        #[test]
        fn a_committed_readable_page_is_readable() {
            assert!(crate::fault::readable(0x1000, 0x04), "PAGE_READWRITE");
            assert!(crate::fault::readable(0x1000, 0x20), "PAGE_EXECUTE_READ");
        }

        #[test]
        fn an_uncommitted_page_is_not_readable() {
            assert!(!crate::fault::readable(0x2000, 0x04), "MEM_RESERVE");
            assert!(!crate::fault::readable(0x10000, 0x04), "MEM_FREE");
        }

        #[test]
        fn a_noaccess_page_is_not_readable() {
            assert!(!crate::fault::readable(0x1000, 0x01));
        }

        #[test]
        fn a_guard_page_is_not_readable_whatever_its_protection() {
            assert!(
                !crate::fault::readable(0x1000, 0x04 | 0x100),
                "PAGE_READWRITE | PAGE_GUARD"
            );
            assert!(
                !crate::fault::readable(0x1000, 0x01 | 0x100),
                "PAGE_NOACCESS | PAGE_GUARD"
            );
        }

        // The worst case the overflow line has to hold: every frame the walk keeps, each with a Windows module path for its
        // owner, and the sentence around them. The runner's line was cut at six frames in a 512-byte buffer, and the same cut
        // would have come back at the frame count this case measures (docs/DECISIONS.md entries 875 and 877).
        #[test]
        fn every_frame_the_walk_keeps_fits_the_buffer_with_the_longest_owner() {
            let long = "C:\\Users\\runneradmin\\AppData\\Local\\Temp\\anyandroid\\build\\shim\\target\\x86_64\\anyandroid_shim.dll";
            let mut owners = Vec::new();
            for _ in 0..super::OVERFLOW_FRAMES {
                owners.push((0x7ffcdfa5fa54usize, Some((long, 0x5fa54usize))));
            }
            let mut out = Buffer::new();
            load_overflow_line(
                &mut out,
                0x1de7545be00,
                &owners,
                Walk {
                    found: super::OVERFLOW_FRAMES,
                    scanned: 4096,
                    stopped_at: None,
                },
                1,
                MAX_LINES,
            );
            let bytes = out.as_bytes();
            assert_eq!(
                *bytes.last().unwrap(),
                b'\n',
                "the line has to end in a newline"
            );
            assert!(
                bytes.len() < crate::fault::CAPACITY,
                "{} frames at {} bytes an owner printed {} bytes, which is at the buffer's limit",
                super::OVERFLOW_FRAMES,
                long.len(),
                bytes.len()
            );
            assert_eq!(
                String::from_utf8_lossy(bytes).matches("[in ").count(),
                super::OVERFLOW_FRAMES,
                "every frame the walk keeps has to reach the line"
            );
        }

        // The line that says the handler ran, and the reason this cut exists: a record that does not begin with it is a
        // handler that did not run, which is a different fact from a handler that ran and resolved nothing
        // (docs/DECISIONS.md entry 879).
        #[test]
        fn the_handler_line_names_the_exception_the_address_and_the_stack_pointer() {
            let mut out = Buffer::new();
            load_handler_line(
                &mut out,
                0xc00000fd,
                0x7ff73950dcd4,
                Some(0x1de7545be00),
                1,
                MAX_LINES,
            );
            assert_eq!(
                String::from_utf8_lossy(out.as_bytes()),
                "loader fault: the handler ran on exception 0xc00000fd at 0x7ff73950dcd4, reading Rsp 0x1de7545be00; line 1 of at most 24, continued to the next handler\n"
            );
            let mut out = Buffer::new();
            load_handler_line(&mut out, 0xc0000005, 0x7ff6_1234, None, 1, MAX_LINES);
            assert!(
                String::from_utf8_lossy(out.as_bytes())
                    .contains("reading Rsp of no context: the record carried none"),
                "a record with no context has to say so rather than print a zero"
            );
        }

        // The dropped-frame branch, on a host that never overflows a stack: frames the walk found beyond the ones printed are
        // counted rather than dropped, and the count is beside the number of words the walk read, so a reader can hold the
        // two against each other instead of trusting the subtraction (docs/DECISIONS.md entries 875 and 877).
        #[test]
        fn the_overflow_line_counts_the_frames_it_does_not_print() {
            let owners: Vec<(usize, Option<(&str, usize)>)> = (0..super::OVERFLOW_FRAMES)
                .map(|i| (0x1000 + i * 8, Some(("ntdll.dll", i))))
                .collect();
            let mut out = Buffer::new();
            load_overflow_line(
                &mut out,
                0x1de7545be00,
                &owners,
                Walk {
                    found: 27,

                    scanned: 512,

                    stopped_at: None,
                },
                2,
                MAX_LINES,
            );
            let text = String::from_utf8_lossy(out.as_bytes()).to_string();
            assert!(
                text.contains("; the walk read 512 word(s) from Rsp before it stopped at the end of its range, and 27 of them named code, 0 of the 24 frame(s) this line prints guest"),
                "the scanned and found counts read: {text}"
            );
            assert!(
                text.contains(", and 3 more frame(s) this line does not print; line 2 of at most 24, continued to the next handler\n"),
                "the tail reads: {text}"
            );
        }

        // The question a wider walk is for: are the guest's own frames in the line, or is every printed frame on the host's
        // side? A line of host frames is complete and useless, so the count of guest frames is stated by name and the case
        // that holds it counts the same list the line printed (docs/DECISIONS.md entry 877).
        #[test]
        fn the_overflow_line_names_the_guest_frames_among_the_printed_ones() {
            let mut out = Buffer::new();
            load_overflow_line(
                &mut out,
                0x1de7545be00,
                &[
                    (
                        0x7ffcdfa5fa54,
                        Some(("C:\\Windows\\SYSTEM32\\ntdll.dll", 0x5fa54)),
                    ),
                    (0x24337109bfb6, Some(("libc++_shared.so", 0x15b6c8))),
                    (0x7ff6f0d31a20, Some(("p0_translate.exe", 0x11a20))),
                    (0x2433710a4f02, Some(("libc++_shared.so", 0x15b6c8))),
                ],
                Walk {
                    found: 4,

                    scanned: 4096,

                    stopped_at: None,
                },
                1,
                MAX_LINES,
            );
            let text = String::from_utf8_lossy(out.as_bytes()).to_string();
            assert!(
                text.contains("before it stopped at the end of its range, and 4 of them named code, 2 of the 4 frame(s) this line prints guest"),
                "the guest count reads: {text}"
            );
        }

        // The tail is reserved rather than hoped into: with more frame text than the buffer holds, the line prints the frames
        // that fit, still ends in a newline, and still carries the count of the ones it did not print (docs/DECISIONS.md
        // entry 877).
        #[test]
        fn the_overflow_line_keeps_its_tail_when_the_frames_do_not_fit() {
            let long = "C:\\Users\\runneradmin\\AppData\\Local\\Temp\\anyandroid\\build\\shim\\target\\x86_64\\a_very_long_module_name_for_this_case_only_padded_out_so_that_twenty_four_of_them_cannot_fit_the_buffer_at_all.dll";
            let owners: Vec<(usize, Option<(&str, usize)>)> = (0..super::OVERFLOW_FRAMES)
                .map(|i| (0x7ffcdfa5fa54 + i * 8, Some((long, 0x5fa54usize))))
                .collect();
            let mut out = Buffer::new();
            load_overflow_line(
                &mut out,
                0x1de7545be00,
                &owners,
                Walk {
                    found: super::OVERFLOW_FRAMES,
                    scanned: 4096,
                    stopped_at: None,
                },
                1,
                MAX_LINES,
            );
            let text = String::from_utf8_lossy(out.as_bytes()).to_string();
            assert!(
                text.ends_with("continued to the next handler\n"),
                "the tail reads: {text}"
            );
            assert!(
                text.contains("more frame(s) this line does not print"),
                "a line that dropped frames has to say so: {text}"
            );
            assert!(
                text.matches("[in ").count() < super::OVERFLOW_FRAMES,
                "this case is only a case if the buffer could not hold every frame: {text}"
            );
        }

        #[test]
        fn the_overflow_line_names_each_frame_and_the_side_it_is_on() {
            let mut out = Buffer::new();
            load_overflow_line(
                &mut out,
                0x1de7545be00,
                &[
                    (0x7ffcdfa5fa54, Some(("ntdll.dll", 0x5fa54))),
                    (0x24337109bfb6, None),
                ],
                Walk {
                    found: 2,

                    scanned: 4096,

                    stopped_at: None,
                },
                1,
                MAX_LINES,
            );
            assert_eq!(
                String::from_utf8_lossy(out.as_bytes()),
                "loader fault: the stack overflowed at Rsp 0x1de7545be00, and the words above it that name code are: 0x7ffcdfa5fa54 [in ntdll.dll + 0x5fa54], 0x24337109bfb6 [in no module]; the walk read 4096 word(s) from Rsp before it stopped at the end of its range, and 2 of them named code, 0 of the 2 frame(s) this line prints guest; line 1 of at most 24, continued to the next handler\n"
            );
        }

        // A walk that finds nothing is a fact too, and it is the fact that says the frames were overwritten rather than that
        // the walk failed: the line says so instead of printing an empty list (docs/DECISIONS.md entry 874).
        #[test]
        fn the_overflow_line_says_so_when_no_word_above_the_stack_names_code() {
            let mut out = Buffer::new();
            load_overflow_line(
                &mut out,
                0x1000,
                &[],
                Walk {
                    found: 0,
                    scanned: 4096,
                    stopped_at: None,
                },
                2,
                MAX_LINES,
            );
            assert_eq!(
                String::from_utf8_lossy(out.as_bytes()),
                "loader fault: the stack overflowed at Rsp 0x1000, and the words above it that name code are none: every word read there is data, not a return address; the walk read 4096 word(s) from Rsp before it stopped at the end of its range, and 0 of them named code, 0 of the 0 frame(s) this line prints guest; line 2 of at most 24, continued to the next handler\n"
            );
        }

        #[test]
        fn the_load_fault_line_names_the_code_the_address_and_the_module_offset() {
            let mut out = Buffer::new();
            load_fault_line(
                &mut out,
                Record {
                    code: 0xc000_0005,
                    at: 0x7ff6_1234,
                    information: &[8, 0x3a76],
                },
                Some(("libc++_shared.so", 0xfa551)),
                0,
                1,
                MAX_LINES,
            );
            assert_eq!(
                String::from_utf8_lossy(out.as_bytes()),
                "loader fault: exception code 0xc0000005 at 0x7ff61234, which is libc++_shared.so + 0xfa551, execute of address 0x3a76; flags 0x0; line 1 of at most 24, continued to the next handler\n"
            );
        }

        // The resolver is the part that can be wrong, and it is pure, so it is measured here on a table this host builds:
        // inside a range, outside every range, in the gap between two, and below the lowest base (entry 776).
        #[test]
        fn the_resolver_names_a_range_an_address_is_inside() {
            let table = [(0x1000usize, 0x2000usize), (0x3000, 0x4000)];
            assert_eq!(resolve(&table, 0x1000), Some((0, 0)));
            assert_eq!(resolve(&table, 0x1ff8), Some((0, 0xff8)));
            assert_eq!(resolve(&table, 0x3004), Some((1, 4)));
        }

        #[test]
        fn the_resolver_refuses_an_address_outside_every_range() {
            let table = [(0x1000usize, 0x2000usize), (0x3000, 0x4000)];
            assert_eq!(resolve(&table, 0x2000), None, "an end is exclusive");
            assert_eq!(resolve(&table, 0x2fff), None, "the gap between two ranges");
            assert_eq!(resolve(&table, 0x4000), None, "past the last range");
        }

        #[test]
        fn the_resolver_refuses_an_address_below_the_lowest_base() {
            let table = [(0x1000usize, 0x2000usize)];
            assert_eq!(resolve(&table, 0xfff), None);
            assert_eq!(resolve(&table, 0), None);
        }

        #[test]
        fn the_resolver_skips_a_slot_that_was_never_filled() {
            let table = [(0usize, 0usize), (0x1000, 0x2000)];
            assert_eq!(resolve(&table, 0x1000), Some((1, 0)));
            assert_eq!(resolve(&table, 0), None);
        }

        // Four words, each marked: the one-word form produced 0x5600000004, which was in no module and was not a caller
        // (docs/DECISIONS.md entry 781).
        #[test]
        fn the_stack_line_marks_each_word_by_whether_it_falls_in_a_module() {
            let mut out = Buffer::new();
            load_stack_line(
                &mut out,
                0x1de7545bea0,
                0x1de7545bf20,
                &[
                    (0x1004, Some(("anyandroid_shim.dll", 0x4))),
                    (0x56_0000_0004, None),
                ],
                2,
                MAX_LINES,
            );
            assert_eq!(
                String::from_utf8_lossy(out.as_bytes()),
                "loader fault: the stack holds, with Rsp 0x1de7545bea0 and Rbp 0x1de7545bf20, 0x1004 [in anyandroid_shim.dll + 0x4], 0x5600000004 [in no module]; line 2 of at most 24, continued to the next handler\n"
            );
        }

        /// The line exists because the record named where the fault was and what the stack held, and neither says what the
        /// registers held when it happened: a fault inside a function that stores through a pointer is answered by which
        /// register the store used, and the
        /// four argument registers are where the x64 ABI keeps it (docs/DECISIONS.md entry 800).
        #[test]
        fn the_call_line_names_the_four_arguments_and_the_fault_address() {
            let mut out = Buffer::new();
            load_call_line(
                &mut out,
                &[Some(0x1de7545be00), Some(0x0), Some(0x1), Some(0x3f8)],
                0x7ffc41253a76,
                3,
                MAX_LINES,
            );
            assert_eq!(
                String::from_utf8_lossy(out.as_bytes()),
                "loader fault: at the fault at 0x7ffc41253a76 the registers held RCX 0x1de7545be00 RDX 0x0 R8 0x1 R9 0x3f8; line 3 of at most 24, continued to the next handler\n"
            );
        }

        /// The offsets and the names are one table, and this is what proves it: a CONTEXT built by hand with a distinct known
        /// value in every integer slot, read through the same function the handler uses and printed by the same line, has to
        /// come out as RCX, RDX, R8 and R9 holding the values that were written at 0x80, 0x88, 0xb8 and 0xc0 - and the value at
        /// 0x78, which is Rax, has to appear nowhere in the line. The record carried labels one slot to the left for a night,
        /// so a test that asserts the shape of the string would have passed throughout (docs/DECISIONS.md entry 807).
        #[test]
        fn the_argument_line_reads_the_slots_the_x64_context_puts_the_arguments_in() {
            let mut context = [0u8; CONTEXT_BYTES];
            let mut written = std::collections::BTreeSet::new();
            for (index, offset) in (0x78usize..CONTEXT_BYTES).step_by(8).enumerate() {
                let value = 0xa000_0000usize + index * 0x111;
                written.insert(value);
                context[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
            }
            let args = arguments_from(&context);
            assert_eq!(
                args,
                [
                    Some(0xa000_0000 + 0x111),
                    Some(0xa000_0000 + 0x222),
                    Some(0xa000_0000 + 0x888),
                    Some(0xa000_0000 + 0x999)
                ]
            );
            let mut out = Buffer::new();
            load_call_line(&mut out, &args, 0x7ffc41253a76, 3, MAX_LINES);
            let line = String::from_utf8_lossy(out.as_bytes()).to_string();
            assert_eq!(
                line,
                "loader fault: at the fault at 0x7ffc41253a76 the registers held RCX 0xa0000111 RDX 0xa0000222 R8 0xa0000888 R9 0xa0000999; line 3 of at most 24, continued to the next handler\n"
            );
            let rax = usize::from_le_bytes(context[0x78..0x80].try_into().unwrap());
            assert!(
                !line.contains(&format!("0x{rax:x}")),
                "the line printed Rax 0x{rax:x}, which is not an argument: {line}"
            );
        }

        /// A register the CONTEXT could not give is named as unreadable rather than printed as a zero, because a zero in this
        /// line is a real value an argument can have and the two must not read the same (docs/DECISIONS.md entry 800).
        #[test]
        fn an_argument_that_could_not_be_read_is_not_printed_as_zero() {
            let mut out = Buffer::new();
            load_call_line(
                &mut out,
                &[None, Some(0), None, Some(0x3f8)],
                0x10,
                4,
                MAX_LINES,
            );
            let line = String::from_utf8_lossy(out.as_bytes()).to_string();
            assert!(line.contains("RCX unreadable"), "{line}");
            assert!(line.contains("RDX 0x0"), "{line}");
            assert!(line.contains("R9 0x3f8"), "{line}");
        }

        #[test]
        fn the_caller_line_names_the_address_and_the_module_it_is_in() {
            let mut out = Buffer::new();
            load_caller_line(&mut out, 0x7ffe_0961_3a76, None, 2, MAX_LINES);
            assert_eq!(
                String::from_utf8_lossy(out.as_bytes()),
                "loader fault: called from 0x7ffe09613a76, which is in no module the snapshot holds; line 2 of at most 24, continued to the next handler\n"
            );
            let mut out = Buffer::new();
            load_caller_line(
                &mut out,
                0x1004,
                Some(("libc++_shared.so", 0x10)),
                2,
                MAX_LINES,
            );
            assert_eq!(
                String::from_utf8_lossy(out.as_bytes()),
                "loader fault: called from 0x1004, which is libc++_shared.so + 0x10; line 2 of at most 24, continued to the next handler\n"
            );
        }

        // The kinds the line can name and the ones it cannot: each is driven here, so a kind the line does not know cannot be
        // printed as a read, and a record carrying fewer than two parameters cannot be printed as an address of zero
        // (docs/DECISIONS.md entry 783).
        #[test]
        fn the_load_fault_line_names_the_access_kind_and_the_address_or_says_there_is_none() {
            // The record's count is the length of the slice the caller passes, so "fewer than two parameters" is a slice of
            // one word here, and the line must say no address was reported rather than printing that word as one.
            let cases: [(&[usize], &str); 5] = [
                (&[0, 0x1000], ", read of address 0x1000"),
                (&[1, 0x2000], ", write of address 0x2000"),
                (&[8, 0x3a76], ", execute of address 0x3a76"),
                (&[0], ", no access address reported"),
                (
                    &[7, 0x10],
                    ", an access of a kind this row does not name of address 0x10",
                ),
            ];
            for (information, want) in cases {
                let mut out = Buffer::new();
                load_fault_line(
                    &mut out,
                    Record {
                        code: 0xc000_0005,
                        at: 0x1000,
                        information,
                    },
                    None,
                    0,
                    1,
                    MAX_LINES,
                );
                let text = String::from_utf8_lossy(out.as_bytes()).to_string();
                assert!(text.contains(want), "information {information:?}: {text}");
            }
        }

        #[test]
        fn the_load_fault_line_says_so_when_no_module_holds_the_address() {
            let mut out = Buffer::new();
            load_fault_line(
                &mut out,
                Record {
                    code: 0xc000_0005,
                    at: 0x10,
                    information: &[0, 0x40],
                },
                None,
                0,
                8,
                MAX_LINES,
            );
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
    use super::load::{
        claim_line, load_fault_line, load_page_line, owner_of, MAX_LINES, OVERFLOW_FRAMES,
        OVERFLOW_SCAN,
    };
    use super::Buffer;

    #[repr(C)]
    pub struct ExceptionRecord {
        pub code: u32,
        pub flags: u32,
        pub record: *mut ExceptionRecord,
        pub address: *mut core::ffi::c_void,
        /// The record's own `NumberParameters`. It was missing from this struct, so the first word of `parameters` was read
        /// where the count lives: an access violation carries two parameters and the line said the kind and the address only
        /// for the fields it never received (docs/DECISIONS.md entry 783).
        pub number_parameters: u32,
        pub parameters: [usize; 15],
    }

    #[repr(C)]
    pub struct ExceptionPointers {
        pub record: *mut ExceptionRecord,
        pub context: *mut core::ffi::c_void,
    }

    use std::sync::atomic::{AtomicUsize, Ordering};

    pub static LOG: AtomicUsize = AtomicUsize::new(0);

    /// The file the handle above belongs to, kept alive for the life of the process: a handle whose `File` is dropped is a
    /// closed handle, and the handler would write to nothing again (docs/DECISIONS.md entry 774).
    pub static LOG_FILE: std::sync::OnceLock<std::fs::File> = std::sync::OnceLock::new();

    /// Modules the whole process has loaded, taken once at install. The load table holds only what the load path mapped, so
    /// an address inside a system DLL lands in no range there; this snapshot is what names it. Taken at install rather than on
    /// the fault path, because a snapshot is read-only memory in the handler and cannot fault, while walking the loader list
    /// there could (docs/DECISIONS.md entry 776).
    pub const SNAP_SLOTS: usize = 256;
    static SNAP_BASE: [AtomicUsize; SNAP_SLOTS] = [const { AtomicUsize::new(0) }; SNAP_SLOTS];
    static SNAP_END: [AtomicUsize; SNAP_SLOTS] = [const { AtomicUsize::new(0) }; SNAP_SLOTS];
    static SNAP_COUNT: AtomicUsize = AtomicUsize::new(0);
    static SNAP_DROPPED: AtomicUsize = AtomicUsize::new(0);
    static mut SNAP_NAMES: [[u8; 96]; SNAP_SLOTS] = [[0u8; 96]; SNAP_SLOTS];

    #[repr(C)]
    struct ModuleInformation {
        base: *mut core::ffi::c_void,
        size: u32,
        entry: *mut core::ffi::c_void,
    }

    extern "system" {
        fn GetCurrentProcess() -> *mut core::ffi::c_void;
        fn K32EnumProcessModules(
            process: *mut core::ffi::c_void,
            modules: *mut *mut core::ffi::c_void,
            size: u32,
            needed: *mut u32,
        ) -> i32;
        fn K32GetModuleInformation(
            process: *mut core::ffi::c_void,
            module: *mut core::ffi::c_void,
            info: *mut ModuleInformation,
            size: u32,
        ) -> i32;
        fn GetModuleFileNameA(module: *mut core::ffi::c_void, name: *mut u8, size: u32) -> u32;
    }

    /// Take the snapshot. Called once from `install`, after the handler is registered and before any fault can reach it.
    pub fn snapshot_modules() {
        let process = unsafe { GetCurrentProcess() };
        let mut handles = [core::ptr::null_mut::<core::ffi::c_void>(); SNAP_SLOTS];
        let mut needed = 0u32;
        let width = core::mem::size_of::<*mut core::ffi::c_void>() as u32;
        let ok = unsafe {
            K32EnumProcessModules(
                process,
                handles.as_mut_ptr(),
                SNAP_SLOTS as u32 * width,
                &mut needed,
            )
        };
        if ok == 0 {
            return;
        }
        let total = needed as usize / width as usize;
        let count = total.min(SNAP_SLOTS);
        if total > SNAP_SLOTS {
            SNAP_DROPPED.store(total - SNAP_SLOTS, Ordering::Relaxed);
        }
        for (index, handle) in handles.iter().enumerate().take(count) {
            let mut info = ModuleInformation {
                base: core::ptr::null_mut(),
                size: 0,
                entry: core::ptr::null_mut(),
            };
            let ok = unsafe {
                K32GetModuleInformation(
                    process,
                    *handle,
                    &mut info,
                    core::mem::size_of::<ModuleInformation>() as u32,
                )
            };
            if ok == 0 || info.base.is_null() || info.size == 0 {
                continue;
            }
            let mut name = [0u8; 96];
            let len = unsafe { GetModuleFileNameA(*handle, name.as_mut_ptr(), 96) } as usize;
            let len = len.min(95);
            unsafe {
                let names = &mut *core::ptr::addr_of_mut!(SNAP_NAMES);
                names[index][..len].copy_from_slice(&name[..len]);
            }
            SNAP_BASE[index].store(info.base as usize, Ordering::Relaxed);
            SNAP_END[index].store(info.base as usize + info.size as usize, Ordering::Relaxed);
            SNAP_COUNT.store(index + 1, Ordering::Relaxed);
        }
    }

    /// Which table holds the destination, asked in order: the load table first, the snapshot second, neither last.
    ///
    /// The load table holds what the load path mapped itself and the snapshot holds what the process had loaded at install, so
    /// the order is the question: an address in the first is an image this runtime mapped, and an address in neither is an image
    /// no table of ours knows (docs/DECISIONS.md entry 827).
    pub fn place_of(addr: usize) -> super::load::Place {
        if let Some((index, offset)) = super::load::table_of(addr) {
            return super::load::Place::Load(index, offset);
        }
        match snapshot_of(addr) {
            Some((index, offset)) => super::load::Place::Snapshot(index, offset),
            None => super::load::Place::Neither,
        }
    }

    /// The snapshot module a destination falls in, as (index, offset), with no name and no allocation.
    ///
    /// The page line asks which image the destination is in, and until this function nothing in the record could answer: the
    /// snapshot is a fixed array of bases and ends taken at install, so the answer is a loop and a comparison over storage that
    /// cannot fault, not a `String` (docs/DECISIONS.md entry 824).
    pub fn snapshot_of(addr: usize) -> Option<(usize, usize)> {
        let count = SNAP_COUNT.load(Ordering::Relaxed).min(SNAP_SLOTS);
        let mut ranges = [(0usize, 0usize); SNAP_SLOTS];
        for (index, range) in ranges.iter_mut().enumerate().take(count) {
            *range = (
                SNAP_BASE[index].load(Ordering::Relaxed),
                SNAP_END[index].load(Ordering::Relaxed),
            );
        }
        super::load::resolve(&ranges[..count], addr)
    }

    /// The module a snapshot address falls in, as (path, offset), through the same resolver the load table uses.
    pub fn owner_in_snapshot(addr: usize) -> Option<(String, usize)> {
        let count = SNAP_COUNT.load(Ordering::Relaxed).min(SNAP_SLOTS);
        let mut ranges = [(0usize, 0usize); SNAP_SLOTS];
        for (index, range) in ranges.iter_mut().enumerate().take(count) {
            *range = (
                SNAP_BASE[index].load(Ordering::Relaxed),
                SNAP_END[index].load(Ordering::Relaxed),
            );
        }
        let (index, offset) = super::load::resolve(&ranges[..count], addr)?;
        let names = unsafe { &*core::ptr::addr_of!(SNAP_NAMES) };
        let len = names[index]
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(96);
        Some((
            String::from_utf8_lossy(&names[index][..len]).to_string(),
            offset,
        ))
    }

    /// What the snapshot holds, as one sentence for the load line and for a row.
    pub fn describe_snapshot() -> String {
        let count = SNAP_COUNT.load(Ordering::Relaxed).min(SNAP_SLOTS);
        let dropped = SNAP_DROPPED.load(Ordering::Relaxed);
        format!("{count} module(s) in the process snapshot, and {dropped} not recorded because the snapshot was full")
    }

    /// The address the faulting function returns to: the CONTEXT's stack pointer, and the word it points at.
    ///
    /// # Safety
    ///
    /// The caller is the operating system's exception dispatch: `info` is the pointer it passed, `context` is the CONTEXT it
    /// filled, and the word at the stack pointer is this thread's own return address. A stack pointer of zero is refused
    /// rather than dereferenced.
    /// How many words off the stack are reported. Four is enough to see a return address and its neighbours, and few enough
    /// that the line stays one line.
    const STACK_WORDS: usize = 8;

    /// The four argument registers as the x64 CONTEXT holds them **at the fault**, not at entry.
    ///
    /// The difference is the whole reason this sentence was rewritten (docs/DECISIONS.md entry 802): a function that has run
    /// for a hundred instructions has clobbered most of its argument registers, so a line claiming what the call "was handed"
    /// claims more than a CONTEXT can support. What it can support is what the registers held when the fault happened, and
    /// that is what the line now says.
    ///
    /// The record already says where the fault was and, on the next line, what the stack held. Neither says what the call was
    /// given, and for a fault inside a shim function whose first argument is a pointer - an atomic on a word, a lock on a
    /// mutex - the argument is the question: a pointer into the guest's own text is the pointer, a pointer into the guest's
    /// data that arrived wrong is arithmetic. One record answers it, which is why these are read at all
    /// (docs/DECISIONS.md entry 800).
    ///
    /// # Safety
    ///
    /// The caller is the operating system's exception dispatch and `context` is the CONTEXT it filled. Only the four
    /// argument slots of the x64 CONTEXT are read, at the offsets the ABI fixes.
    unsafe fn call_arguments(info: *mut ExceptionPointers) -> [Option<usize>; 4] {
        let context = unsafe { (*info).context } as *const u8;
        if context.is_null() {
            return [None; 4];
        }
        let bytes = unsafe { core::slice::from_raw_parts(context, super::load::CONTEXT_BYTES) };
        super::load::arguments_from(bytes)
    }

    /// # Safety
    ///
    /// The caller is the operating system's exception dispatch: `info` is the pointer it passed, `context` is the CONTEXT it
    /// filled, and the words read are this thread's own stack. A stack pointer of zero is refused rather than dereferenced.
    unsafe fn stack_words(
        info: *mut ExceptionPointers,
    ) -> ([usize; 2], [Option<usize>; STACK_WORDS]) {
        let mut words = [None; STACK_WORDS];
        let mut registers = [0usize; 2];
        let context = unsafe { (*info).context } as *const u8;
        if context.is_null() {
            return (registers, words);
        }
        // x64 CONTEXT: Rsp at 0x98, Rbp at 0xa0. Both are recorded as values rather than interpreted.
        let rsp = unsafe { *(context.add(0x98) as *const usize) };
        let rbp = unsafe { *(context.add(0xa0) as *const usize) };
        registers = [rsp, rbp];
        if rsp == 0 {
            return (registers, words);
        }
        for (index, slot) in words.iter_mut().enumerate() {
            let word = unsafe { *((rsp + index * core::mem::size_of::<usize>()) as *const usize) };
            if word != 0 {
                *slot = Some(word);
            }
        }
        (registers, words)
    }

    /// The frames still on the stack when it overflowed: from Rsp upward, only words that name code.
    ///
    /// Upward, because the stack grows down: at an overflow Rsp is the lowest live address, the guard page is below it, and
    /// everything above it is committed stack. Every read is gated on the page being committed and readable, so a walk that
    /// meets the guard page or an uncommitted hole stops rather than faulting inside the handler that is reporting the fault
    /// (docs/DECISIONS.md entry 874).
    unsafe fn overflow_words(
        info: *mut ExceptionPointers,
    ) -> (
        [usize; 2],
        [Option<usize>; OVERFLOW_FRAMES],
        usize,
        usize,
        Option<usize>,
    ) {
        let mut frames = [None; OVERFLOW_FRAMES];
        let mut omitted = 0usize;
        let mut scanned = 0usize;
        let mut registers = [0usize; 2];
        let context = unsafe { (*info).context } as *const u8;
        if context.is_null() {
            return (registers, frames, omitted, scanned, None);
        }
        // x64 CONTEXT: Rsp at 0x98, Rbp at 0xa0, read as values rather than interpreted.
        let rsp = unsafe { *(context.add(0x98) as *const usize) };
        let rbp = unsafe { *(context.add(0xa0) as *const usize) };
        registers = [rsp, rbp];
        if rsp == 0 {
            return (registers, frames, omitted, scanned, None);
        }
        let mut kept = 0;
        let mut stopped_at = None;
        for index in 0..OVERFLOW_SCAN {
            let at = rsp + index * core::mem::size_of::<usize>();
            // The predicate is the module-level one, so the host that cuts the bundle tests the same condition the handler
            // applies rather than a copy of it (docs/DECISIONS.md entry 874).
            let can_read = match page_of(at) {
                Some((state, protect, _)) => super::readable(state, protect),
                None => false,
            };
            if !can_read {
                // The page, not the word: the walk stops at the first page that is not committed and readable, and the line
                // says where, so a partial read is visible as one (docs/DECISIONS.md entry 879).
                stopped_at = Some(at);
                break;
            }
            let word = unsafe { *(at as *const usize) };
            scanned = index + 1;
            if word == 0 {
                continue;
            }
            if owner_of(word).is_some() || owner_in_snapshot(word).is_some() {
                if kept < OVERFLOW_FRAMES {
                    frames[kept] = Some(word);
                    kept += 1;
                } else {
                    omitted += 1;
                }
            }
        }
        (registers, frames, omitted, scanned, stopped_at)
    }

    /// What the page at `address` is, as `VirtualQuery` reports it, or `None` when the call itself failed.
    ///
    /// The query itself lives in `crate::sys`, which already declares `VirtualQuery` and the structure it fills; a second
    /// declaration of the same symbol here is the clash the compiler warns about, and one declaration is the rule this tree
    /// applies to every platform call it makes twice (docs/DECISIONS.md entry 819).
    pub fn page_of(address: usize) -> Option<(u32, u32, usize)> {
        crate::sys::region_of(address)
    }

    extern "system" {
        pub fn AddVectoredExceptionHandler(
            first: u32,
            handler: Option<unsafe extern "system" fn(*mut ExceptionPointers) -> i32>,
        ) -> *mut core::ffi::c_void;
        pub fn WriteFile(
            file: *mut core::ffi::c_void,
            buffer: *const u8,
            to_write: u32,
            written: *mut u32,
            overlapped: *mut core::ffi::c_void,
        ) -> i32;
    }

    /// The line buffer, outside the faulting stack.
    ///
    /// A 4096-byte local in a handler that is running because the stack ran out is the handler asking for the thing that just
    /// ran out: on the runner the two rows that had printed a ten-frame overflow line stopped printing anything at all once
    /// the buffer grew, which is a handler that faults while formatting the report of a fault (docs/DECISIONS.md entry 879).
    /// One buffer serves every line the handler writes; a second thread that faults while it is held is refused rather than
    /// racing, and a refused line is a missing line rather than a corrupt one.
    static mut LINE_BUFFER: Buffer = Buffer::new();
    static LINE_BUSY: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

    fn line_buffer() -> Option<&'static mut Buffer> {
        if LINE_BUSY.swap(true, core::sync::atomic::Ordering::Acquire) {
            return None;
        }
        Some(unsafe { &mut *core::ptr::addr_of_mut!(LINE_BUFFER) })
    }

    fn line_buffer_release() {
        LINE_BUSY.store(false, core::sync::atomic::Ordering::Release);
    }

    /// The stack pointer the handler is reading from, or `None` when the record carried no context.
    unsafe fn handler_rsp(info: *mut ExceptionPointers) -> Option<usize> {
        let context = unsafe { (*info).context } as *const u8;
        if context.is_null() {
            return None;
        }
        // x64 CONTEXT: Rsp at 0x98, the same slot `overflow_words` reads.
        Some(unsafe { *(context.add(0x98) as *const usize) })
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
        // The record is checked before the line is claimed: a claim is spent for the life of the process, so a null record
        // that claimed one would take a line from a later fault and write nothing for it, which is the one thing a line
        // number is not allowed to do (docs/DECISIONS.md entry 821). This order is what makes the maxim in 819's §2 true of
        // every path, not only of the paths that have something to print.
        let record = unsafe { (*info).record };
        if record.is_null() {
            return CONTINUE_SEARCH;
        }
        let Some(line) = claim_line() else {
            return CONTINUE_SEARCH;
        };
        let (code, address, flags) =
            unsafe { ((*record).code, (*record).address as usize, (*record).flags) };
        // Before it touches a frame or reads a word: the line that says the handler ran, on what, and from where. A record
        // that does not begin with it is a handler that did not run, which is a different fact from a handler that ran and
        // resolved nothing, and the four Windows reds could not tell them apart because both looked like an empty file
        // (docs/DECISIONS.md entry 879).
        if let Some(out) = line_buffer() {
            let rsp = unsafe { handler_rsp(info) };
            super::load::load_handler_line(out, code, address, rsp, line, MAX_LINES);
            write_line_to_log(out);
            line_buffer_release();
        }
        let reported = unsafe { (*record).number_parameters } as usize;
        // From the raw parts rather than by indexing the dereferenced record: an implicit autoref of a dereferenced raw
        // pointer is what the Windows clippy refuses, and it is right to - the reference would outlive the guarantee that the
        // record is valid, which is the caller's promise and not this function's (docs/DECISIONS.md entry 783).
        let information =
            unsafe { core::slice::from_raw_parts((*record).parameters.as_ptr(), reported.min(15)) };
        let owner = owner_of(address).or_else(|| owner_in_snapshot(address));
        let Some(out) = line_buffer() else {
            return CONTINUE_SEARCH;
        };
        load_fault_line(
            out,
            super::load::Record {
                code,
                at: address,
                information,
            },
            owner
                .as_ref()
                .map(|(path, offset)| (path.as_str(), *offset)),
            flags,
            line,
            MAX_LINES,
        );
        write_line_to_log(out);
        line_buffer_release();
        // The stack, resolved word by word, when there is a line left in the cap: a single word is not a caller, and the
        // one-word form produced a value in no module at all (docs/DECISIONS.md entry 781).
        let (registers, words) = unsafe { stack_words(info) };
        if words.iter().any(|word| word.is_some()) {
            if let Some(next) = claim_line() {
                let mut resolved: [(usize, Option<(String, usize)>); STACK_WORDS] =
                    std::array::from_fn(|_| (0usize, None));
                for (index, word) in words.iter().enumerate() {
                    if let Some(word) = word {
                        resolved[index] =
                            (*word, owner_of(*word).or_else(|| owner_in_snapshot(*word)));
                    }
                }
                let mut kept: [(usize, Option<(&str, usize)>); STACK_WORDS] =
                    [(0usize, None); STACK_WORDS];
                let mut count = 0;
                for (word, owner) in resolved.iter() {
                    if *word != 0 {
                        kept[count] = (
                            *word,
                            owner
                                .as_ref()
                                .map(|(path, offset)| (path.as_str(), *offset)),
                        );
                        count += 1;
                    }
                }
                let Some(out) = line_buffer() else {
                    return CONTINUE_SEARCH;
                };
                super::load::load_stack_line(
                    out,
                    registers[0],
                    registers[1],
                    &kept[..count],
                    next,
                    MAX_LINES,
                );
                write_line_to_log(out);
                line_buffer_release();
            }
        }
        // A stack overflow gets its own line, because the one above reads the words at Rsp and at an overflow those are the
        // end of the stack: the runner's records carried the exception and the registers and no stack at all. This walks up
        // from Rsp and names the code it finds, which is the fact that says whether the descent was guest or host
        // (docs/DECISIONS.md entry 874).
        if code == super::STACK_OVERFLOW {
            // The initialiser the death was inside, when it was inside one: the constructors run on a stack the loader
            // creates (docs/DECISIONS.md entry 937), so the index recorded before each call is what turns "the stack
            // overflowed" into "the third initialiser of that object died".
            use std::fmt::Write as _;
            let index = crate::INIT_IN_PROGRESS.load(std::sync::atomic::Ordering::Relaxed);
            if index != 0 {
                let total = crate::INIT_TOTAL.load(std::sync::atomic::Ordering::Relaxed);
                if let Some(out) = line_buffer() {
                    let _ = write!(
                        out,
                        "loader fault: the stack overflowed inside initialiser {index} of {total} of an object this process loaded, so that constructor is the one that died"
                    );
                    write_line_to_log(out);
                    line_buffer_release();
                }
            }
            let (
                overflow_registers,
                overflow,
                overflow_omitted,
                overflow_scanned,
                overflow_stopped,
            ) = unsafe { overflow_words(info) };
            if let Some(next) = claim_line() {
                let mut resolved: [(usize, Option<(String, usize)>); OVERFLOW_FRAMES] =
                    std::array::from_fn(|_| (0usize, None));
                for (index, word) in overflow.iter().enumerate() {
                    if let Some(word) = word {
                        resolved[index] =
                            (*word, owner_of(*word).or_else(|| owner_in_snapshot(*word)));
                    }
                }
                let mut kept: [(usize, Option<(&str, usize)>); OVERFLOW_FRAMES] =
                    [(0usize, None); OVERFLOW_FRAMES];
                let mut count = 0;
                for (word, owner) in resolved.iter() {
                    if *word != 0 {
                        kept[count] = (
                            *word,
                            owner
                                .as_ref()
                                .map(|(path, offset)| (path.as_str(), *offset)),
                        );
                        count += 1;
                    }
                }
                let Some(out) = line_buffer() else {
                    return CONTINUE_SEARCH;
                };
                super::load::load_overflow_line(
                    out,
                    overflow_registers[0],
                    &kept[..count],
                    super::load::Walk {
                        found: count + overflow_omitted,
                        scanned: overflow_scanned,
                        stopped_at: overflow_stopped,
                    },
                    next,
                    MAX_LINES,
                );
                write_line_to_log(out);
                line_buffer_release();
            }
        }
        // What the registers held at the fault, when there is a line left in the cap: the stack says who called and this says
        // what the registers held when it happened,
        // and for a fault inside a function whose first argument is a pointer those are two different questions
        // (docs/DECISIONS.md entry 800).
        if let Some(next) = claim_line() {
            let args = unsafe { call_arguments(info) };
            let Some(out) = line_buffer() else {
                return CONTINUE_SEARCH;
            };
            super::load::load_call_line(out, &args, address, next, MAX_LINES);
            write_line_to_log(out);
            line_buffer_release();
        }
        // What the page the write was aimed at is, when there is a line left in the cap: the four Windows reds write into two
        // different kinds of address, and whether the destination is committed and read-only or not mapped at all is the fact
        // that decides what the fault means (docs/DECISIONS.md entries 818 and 819). The access address is the record's second
        // parameter; a fault with no access address has nothing to query and says nothing here.
        // 0xc000_0005 is the access violation the fault line names, written here as the record carries it: the constant in
        // the load module is that module's, and a second reader of the same number is one rename away from disagreeing.
        if code == 0xc000_0005 && information.len() >= 2 {
            let destination = information[1];
            // The line is claimed before the query, so a spent cap costs nothing: `VirtualQuery` takes the address space lock,
            // and this process's own loader calls `VirtualAlloc` and `VirtualProtect` on the same space, which is the one place
            // a fault path must not re-enter the memory manager for nothing (docs/DECISIONS.md entry 819).
            if let Some(next) = claim_line() {
                let Some((state, protect, region)) = super::win::page_of(destination) else {
                    // The line is already taken, so it is written: a spent line with nothing to show for it is the defect this
                    // entry is about, one level down.
                    let Some(out) = line_buffer() else {
                        return CONTINUE_SEARCH;
                    };
                    super::load::load_page_unqueryable_line(out, destination, next, MAX_LINES);
                    write_line_to_log(out);
                    line_buffer_release();
                    return CONTINUE_SEARCH;
                };
                let Some(out) = line_buffer() else {
                    return CONTINUE_SEARCH;
                };
                load_page_line(
                    out,
                    destination,
                    super::load::Page {
                        state,
                        protect,
                        region,
                        place: place_of(destination),
                    },
                    next,
                    MAX_LINES,
                );
                write_line_to_log(out);
                line_buffer_release();
            }
        }
        CONTINUE_SEARCH
    }

    /// Write one buffer to the log the install path opened. The result is discarded: a handler that fails while reporting a
    /// fault must not turn the report into a second fault.
    fn write_line_to_log(out: &mut Buffer) {
        let handle = LOG.load(Ordering::Relaxed) as *mut core::ffi::c_void;
        if handle.is_null() {
            return;
        }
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

    #[cfg(test)]
    mod tests {
        use super::super::load::printed;
        use super::handler;
        use super::ExceptionPointers;

        /// The line a null record must not spend.
        ///
        /// Before this entry the handler claimed its line first and then found no record to report, so an exception it
        /// could not describe cost the process a line out of a budget nothing resets, and the number that line would have
        /// carried was skipped for a fault that was never printed (docs/DECISIONS.md entry 821). Against that order this
        /// test reds on the second assertion, which is what makes it worth having.
        ///
        /// It asserts a delta rather than zero because the counter is process-wide: the cap test in the module above claims
        /// the whole cap, and a test that ran beside it would read a number that is not its own.
        #[test]
        fn a_null_record_spends_no_line() {
            let mut pointers = ExceptionPointers {
                record: core::ptr::null_mut(),
                context: core::ptr::null_mut(),
            };
            let before = printed();
            let answer = unsafe { handler(&mut pointers) };
            assert_eq!(
                answer, 0,
                "a null record was not continued to the next handler"
            );
            assert_eq!(
                printed(),
                before,
                "a null record spent a line: the claim came before the record was known to exist"
            );
        }
    }
}
