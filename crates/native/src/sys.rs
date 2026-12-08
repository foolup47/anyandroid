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

/// Round `v` up to a multiple of `a`, which must not be zero.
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
