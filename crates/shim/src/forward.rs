//! The host's own implementation of a symbol, reached without binding to this shim's export of the same name.
//!
//! Every forwarder in this shim exports a name that the host also has, so a direct call would bind to the shim's
//! own definition and recurse. `dlsym(RTLD_NEXT, ...)` asks for the next definition in the search order, which is
//! the host's, and the result is cached because a resolver call per `memcpy` is not a shim, it is a slowdown.

use std::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicPtr, Ordering};

extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

const RTLD_NEXT: *mut c_void = -1isize as *mut c_void;

/// Resolve `name` in the host's libraries, once, and return it. Null when the host has no such symbol.
pub unsafe fn resolve(name: &'static str) -> *mut c_void {
    let cell = match name {
        "write" => &WRITE,
        "read" => &READ,
        "malloc" => &MALLOC,
        "free" => &FREE,
        "close" => &CLOSE,
        _ => return std::ptr::null_mut(),
    };
    let mut p = cell.load(Ordering::Relaxed);
    if p.is_null() {
        let c = std::ffi::CString::new(name).expect("a symbol name with no interior nul");
        p = dlsym(RTLD_NEXT, c.as_ptr());
        cell.store(p, Ordering::Relaxed);
    }
    p
}

static WRITE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static READ: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static MALLOC: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static FREE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static CLOSE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

type WriteFn = unsafe extern "C" fn(i32, *const c_void, usize) -> isize;

/// Write to a descriptor through the host, which is how this shim reaches a file without exporting `write`.
pub unsafe fn host_write(fd: i32, buf: *const u8, len: usize) -> isize {
    let p = resolve("write");
    if p.is_null() {
        return -1;
    }
    let f: WriteFn = std::mem::transmute(p);
    f(fd, buf as *const c_void, len)
}

type CloseFn = unsafe extern "C" fn(i32) -> i32;

/// Close a descriptor through the host.
pub unsafe fn host_close(fd: i32) -> i32 {
    let p = resolve("close");
    if p.is_null() {
        return -1;
    }
    let f: CloseFn = std::mem::transmute(p);
    f(fd)
}
