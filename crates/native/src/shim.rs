//! The shim's first slice (docs/DECISIONS.md entry 89): the names an Android object cannot live without,
//! answered from the C runtime this process already runs on.
//!
//! Nothing here is reimplemented. Each name is a `sysv64` trampoline — the convention the object calls
//! with — that forwards to the host's own C runtime through the host's own convention. That split is not
//! decoration: on a Linux host the two conventions are the same one, and on a Windows host they are not,
//! so a pointer straight at the CRT's `memcpy` would hand it the first argument in a register it never
//! reads (entry 83, in the other direction).
//!
//! Two things this slice does not do, and says so instead of pretending: it does not provide
//! `__cxa_atexit` or `__cxa_finalize` (see `DEFERRED`), and it does not provide anything the table below
//! does not name — an object that imports a name outside it is refused by name, which is the point of a
//! table rather than a blanket allow.

use crate::Host;

mod crt {
    use core::ffi::c_void;
    extern "C" {
        pub fn memcpy(dst: *mut c_void, src: *const c_void, n: usize) -> *mut c_void;
        pub fn memmove(dst: *mut c_void, src: *const c_void, n: usize) -> *mut c_void;
        pub fn memset(dst: *mut c_void, c: i32, n: usize) -> *mut c_void;
        pub fn memcmp(a: *const c_void, b: *const c_void, n: usize) -> i32;
        pub fn strlen(s: *const i8) -> usize;
        pub fn strcmp(a: *const u8, b: *const u8) -> i32;
        pub fn malloc(n: usize) -> *mut c_void;
        pub fn free(p: *mut c_void);
        pub fn realloc(p: *mut c_void, n: usize) -> *mut c_void;
        pub fn abort() -> !;
    }
}

/// `void *memcpy(void *dst, const void *src, size_t n)`
///
/// # Safety
/// `dst` must be writable for `n` bytes and `src` readable for `n` bytes, and the two must not
/// overlap: this is the C library's contract, and it is checked nowhere.
pub unsafe extern "sysv64" fn memcpy(dst: i64, src: i64, n: i64) -> i64 {
    unsafe { crt::memcpy(dst as *mut _, src as *const _, n as usize) as i64 }
}

/// `void *memmove(void *dst, const void *src, size_t n)`
///
/// # Safety
/// `dst` must be writable for `n` bytes and `src` readable for `n` bytes; the ranges may overlap.
pub unsafe extern "sysv64" fn memmove(dst: i64, src: i64, n: i64) -> i64 {
    unsafe { crt::memmove(dst as *mut _, src as *const _, n as usize) as i64 }
}

/// `void *memset(void *dst, int c, size_t n)`
///
/// # Safety
/// `dst` must be writable for `n` bytes.
pub unsafe extern "sysv64" fn memset(dst: i64, c: i64, n: i64) -> i64 {
    unsafe { crt::memset(dst as *mut _, c as i32, n as usize) as i64 }
}

/// `int memcmp(const void *a, const void *b, size_t n)`
///
/// # Safety
/// `a` and `b` must each be readable for `n` bytes.
pub unsafe extern "sysv64" fn memcmp(a: i64, b: i64, n: i64) -> i64 {
    unsafe { crt::memcmp(a as *const _, b as *const _, n as usize) as i64 }
}

/// `size_t strlen(const char *s)`
///
/// # Safety
/// `s` must point at a NUL-terminated string.
pub unsafe extern "sysv64" fn strlen(s: i64) -> i64 {
    unsafe { crt::strlen(s as *const i8) as i64 }
}

/// `int strcmp(const char *a, const char *b)`
///
/// # Safety
/// `a` and `b` must each point at a NUL-terminated string.
pub unsafe extern "sysv64" fn strcmp(a: i64, b: i64) -> i64 {
    unsafe { crt::strcmp(a as *const u8, b as *const u8) as i64 }
}

/// `void *malloc(size_t n)`
///
/// # Safety
/// The returned block is the host's; it must be freed with this shim's `free`, never with a
/// different allocator.
pub unsafe extern "sysv64" fn malloc(n: i64) -> i64 {
    unsafe { crt::malloc(n as usize) as i64 }
}

/// `void free(void *p)`
///
/// # Safety
/// `p` must be a pointer this shim's `malloc` or `realloc` returned, or null, and must not be used
/// afterwards.
pub unsafe extern "sysv64" fn free(p: i64) -> i64 {
    unsafe { crt::free(p as *mut _) };
    0
}

/// `void *realloc(void *p, size_t n)`
///
/// # Safety
/// `p` must be a pointer this shim's `malloc` or `realloc` returned, or null; the old block must not
/// be used afterwards.
pub unsafe extern "sysv64" fn realloc(p: i64, n: i64) -> i64 {
    unsafe { crt::realloc(p as *mut _, n as usize) as i64 }
}

/// `void abort(void)`. Registered so an object that imports it loads; a fixture that called it would end
/// the probe, so the one that imports it calls it only on a branch it never takes.
///
/// # Safety
/// It does not return: it ends this process.
pub unsafe extern "sysv64" fn abort() -> i64 {
    unsafe { crt::abort() }
}

/// The names this slice offers, in the order the table holds them.
pub const NAMES: &[&str] = &[
    "memcpy", "memmove", "memset", "memcmp", "strlen", "strcmp", "malloc", "free", "realloc",
    "abort",
];

/// The version every Bionic import carries. A reference like `memcpy@LIBC` matches only an entry at that
/// version, and a real Android object carries the version on every libc import (the measurement in entry
/// 89 counts 341 of 348), so the shim answers both forms: unversioned for an object built without
/// versions, and `@LIBC` for the objects Android actually produces.
pub const BIONIC_VERSION: &str = "LIBC";

/// The names this slice deliberately does not offer, and why, for the report.
pub const DEFERRED: &[(&str, &str)] = &[
    (
        "__cxa_atexit",
        "the C++ ABI's atexit machinery needs a registration list whose ordering, dso handle and thread safety are the loader's to own; glibc exports it and the MSVC CRT exports neither name, so 'from the host's own C runtime' is not available the same way on both hosts",
    ),
    (
        "__cxa_finalize",
        "the other half of the same list: it walks the registrations a destructor-time call left behind",
    ),
];

/// The addresses of the slice, as (name, address).
pub fn entries() -> Vec<(&'static str, usize)> {
    vec![
        ("memcpy", memcpy as *const () as usize),
        ("memmove", memmove as *const () as usize),
        ("memset", memset as *const () as usize),
        ("memcmp", memcmp as *const () as usize),
        ("strlen", strlen as *const () as usize),
        ("strcmp", strcmp as *const () as usize),
        ("malloc", malloc as *const () as usize),
        ("free", free as *const () as usize),
        ("realloc", realloc as *const () as usize),
        ("abort", abort as *const () as usize),
    ]
}

/// How many names the slice offers.
pub fn count() -> usize {
    entries().len()
}

/// The slice as a host table: every name unversioned and at `LIBC`.
pub fn table() -> Host {
    let mut host = Host::new();
    for (name, addr) in entries() {
        host.add(name, addr).add_version(name, BIONIC_VERSION, addr);
    }
    host
}

/// The names the table holds, both forms, for a caller that wants to compare them with an object's imports.
pub fn names() -> Vec<String> {
    let mut out = Vec::new();
    for (name, _) in entries() {
        out.push(name.to_string());
        out.push(format!("{name}@{BIONIC_VERSION}"));
    }
    out
}
