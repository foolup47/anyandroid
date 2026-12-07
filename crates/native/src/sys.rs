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

/// Round `v` up to a multiple of `a`, which must not be zero.
pub fn align_up(v: usize, a: usize) -> usize {
    let a = a.max(1);
    v.div_ceil(a) * a
}
