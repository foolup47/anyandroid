//! The export-call trace: a thunk per exported name that says which export the guest called and from where.
//!
//! Why it exists: on 99a8d978 a Windows run of the loader died with a stack overflow (0xc00000fd) after the mutex line
//! returned, and the log could not say which export it died in. The loader resolves a name to an address and the guest
//! jumps to it, so nothing of ours runs at the call. This module puts something of ours there: for each name in the table,
//! an entry that prints the name and the guest's return address, then **jumps** to the export with the arguments and the
//! stack exactly as the guest left them (docs/DECISIONS.md entry 861).
//!
//! The shape is the guest's, not the host's. A guest of this tree calls with the System V convention on every host, so the
//! thunk saves rdi, rsi, rdx, rcx, r8, r9 and rax (a variadic call's vector count), and xmm0 to xmm7, which is every
//! register the convention carries an argument in; it calls the reporting function through `extern "sysv64"` for the same
//! reason, and restores all of it before the jump.
//!
//! Jump, never call. A thunk that called the export would put its own return address on the stack, so the export would
//! return into the thunk instead of to the guest and every export's return path would change - a defect far larger than the
//! overflow this exists to find. The jump also leaves the guest's return address on top of the stack, which is where the
//! export expects it and where this thunk reads it.
//!
//! Two encoding traps, both of which produce a thunk that runs and prints while mangling a register: a stack destination
//! needs the SIB byte, not only a modrm and a displacement, and an extension register (r8, r9) needs REX.R, which changes
//! the REX byte and not the modrm. xmm8 to xmm15 would need REX.R after the mandatory `F3` prefix, which is why the thunk
//! saves xmm0 to xmm7 only: the convention carries arguments in those eight and in no others, so the other eight are the
//! callee's to clobber and this thunk is the callee.
//!
//! Off unless `ANYANDROID_TRACE_CALLS` is set, the way the loader's other diagnostics are.

use std::sync::atomic::{AtomicUsize, Ordering};

/// The token a case holds while it reads or resets this module's process-global state.
///
/// The counter, the ring, the floor and the last caller are globals because the instrument's subject is the process, not a
/// thread: it exists to see calls across threads, so per-thread state would change what it measures to make a test pass. The
/// cases therefore cannot run at the same time as each other - a case that resets a global another case is filling is not
/// testing its own subject - and the failure only appears where the scheduling is not the one a local run happens to get:
/// eight of eight passed here and three of eight on the runner (docs/DECISIONS.md entry 868).
///
/// A row that counts `serial::guard();` sites cannot tell a case that holds the guard from a case that calls it and drops the
/// result, so the guarantee is the compiler's instead: `Token` cannot be constructed outside `run`, and every test-side
/// accessor to the globals requires one. A case that reads the state outside the guard does not compile.
#[cfg(test)]
pub mod serial {
    use std::sync::{Mutex, MutexGuard, OnceLock};

    static SERIAL: OnceLock<Mutex<()>> = OnceLock::new();

    /// Proof that the caller holds the one guard. Private field, no constructor outside `run`.
    pub struct Token<'a>(#[allow(dead_code)] MutexGuard<'a, ()>);

    pub fn run<R>(f: impl FnOnce(&Token<'_>) -> R) -> R {
        // A case that panicked while holding this leaves the mutex poisoned and every later case would fail on the poison
        // rather than on its subject, so the poison is cleared and the guard handed over.
        let guard = SERIAL
            .get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        f(&Token(guard))
    }
}

pub use state::{REPEAT_THRESHOLD, RING};

const FRAME: u32 = 0xC8;
const VECTOR_AT: u32 = 0x40;

/// Whether the trace is on. Read once: the switch is an environment variable, not something a running process changes.
pub fn enabled() -> bool {
    static ON: AtomicUsize = AtomicUsize::new(2);
    let seen = ON.load(Ordering::Relaxed);
    if seen != 2 {
        return seen == 1;
    }
    let on = std::env::var_os("ANYANDROID_TRACE_CALLS").is_some();
    ON.store(usize::from(on), Ordering::Relaxed);
    on
}

/// Everything the instrument remembers between calls, in one module so that nothing outside it can name a static.
///
/// Why a module and not private statics beside the tests: a child module can name its parent's private items, so `mod tests`
/// living inside this module could read `super::LAST_REPEATS` and the sentence "a case cannot read the state outside the guard"
/// would be false while it compiled. `mod tests` is a sibling of this module, not a descendant, so the statics do not resolve
/// from a case at all, and every public accessor here takes the serialization token - the compiler refuses the read from
/// anywhere outside, and the row requires the token on every public function inside (docs/DECISIONS.md entry 868).
mod state {
    #[cfg(test)]
    use super::serial;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static LAST_CALLER: AtomicUsize = AtomicUsize::new(0);

    /// How many times in a row the same export has been called from the same address, and which address that was.
    ///
    /// Why this and not a stack depth: the thunk jumps to the export, so it never sees the return and cannot count frames. What
    /// it can see is that the same name arrived again from the same caller, and a recursion is exactly that - the same call site
    /// calling the same export, over and over, with no other export in between. The overflow on 99a8d978 arrives right after
    /// `__cxa_guard_acquire` returns, at fixed arguments with only a stack pointer varying, which is what a repeated call looks
    /// like from outside; this counter names the export and the site that repeats (docs/DECISIONS.md entry 865).
    static LAST_REPEATS: AtomicUsize = AtomicUsize::new(0);
    static PREVIOUS: AtomicUsize = AtomicUsize::new(0);
    static PREVIOUS_CALLER: AtomicUsize = AtomicUsize::new(0);

    /// The count at which a repeat is worth a line: enough to be a recursion and not a loop that calls an export a few times.
    pub const REPEAT_THRESHOLD: usize = 8;

    /// The last `RING` thunk entries, in the order they happened.
    ///
    /// Why a ring and not only the repeat counter: the counter names a self-recursion, because that repeats the same export from
    /// the same caller. The 99a8d978 overflow need not be that shape. A cycle that alternates - guest, shim, guest, a different
    /// shim export, back - repeats no pair, so it runs past the threshold in silence. The ring holds the sequence itself, so an
    /// alternating cycle names itself as the order it is (docs/DECISIONS.md entry 865).
    pub const RING: usize = 16;
    static RING_NAMES: [AtomicUsize; RING] = [const { AtomicUsize::new(0) }; RING];
    static RING_CALLERS: [AtomicUsize; RING] = [const { AtomicUsize::new(0) }; RING];
    static RING_RSPS: [AtomicUsize; RING] = [const { AtomicUsize::new(0) }; RING];
    static RING_AT: AtomicUsize = AtomicUsize::new(0);

    /// The guest stack pointer at the first entry of the chain now running, or 0 for no chain yet.
    ///
    /// A chain starts when the guest's stack pointer is above the floor - the stack has unwound past where this chain began - and
    /// runs while it descends. Any descent below the floor is a new depth this run has not reached before, which is what an
    /// unbounded recursion does to a stack, so it is the second thing that prints the ring in full.
    static FLOOR: AtomicUsize = AtomicUsize::new(0);

    /// How many times the ring has been printed for a reason other than the repeat threshold. A number a test can assert.
    static RING_TRIPS: AtomicUsize = AtomicUsize::new(0);

    /// The ring as it stands: `(name, caller, rsp)` for each entry written, oldest first, for a test to read instead of parsing
    /// stderr.
    ///
    /// Oldest first means the order the calls happened in, which is not the order of the slots once the buffer has wrapped: the
    /// ring is circular, so slot 0 stops being the oldest entry the moment `RING_AT` passes sixteen, and a snapshot that read the
    /// slots in index order was a rotation of the sequence while calling itself chronological. A rotation of an odd-length
    /// alternating sequence always contains exactly one equal adjacent pair, which is how a reader would have met this - as an
    /// alternating sequence that is not alternating, in the printed block, for any cycle longer than the buffer
    /// (docs/DECISIONS.md entry 866).
    fn ring_snapshot() -> Vec<(String, usize, usize)> {
        let at = RING_AT.load(Ordering::Relaxed);
        let written = at.min(RING);
        let first = if at >= RING { at % RING } else { 0 };
        let mut out = Vec::with_capacity(written);
        for k in 0..written {
            let i = (first + k) % RING;
            let name = RING_NAMES[i].load(Ordering::Relaxed);
            let text = if name == 0 {
                String::new()
            } else {
                // SAFETY: every name stored here is a NUL-terminated string in a page this module keeps for the life of the
                // process, written by `Thunks::add` before the thunk that reads it exists.
                unsafe { std::ffi::CStr::from_ptr(name as *const std::ffi::c_char) }
                    .to_string_lossy()
                    .into_owned()
            };
            out.push((
                text,
                RING_CALLERS[i].load(Ordering::Relaxed),
                RING_RSPS[i].load(Ordering::Relaxed),
            ));
        }
        out
    }

    /// Empty the ring and its floor, so a test asserts the sequence it made rather than whatever ran before it in this process.
    /// Test-only: the instrument never clears its own buffer, and a reset reachable from production code would be a way to lose
    /// the sequence a crash is about to print.
    #[cfg(test)]
    fn ring_reset() {
        RING_AT.store(0, Ordering::Relaxed);
        FLOOR.store(0, Ordering::Relaxed);
        for i in 0..RING {
            RING_NAMES[i].store(0, Ordering::Relaxed);
            RING_CALLERS[i].store(0, Ordering::Relaxed);
            RING_RSPS[i].store(0, Ordering::Relaxed);
        }
    }

    /// Print the ring in full: the sequence, oldest first, which is the shape an alternating cycle has and a counter cannot see.
    fn print_ring() {
        let entries = ring_snapshot();
        eprintln!(
            "call trace: the last {} export call(s), oldest first:",
            entries.len()
        );
        for (i, (name, caller, rsp)) in entries.iter().enumerate() {
            eprintln!("call trace:   [{i}] {name} from {caller:#x}, guest rsp {rsp:#x}");
        }
    }

    /// The reporting function the thunk calls. `extern "sysv64"` because the thunk is a guest-convention frame on every host.
    ///
    /// # Safety
    /// `name` is a NUL-terminated string this module copied into memory it keeps; `caller` is the address the thunk read from
    /// the top of its frame.
    pub(super) unsafe extern "sysv64" fn report(name: *const u8, caller: usize, rsp: usize) {
        LAST_CALLER.store(caller, Ordering::Relaxed);
        let at = RING_AT.fetch_add(1, Ordering::Relaxed) % RING;
        RING_NAMES[at].store(name as usize, Ordering::Relaxed);
        RING_CALLERS[at].store(caller, Ordering::Relaxed);
        RING_RSPS[at].store(rsp, Ordering::Relaxed);
        // The floor: a chain starts where the stack has unwound to, and a descent below it is a depth this run has not reached.
        let floor = FLOOR.load(Ordering::Relaxed);
        let descended = if floor == 0 || rsp >= floor {
            FLOOR.store(rsp, Ordering::Relaxed);
            false
        } else {
            FLOOR.store(rsp, Ordering::Relaxed);
            true
        };
        let previous = PREVIOUS.swap(name as usize, Ordering::Relaxed);
        let previous_caller = PREVIOUS_CALLER.swap(caller, Ordering::Relaxed);
        let repeats = if previous == name as usize && previous_caller == caller {
            LAST_REPEATS.fetch_add(1, Ordering::Relaxed) + 1
        } else {
            LAST_REPEATS.store(1, Ordering::Relaxed);
            1
        };
        let name = std::ffi::CStr::from_ptr(name as *const std::ffi::c_char).to_string_lossy();
        // One line per call, unbuffered: the trace is read after a crash, so a buffered line is a line that is not there.
        if std::env::var_os("ANYANDROID_TRACE_CALLS_QUIET").is_none() {
            eprintln!("call trace: the guest called {name} and returns to {caller:#x}");
            if repeats >= REPEAT_THRESHOLD {
                eprintln!(
                    "call trace: {name} has now been called {repeats} times in a row from {caller:#x}, which is what a recursion looks like from here"
                );
                print_ring();
            }
            if descended {
                RING_TRIPS.fetch_add(1, Ordering::Relaxed);
                eprintln!(
                    "call trace: the guest stack fell to {rsp:#x}, below the {floor:#x} this chain started at, and this is the sequence that got there"
                );
                print_ring();
            }
        }
    }

    /// The caller, the repeats and the ring trips, for a case that holds the token.
    #[cfg(test)]
    pub fn test_state(_token: &serial::Token<'_>) -> (usize, usize, usize) {
        (
            LAST_CALLER.load(Ordering::Relaxed),
            LAST_REPEATS.load(Ordering::Relaxed),
            RING_TRIPS.load(Ordering::Relaxed),
        )
    }

    /// The ring, for a case that holds the token.
    #[cfg(test)]
    pub fn test_ring(_token: &serial::Token<'_>) -> Vec<(String, usize, usize)> {
        ring_snapshot()
    }

    /// Empty the ring and its floor, for a case that holds the token.
    #[cfg(test)]
    pub fn test_ring_reset(_token: &serial::Token<'_>) {
        ring_reset()
    }
}

/// The general registers saved, as (REX, modrm register field). The order is the order of the save slots.
const GPRS: [(u8, u8); 7] = [
    (0x48, 7), // rdi
    (0x48, 6), // rsi
    (0x48, 2), // rdx
    (0x48, 1), // rcx
    (0x4C, 0), // r8
    (0x4C, 1), // r9
    (0x48, 0), // rax
];

/// Write one thunk into `code` at offset `at`, returning the length it took.
///
/// `base` is the address `code[0]` will be executed at. It is kept as a parameter because the first version of this
/// computed a relative `call` from the offset in the page instead of the address, and the thunk died on it; the call is
/// absolute now, and the address is still what a reader needs to reason about the code.
fn emit(code: &mut [u8], base: usize, at: usize, name: usize, target: usize) -> usize {
    let _ = base;
    let mut w = at;
    macro_rules! put {
        ($($b:expr),+) => {{
            for b in [$($b),+] { code[w] = b; w += 1; }
        }};
    }
    // sub rsp, FRAME
    put!(0x48, 0x81, 0xEC);
    for b in FRAME.to_le_bytes() {
        put!(b);
    }
    // mov [rsp+disp32], reg for each saved general register
    for (i, (rex, reg)) in GPRS.iter().enumerate() {
        put!(*rex, 0x89, 0x84 | (reg << 3), 0x24);
        for b in ((i as u32) * 8).to_le_bytes() {
            put!(b);
        }
    }
    // movdqu [rsp+disp32], xmm0..xmm7
    for i in 0..8u32 {
        put!(0xF3, 0x0F, 0x7F, 0x84 | ((i as u8) << 3), 0x24);
        for b in (VECTOR_AT + i * 16).to_le_bytes() {
            put!(b);
        }
    }
    // mov rdi, name
    put!(0x48, 0xBF);
    for b in (name as u64).to_le_bytes() {
        put!(b);
    }
    // mov rsi, [rsp+FRAME] - the guest's return address
    put!(0x48, 0x8B, 0xB4, 0x24);
    for b in FRAME.to_le_bytes() {
        put!(b);
    }
    // lea rdx, [rsp+FRAME] - the guest's stack pointer as it arrived, which is where the floor is measured.
    put!(0x48, 0x8D, 0x94, 0x24);
    for b in FRAME.to_le_bytes() {
        put!(b);
    }
    // mov rax, report; call rax - an absolute call, not a relative one. The thunk page is `mmap`ed wherever the kernel
    // puts it and this binary is loaded wherever the loader puts it, and the distance between them is far past the two
    // gigabytes a rel32 can reach: the relative form pointed into nowhere and the thunk died on it.
    put!(0x48, 0xB8);
    for b in (state::report as *const () as usize as u64).to_le_bytes() {
        put!(b);
    }
    put!(0xFF, 0xD0);
    // movdqu xmm0..xmm7, [rsp+disp32]
    for i in 0..8u32 {
        put!(0xF3, 0x0F, 0x6F, 0x84 | ((i as u8) << 3), 0x24);
        for b in (VECTOR_AT + i * 16).to_le_bytes() {
            put!(b);
        }
    }
    // mov reg, [rsp+disp32] for each saved general register
    for (i, (rex, reg)) in GPRS.iter().enumerate() {
        put!(*rex, 0x8B, 0x84 | (reg << 3), 0x24);
        for b in ((i as u32) * 8).to_le_bytes() {
            put!(b);
        }
    }
    // add rsp, FRAME
    put!(0x48, 0x81, 0xC4);
    for b in FRAME.to_le_bytes() {
        put!(b);
    }
    // mov rax, target; jmp rax - a jump, so the export's return goes to the guest and not back here
    put!(0x48, 0xB8);
    for b in (target as u64).to_le_bytes() {
        put!(b);
    }
    put!(0xFF, 0xE0);
    w - at
}

/// The most bytes one thunk takes, so a page can be sized before anything is emitted.
pub const THUNK_BYTES: usize = 320;

/// Executable memory this process wrote, kept for the life of the process because a guest holds the addresses.
pub struct Thunks {
    base: usize,
    used: usize,
    size: usize,
}

impl Thunks {
    /// Reserve room for `count` thunks.
    pub fn new(count: usize) -> Result<Thunks, String> {
        let size = (count * THUNK_BYTES).next_multiple_of(4096).max(4096);
        let base = crate::sys::reserve(size)?;
        crate::sys::commit(
            base,
            size,
            crate::sys::PROT_READ | crate::sys::PROT_WRITE | crate::sys::PROT_EXEC,
        )?;
        Ok(Thunks {
            base,
            used: 0,
            size,
        })
    }

    /// A thunk for `name` jumping to `target`.
    pub fn add(&mut self, name: &str, target: usize) -> Result<usize, String> {
        if self.used + THUNK_BYTES > self.size {
            return Err(format!(
                "the thunk page holds {} thunks and this is one more",
                self.size / THUNK_BYTES
            ));
        }
        let name_at = crate::sys::reserve(64)?;
        crate::sys::commit(name_at, 64, crate::sys::PROT_READ | crate::sys::PROT_WRITE)?;
        let bytes: Vec<u8> = name
            .as_bytes()
            .iter()
            .copied()
            .chain(std::iter::once(0))
            .collect();
        if bytes.len() > 64 {
            return Err(format!(
                "the name {name} does not fit the 64 bytes kept for it"
            ));
        }
        // SAFETY: the mapping above is this process's own, committed writable, and 64 bytes long.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), name_at as *mut u8, bytes.len()) };
        let at = self.base + self.used;
        // SAFETY: `at` is inside the committed executable mapping and THUNK_BYTES of it are free.
        let code = unsafe { std::slice::from_raw_parts_mut(self.base as *mut u8, self.size) };
        let took = emit(code, self.base, self.used, name_at, target);
        debug_assert!(took <= THUNK_BYTES);
        self.used += THUNK_BYTES;
        Ok(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The probe sets the six integer arguments itself, calls the thunk in rbx, and exposes the address of the instruction
    // after the call: that address is what the thunk must report as the guest's return address, and asserting it exactly is
    // the difference between "a thunk forwards calls" and "a thunk forwards calls and does not change the return path".
    //
    // It also copies the four words of its own caller's frame, which sit above its return address, out before the call and
    // again after it: a thunk that wrote into the frame it was called from shows up as a difference. It reads them rather
    // than writing a pattern there, because those words belong to the caller and a probe that overwrote them would be the
    // defect it is looking for.
    std::arch::global_asm!(
        ".globl anyandroid_trace_probe",
        "anyandroid_trace_probe:",
        "  push rbx",
        "  mov rbx, rdi",
        "  mov rax, [rsp+16]",
        "  mov [rip+anyandroid_trace_probe_seen], rax",
        "  mov rax, [rsp+24]",
        "  mov [rip+anyandroid_trace_probe_seen+8], rax",
        "  mov rax, [rsp+32]",
        "  mov [rip+anyandroid_trace_probe_seen+16], rax",
        "  mov rax, [rsp+40]",
        "  mov [rip+anyandroid_trace_probe_seen+24], rax",
        "  mov rdi, 11",
        "  mov rsi, 22",
        "  mov rdx, 33",
        "  mov rcx, 44",
        "  mov r8, 55",
        "  mov r9, 66",
        "  call rbx",
        ".globl anyandroid_trace_probe_marker",
        "anyandroid_trace_probe_marker:",
        "  mov r10, rax",
        "  mov rax, [rsp+16]",
        "  mov [rip+anyandroid_trace_probe_seen+32], rax",
        "  mov rax, [rsp+24]",
        "  mov [rip+anyandroid_trace_probe_seen+40], rax",
        "  mov rax, [rsp+32]",
        "  mov [rip+anyandroid_trace_probe_seen+48], rax",
        "  mov rax, [rsp+40]",
        "  mov [rip+anyandroid_trace_probe_seen+56], rax",
        "  mov rax, r10",
        "  pop rbx",
        "  ret",
        ".bss",
        ".globl anyandroid_trace_probe_seen",
        // The alignment is declared, because nothing else declares it. Without this line the symbol lands wherever the
        // section's default puts it, and on the Windows runner it landed four bytes off: the case then read an [i64; 8]
        // through a pointer that was not a multiple of eight, and Rust's own check aborted the binary with
        // `misaligned pointer dereference: address must be a multiple of 0x8 but is 0x7ff73950dcd4` - which reads as a
        // pointer bug in the test rather than a symbol with no alignment (docs/DECISIONS.md entry 876).
        ".p2align 3",
        "anyandroid_trace_probe_seen:",
        "  .zero 64",
        ".text",
    );

    // `extern "sysv64"`, not `extern "C"`: the probe is hand-written assembly that takes the thunk in rdi, and on Windows
    // `extern "C"` is the win64 convention, which carries the first argument in rcx. The Rust side therefore passed the thunk
    // in rcx while the assembly read rdi, and `call rbx` jumped to whatever rbx held - the access violation the Windows run
    // died of, in the case that asserts the thunk's return address. The module's machine code is one convention on every
    // host, so every declaration beside it says which one rather than taking the platform's
    // (docs/DECISIONS.md entry 873).
    extern "sysv64" {
        fn anyandroid_trace_probe(thunk: usize) -> i64;
        fn anyandroid_trace_probe_marker();
        static anyandroid_trace_probe_seen: [i64; 8];
    }

    /// The export the thunk stands in front of: six integers added, so every argument register has to arrive.
    unsafe extern "sysv64" fn sum6(a: i64, b: i64, c: i64, d: i64, e: i64, f: i64) -> i64 {
        a + b + c + d + e + f
    }

    /// The module's machine code is one convention, and its declarations say which. On Linux `extern "C"` is the SysV
    /// convention, so a declaration that drifted back to it would pass every test on this host and fail on Windows the way
    /// entry 873's access violation failed; the source is the only place the difference is visible here.
    ///
    /// Comments are stripped before the search, because this module's own prose names the platform convention twice and a
    /// scan that read prose would red on its own explanation. And the search is for `extern` followed by `"C"`, not for the
    /// braced form: a foreign function is usually declared bare - `extern "C" fn name();` - and a check that matched only
    /// `extern "C" {` would pass the spelling the next person writes (docs/DECISIONS.md entry 873).
    #[test]
    fn no_declaration_in_this_module_takes_the_platform_convention() {
        crate::call_trace::serial::run(|_s| {
            const SOURCE: &str = include_str!("call_trace.rs");
            let mut code = String::with_capacity(SOURCE.len());
            let mut rest = SOURCE;
            // Comments removed without a regex, because this crate keeps its dependencies to the standard library.
            while let Some(start) = rest.find("//") {
                code.push_str(&rest[..start]);
                match rest[start..].find('\n') {
                    Some(end) => rest = &rest[start + end..],
                    None => {
                        rest = "";
                        break;
                    }
                }
            }
            code.push_str(rest);
            let mut offenders = Vec::new();
            let mut from = 0;
            while let Some(at) = code[from..].find("extern") {
                let after = &code[from + at + "extern".len()..];
                let trimmed = after.trim_start();
                if trimmed.starts_with("\"C\"") {
                    offenders.push(from + at);
                }
                from += at + "extern".len();
            }
            assert!(
                offenders.is_empty(),
                "a declaration in call_trace.rs takes the platform's convention, and the machine code beside it is SysV"
            );
            assert!(
                code.contains("extern \"sysv64\""),
                "the probe is not declared with the convention its assembly is written for"
            );
        });
    }

    #[test]
    fn the_thunk_forwards_every_argument_and_the_return_address_is_the_instruction_after_the_call()
    {
        crate::call_trace::serial::run(|s| {
            let mut thunks = Thunks::new(4).expect("a page of thunks");
            let thunk = thunks
                .add("sum6", sum6 as *const () as usize)
                .expect("a thunk");
            let returned = unsafe { anyandroid_trace_probe(thunk) };
            assert_eq!(
                returned,
                11 + 22 + 33 + 44 + 55 + 66,
                "an argument did not arrive through the thunk"
            );
            // The symbol the words are read from has to be aligned for an [i64; 8], and this says so by name rather than
            // letting the read abort with Rust's generic misaligned-pointer message (docs/DECISIONS.md entry 876).
            let seen_at = core::ptr::addr_of!(anyandroid_trace_probe_seen) as usize;
            assert_eq!(
                seen_at % 8,
                0,
                "the words live at {seen_at:#x}, which is not a multiple of eight, so the symbol carries no alignment"
            );
            let marker = anyandroid_trace_probe_marker as *const () as usize;
            let seen = unsafe { anyandroid_trace_probe_seen };
            let _ = seen;
            for i in 0..4 {
                assert_eq!(
                    seen[i],
                    seen[4 + i],
                    "the thunk wrote into the caller's frame, word {i} above the return address"
                );
            }
            // The reported caller is the marker: the address of the instruction after the call the probe made.
            let reported = crate::call_trace::state::test_state(s).0;
            assert_eq!(reported, marker, "the thunk reported {reported:#x} as the guest's return address, and the instruction after the call is {marker:#x}");
        });
    }
}

#[cfg(test)]
mod direct {
    use super::*;

    unsafe extern "sysv64" fn sum6(a: i64, b: i64, c: i64, d: i64, e: i64, f: i64) -> i64 {
        a + b + c + d + e + f
    }

    #[test]
    fn the_thunk_forwards_a_call_made_from_rust() {
        crate::call_trace::serial::run(|_s| {
            let mut thunks = Thunks::new(4).expect("a page of thunks");
            let thunk = thunks
                .add("sum6", sum6 as *const () as usize)
                .expect("a thunk");
            let call: unsafe extern "sysv64" fn(i64, i64, i64, i64, i64, i64) -> i64 =
                unsafe { std::mem::transmute(thunk) };
            let returned = unsafe { call(1, 2, 3, 4, 5, 6) };
            assert_eq!(returned, 21);
        });
    }
}

#[cfg(test)]
mod probe {
    use super::*;

    #[test]
    fn the_page_is_executable_and_the_bytes_are_what_we_think() {
        crate::call_trace::serial::run(|_s| {
            let base = crate::sys::reserve(4096).expect("reserve");
            crate::sys::commit(
                base,
                4096,
                crate::sys::PROT_READ | crate::sys::PROT_WRITE | crate::sys::PROT_EXEC,
            )
            .expect("protect");
            unsafe { std::ptr::write(base as *mut u8, 0xC3) };
            let f: unsafe extern "sysv64" fn() = unsafe { std::mem::transmute(base) };
            unsafe { f() };
            // The emitter's own length, so the page can be sized without guessing: a thunk that outgrows THUNK_BYTES would
            // overlap the next one and every call after it would be a jump into the middle of a thunk.
            let mut code = vec![0u8; 512];
            let n = emit(&mut code, 0x4000, 0, 0x1000, 0x2000);
            assert!(
                n <= THUNK_BYTES,
                "a thunk takes {n} bytes and the page gives each one {THUNK_BYTES}"
            );
        });
    }
}

#[cfg(test)]
mod bisect {
    use super::*;

    #[test]
    fn a_thunk_in_front_of_a_ret_returns() {
        crate::call_trace::serial::run(|_s| {
            let base = crate::sys::reserve(4096).expect("reserve");
            crate::sys::commit(
                base,
                4096,
                crate::sys::PROT_READ | crate::sys::PROT_WRITE | crate::sys::PROT_EXEC,
            )
            .expect("protect");
            unsafe { std::ptr::write(base as *mut u8, 0xC3) };
            let mut thunks = Thunks::new(4).expect("page");
            let thunk = thunks.add("ret", base).expect("thunk");
            let f: unsafe extern "sysv64" fn() = unsafe { std::mem::transmute(thunk) };
            unsafe { f() };
        });
    }
}

#[cfg(test)]
mod repeats {
    use super::*;

    unsafe extern "sysv64" fn sum6(a: i64, b: i64, c: i64, d: i64, e: i64, f: i64) -> i64 {
        a + b + c + d + e + f
    }

    #[test]
    fn the_same_export_from_the_same_site_is_counted_as_a_repeat() {
        crate::call_trace::serial::run(|s| {
            let mut thunks = Thunks::new(4).expect("a page of thunks");
            let thunk = thunks
                .add("sum6", sum6 as *const () as usize)
                .expect("a thunk");
            let call: unsafe extern "sysv64" fn(i64, i64, i64, i64, i64, i64) -> i64 =
                unsafe { std::mem::transmute(thunk) };
            // One call site, sixteen calls: the caller address is the same every time, which is the shape a recursion has.
            for _ in 0..16 {
                assert_eq!(unsafe { call(1, 2, 3, 4, 5, 6) }, 21);
            }
            assert!(
                crate::call_trace::state::test_state(s).1 >= REPEAT_THRESHOLD,
                "sixteen calls from one site did not reach the threshold: {}",
                crate::call_trace::state::test_state(s).1
            );
        });
    }
}

#[cfg(test)]
mod ring {
    use super::*;

    unsafe extern "sysv64" fn one(a: i64, b: i64, c: i64, d: i64, e: i64, f: i64) -> i64 {
        a + b + c + d + e + f
    }

    /// The entries this module's own thunks wrote, oldest first. Filtered by name because the ring is shared with every
    /// other test in this binary, and an unfiltered assertion would be an assertion about which test ran first.
    fn ours(s: &crate::call_trace::serial::Token<'_>) -> Vec<(String, usize, usize)> {
        crate::call_trace::state::test_ring(s)
            .into_iter()
            .filter(|(name, _, _)| name == "ring-a" || name == "ring-b")
            .collect()
    }

    // A recursion, so the guest's stack pointer descends one frame per level: the second thing that prints the ring. Two
    // exports alternate down the chain, because that is the shape the repeat counter cannot see and the one this test exists
    // for. The chain is real - one frame per level, on this thread's own stack - and it stops at nine levels rather than at
    // the guard page, because a stack that actually overflows takes the whole test binary with it and the ring's print would
    // go to a process that no longer exists to be read.
    #[inline(never)]
    fn descend(a: usize, b: usize, depth: usize) -> i64 {
        let call_a: unsafe extern "sysv64" fn(i64, i64, i64, i64, i64, i64) -> i64 =
            unsafe { std::mem::transmute(a) };
        let call_b: unsafe extern "sysv64" fn(i64, i64, i64, i64, i64, i64) -> i64 =
            unsafe { std::mem::transmute(b) };
        let here = unsafe { call_a(0, 0, 0, 0, 0, 0) } + unsafe { call_b(0, 0, 0, 0, 0, 0) };
        if depth == 0 {
            return here;
        }
        here + descend(a, b, depth - 1)
    }

    #[test]
    fn the_ring_keeps_the_order_an_alternating_cycle_makes() {
        crate::call_trace::serial::run(|s| {
            crate::call_trace::state::test_ring_reset(s);
            let mut thunks = Thunks::new(4).expect("a page of thunks");
            let a = thunks
                .add("ring-a", one as *const () as usize)
                .expect("a thunk");
            let b = thunks
                .add("ring-b", one as *const () as usize)
                .expect("a thunk");
            let call_a: unsafe extern "sysv64" fn(i64, i64, i64, i64, i64, i64) -> i64 =
                unsafe { std::mem::transmute(a) };
            let call_b: unsafe extern "sysv64" fn(i64, i64, i64, i64, i64, i64) -> i64 =
                unsafe { std::mem::transmute(b) };
            // The shape a counter cannot see: two exports, one after the other, no pair repeating.
            for _ in 0..3 {
                assert_eq!(unsafe { call_a(1, 0, 0, 0, 0, 0) }, 1);
                assert_eq!(unsafe { call_b(2, 0, 0, 0, 0, 0) }, 2);
            }
            let entries = ours(s);
            assert!(
                entries.len() >= 2,
                "the ring kept {} of this test's calls",
                entries.len()
            );
            let names: Vec<&str> = entries.iter().map(|(n, _, _)| n.as_str()).collect();
            assert!(
                names.contains(&"ring-a") && names.contains(&"ring-b"),
                "the ring does not name both exports: {names:?}"
            );
            // Alternating, not two runs: an entry's neighbour is the other name, which is the sequence a cycle has.
            for pair in names.windows(2) {
                assert_ne!(
                    pair[0], pair[1],
                    "the ring lost the alternation between this test's calls: {names:?}"
                );
            }
            // And the caller is recorded beside the name, so the sequence says where each call came from.
            assert!(
                entries
                    .iter()
                    .all(|(_, caller, rsp)| *caller != 0 && *rsp != 0),
                "an entry in the ring has no caller or no stack pointer: {entries:?}"
            );
        });
    }

    #[test]
    fn the_ring_reads_chronologically_past_the_end_of_the_buffer() {
        crate::call_trace::serial::run(|s| {
            // The case the rotation survived: twenty entries through a sixteen-slot ring, each a different export called once, in
            // a known order. Reading the slots in index order returns a rotation of that order once the buffer has wrapped, and a
            // rotation is not the sequence - which is what the printed block would have shown to a reader as an alternating
            // sequence that is not alternating (docs/DECISIONS.md entry 866).
            crate::call_trace::state::test_ring_reset(s);
            let mut thunks = Thunks::new(24).expect("a page of thunks");
            let mut calls: Vec<unsafe extern "sysv64" fn(i64, i64, i64, i64, i64, i64) -> i64> =
                Vec::new();
            for i in 0..20 {
                let thunk = thunks
                    .add(&format!("ring-seq-{i}"), one as *const () as usize)
                    .expect("a thunk");
                calls.push(unsafe {
                    std::mem::transmute::<
                        usize,
                        unsafe extern "sysv64" fn(i64, i64, i64, i64, i64, i64) -> i64,
                    >(thunk)
                });
            }
            for call in &calls {
                assert_eq!(unsafe { call(1, 0, 0, 0, 0, 0) }, 1);
            }
            let names: Vec<String> = crate::call_trace::state::test_ring(s)
                .into_iter()
                .map(|(name, _, _)| name)
                .filter(|name| name.starts_with("ring-seq-"))
                .collect();
            // Sixteen slots, twenty calls: the window holds the last sixteen, in the order they were made.
            let want: Vec<String> = (4..20).map(|i| format!("ring-seq-{i}")).collect();
            assert_eq!(
                names, want,
                "the ring did not read chronologically past the end of the buffer"
            );
        });
    }

    #[test]
    fn a_descent_below_the_chain_floor_prints_the_ring() {
        crate::call_trace::serial::run(|s| {
            let mut thunks = Thunks::new(4).expect("a page of thunks");
            let a = thunks
                .add("ring-a", one as *const () as usize)
                .expect("a thunk");
            let b = thunks
                .add("ring-b", one as *const () as usize)
                .expect("a thunk");
            // The ring this case asserts on is the one this case makes: a shared buffer with whatever ran before it in
            // this process is not a sequence, and asserting on it is asserting about the order the tests were scheduled in.
            crate::call_trace::state::test_ring_reset(s);
            let before = crate::call_trace::state::test_state(s).2;
            let sum = descend(a, b, 8);
            assert_eq!(sum, 0);
            let after = crate::call_trace::state::test_state(s).2;
            assert!(
            after > before,
            "nine levels of a real recursion did not take the guest stack below the floor this chain started at: {before} -> {after}"
        );
            // And the sequence that got there alternates, which is what the printed ring has to show.
            let names: Vec<String> = ours(s).into_iter().map(|(n, _, _)| n).collect();
            assert!(
                names.len() >= 8,
                "the ring kept {} of the calls the chain made",
                names.len()
            );
            for pair in names.windows(2) {
                assert_ne!(
                    pair[0], pair[1],
                    "the descent did not alternate in the ring: {names:?}"
                );
            }
        });
    }
}

#[cfg(test)]
mod commit {
    #[test]
    fn a_reservation_that_is_committed_can_be_written_and_run() {
        // The pair the trace needs and the pair it used: reserve, then commit, then write, then execute. On Windows `reserve`
        // is VirtualAlloc(MEM_RESERVE) and commits nothing, and `VirtualProtect` on uncommitted memory fails with
        // ERROR_INVALID_ADDRESS (487) - so the trace asked Windows to protect memory it had never been given and could not
        // execute there at all. This case is the same on every host, which is why the Windows run of it is the measurement
        // that was missing (docs/DECISIONS.md entry 869).
        crate::call_trace::serial::run(|_s| {
            let base = crate::sys::reserve(4096).expect("a reservation");
            crate::sys::commit(
                base,
                4096,
                crate::sys::PROT_READ | crate::sys::PROT_WRITE | crate::sys::PROT_EXEC,
            )
            .expect("the reservation is committed with the rights the trace needs");
            unsafe { std::ptr::write(base as *mut u8, 0xC3) };
            let f: unsafe extern "sysv64" fn() = unsafe { std::mem::transmute(base) };
            unsafe { f() };
        });
    }
}
