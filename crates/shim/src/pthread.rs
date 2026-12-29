//! The pthread objects, in bionic's shape rather than glibc's.
//!
//! bionic's `pthread_mutex_t` is four bytes and glibc's is forty; a forwarding wrapper hands the guest's object to
//! glibc, which writes past the end of it and corrupts the guest's struct (docs/NATIVE_SHIM_SPIKE.md, 3.1). So the
//! object is ours and the operations are implemented on it: an atomic word, and a futex wait when it is contended.
//!
//! What this does not claim: real concurrency, and any memory ordering beyond what the atomics themselves provide.
//! Nothing on the path measured so far creates a thread, so `pthread_create` stays trapped.

use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};

const UNLOCKED: i32 = 0;
const LOCKED: i32 = 1;
const CONTENDED: i32 = 2;
const EBUSY: i32 = 16;

/// bionic's `pthread_mutex_t`: four bytes.
#[repr(C)]
pub struct Mutex {
    state: AtomicI32,
}

#[allow(dead_code)]
impl Mutex {
    const fn new() -> Self {
        Mutex {
            state: AtomicI32::new(UNLOCKED),
        }
    }
}

/// bionic's `pthread_cond_t`: four bytes, a sequence counter waited on through the futex.
#[repr(C)]
pub struct Cond {
    seq: AtomicI32,
}

#[allow(dead_code)]
impl Cond {
    const fn new() -> Self {
        Cond {
            seq: AtomicI32::new(0),
        }
    }
}

const FUTEX_WAIT: i64 = 0;
const FUTEX_WAKE: i64 = 1;

extern "C" {
    fn syscall(number: i64, ...) -> i64;
}

/// The host's futex number, read from the host's headers by build.rs. The number is the host's; a wrong one is a
/// hang rather than an error, which is why it is not typed here.
fn futex_number() -> i64 {
    env!("SHIM_SYS_FUTEX").parse().unwrap_or(0)
}

unsafe fn futex_wait(word: *const i32, expected: i32) {
    let n = futex_number();
    if n == 0 {
        return;
    }
    let _ = syscall(
        n,
        word,
        FUTEX_WAIT,
        expected,
        std::ptr::null::<u8>(),
        std::ptr::null::<u8>(),
        0,
    );
}

unsafe fn futex_wake(word: *const i32, count: i32) {
    let n = futex_number();
    if n == 0 {
        return;
    }
    let _ = syscall(
        n,
        word,
        FUTEX_WAKE,
        count,
        std::ptr::null::<u8>(),
        std::ptr::null::<u8>(),
        0,
    );
}

#[no_mangle]
pub unsafe extern "C" fn pthread_mutex_init(m: *mut Mutex, _attr: *const i32) -> i32 {
    if m.is_null() {
        return 22; // EINVAL
    }
    (*m).state.store(UNLOCKED, Ordering::Relaxed);
    0
}

#[no_mangle]
pub unsafe extern "C" fn pthread_mutex_destroy(_m: *mut Mutex) -> i32 {
    0
}

/// The caller's return address and the argument registers, as the call that reached this shim left them.
///
/// A stack walk answers a different question: it names the frames a walker can see, not the call that was made. These are
/// captured by the stub in front of `pthread_mutex_lock` before any prologue moves the stack, and printed by the trace
/// (docs/DECISIONS.md entry 852).
///
/// The four registers the stub captures are rcx, rdx, r8 and r9. They are the argument registers on the Windows x64 ABI,
/// which is the ABI the four reds fault under, and they are printed on every host because a stub that captured one set on
/// one host and another set on another would be two instruments. On a SysV host they are not the arguments - the object's
/// arguments arrive in rdi and rsi there - and the line says what they held rather than calling them arguments
/// (docs/DECISIONS.md entry 852).
pub static ENTRY_RETURN: AtomicU64 = AtomicU64::new(0);
pub static ENTRY_ARG0: AtomicU64 = AtomicU64::new(0);
pub static ENTRY_ARG1: AtomicU64 = AtomicU64::new(0);
pub static ENTRY_ARG2: AtomicU64 = AtomicU64::new(0);
pub static ENTRY_ARG3: AtomicU64 = AtomicU64::new(0);

/// The captured entry values, for the trace to print.
pub fn entry_capture() -> (usize, [usize; 4]) {
    (
        ENTRY_RETURN.load(Ordering::Relaxed) as usize,
        [
            ENTRY_ARG0.load(Ordering::Relaxed) as usize,
            ENTRY_ARG1.load(Ordering::Relaxed) as usize,
            ENTRY_ARG2.load(Ordering::Relaxed) as usize,
            ENTRY_ARG3.load(Ordering::Relaxed) as usize,
        ],
    )
}

// The stub in front of `pthread_mutex_lock`, which writes the return address and the four argument registers and then
// jumps to the body. It clobbers only rax, so the call it forwards is the call that arrived. This copy is the ELF one and
// carries `.type` and `.size`; the COFF copy below is the same instructions without them, and both capture - the Windows
// build is not a build without the capture (docs/DECISIONS.md entries 100 and 853).
// ELF only, and named as ELF rather than as "not Windows": Mach-O refuses `.type` and `.size` as well, and a cfg written
// as the complement of one format selects the other one that does not take them (docs/DECISIONS.md entry 853).
#[cfg(all(
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "android")
))]
core::arch::global_asm!(
    ".globl pthread_mutex_lock",
    ".type pthread_mutex_lock, @function",
    "pthread_mutex_lock:",
    "  mov (%rsp), %rax",
    "  mov %rax, {ret}(%rip)",
    "  mov %rcx, {a0}(%rip)",
    "  mov %rdx, {a1}(%rip)",
    "  mov %r8,  {a2}(%rip)",
    "  mov %r9,  {a3}(%rip)",
    "  jmp {body}",
    ".size pthread_mutex_lock, .-pthread_mutex_lock",
    ret = sym ENTRY_RETURN,
    a0 = sym ENTRY_ARG0,
    a1 = sym ENTRY_ARG1,
    a2 = sym ENTRY_ARG2,
    a3 = sym ENTRY_ARG3,
    body = sym pthread_mutex_lock_body,
    options(att_syntax)
);

// The same stub on COFF, which has no `.type` or `.size` and refuses them: the instructions are the same, and the symbol is
// still global so the object's call reaches it (docs/DECISIONS.md entry 100).
#[cfg(all(target_arch = "x86_64", target_os = "windows"))]
core::arch::global_asm!(
    ".globl pthread_mutex_lock",
    "pthread_mutex_lock:",
    "  mov (%rsp), %rax",
    "  mov %rax, {ret}(%rip)",
    "  mov %rcx, {a0}(%rip)",
    "  mov %rdx, {a1}(%rip)",
    "  mov %r8,  {a2}(%rip)",
    "  mov %r9,  {a3}(%rip)",
    "  jmp {body}",
    ret = sym ENTRY_RETURN,
    a0 = sym ENTRY_ARG0,
    a1 = sym ENTRY_ARG1,
    a2 = sym ENTRY_ARG2,
    a3 = sym ENTRY_ARG3,
    body = sym pthread_mutex_lock_body,
    options(att_syntax)
);

/// Where a mutex pointer came from, printed when `ANYANDROID_TRACE_MUTEX` is set.
///
/// The four Windows reds fault inside the shim's compare-exchange writing to `libc++_shared.so + 0xfbe00`, which is that
/// library's `.text`: a mutex pointer that is a code address. `pthread_mutex_lock` is the only path in this shim that
/// compares and exchanges on an address the guest supplied, so the question "where did this pointer come from" is asked
/// here, with the address resolved to the module that owns it and the protection committed there
/// (docs/DECISIONS.md entry 848).
///
/// What it does not do: name the module on a host whose maps it cannot read. The Linux branch reads `/proc/self/maps`; the
/// Windows branch queries the page with `VirtualQuery` and the owning image with `GetModuleFileNameW`, and that branch is
/// written and printed on 850's run, which is what named `libc++_shared.so + 0xfbe00` and its `PAGE_EXECUTE_READ`
/// protection. A host that can answer neither prints the address and says so rather than inventing a module name
/// (docs/DECISIONS.md entries 849, 850 and 852).
fn trace_mutex(what: &str, m: *mut Mutex) {
    if std::env::var_os("ANYANDROID_TRACE_MUTEX").is_none() {
        return;
    }
    let address = m as usize;
    // One line per distinct address, and the not-writable sentence once for that address: the trace exists to answer
    // "where did this pointer come from", and a line per lock call buries the answer in volume. The run that carried it
    // per call lost two rows to the 600s budget with no output at all, which is the opposite of evidence
    // (docs/DECISIONS.md entry 851).
    static SEEN: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());
    {
        let mut seen = match SEEN.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if seen.contains(&address) {
            return;
        }
        seen.push(address);
    }
    let described = describe_address(address);
    // The not-writable line is outside the branch that names a module on purpose. It sat inside it once, which made it
    // unreachable on every host whose lookup answered nothing - the line that says "this is not a mutex" could not fire
    // on the host where the fault happens (docs/DECISIONS.md entry 849). The host spells a permission in its own case, so
    // both cases are read rather than one being assumed (entry 848).
    let writable = described
        .as_ref()
        .map(|(_, _, protection, _)| protection.contains('w') || protection.contains('W'))
        .unwrap_or(false);
    // The module's name and digest are taken before the match moves the tuple, because the slot block below needs them
    // and the match consumes it (docs/DECISIONS.md entry 853).
    let module_name = described.as_ref().map(|(module, _, _, _)| module.clone());
    let module_digest = described.as_ref().map(|(_, _, _, digest)| digest.clone());
    match described {
        Some((module, offset, protection, digest)) => {
            eprintln!(
                "shim mutex: {what}({address:#x}) is {module} + {offset:#x}, committed {protection}, sha256 {digest}"
            );
        }
        None => eprintln!(
            "shim mutex: {what}({address:#x}) is in no mapping this host can name, so this build cannot say which module owns it"
        ),
    }
    if !writable {
        eprintln!(
            "shim mutex: {what} was handed an address that is not writable, so it is not a mutex: the compare-exchange there faults on the page rather than on the guest's own request"
        );
    }
    // The caller, and the argument registers as the call arrived. Printed on every call that reaches the trace, not only
    // on the not-writable ones: the comparison that matters is between a run whose destination is a data address and one
    // whose destination is code, and that comparison only exists if the runs that pass are in the log too
    // (docs/DECISIONS.md entry 852).
    let (return_address, args) = entry_capture();
    if return_address != 0 {
        let caller = match describe_address(return_address) {
            Some((module, offset, protection, _)) => {
                format!("{module} + {offset:#x}, committed {protection}")
            }
            None => "no mapping this host can name".to_string(),
        };
        // The bytes are read only where the address resolves to a mapping, so the trace cannot fault on a return address a
        // host cannot place: an unreadable page is a worse outcome than a line that says where the call came from.
        let bytes = if describe_address(return_address).is_some() {
            let mut out = String::new();
            for index in 0..32 {
                let byte =
                    unsafe { std::ptr::read_volatile((return_address as *const u8).add(index)) };
                out.push_str(&format!("{byte:02x}"));
            }
            out
        } else {
            "not readable here".to_string()
        };
        eprintln!(
            "shim mutex: {what} was called from {caller}, and the 32 bytes there are {bytes}"
        );
        eprintln!(
            "shim mutex: the call arrived with rcx {:#x}, rdx {:#x}, r8 {:#x}, r9 {:#x} (the argument registers on the Windows x64 ABI this fault is on; on a SysV host the object's arguments arrive in rdi and rsi)",
            args[0], args[1], args[2], args[3]
        );
        // The three slots, printed only for the build whose offsets they are. A slot's offset is measured from the module's
        // base, and `describe_address` answers with an offset into the mapping that holds the address, so the base is
        // resolved separately (docs/DECISIONS.md entry 853).
        if module_digest.as_deref() == Some(LIBCXX_X86_64_SHA256) {
            {
                if let Some(base) = module_base_for(address) {
                    for line in slot_lines(base, |at| unsafe { *(at as *const usize) }) {
                        eprintln!("{line}");
                    }
                } else {
                    eprintln!(
                        "shim mutex: {} is the build the record names and this host cannot resolve its base, so the three slots are not read",
                        module_name.as_deref().unwrap_or("this module")
                    );
                }
            }
        }
    }
}

/// The digest of the x86_64 `libc++_shared.so` the four reds fault in, as the trace printed it on 850's run.
///
/// The slot offsets below belong to that build, so they are printed only for a module whose digest is this one: a line
/// about another library would be a number without its build, which is the defect this record keeps removing
/// (docs/DECISIONS.md entries 852 and 853).
const LIBCXX_X86_64_SHA256: &str =
    "39faf2d59346e65a18980f207794fab2f1faff8a8de3f087b8319a181fa16fbd";

/// The three slots the record names, as (offset from the module base, the address the record expects, what the slot is).
const NAMED_SLOTS: [(usize, usize, &str); 3] = [
    (
        0x156598,
        0xface0,
        "the GOT slot for _ZNSt6__ndk18ios_base4InitC1Ev",
    ),
    (
        0x156440,
        0xe96e0,
        "the GOT slot for _ZNSt6__ndk18ios_base4initEPv",
    ),
    (
        0x1522b8,
        0xfbdd0,
        "the .data.rel.ro vtable slot for __stdoutbuf<wchar_t>::overflow",
    ),
];

/// One line per named slot, with the value found and the value the record expects, so a correct run and a broken one are
/// different lines rather than different readings of the same one.
///
/// `read` is how the caller reads a word, which is what makes this testable on a host that does not have the library: the
/// test supplies a closure over a buffer and gets the same lines a run would print (docs/DECISIONS.md entry 853).
fn slot_lines(base: usize, read: impl Fn(usize) -> usize) -> Vec<String> {
    NAMED_SLOTS
        .iter()
        .map(|(offset, expected, what)| {
            let found = read(base + offset);
            let expected_address = base + expected;
            let verdict = if found == expected_address {
                "as the record expects"
            } else {
                "NOT what the record expects"
            };
            format!(
                "shim mutex: {what} at base+{offset:#x} holds {found:#x}, and the record expects base+{expected:#x} ({expected_address:#x}): {verdict}"
            )
        })
        .collect()
}

/// The base of the module that owns an address: the lowest mapping of the same file, which is where a slot's offset is
/// measured from.
///
/// `describe_address` answers with an offset into the mapping that holds the address, and a mapping is not a module: a
/// library has several, and only the first starts at the base (docs/DECISIONS.md entry 853).
#[cfg(target_os = "linux")]
fn module_base_for(address: usize) -> Option<usize> {
    let maps = std::fs::read_to_string("/proc/self/maps").ok()?;
    let mut path = None;
    for line in maps.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 6 || !fields[5].starts_with('/') {
            continue;
        }
        let mut ends = fields[0].split('-');
        let start = usize::from_str_radix(ends.next()?, 16).ok()?;
        let end = usize::from_str_radix(ends.next()?, 16).ok()?;
        if start <= address && address < end {
            path = Some(fields[5].to_string());
            break;
        }
    }
    let path = path?;
    let mut lowest: Option<usize> = None;
    for line in maps.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 6 || fields[5] != path {
            continue;
        }
        let start = usize::from_str_radix(fields[0].split('-').next()?, 16).ok()?;
        lowest = Some(lowest.map_or(start, |current| current.min(start)));
    }
    lowest
}

/// The base of the module that owns an address, from the page's own allocation base: an image mapping's allocation base
/// is the module's base, which is where a slot's offset is measured from (docs/DECISIONS.md entry 853).
#[cfg(target_os = "windows")]
fn module_base_for(address: usize) -> Option<usize> {
    #[repr(C)]
    struct MemoryBasicInformation {
        base_address: usize,
        allocation_base: usize,
        allocation_protect: u32,
        partition_id: u16,
        region_size: usize,
        state: u32,
        protect: u32,
        ty: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn VirtualQuery(
            address: *const core::ffi::c_void,
            buffer: *mut MemoryBasicInformation,
            length: usize,
        ) -> usize;
    }
    let mut information = MemoryBasicInformation {
        base_address: 0,
        allocation_base: 0,
        allocation_protect: 0,
        partition_id: 0,
        region_size: 0,
        state: 0,
        protect: 0,
        ty: 0,
    };
    let written = unsafe {
        VirtualQuery(
            address as *const core::ffi::c_void,
            &mut information,
            core::mem::size_of::<MemoryBasicInformation>(),
        )
    };
    if written == 0 || information.allocation_base == 0 {
        return None;
    }
    Some(information.allocation_base)
}

/// The module, offset, protection and digest for an address, from the host's own map of the process.
///
/// The digest is of the file the mapping names, so a line that says `libc++_shared.so + 0xfbe00` can be checked against the
/// copy the run actually loaded rather than against a copy the reader assumes (docs/DECISIONS.md entries 847 and 849).
#[cfg(target_os = "linux")]
fn describe_address(address: usize) -> Option<(String, usize, String, String)> {
    let maps = std::fs::read_to_string("/proc/self/maps").ok()?;
    for line in maps.lines() {
        let mut fields = line.split_whitespace();
        let range = fields.next()?;
        let protection = fields.next()?.to_string();
        let mut ends = range.split('-');
        let start = usize::from_str_radix(ends.next()?, 16).ok()?;
        let end = usize::from_str_radix(ends.next()?, 16).ok()?;
        if start <= address && address < end {
            let (module, digest) = match fields.last() {
                Some(path) if path.starts_with('/') => {
                    let name = std::path::Path::new(path).file_name().map_or_else(
                        || path.to_string(),
                        |file| file.to_string_lossy().into_owned(),
                    );
                    let digest = crate::sha256::file(std::path::Path::new(path))
                        .unwrap_or_else(|why| format!("unreadable ({why})"));
                    (name, digest)
                }
                _ => ("an anonymous mapping".to_string(), "not-a-file".to_string()),
            };
            return Some((module, address - start, protection, digest));
        }
    }
    None
}

/// The same answer on Windows: the page's committed protection from `VirtualQuery`, and the owning image's path from
/// `GetModuleFileNameW` with the digest of that file.
///
/// This branch cannot be compiled or run on the host this cut was written on, and the entry says so rather than implying it
/// was tested: what is checked here is the Linux branch and the digest, and the Windows branch is checked by the Windows
/// job compiling it and by the first run that prints a line.
#[cfg(target_os = "windows")]
fn describe_address(address: usize) -> Option<(String, usize, String, String)> {
    #[repr(C)]
    struct MemoryBasicInformation {
        base_address: usize,
        allocation_base: usize,
        allocation_protect: u32,
        partition_id: u16,
        region_size: usize,
        state: u32,
        protect: u32,
        ty: u32,
    }
    extern "system" {
        fn VirtualQuery(
            address: usize,
            buffer: *mut MemoryBasicInformation,
            length: usize,
        ) -> usize;
        fn GetModuleFileNameW(module: usize, filename: *mut u16, size: u32) -> u32;
    }
    let mut information = MemoryBasicInformation {
        base_address: 0,
        allocation_base: 0,
        allocation_protect: 0,
        partition_id: 0,
        region_size: 0,
        state: 0,
        protect: 0,
        ty: 0,
    };
    let written = unsafe {
        VirtualQuery(
            address,
            &mut information,
            std::mem::size_of::<MemoryBasicInformation>(),
        )
    };
    if written == 0 {
        return None;
    }
    let protection = match information.protect & 0xff {
        0x01 => "PAGE_NOACCESS",
        0x02 => "PAGE_READONLY",
        0x04 => "PAGE_READWRITE",
        0x08 => "PAGE_WRITECOPY",
        0x10 => "PAGE_EXECUTE",
        0x20 => "PAGE_EXECUTE_READ",
        0x40 => "PAGE_EXECUTE_READWRITE",
        0x80 => "PAGE_EXECUTE_WRITECOPY",
        _ => "an unrecognised protection",
    }
    .to_string();
    let mut buffer = vec![0u16; 32768];
    let length =
        unsafe { GetModuleFileNameW(information.allocation_base, buffer.as_mut_ptr(), 32768) };
    if length == 0 {
        return Some((
            "a mapping with no module behind it".to_string(),
            address - information.allocation_base,
            protection,
            "not-a-file".to_string(),
        ));
    }
    let path = String::from_utf16_lossy(&buffer[..length as usize]);
    let name = std::path::Path::new(&path)
        .file_name()
        .map_or_else(|| path.clone(), |file| file.to_string_lossy().into_owned());
    let digest = crate::sha256::file(std::path::Path::new(&path))
        .unwrap_or_else(|why| format!("unreadable ({why})"));
    Some((
        name,
        address - information.allocation_base,
        protection,
        digest,
    ))
}

/// The name the object imports, on a host whose architecture has no stub: the body itself, so the export exists and the
/// trace prints its lines without the caller's return address, which that build cannot capture.
#[cfg(not(target_arch = "x86_64"))]
#[no_mangle]
pub unsafe extern "C" fn pthread_mutex_lock(m: *mut Mutex) -> i32 {
    pthread_mutex_lock_body(m)
}

/// `int pthread_mutex_lock(pthread_mutex_t *)`, the body the stub forwards to.
///
/// # Safety
/// `m` is the object's mutex word: it must point to at least 40 readable and writable bytes, or be null, which is answered
/// with EINVAL rather than dereferenced. The word is written only at this module's own offsets inside those 40 bytes, and a
/// pointer to a page that is not writable is reported by the trace and then faults at the compare-exchange, which is the
/// defect the trace exists to name.
#[export_name = "pthread_mutex_lock_body"]
pub unsafe extern "C" fn pthread_mutex_lock_body(m: *mut Mutex) -> i32 {
    if m.is_null() {
        return 22;
    }
    trace_mutex("pthread_mutex_lock", m);
    let state = &(*m).state;
    if state
        .compare_exchange(UNLOCKED, LOCKED, Ordering::Acquire, Ordering::Relaxed)
        .is_ok()
    {
        return 0;
    }
    // Contended: mark it and wait until the word is no longer CONTENDED. A waiter that loses the race loops, which
    // is the shape the futex requires and the reason the wake is issued by the unlocker.
    loop {
        if state.swap(CONTENDED, Ordering::Acquire) != CONTENDED {
            futex_wait(state.as_ptr(), CONTENDED);
        }
        if state
            .compare_exchange(UNLOCKED, CONTENDED, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
        {
            return 0;
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn pthread_mutex_trylock(m: *mut Mutex) -> i32 {
    if m.is_null() {
        return 22;
    }
    trace_mutex("pthread_mutex_trylock", m);
    match (*m)
        .state
        .compare_exchange(UNLOCKED, LOCKED, Ordering::Acquire, Ordering::Relaxed)
    {
        Ok(_) => 0,
        Err(_) => EBUSY,
    }
}

#[no_mangle]
pub unsafe extern "C" fn pthread_mutex_unlock(m: *mut Mutex) -> i32 {
    if m.is_null() {
        return 22;
    }
    trace_mutex("pthread_mutex_unlock", m);
    if m.is_null() {
        return 22;
    }
    let state = &(*m).state;
    if state.swap(UNLOCKED, Ordering::Release) == CONTENDED {
        futex_wake(state.as_ptr(), 1);
    }
    0
}

#[no_mangle]
pub unsafe extern "C" fn pthread_cond_init(c: *mut Cond, _attr: *const i32) -> i32 {
    if c.is_null() {
        return 22;
    }
    (*c).seq.store(0, Ordering::Relaxed);
    0
}

#[no_mangle]
pub unsafe extern "C" fn pthread_cond_destroy(_c: *mut Cond) -> i32 {
    0
}

#[no_mangle]
pub unsafe extern "C" fn pthread_cond_wait(c: *mut Cond, m: *mut Mutex) -> i32 {
    if c.is_null() || m.is_null() {
        return 22;
    }
    let seq = (*c).seq.load(Ordering::Relaxed);
    pthread_mutex_unlock(m);
    futex_wait((*c).seq.as_ptr(), seq);
    pthread_mutex_lock_body(m);
    0
}

#[no_mangle]
pub unsafe extern "C" fn pthread_cond_signal(c: *mut Cond) -> i32 {
    if c.is_null() {
        return 22;
    }
    (*c).seq.fetch_add(1, Ordering::Release);
    futex_wake((*c).seq.as_ptr(), 1);
    0
}

#[no_mangle]
pub unsafe extern "C" fn pthread_cond_broadcast(c: *mut Cond) -> i32 {
    if c.is_null() {
        return 22;
    }
    (*c).seq.fetch_add(1, Ordering::Release);
    futex_wake((*c).seq.as_ptr(), i32::MAX);
    0
}

// The attribute objects are four bytes each, as bionic has them: the guest writes into one and hands it back, so
// the size has to match bionic's, not glibc's. The mutex type lives in the low two bits, which is where bionic
// keeps it.
#[no_mangle]
pub unsafe extern "C" fn pthread_mutexattr_init(a: *mut i32) -> i32 {
    if a.is_null() {
        return 22;
    }
    *a = 0;
    0
}

#[no_mangle]
pub unsafe extern "C" fn pthread_mutexattr_destroy(_a: *mut i32) -> i32 {
    0
}

#[no_mangle]
pub unsafe extern "C" fn pthread_mutexattr_settype(a: *mut i32, t: i32) -> i32 {
    if a.is_null() {
        return 22;
    }
    *a = (*a & !3) | (t & 3);
    0
}

#[no_mangle]
pub unsafe extern "C" fn pthread_mutexattr_gettype(a: *const i32, t: *mut i32) -> i32 {
    if a.is_null() || t.is_null() {
        return 22;
    }
    *t = *a & 3;
    0
}

#[no_mangle]
pub unsafe extern "C" fn pthread_condattr_init(a: *mut i32) -> i32 {
    if a.is_null() {
        return 22;
    }
    *a = 0;
    0
}

#[no_mangle]
pub unsafe extern "C" fn pthread_condattr_destroy(_a: *mut i32) -> i32 {
    0
}

#[cfg(test)]
mod slot_tests {
    use super::{slot_lines, NAMED_SLOTS};

    /// The slot lines say both numbers, and the verdict is the comparison rather than a constant: a host that printed
    /// "as the record expects" without reading the word would pass the first case and fail the second
    /// (docs/DECISIONS.md entry 853).
    #[test]
    fn a_slot_holding_the_expected_address_and_one_holding_something_else_are_different_lines() {
        let base = 0x1000_0000usize;
        let correct: Vec<(usize, usize)> = NAMED_SLOTS
            .iter()
            .map(|(offset, expected, _)| (base + offset, base + expected))
            .collect();
        let lines = slot_lines(base, |at| {
            correct
                .iter()
                .find(|(slot, _)| *slot == at)
                .map_or(0xdead_beef, |(_, value)| *value)
        });
        assert_eq!(lines.len(), 3);
        for line in &lines {
            assert!(
                line.contains("as the record expects"),
                "a slot holding the expected address was not reported as expected: {line}"
            );
        }
        // One slot holds a code address that is not the one the record expects, which is the shape of the defect the
        // four reds are: the line must say so rather than printing a number and leaving the reader to compare.
        let broken = slot_lines(base, |at| {
            if at == base + NAMED_SLOTS[0].0 {
                base + 0xfbe00
            } else {
                correct
                    .iter()
                    .find(|(slot, _)| *slot == at)
                    .map_or(0, |(_, value)| *value)
            }
        });
        assert!(
            broken[0].contains("NOT what the record expects"),
            "a slot holding base+0xfbe00 was not reported as wrong: {}",
            broken[0]
        );
        assert!(
            broken[0].contains("fbe00") && broken[0].contains("face0"),
            "the line does not carry both the value found and the value expected: {}",
            broken[0]
        );
    }
}
