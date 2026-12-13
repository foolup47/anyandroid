//! What an unimplemented call does: print its own name and the address that called it, then stop.
//!
//! This is the mechanism that keeps the shim honest, so it is under test itself (scripts/row-shim-trap.sh): a later
//! change must not be able to turn a trap into a return, a null or a log-and-continue.
//!
//! Nothing here goes through stdio: this shim exports `stdout` and `stderr` as its own data objects, so a stdio call
//! inside the shim would be a question about which object the symbol resolves to rather than about the trap. The
//! report goes straight to descriptor 2.

#[cfg(unix)]
use std::ffi::c_void;
#[cfg(unix)]
use std::ffi::{c_char, CStr};

use crate::forward::host_write;

// Symbolization is the host's: `backtrace` and `dladdr` are glibc's. On Windows there is no dladdr and no backtrace,
// and this shim does not fabricate a name for a frame it cannot resolve - a frame with no name is honest, a made-up
// name is not (docs/DECISIONS.md entry 299). The trap still prints the call's own name and still stops.
#[cfg(unix)]
extern "C" {
    fn backtrace(buffer: *mut *mut c_void, size: i32) -> i32;
    fn dladdr(addr: *const c_void, info: *mut DlInfo) -> i32;
}

#[cfg(unix)]
#[repr(C)]
struct DlInfo {
    dli_fname: *const c_char,
    dli_fbase: *mut c_void,
    dli_sname: *const c_char,
    dli_saddr: *mut c_void,
}

/// Report `name` and the first frame outside this shim, then abort. Never returns.
pub fn trap(name: &str) -> ! {
    let mut line = String::with_capacity(160);
    line.push_str("stub called: ");
    line.push_str(name);
    line.push('\n');
    line.push_str(&format!("caller: {}\n", caller_frame()));
    unsafe {
        host_write(2, line.as_ptr(), line.len());
    }
    std::process::abort()
}

/// Report a GL entry point and stop, saying what the symbol is and what would have to exist to serve it.
///
/// The GL group is declared rather than implemented (docs/DECISIONS.md entry 361), and a declaration is only worth
/// anything if the trap teaches the next reader something: that this is a GL entry point, that the measured path does
/// not reach it, and that serving it needs a GL implementation this project does not have. The caller frame is printed
/// as it is for every other trap.
pub fn trap_gl(name: &str) -> ! {
    let mut line = String::with_capacity(320);
    line.push_str("stub called: ");
    line.push_str(name);
    line.push('\n');
    line.push_str("which is a GL entry point. The measured path - the guest's --version path, the one this stage was sized against - does not reach it, and serving it would need a GL implementation on the host, which this project does not have. If this fires, that path now reaches GL and the assumption behind the declaration is wrong.\n");
    line.push_str(&format!("caller: {}\n", caller_frame()));
    unsafe {
        host_write(2, line.as_ptr(), line.len());
    }
    std::process::abort()
}

/// The load address of this shim, resolved once from a function in it.
#[cfg(unix)]
fn own_base() -> *mut c_void {
    static BASE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let base = *BASE.get_or_init(|| {
        let mut info = DlInfo {
            dli_fname: std::ptr::null(),
            dli_fbase: std::ptr::null_mut(),
            dli_sname: std::ptr::null(),
            dli_saddr: std::ptr::null_mut(),
        };
        let ok = unsafe { dladdr(own_base as *const c_void, &mut info) };
        if ok != 0 {
            info.dli_fbase as usize
        } else {
            0
        }
    });
    base as *mut c_void
}

/// The first frame that is not this shim's own trap machinery, as an address and, when the symbol table has it, a
/// name. A number with no symbol is still a place to look, which is why both are printed.
#[cfg(unix)]
fn caller_frame() -> String {
    let mut frames = [std::ptr::null_mut::<c_void>(); 16];
    let n = unsafe { backtrace(frames.as_mut_ptr(), frames.len() as i32) };
    if n <= 0 {
        return "unknown".to_string();
    }
    for frame in frames.iter().take(n as usize) {
        if frame.is_null() {
            continue;
        }
        let mut info = DlInfo {
            dli_fname: std::ptr::null(),
            dli_fbase: std::ptr::null_mut(),
            dli_sname: std::ptr::null(),
            dli_saddr: std::ptr::null_mut(),
        };
        let ok = unsafe { dladdr(*frame as *const c_void, &mut info) };
        let file = if ok != 0 && !info.dli_fname.is_null() {
            unsafe { CStr::from_ptr(info.dli_fname) }
                .to_string_lossy()
                .to_string()
        } else {
            String::new()
        };
        // Skip this shim's own frames by the object's load base, not by its file name: the shim is loaded under
        // several names (libc.so, libm.so, ...) and a name filter let its own frame through once already.
        if ok != 0 && info.dli_fbase == own_base() {
            continue;
        }
        let symbol = if ok != 0 && !info.dli_sname.is_null() {
            unsafe { CStr::from_ptr(info.dli_sname) }
                .to_string_lossy()
                .to_string()
        } else {
            "?".to_string()
        };
        return format!("{} in {} ({})", *frame as usize, file, symbol);
    }
    "unknown".to_string()
}

/// On a host with no `dladdr` and no `backtrace`, the trap says so rather than inventing a frame.
#[cfg(not(unix))]
fn caller_frame() -> String {
    "unknown (this host has no symbolization: no dladdr, no backtrace)".to_string()
}
