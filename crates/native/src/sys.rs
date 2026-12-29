//! The platform calls the loader needs: anonymous memory with a chosen protection, and the %fs base of
//! the current thread. Nothing here is a wrapper library: it is the two calls each platform offers,
//! declared by hand, so the crate keeps its promise of no dependencies (docs/DECISIONS.md entry 82).

pub const PROT_READ: u32 = 1;
pub const PROT_WRITE: u32 = 2;
pub const PROT_EXEC: u32 = 4;

/// Reserve `size` bytes of address space with no access. The loader maps the segments inside it.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn reserve(size: usize) -> Result<usize, String> {
    // mmap(NULL, size, PROT_NONE, MAP_PRIVATE|MAP_ANONYMOUS, -1, 0)
    let p = unsafe { syscall6(9, 0, size, 0, 0x22, usize::MAX, 0) };
    if p < 0 {
        return Err(format!("mmap(PROT_NONE, {size}) failed: errno {}", -p));
    }
    Ok(p as usize)
}

/// Map `size` bytes at exactly `addr` with `prot`.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn map_at(addr: usize, size: usize, prot: u32) -> Result<(), String> {
    // MAP_PRIVATE|MAP_ANONYMOUS|MAP_FIXED
    let p = unsafe { syscall6(9, addr, size, prot as usize, 0x32, usize::MAX, 0) };
    if p < 0 {
        return Err(format!(
            "mmap(MAP_FIXED, {size} at {addr:#x}) failed: errno {}",
            -p
        ));
    }
    if p as usize != addr {
        return Err(format!(
            "mmap moved the mapping: asked {addr:#x}, got {p:#x}"
        ));
    }
    Ok(())
}

/// Give `addr` `size` bytes of the address space `prot`, committing them if this platform needs that.
///
/// Why this is not `protect`: on Windows `reserve` is `VirtualAlloc(MEM_RESERVE)`, which reserves address space and commits
/// nothing, and `VirtualProtect` on a page that is not committed fails with ERROR_INVALID_ADDRESS (487). A caller that
/// reserved and then changed protection was asking Windows to protect memory it had not been given, which is the defect
/// that stopped the export-call trace from running on Windows at all (docs/DECISIONS.md entry 869). On Linux the mapping
/// `reserve` made is already there, so committing is changing its protection.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn commit(addr: usize, size: usize, prot: u32) -> Result<(), String> {
    protect(addr, size, prot)
}

/// Change the protection of an existing mapping.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn protect(addr: usize, size: usize, prot: u32) -> Result<(), String> {
    let p = unsafe { syscall6(10, addr, size, prot as usize, 0, 0, 0) };
    if p < 0 {
        return Err(format!(
            "mprotect({addr:#x}, {size}, {prot}) failed: errno {}",
            -p
        ));
    }
    Ok(())
}

/// Zeroed, readable and writable memory, anywhere in the address space.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn alloc(size: usize) -> Result<usize, String> {
    let p = unsafe { syscall6(9, 0, size, 3, 0x22, usize::MAX, 0) };
    if p < 0 {
        return Err(format!("mmap(RW, {size}) failed: errno {}", -p));
    }
    Ok(p as usize)
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
unsafe fn syscall6(
    n: usize,
    a1: usize,
    a2: usize,
    a3: usize,
    a4: usize,
    a5: usize,
    a6: usize,
) -> isize {
    let ret: isize;
    core::arch::asm!(
        "syscall",
        inlateout("rax") n as isize => ret,
        in("rdi") a1,
        in("rsi") a2,
        in("rdx") a3,
        in("r10") a4,
        in("r8") a5,
        in("r9") a6,
        lateout("rcx") _,
        lateout("r11") _,
        options(nostack)
    );
    ret
}

/// What `VirtualQuery` fills in, for the platform's own answer about a region's protection.
#[cfg(target_os = "windows")]
#[repr(C)]
pub struct MemoryBasicInformation {
    pub base: usize,
    pub allocation_base: usize,
    pub allocation_protect: u32,
    pub partition_id: u16,
    pub pad: u16,
    pub region_size: usize,
    pub state: u32,
    pub protect: u32,
    pub kind: u32,
}

#[cfg(target_os = "windows")]
mod win {
    pub const MEM_COMMIT: u32 = 0x1000;
    pub const MEM_RESERVE: u32 = 0x2000;
    pub const PAGE_NOACCESS: u32 = 0x01;
    pub const PAGE_READONLY: u32 = 0x02;
    pub const PAGE_READWRITE: u32 = 0x04;
    pub const PAGE_EXECUTE_READ: u32 = 0x20;
    pub const PAGE_EXECUTE_READWRITE: u32 = 0x40;

    extern "system" {
        pub fn VirtualAlloc(addr: usize, size: usize, ty: u32, protect: u32) -> usize;
        pub fn VirtualProtect(addr: usize, size: usize, new: u32, old: *mut u32) -> i32;
        pub fn GetLastError() -> u32;
        pub fn VirtualQuery(
            addr: usize,
            buf: *mut super::MemoryBasicInformation,
            len: usize,
        ) -> usize;
    }
}

#[cfg(target_os = "windows")]
pub fn reserve(size: usize) -> Result<usize, String> {
    let p = unsafe { win::VirtualAlloc(0, size, win::MEM_RESERVE, win::PAGE_NOACCESS) };
    if p == 0 {
        return Err(format!("VirtualAlloc(reserve {size}) failed: {}", unsafe {
            win::GetLastError()
        }));
    }
    Ok(p)
}

#[cfg(target_os = "windows")]
pub fn map_at(addr: usize, size: usize, prot: u32) -> Result<(), String> {
    let page = win_page(prot, true);
    let p = unsafe { win::VirtualAlloc(addr, size, win::MEM_COMMIT, page) };
    if p == 0 {
        return Err(format!(
            "VirtualAlloc(commit {size} at {addr:#x}) failed: {}",
            unsafe { win::GetLastError() }
        ));
    }
    if p != addr {
        return Err(format!(
            "VirtualAlloc moved the mapping: asked {addr:#x}, got {p:#x}"
        ));
    }
    Ok(())
}

/// Commit `addr` `size` bytes with `prot`, for a reservation this process already holds.
#[cfg(target_os = "windows")]
pub fn commit(addr: usize, size: usize, prot: u32) -> Result<(), String> {
    let page = win_page(prot, true);
    let p = unsafe { win::VirtualAlloc(addr, size, win::MEM_COMMIT, page) };
    if p == 0 {
        return Err(format!(
            "VirtualAlloc(commit {size} at {addr:#x}) failed: {}",
            unsafe { win::GetLastError() }
        ));
    }
    if p != addr {
        return Err(format!(
            "VirtualAlloc moved the mapping: asked {addr:#x}, got {p:#x}"
        ));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
pub fn protect(addr: usize, size: usize, prot: u32) -> Result<(), String> {
    let mut old = 0u32;
    let ok = unsafe { win::VirtualProtect(addr, size, win_page(prot, false), &mut old) };
    if ok == 0 {
        return Err(format!(
            "VirtualProtect({addr:#x}, {size}, {prot}) failed: {}",
            unsafe { win::GetLastError() }
        ));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
pub fn alloc(size: usize) -> Result<usize, String> {
    let p = unsafe {
        win::VirtualAlloc(
            0,
            size,
            win::MEM_COMMIT | win::MEM_RESERVE,
            win::PAGE_READWRITE,
        )
    };
    if p == 0 {
        return Err(format!("VirtualAlloc({size}) failed: {}", unsafe {
            win::GetLastError()
        }));
    }
    Ok(p)
}

#[cfg(target_os = "windows")]
fn win_page(prot: u32, writable: bool) -> u32 {
    let exec = prot & PROT_EXEC != 0;
    let write = writable || prot & PROT_WRITE != 0;
    match (exec, write) {
        (true, true) => win::PAGE_EXECUTE_READWRITE,
        (true, false) => win::PAGE_EXECUTE_READ,
        (false, true) => win::PAGE_READWRITE,
        (false, false) => win::PAGE_READONLY,
    }
}

/// The current thread's %fs base. The instructions fault where the CPU or the OS does not offer
/// FSGSBASE; the spike in spike/fsgsbase measures that, and this crate assumes the answer it found.
#[cfg(target_arch = "x86_64")]
pub fn read_fs_base() -> u64 {
    let base: u64;
    unsafe {
        core::arch::asm!("rdfsbase {}", out(reg) base, options(nostack, nomem));
    }
    base
}

#[cfg(target_arch = "x86_64")]
pub fn write_fs_base(base: u64) {
    unsafe {
        core::arch::asm!("wrfsbase {}", in(reg) base, options(nostack, nomem));
    }
    trace_write(base);
}

/// The `%fs` base to put back after a host call, read before the call. Zero off Windows, where the host's C library
/// owns the register and this code must not touch it.
pub fn host_call_fs_base() -> u64 {
    #[cfg(windows)]
    {
        read_fs_base()
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// Put the base back after a host call that may have blocked. A real wait clears `%fs` on this platform - measured at
/// 200 of 200 for `Sleep(1)` and 0 of 2000 for a yield (docs/DECISIONS.md entries 566 and 573) - so every host call the
/// shim forwards saves the base first and restores it here, and only when the call actually changed it.
pub fn restore_fs_base(before: u64) {
    #[cfg(windows)]
    {
        if read_fs_base() != before {
            write_fs_base(before);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = before;
    }
}

/// Whether `write_fs_base` reports each write. Off by default, so no other row's log changes; a row that wants the
/// trace turns it on itself, and says in its own output that it did (docs/DECISIONS.md entry 564).
static TRACE_WRITES: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// One number per write, so the log can be read as a sequence: which write was the last one before a fault.
static WRITE_SEQUENCE: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// Turn the write trace on. Called by a row that wants every write reported, before it starts calling the guest.
pub fn trace_writes(on: bool) {
    TRACE_WRITES.store(on, core::sync::atomic::Ordering::Relaxed);
}

/// Report one write: its sequence number, the value asked for, the value read back immediately afterwards, the
/// boundary's nesting depth and the thread. Only two things in this process can write `%fs` - the guest's own code
/// and this function - so a log of every write through this function either shows a write of zero between the last
/// correct write and a fault, or shows none (docs/DECISIONS.md entry 564).
/// How many writes the trace has reported, so a test can say the instrument runs at all.
pub fn write_sequence() -> u64 {
    WRITE_SEQUENCE.load(core::sync::atomic::Ordering::Relaxed)
}

fn trace_write(asked: u64) {
    if !TRACE_WRITES.load(core::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let sequence = WRITE_SEQUENCE.fetch_add(1, core::sync::atomic::Ordering::Relaxed) + 1;
    let read_back = read_fs_base();
    eprintln!(
        "fs writes: #{sequence} asked 0x{asked:x}, read back 0x{read_back:x}, boundary depth {}, on thread {}",
        crate::guest_tls::nesting_depth(),
        crate::fault::thread_id()
    );
}

/// The protection the platform reports for the page containing `addr`, as `PROT_*` bits, with the
/// platform's own description of the region (docs/DECISIONS.md entry 88).
///
/// This is a read of the platform's record, not the loader's intention: the point of asking is that a
/// line saying "the loader made the GOT read-only" proves nothing, and the mapping's own permissions do.
/// `None` means the platform would not answer, and the caller prints that instead of a value.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn protection_of(addr: usize) -> Option<(u32, String)> {
    let maps = std::fs::read_to_string("/proc/self/maps").ok()?;
    for line in maps.lines() {
        let mut fields = line.split_whitespace();
        let range = fields.next()?;
        let perms = fields.next()?;
        let (lo, hi) = range.split_once('-')?;
        let lo = usize::from_str_radix(lo, 16).ok()?;
        let hi = usize::from_str_radix(hi, 16).ok()?;
        if addr < lo || addr >= hi {
            continue;
        }
        let b = perms.as_bytes();
        let mut bits = 0;
        if b.first() == Some(&b'r') {
            bits |= PROT_READ;
        }
        if b.get(1) == Some(&b'w') {
            bits |= PROT_WRITE;
        }
        if b.get(2) == Some(&b'x') {
            bits |= PROT_EXEC;
        }
        return Some((bits, format!("/proc/self/maps: {line}")));
    }
    None
}

/// The same question on Windows, through `VirtualQuery`: the protection the memory manager holds for the
/// region containing `addr`, which is what `VirtualProtect` last set.
#[cfg(target_os = "windows")]
pub fn protection_of(addr: usize) -> Option<(u32, String)> {
    let mut info = MemoryBasicInformation {
        base: 0,
        allocation_base: 0,
        allocation_protect: 0,
        partition_id: 0,
        pad: 0,
        region_size: 0,
        state: 0,
        protect: 0,
        kind: 0,
    };
    let asked = core::mem::size_of::<MemoryBasicInformation>();
    let got = unsafe { win::VirtualQuery(addr, &mut info, asked) };
    if got == 0 {
        return None;
    }
    let bits = match info.protect & 0xff {
        win::PAGE_NOACCESS => 0,
        win::PAGE_READONLY => PROT_READ,
        win::PAGE_READWRITE | 0x08 => PROT_READ | PROT_WRITE,
        0x10 => PROT_EXEC,
        win::PAGE_EXECUTE_READ => PROT_READ | PROT_EXEC,
        win::PAGE_EXECUTE_READWRITE | 0x80 => PROT_READ | PROT_WRITE | PROT_EXEC,
        _ => return None,
    };
    Some((
        bits,
        format!(
            "VirtualQuery: base {:#x}, size {}, state {:#x}, protect {:#x}",
            info.base, info.region_size, info.state, info.protect
        ),
    ))
}

/// What `VirtualQuery` says about the region holding `addr`: its state, its protection and its size, with nothing allocated.
///
/// `protection_of` above answers the same question for the load path and formats a sentence; a fault handler cannot allocate
/// and does not need the sentence, so the three fields come back raw and the caller words them (docs/DECISIONS.md entry 819).
#[cfg(target_os = "windows")]
pub fn region_of(addr: usize) -> Option<(u32, u32, usize)> {
    let mut info = MemoryBasicInformation {
        base: 0,
        allocation_base: 0,
        allocation_protect: 0,
        partition_id: 0,
        pad: 0,
        region_size: 0,
        state: 0,
        protect: 0,
        kind: 0,
    };
    let asked = core::mem::size_of::<MemoryBasicInformation>();
    let got = unsafe { win::VirtualQuery(addr, &mut info, asked) };
    if got == 0 {
        return None;
    }
    Some((info.state, info.protect, info.region_size))
}

/// Round `v` up to a multiple of `a`, which must not be zero.
/// The address of `name` in the host process itself, or nothing.
///
/// A host image - our own shim, compiled for this host - imports the host's C library, and under `dlopen` the system
/// loader would answer those imports from the process's own tables. Loading such an image as a module has to do the same
/// thing, and this is that question asked of the platform: `dlsym(RTLD_DEFAULT, ...)` on a Unix host, `GetProcAddress`
/// over the modules the process already holds on Windows. A guest image never reaches this function: its imports are the
/// census table's and its own `DT_NEEDED` (docs/DECISIONS.md entry 505).
#[cfg(unix)]
pub fn host_symbol(name: &str) -> Option<usize> {
    use core::ffi::{c_char, c_void};
    use std::ffi::CString;
    extern "C" {
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    let asked = CString::new(name).ok()?;
    // RTLD_DEFAULT is the null handle on every libc this crate runs on, and it means "the process and everything it has
    // loaded", which is the scope the system loader would have searched.
    let found = unsafe { dlsym(core::ptr::null_mut(), asked.as_ptr()) };
    if found.is_null() {
        None
    } else {
        Some(found as usize)
    }
}

/// Load a host library into this process, so its symbols answer `host_symbol` from then on.
///
/// A soname the mapping hands to the host - `libz.so` is the host's zlib - is only answerable if the process actually has
/// that library: `dlsym(RTLD_DEFAULT, ...)` sees what is loaded, not what is on disk. This is the system loader doing the
/// loading, which is the same thing the dlopen path did (docs/DECISIONS.md entries 489 and 505).
#[cfg(unix)]
pub fn load_host_library(path: &str) -> Result<(), String> {
    use core::ffi::{c_char, c_void};
    use std::ffi::CString;
    extern "C" {
        fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
        fn dlerror() -> *mut c_char;
    }
    let asked = CString::new(path).map_err(|e| format!("{path} is not a path: {e}"))?;
    // RTLD_NOW | RTLD_GLOBAL: every symbol resolved now, and the library's names in the process's global scope.
    let handle = unsafe { dlopen(asked.as_ptr(), 2 | 0x100) };
    if handle.is_null() {
        let why = unsafe {
            let error = dlerror();
            if error.is_null() {
                "no reason given".to_string()
            } else {
                std::ffi::CStr::from_ptr(error)
                    .to_string_lossy()
                    .into_owned()
            }
        };
        return Err(format!(
            "{path} could not be loaded into this process: {why}"
        ));
    }
    Ok(())
}

/// The Windows half of `load_host_library`: `LoadLibraryA`, which puts the DLL's exports in the process.
#[cfg(windows)]
pub fn load_host_library(path: &str) -> Result<(), String> {
    use core::ffi::c_void;
    use std::ffi::CString;
    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryA(name: *const u8) -> *mut c_void;
    }
    let asked = CString::new(path).map_err(|e| format!("{path} is not a path: {e}"))?;
    let module = unsafe { LoadLibraryA(asked.as_ptr() as *const u8) };
    if module.is_null() {
        Err(format!("{path} could not be loaded into this process"))
    } else {
        Ok(())
    }
}

/// Whether `addr` belongs to the library at `path` rather than to anything else the process has loaded.
///
/// This is what keeps a host library from answering names that are not its own: `dlsym(RTLD_DEFAULT, "malloc")` finds the C
/// library's `malloc` whatever library the caller meant, so a guest's `malloc` would be answered by the host's through a
/// soname mapping meant for zlib. `dladdr` says which file an address came from, and only that file's own names are
/// answered (docs/DECISIONS.md entry 505).
#[cfg(unix)]
pub fn address_belongs_to(addr: usize, path: &str) -> bool {
    use core::ffi::{c_char, c_void};
    #[repr(C)]
    struct DlInfo {
        dli_fname: *const c_char,
        dli_fbase: *mut c_void,
        dli_sname: *const c_char,
        dli_saddr: *mut c_void,
    }
    #[cfg(unix)]
    extern "C" {
        fn dladdr(addr: *const c_void, info: *mut DlInfo) -> i32;
    }
    let mut info = DlInfo {
        dli_fname: core::ptr::null(),
        dli_fbase: core::ptr::null_mut(),
        dli_sname: core::ptr::null(),
        dli_saddr: core::ptr::null_mut(),
    };
    let found = unsafe { dladdr(addr as *const c_void, &mut info) };
    if found == 0 || info.dli_fname.is_null() {
        return false;
    }
    let file = unsafe { std::ffi::CStr::from_ptr(info.dli_fname) }.to_string_lossy();
    // The paths differ in their leading directories on some hosts, so the comparison is on the file's own name.
    let wanted = std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string());
    file.ends_with(&wanted)
}

/// The Windows half: the module an address belongs to, compared with the module the path names.
#[cfg(windows)]
pub fn address_belongs_to(addr: usize, path: &str) -> bool {
    use core::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleExA(flags: u32, name: *const u8, module: *mut *mut c_void) -> i32;
        fn GetModuleFileNameA(module: *mut c_void, buffer: *mut u8, size: u32) -> u32;
    }
    const FROM_ADDRESS: u32 = 0x4;
    const UNCHANGED_REFCOUNT: u32 = 0x2;
    let mut owner: *mut c_void = core::ptr::null_mut();
    let ok = unsafe {
        GetModuleHandleExA(
            FROM_ADDRESS | UNCHANGED_REFCOUNT,
            addr as *const u8,
            &mut owner,
        )
    };
    if ok == 0 || owner.is_null() {
        return false;
    }
    let mut buffer = [0u8; 1024];
    let len =
        unsafe { GetModuleFileNameA(owner, buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    let file = String::from_utf8_lossy(&buffer[..len.min(buffer.len())]).to_string();
    let wanted = std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string());
    file.ends_with(&wanted)
}

/// The Windows half of `host_symbol`: the executable's own module first, then the C runtime the process links, because a
/// host image's imports are `malloc` and `memcpy` rather than anything the executable exports.
#[cfg(windows)]
pub fn host_symbol(name: &str) -> Option<usize> {
    use core::ffi::c_void;
    use std::ffi::CString;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleA(name: *const u8) -> *mut c_void;
        fn LoadLibraryA(name: *const u8) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    }
    let asked = CString::new(name).ok()?;
    // Every module the process has loaded, not a list of three: a hand-written list of what the platform provides is
    // plausible, self-consistent and wrong, and this one was wrong in the direction that hides work - `windows-provided.txt`
    // says the platform has `wcslen` while the shim run's own unresolved list said nothing answered it
    // (docs/DECISIONS.md entry 534). `EnumProcessModules` asks the loader what is there.
    let mut modules: Vec<*mut c_void> = Vec::new();
    unsafe {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentProcess() -> *mut c_void;
        }
        #[link(name = "psapi")]
        extern "system" {
            fn EnumProcessModules(
                process: *mut c_void,
                modules: *mut *mut c_void,
                size: u32,
                needed: *mut u32,
            ) -> i32;
        }
        let process = GetCurrentProcess();
        let mut needed: u32 = 0;
        EnumProcessModules(process, core::ptr::null_mut(), 0, &mut needed);
        let count = needed as usize / core::mem::size_of::<*mut c_void>();
        if count > 0 {
            let mut listed: Vec<*mut c_void> = vec![core::ptr::null_mut(); count];
            if EnumProcessModules(process, listed.as_mut_ptr(), needed, &mut needed) != 0 {
                modules = listed;
            }
        }
    }
    // The exe and the CRT are asked first and kept, so a name the loader's list somehow leaves out is still answered by the
    // module this process started in (docs/DECISIONS.md entry 534).
    for library in [
        None,
        Some("ucrtbase.dll"),
        Some("msvcrt.dll"),
        Some("kernel32.dll"),
    ] {
        let module = match library {
            None => unsafe { GetModuleHandleA(core::ptr::null()) },
            Some(lib) => match CString::new(lib) {
                Ok(name) => unsafe { LoadLibraryA(name.as_ptr() as *const u8) },
                Err(_) => core::ptr::null_mut(),
            },
        };
        if !module.is_null() && !modules.contains(&module) {
            modules.push(module);
        }
    }
    for module in modules {
        if module.is_null() {
            continue;
        }
        let found = unsafe { GetProcAddress(module, asked.as_ptr() as *const u8) };
        if !found.is_null() {
            return Some(found as usize);
        }
    }
    None
}

pub fn align_up(v: usize, a: usize) -> usize {
    let a = a.max(1);
    v.div_ceil(a) * a
}

/// Readable and writable memory at exactly `addr`, for a page that has to sit beside something else. The canary
/// patch places its guard this way, so that a 32-bit `%rip` displacement reaches it (docs/DECISIONS.md entry 163).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn alloc_at(addr: usize, size: usize) -> Result<usize, String> {
    // MAP_PRIVATE|MAP_ANONYMOUS|MAP_FIXED_NOREPLACE: a page that has to sit beside something else, and a
    // refusal rather than a clobber if something is already there.
    let p = unsafe { syscall6(9, addr, size, 3, 0x100022, usize::MAX, 0) };
    if p < 0 || p as usize != addr {
        return Err(format!(
            "mmap(MAP_FIXED_NOREPLACE, {size} at {addr:#x}) refused: {}",
            if p < 0 {
                format!("errno {}", -p)
            } else {
                format!("the kernel chose {p:#x}")
            }
        ));
    }
    Ok(addr)
}

/// Eight bytes from the platform's random source. `None` where the call fails, and the caller then refuses to
/// patch rather than using a value that is not random.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn random_u64() -> Option<u64> {
    let mut value = 0u64;
    // getrandom(2) is 318 on x86-64.
    let n = unsafe { syscall6(318, &mut value as *mut u64 as usize, 8, 0, 0, 0, 0) };
    if n == 8 {
        Some(value)
    } else {
        None
    }
}

/// Make the instruction cache agree with bytes just written into the text. x86-64 hosts are coherent, so this is
/// the call that does nothing rather than a missing one.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn flush_instructions(_addr: usize, _size: usize) -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "windows")]
pub fn alloc_at(addr: usize, size: usize) -> Result<usize, String> {
    let p = unsafe {
        win::VirtualAlloc(
            addr,
            size,
            win::MEM_COMMIT | win::MEM_RESERVE,
            win::PAGE_READWRITE,
        )
    };
    if p == 0 {
        return Err(format!(
            "VirtualAlloc({addr:#x}, {size}) failed: {}",
            unsafe { win::GetLastError() }
        ));
    }
    Ok(p)
}

#[cfg(target_os = "windows")]
pub fn random_u64() -> Option<u64> {
    #[link(name = "advapi32")]
    extern "system" {
        fn SystemFunction036(buffer: *mut u8, length: u32) -> u8;
    }
    let mut value = 0u64;
    let ok = unsafe { SystemFunction036(&mut value as *mut u64 as *mut u8, 8) };
    if ok != 0 {
        Some(value)
    } else {
        None
    }
}

#[cfg(target_os = "windows")]
pub fn flush_instructions(addr: usize, size: usize) -> Result<(), String> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut core::ffi::c_void;
        fn FlushInstructionCache(
            process: *mut core::ffi::c_void,
            base: *const core::ffi::c_void,
            size: usize,
        ) -> i32;
    }
    let ok = unsafe {
        FlushInstructionCache(GetCurrentProcess(), addr as *const core::ffi::c_void, size)
    };
    if ok == 0 {
        return Err(format!("FlushInstructionCache failed: {}", unsafe {
            win::GetLastError()
        }));
    }
    Ok(())
}

#[cfg(test)]
mod trace_tests {
    use super::*;

    /// The instrument must run at least once somewhere, or it is the "collector that prints nothing" again: this test
    /// turns the trace on, reports two writes and checks the sequence advanced, which exercises the whole line -
    /// including the read-back and the thread - on the host that cuts the bundle (docs/DECISIONS.md entry 564).
    #[test]
    fn the_write_trace_counts_every_write_it_reports() {
        let before = write_sequence();
        trace_writes(true);
        trace_write(0x28);
        trace_write(0);
        trace_writes(false);
        assert_eq!(write_sequence(), before + 2);
        trace_write(0x28);
        assert_eq!(
            write_sequence(),
            before + 2,
            "a write reported while the trace is off must not count"
        );
    }
}
