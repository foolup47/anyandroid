//! The names the shim answers itself, and why each one is the shim's to answer (docs/DECISIONS.md
//! entry 90).
//!
//! Three kinds, and the kind is printed with every name:
//!
//! * the fortify checks (`__memcpy_chk` and its relatives): Bionic's headers rewrite a `memcpy` into a
//!   call that also carries the destination's size, and the check is the point of the call. The check is
//!   written here, in a few lines, because it is a comparison and a call to the same routine the object
//!   would have called anyway. It is not a Bionic object and it holds no Bionic state.
//! * the two entries the host does not export the same way on both platforms: `__errno` (glibc's
//!   `__errno_location`, the MSVC CRT's `_errno`) and `__stack_chk_fail` (glibc exports it, the MSVC CRT
//!   does not).
//! * `qsort` and `bsearch`: the comparator is the object's own code, and the host's sorter would call it
//!   with the host's convention. The shim sorts and calls the comparator with the object's convention,
//!   which is the only way this call is correct on both hosts.
//!
//! `clock_gettime` and `gettimeofday` are forwarded on Linux (see `super::posix`) and answered here on
//! Windows, where the C runtime has no such call: the times are the host's own clock, read through the
//! host's own API, in the layout the object expects.

use core::ffi::{c_int, c_void};

use super::{Entry, ADAPTER, CHECKED, SCALARS, STAMP};

mod host {
    use core::ffi::c_int;
    #[cfg(unix)]
    extern "C" {
        pub fn __errno_location() -> *mut c_int;
    }
    #[cfg(windows)]
    extern "C" {
        pub fn _errno() -> *mut c_int;
    }
}

/// The shim's one way of refusing a call it has decided not to make.
/// `void __cxa_pure_virtual(void)`: the C++ ABI's answer to a call through a pointer to a pure virtual function. The
/// ABI says the program is in an error state and the function does not return; this one records the call and ends the
/// process through the shim's own abort path, so a guest that reaches it says which name it reached rather than
/// returning into whatever the call site does next (docs/DECISIONS.md entry 406).
///
/// # Safety
///
/// It does not return: the process ends here, so a caller that reaches it does not run any code after the call.
pub unsafe extern "sysv64" fn __cxa_pure_virtual() -> ! {
    fail(
        "__cxa_pure_virtual",
        "a guest called a pure virtual function: the C++ ABI makes this a program error that does not return",
    )
}

pub fn fail(what: &str, detail: &str) -> ! {
    eprintln!("shim: {what}: {detail}");
    std::process::abort()
}

/// `int *__errno(void)`: the address of the host's `errno` for this thread, which is what Bionic's
/// `__errno` returns too. The object stores through the pointer and never inspects it.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn __errno() -> *mut c_int {
    unsafe {
        #[cfg(unix)]
        {
            host::__errno_location()
        }
        #[cfg(windows)]
        {
            host::_errno()
        }
    }
}

/// `void __stack_chk_fail(void)`: the stack canary was wrong. The call never returns.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn __stack_chk_fail() -> ! {
    fail("__stack_chk_fail", "the stack canary was wrong")
}

/// `void __assert2(const char *file, int line, const char *func, const char *expr)`.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn __assert2(file: i64, line: i64, func: i64, expr: i64) -> ! {
    let s = |p: i64| -> String {
        if p == 0 {
            return String::new();
        }
        unsafe { std::ffi::CStr::from_ptr(p as *const i8) }
            .to_string_lossy()
            .into_owned()
    };
    fail(
        "__assert2",
        &format!(
            "{}:{}: {}: assertion `{}` failed",
            s(file),
            line,
            s(func),
            s(expr)
        ),
    )
}

/// `void *__memcpy_chk(void *dst, const void *src, size_t n, size_t dstlen)`.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn __memcpy_chk(dst: i64, src: i64, n: i64, dstlen: i64) -> i64 {
    if n as usize > dstlen as usize {
        fail(
            "__memcpy_chk",
            &format!("{n} bytes into a buffer of {dstlen}"),
        );
    }
    unsafe { super::crt::memcpy(dst as *mut c_void, src as *const c_void, n as usize) as i64 }
}

/// `void *__memmove_chk(void *dst, const void *src, size_t n, size_t dstlen)`.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn __memmove_chk(dst: i64, src: i64, n: i64, dstlen: i64) -> i64 {
    if n as usize > dstlen as usize {
        fail(
            "__memmove_chk",
            &format!("{n} bytes into a buffer of {dstlen}"),
        );
    }
    unsafe { super::crt::memmove(dst as *mut c_void, src as *const c_void, n as usize) as i64 }
}

/// `void *__memset_chk(void *dst, int c, size_t n, size_t dstlen)`.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn __memset_chk(dst: i64, c: i64, n: i64, dstlen: i64) -> i64 {
    if n as usize > dstlen as usize {
        fail(
            "__memset_chk",
            &format!("{n} bytes into a buffer of {dstlen}"),
        );
    }
    unsafe { super::crt::memset(dst as *mut c_void, c as c_int, n as usize) as i64 }
}

/// `char *__strcpy_chk(char *dst, const char *src, size_t dstlen)`.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn __strcpy_chk(dst: i64, src: i64, dstlen: i64) -> i64 {
    let n = unsafe { super::crt::strlen(src as *const i8) } + 1;
    if n > dstlen as usize {
        fail(
            "__strcpy_chk",
            &format!("{n} bytes with the terminator into a buffer of {dstlen}"),
        );
    }
    unsafe { super::crt::strcpy(dst as *mut i8, src as *const i8) as i64 }
}

/// `char *__strcat_chk(char *dst, const char *src, size_t dstlen)`.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn __strcat_chk(dst: i64, src: i64, dstlen: i64) -> i64 {
    let have = unsafe { super::crt::strlen(dst as *const i8) };
    let add = unsafe { super::crt::strlen(src as *const i8) } + 1;
    if have + add > dstlen as usize {
        fail(
            "__strcat_chk",
            &format!("{have} bytes in the buffer plus {add} more into {dstlen}"),
        );
    }
    unsafe { super::crt::strcat(dst as *mut i8, src as *const i8) as i64 }
}

/// `size_t __strlen_chk(const char *s, size_t slen)`: the length, or a refusal when the terminator is not
/// inside the buffer the caller says it has.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn __strlen_chk(s: i64, slen: i64) -> i64 {
    let p = s as *const u8;
    for i in 0..slen as usize {
        if unsafe { *p.add(i) } == 0 {
            return i as i64;
        }
    }
    fail("__strlen_chk", &format!("no terminator in {slen} bytes"))
}

/// `char *__strchr_chk(const char *s, int c, size_t slen)`.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn __strchr_chk(s: i64, c: i64, slen: i64) -> i64 {
    let p = s as *const u8;
    for i in 0..slen as usize {
        let b = unsafe { *p.add(i) };
        if b == c as u8 {
            return (p as usize + i) as i64;
        }
        if b == 0 {
            return 0;
        }
    }
    fail("__strchr_chk", &format!("no terminator in {slen} bytes"))
}

/// `char *__strncpy_chk2(char *dst, const char *src, size_t n, size_t dstlen, size_t srclen)`.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn __strncpy_chk2(
    dst: i64,
    src: i64,
    n: i64,
    dstlen: i64,
    srclen: i64,
) -> i64 {
    let copy = (n as usize).min(srclen as usize + 1).min(n as usize);
    if copy > dstlen as usize {
        fail(
            "__strncpy_chk2",
            &format!("{copy} bytes into a buffer of {dstlen}"),
        );
    }
    unsafe { super::crt::strncpy(dst as *mut i8, src as *const i8, n as usize) as i64 }
}

/// `void qsort(void *base, size_t n, size_t size, int (*cmp)(const void *, const void *))`.
///
/// An insertion sort, which is enough for the sizes an object sorts at start-up and is written here so
/// that the comparator is called with the convention the object's own code uses.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn qsort(base: i64, n: i64, size: i64, cmp: i64) -> i64 {
    let cmp: unsafe extern "sysv64" fn(i64, i64) -> c_int =
        unsafe { core::mem::transmute(cmp as usize) };
    let n = n as usize;
    let size = size as usize;
    if n < 2 || size == 0 {
        return 0;
    }
    let mut scratch = vec![0u8; size];
    for i in 1..n {
        let at = base as usize + i * size;
        unsafe { core::ptr::copy_nonoverlapping(at as *const u8, scratch.as_mut_ptr(), size) };
        let mut j = i;
        while j > 0 {
            let prev = base as usize + (j - 1) * size;
            let order = unsafe { cmp(scratch.as_ptr() as i64, prev as i64) };
            if order >= 0 {
                break;
            }
            unsafe {
                core::ptr::copy_nonoverlapping(prev as *const u8, (prev + size) as *mut u8, size)
            };
            j -= 1;
        }
        unsafe {
            core::ptr::copy_nonoverlapping(
                scratch.as_ptr(),
                (base as usize + j * size) as *mut u8,
                size,
            )
        };
    }
    0
}

/// `void *bsearch(const void *key, const void *base, size_t n, size_t size, int (*cmp)(...))`.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn bsearch(key: i64, base: i64, n: i64, size: i64, cmp: i64) -> i64 {
    let cmp: unsafe extern "sysv64" fn(i64, i64) -> c_int =
        unsafe { core::mem::transmute(cmp as usize) };
    let (mut lo, mut hi) = (0usize, n as usize);
    let size = size as usize;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let at = base as usize + mid * size;
        let order = unsafe { cmp(key, at as i64) };
        if order == 0 {
            return at as i64;
        }
        if order < 0 {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    0
}

/// `int __android_log_write(int prio, const char *tag, const char *text)`: written to this process's
/// standard error, so the call is observable in the row that makes it.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn __android_log_write(prio: i64, tag: i64, text: i64) -> i64 {
    let s = |p: i64| -> String {
        if p == 0 {
            return String::new();
        }
        unsafe { std::ffi::CStr::from_ptr(p as *const i8) }
            .to_string_lossy()
            .into_owned()
    };
    let line = format!("android log [{prio}] {}: {}\n", s(tag), s(text));
    use std::io::Write;
    let _ = std::io::stderr().write_all(line.as_bytes());
    line.len() as i64
}

/// `int clock_gettime(clockid_t, struct timespec *)` on a host whose C runtime has no such call: the
/// time is the host's own, and the layout is the one the object expects, `{ int64 tv_sec; int64 tv_nsec }`.
#[cfg(windows)]
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn clock_gettime(clock: i64, out: i64) -> i64 {
    if out == 0 {
        return -1;
    }
    let p = out as *mut i64;
    match clock {
        0 => {
            let (sec, nsec) = unsafe { super::winclock::realtime() };
            unsafe { *p = sec };
            unsafe { *p.add(1) = nsec };
            0
        }
        1 => {
            let (sec, nsec) = unsafe { super::winclock::monotonic() };
            unsafe { *p = sec };
            unsafe { *p.add(1) = nsec };
            0
        }
        _ => -1,
    }
}

/// `int gettimeofday(struct timeval *, void *)` on the same host: `{ int64 tv_sec; int32 tv_usec }`.
#[cfg(windows)]
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn gettimeofday(tv: i64, _tz: i64) -> i64 {
    if tv == 0 {
        return -1;
    }
    let (sec, nsec) = unsafe { super::winclock::realtime() };
    let p = tv as *mut i64;
    unsafe { *p = sec };
    unsafe { *(p as *mut i32).add(2) = (nsec / 1000) as i32 };
    0
}

macro_rules! table {
    ($( ($name:literal, $f:path, $shape:expr) ),* $(,)?) => {
        vec![ $( Entry { name: $name, addr: $f as *const () as usize, shape: $shape } ),* ]
    };
}

pub fn entries() -> Vec<Entry> {
    #[allow(unused_mut)]
    let mut out = table![
        ("__errno", __errno, SCALARS),
        ("__cxa_pure_virtual", __cxa_pure_virtual, SCALARS),
        ("__stack_chk_fail", __stack_chk_fail, SCALARS),
        ("__assert2", __assert2, CHECKED),
        ("__memcpy_chk", __memcpy_chk, CHECKED),
        ("__memmove_chk", __memmove_chk, CHECKED),
        ("__memset_chk", __memset_chk, CHECKED),
        ("__strcpy_chk", __strcpy_chk, CHECKED),
        ("__strcat_chk", __strcat_chk, CHECKED),
        ("__strlen_chk", __strlen_chk, CHECKED),
        ("__strchr_chk", __strchr_chk, CHECKED),
        ("__strncpy_chk2", __strncpy_chk2, CHECKED),
        ("qsort", qsort, ADAPTER),
        ("bsearch", bsearch, ADAPTER),
        ("__android_log_write", __android_log_write, STAMP),
    ];
    #[cfg(windows)]
    out.extend(table![
        ("clock_gettime", clock_gettime, STAMP),
        ("gettimeofday", gettimeofday, STAMP),
    ]);
    out
}
