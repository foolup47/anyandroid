//! The names the shim forwards to the host's C runtime, and the shape that makes each one safe
//! (docs/DECISIONS.md entry 90).
//!
//! A name belongs here when both sides agree on everything the call touches: scalars of the same width,
//! pointers to buffers the caller owns, and nothing else. Each wrapper is `sysv64` because that is the
//! convention the object calls with, and it forwards to a `extern "C"` declaration of the host's own
//! function, because that is the convention the host's runtime uses. On Linux those are the same
//! convention. On Windows they are not, and the two layers are what make the same code correct on both
//! (docs/DECISIONS.md entry 83).

use core::ffi::{c_int, c_void};

use super::{Entry, BUFFERS, FILE, SCALARS, STRINGS};

mod host {
    use core::ffi::{c_int, c_void};
    extern "C" {
        pub fn memcpy(dst: *mut c_void, src: *const c_void, n: usize) -> *mut c_void;
        pub fn memmove(dst: *mut c_void, src: *const c_void, n: usize) -> *mut c_void;
        pub fn memset(dst: *mut c_void, c: c_int, n: usize) -> *mut c_void;
        pub fn memcmp(a: *const c_void, b: *const c_void, n: usize) -> c_int;
        pub fn memchr(s: *const c_void, c: c_int, n: usize) -> *mut c_void;
        pub fn strlen(s: *const i8) -> usize;
        pub fn strcmp(a: *const i8, b: *const i8) -> c_int;
        pub fn strncmp(a: *const i8, b: *const i8, n: usize) -> c_int;
        pub fn strcpy(dst: *mut i8, src: *const i8) -> *mut i8;
        pub fn strncpy(dst: *mut i8, src: *const i8, n: usize) -> *mut i8;
        pub fn strcat(dst: *mut i8, src: *const i8) -> *mut i8;
        pub fn strncat(dst: *mut i8, src: *const i8, n: usize) -> *mut i8;
        pub fn strchr(s: *const i8, c: c_int) -> *mut i8;
        pub fn strrchr(s: *const i8, c: c_int) -> *mut i8;
        pub fn strstr(h: *const i8, n: *const i8) -> *mut i8;
        pub fn strspn(s: *const i8, accept: *const i8) -> usize;
        pub fn strcspn(s: *const i8, reject: *const i8) -> usize;
        pub fn malloc(n: usize) -> *mut c_void;
        pub fn free(p: *mut c_void);
        pub fn realloc(p: *mut c_void, n: usize) -> *mut c_void;
        pub fn calloc(n: usize, size: usize) -> *mut c_void;
        pub fn abort();
        pub fn getenv(name: *const i8) -> *mut i8;
        pub fn atoi(s: *const i8) -> c_int;
        pub fn atof(s: *const i8) -> f64;
        pub fn strtod(s: *const i8, end: *mut *mut i8) -> f64;
        pub fn strtof(s: *const i8, end: *mut *mut i8) -> f32;
        pub fn strtoll(s: *const i8, end: *mut *mut i8, base: c_int) -> i64;
        pub fn strtoull(s: *const i8, end: *mut *mut i8, base: c_int) -> u64;
        pub fn abs(x: c_int) -> c_int;
        pub fn llround(x: f64) -> i64;
        pub fn time(t: *mut i64) -> i64;
        pub fn strerror(e: c_int) -> *mut i8;
        pub fn rand() -> c_int;
        pub fn srand(seed: u32);
        pub fn setlocale(category: c_int, name: *const i8) -> *mut i8;
    }
}

/// One `sysv64` wrapper per name, forwarding to the host's own function through the host's convention.
macro_rules! bind {
    ($name:ident ( $($a:ident : $t:ty),* $(,)? ) -> $r:ty) => {
        #[allow(clippy::missing_safety_doc)]
        pub unsafe extern "sysv64" fn $name($($a: $t),*) -> $r {
            unsafe { host::$name($($a),*) }
        }
    };
    ($name:ident ( $($a:ident : $t:ty),* $(,)? )) => {
        #[allow(clippy::missing_safety_doc)]
        pub unsafe extern "sysv64" fn $name($($a: $t),*) {
            unsafe { host::$name($($a),*) }
        }
    };
}

bind!(memcpy(dst: *mut c_void, src: *const c_void, n: usize) -> *mut c_void);
bind!(memmove(dst: *mut c_void, src: *const c_void, n: usize) -> *mut c_void);
bind!(memset(dst: *mut c_void, c: c_int, n: usize) -> *mut c_void);
bind!(memcmp(a: *const c_void, b: *const c_void, n: usize) -> c_int);
bind!(memchr(s: *const c_void, c: c_int, n: usize) -> *mut c_void);
bind!(strlen(s: *const i8) -> usize);
bind!(strcmp(a: *const i8, b: *const i8) -> c_int);
bind!(strncmp(a: *const i8, b: *const i8, n: usize) -> c_int);
bind!(strcpy(dst: *mut i8, src: *const i8) -> *mut i8);
bind!(strncpy(dst: *mut i8, src: *const i8, n: usize) -> *mut i8);
bind!(strcat(dst: *mut i8, src: *const i8) -> *mut i8);
bind!(strncat(dst: *mut i8, src: *const i8, n: usize) -> *mut i8);
bind!(strchr(s: *const i8, c: c_int) -> *mut i8);
bind!(strrchr(s: *const i8, c: c_int) -> *mut i8);
bind!(strstr(h: *const i8, n: *const i8) -> *mut i8);
bind!(strspn(s: *const i8, accept: *const i8) -> usize);
bind!(strcspn(s: *const i8, reject: *const i8) -> usize);
bind!(malloc(n: usize) -> *mut c_void);
bind!(free(p: *mut c_void));
bind!(realloc(p: *mut c_void, n: usize) -> *mut c_void);
bind!(calloc(n: usize, size: usize) -> *mut c_void);
bind!(abort());
bind!(getenv(name: *const i8) -> *mut i8);
bind!(atoi(s: *const i8) -> c_int);
bind!(atof(s: *const i8) -> f64);
bind!(strtod(s: *const i8, end: *mut *mut i8) -> f64);
bind!(strtof(s: *const i8, end: *mut *mut i8) -> f32);
bind!(strtoll(s: *const i8, end: *mut *mut i8, base: c_int) -> i64);
bind!(strtoull(s: *const i8, end: *mut *mut i8, base: c_int) -> u64);
bind!(abs(x: c_int) -> c_int);
bind!(llround(x: f64) -> i64);
bind!(time(t: *mut i64) -> i64);
bind!(strerror(e: c_int) -> *mut i8);
bind!(rand() -> c_int);
bind!(srand(seed: u32));
bind!(setlocale(category: c_int, name: *const i8) -> *mut i8);

macro_rules! table {
    ($( ($name:literal, $f:path, $shape:expr) ),* $(,)?) => {
        vec![ $( Entry { name: $name, addr: $f as *const () as usize, shape: $shape } ),* ]
    };
}

/// The names in this module, with the shape that makes each one safe.
pub fn entries() -> Vec<Entry> {
    table![
        ("memcpy", memcpy, BUFFERS),
        ("memmove", memmove, BUFFERS),
        ("memset", memset, BUFFERS),
        ("memcmp", memcmp, BUFFERS),
        ("memchr", memchr, BUFFERS),
        ("strlen", strlen, STRINGS),
        ("strcmp", strcmp, STRINGS),
        ("strncmp", strncmp, STRINGS),
        ("strcpy", strcpy, STRINGS),
        ("strncpy", strncpy, STRINGS),
        ("strcat", strcat, STRINGS),
        ("strncat", strncat, STRINGS),
        ("strchr", strchr, STRINGS),
        ("strrchr", strrchr, STRINGS),
        ("strstr", strstr, STRINGS),
        ("strspn", strspn, STRINGS),
        ("strcspn", strcspn, STRINGS),
        ("malloc", malloc, SCALARS),
        ("free", free, SCALARS),
        ("realloc", realloc, SCALARS),
        ("calloc", calloc, SCALARS),
        ("abort", abort, SCALARS),
        ("getenv", getenv, STRINGS),
        ("atoi", atoi, STRINGS),
        ("atof", atof, STRINGS),
        ("strtod", strtod, STRINGS),
        ("strtof", strtof, STRINGS),
        ("strtoll", strtoll, STRINGS),
        ("strtoull", strtoull, STRINGS),
        ("abs", abs, SCALARS),
        ("llround", llround, SCALARS),
        ("time", time, SCALARS),
        ("strerror", strerror, SCALARS),
        ("rand", rand, SCALARS),
        ("srand", srand, SCALARS),
        ("setlocale", setlocale, STRINGS),
        ("fopen", crate::shim::stdio::fopen, FILE),
        ("fclose", crate::shim::stdio::fclose, FILE),
        ("fread", crate::shim::stdio::fread, FILE),
        ("fwrite", crate::shim::stdio::fwrite, FILE),
        ("fflush", crate::shim::stdio::fflush, FILE),
        ("feof", crate::shim::stdio::feof, FILE),
        ("ferror", crate::shim::stdio::ferror, FILE),
        ("clearerr", crate::shim::stdio::clearerr, FILE),
        ("fputc", crate::shim::stdio::fputc, FILE),
        ("fputs", crate::shim::stdio::fputs, FILE),
        ("fgets", crate::shim::stdio::fgets, FILE),
        ("puts", crate::shim::stdio::puts, FILE),
        ("remove", crate::shim::stdio::remove, FILE),
        ("rename", crate::shim::stdio::rename, FILE),
        ("setvbuf", crate::shim::stdio::setvbuf, FILE),
        ("setbuf", crate::shim::stdio::setbuf, FILE),
    ]
}
