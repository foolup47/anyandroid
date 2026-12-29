//! The guest's entries for the names this shim implements in C.
//!
//! `crates/shim/c/windows.c` and `strings.c` are compiled by the host's C compiler, which on x86_64 Windows is `cl` and has
//! no `sysv_abi`: a C body there reads rcx, rdx, r8 and r9, while the guest writes rdi, rsi, rdx and rcx. Every one of
//! these names therefore read the wrong registers on Windows and failed quietly - `fopen` returning NULL, `fread` returning
//! 0, the log writing nothing - which a green row cannot refute (docs/DECISIONS.md entry 859).
//!
//! So each C implementation keeps the host's convention under a `anyandroid_c_` name, and one Rust `extern "sysv64"`
//! function per name carries the guest's. The wrapper is a forward and nothing else: it does not translate arguments, it
//! makes the convention explicit in the language that already carries it for the other 43 exports.
//!
//! Two names are not here: `__android_log_print` and `__android_log_assert` are C-variadic, and Rust cannot define a
//! variadic function, so a forward is not available for them. They are the next cut's, and the entry says so.
// The 18 forwards to `windows.c` are Windows-only, and the cfg says what it is for rather than naming one other platform. The defect is
// Windows': `cl` has no `sysv_abi`, so a C body there reads rcx, rdx, r8 and r9 while the guest writes rdi, rsi, rdx and
// rcx. On a System V host the C body already reads the registers the guest wrote, so a forward there would be a link
// whose other side is the same function.
//
// The six forwards that are not gated in the first version of this file left a Rust-only link with nothing to bind - the
// definitions live in the objects compiled into the shared object, not in the crate - and the fix is not to compile a
// second copy here: `versions.c` includes `strings.c` and aliases the `anyandroid_c_` names to `@LIBC`, so the ELF path
// has one copy and the crate does not need one (docs/DECISIONS.md entry 861).
#![allow(clippy::missing_safety_doc)]

// Every forward below is Windows-only, so on any other host none of these types is used and `-D warnings` says so.
use core::ffi::c_char;
#[cfg(windows)]
use core::ffi::{c_int, c_void};

#[cfg(windows)]
extern "C" {
    #[link_name = "anyandroid_c_fopen"]
    fn anyandroid_c_fopen_impl(path: *const c_char, mode: *const c_char) -> *mut c_void;
}

/// The guest's `fopen`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `fopen` takes: the pointers are the guest's own, and this function only forwards them.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "sysv64" fn fopen(path: *const c_char, mode: *const c_char) -> *mut c_void {
    anyandroid_c_fopen_impl(path, mode)
}

#[cfg(windows)]
extern "C" {
    #[link_name = "anyandroid_c_fclose"]
    fn anyandroid_c_fclose_impl(stream: *mut c_void) -> c_int;
}

/// The guest's `fclose`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `fclose` takes: the pointers are the guest's own, and this function only forwards them.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "sysv64" fn fclose(stream: *mut c_void) -> c_int {
    anyandroid_c_fclose_impl(stream)
}

#[cfg(windows)]
extern "C" {
    #[link_name = "anyandroid_c_fread"]
    fn anyandroid_c_fread_impl(
        ptr: *mut c_void,
        size: usize,
        nmemb: usize,
        stream: *mut c_void,
    ) -> usize;
}

/// The guest's `fread`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `fread` takes: the pointers are the guest's own, and this function only forwards them.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "sysv64" fn fread(
    ptr: *mut c_void,
    size: usize,
    nmemb: usize,
    stream: *mut c_void,
) -> usize {
    anyandroid_c_fread_impl(ptr, size, nmemb, stream)
}

#[cfg(windows)]
extern "C" {
    #[link_name = "anyandroid_c_fgetc"]
    fn anyandroid_c_fgetc_impl(stream: *mut c_void) -> c_int;
}

/// The guest's `fgetc`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `fgetc` takes: the pointers are the guest's own, and this function only forwards them.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "sysv64" fn fgetc(stream: *mut c_void) -> c_int {
    anyandroid_c_fgetc_impl(stream)
}

#[cfg(windows)]
extern "C" {
    #[link_name = "anyandroid_c_fileno"]
    fn anyandroid_c_fileno_impl(stream: *mut c_void) -> c_int;
}

/// The guest's `fileno`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `fileno` takes: the pointers are the guest's own, and this function only forwards them.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "sysv64" fn fileno(stream: *mut c_void) -> c_int {
    anyandroid_c_fileno_impl(stream)
}

#[cfg(windows)]
extern "C" {
    #[link_name = "anyandroid_c___errno"]
    fn anyandroid_c___errno_impl() -> *mut c_int;
}

/// The guest's `__errno`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `__errno` takes: the pointers are the guest's own, and this function only forwards them.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "sysv64" fn __errno() -> *mut c_int {
    anyandroid_c___errno_impl()
}

#[cfg(windows)]
extern "C" {
    #[link_name = "anyandroid_c___memcpy_chk"]
    fn anyandroid_c___memcpy_chk_impl(
        d: *mut c_void,
        s: *const c_void,
        n: usize,
        bound: usize,
    ) -> *mut c_void;
}

/// The guest's `__memcpy_chk`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `__memcpy_chk` takes: the pointers are the guest's own, and this function only forwards them.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "sysv64" fn __memcpy_chk(
    d: *mut c_void,
    s: *const c_void,
    n: usize,
    bound: usize,
) -> *mut c_void {
    anyandroid_c___memcpy_chk_impl(d, s, n, bound)
}

#[cfg(windows)]
extern "C" {
    #[link_name = "anyandroid_c___strchr_chk"]
    fn anyandroid_c___strchr_chk_impl(s: *const c_char, c: c_int, bound: usize) -> *mut c_char;
}

/// The guest's `__strchr_chk`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `__strchr_chk` takes: the pointers are the guest's own, and this function only forwards them.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "sysv64" fn __strchr_chk(
    s: *const c_char,
    c: c_int,
    bound: usize,
) -> *mut c_char {
    anyandroid_c___strchr_chk_impl(s, c, bound)
}

#[cfg(windows)]
extern "C" {
    #[link_name = "anyandroid_c___strncpy_chk2"]
    fn anyandroid_c___strncpy_chk2_impl(
        dst: *mut c_char,
        src: *const c_char,
        n: usize,
        dst_len: usize,
        src_len: usize,
    ) -> *mut c_char;
}

/// The guest's `__strncpy_chk2`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `__strncpy_chk2` takes: the pointers are the guest's own, and this function only forwards them.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "sysv64" fn __strncpy_chk2(
    dst: *mut c_char,
    src: *const c_char,
    n: usize,
    dst_len: usize,
    src_len: usize,
) -> *mut c_char {
    anyandroid_c___strncpy_chk2_impl(dst, src, n, dst_len, src_len)
}

#[cfg(windows)]
extern "C" {
    #[link_name = "anyandroid_c___FD_SET_chk"]
    fn anyandroid_c___FD_SET_chk_impl(fd: c_int, set: *mut c_void, set_size: usize);
}

/// The guest's `__FD_SET_chk`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `__FD_SET_chk` takes: the pointers are the guest's own, and this function only forwards them.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "sysv64" fn __FD_SET_chk(fd: c_int, set: *mut c_void, set_size: usize) {
    anyandroid_c___FD_SET_chk_impl(fd, set, set_size)
}

#[cfg(windows)]
extern "C" {
    #[link_name = "anyandroid_c_arc4random"]
    fn anyandroid_c_arc4random_impl() -> u32;
}

/// The guest's `arc4random`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `arc4random` takes: the pointers are the guest's own, and this function only forwards them.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "sysv64" fn arc4random() -> u32 {
    anyandroid_c_arc4random_impl()
}

#[cfg(windows)]
extern "C" {
    #[link_name = "anyandroid_c_arc4random_buf"]
    fn anyandroid_c_arc4random_buf_impl(buf: *mut c_void, n: usize);
}

/// The guest's `arc4random_buf`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `arc4random_buf` takes: the pointers are the guest's own, and this function only forwards them.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "sysv64" fn arc4random_buf(buf: *mut c_void, n: usize) {
    anyandroid_c_arc4random_buf_impl(buf, n)
}

#[cfg(windows)]
extern "C" {
    #[link_name = "anyandroid_c___cxa_atexit"]
    fn anyandroid_c___cxa_atexit_impl(
        f: Option<unsafe extern "C" fn(*mut c_void)>,
        arg: *mut c_void,
        dso: *mut c_void,
    ) -> c_int;
}

/// The guest's `__cxa_atexit`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `__cxa_atexit` takes: the pointers are the guest's own, and this function only forwards them.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "sysv64" fn __cxa_atexit(
    f: Option<unsafe extern "C" fn(*mut c_void)>,
    arg: *mut c_void,
    dso: *mut c_void,
) -> c_int {
    anyandroid_c___cxa_atexit_impl(f, arg, dso)
}

#[cfg(windows)]
extern "C" {
    #[link_name = "anyandroid_c___cxa_finalize"]
    fn anyandroid_c___cxa_finalize_impl(dso: *mut c_void);
}

/// The guest's `__cxa_finalize`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `__cxa_finalize` takes: the pointers are the guest's own, and this function only forwards them.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "sysv64" fn __cxa_finalize(dso: *mut c_void) {
    anyandroid_c___cxa_finalize_impl(dso)
}

#[cfg(windows)]
extern "C" {
    #[link_name = "anyandroid_c___system_property_get"]
    fn anyandroid_c___system_property_get_impl(name: *const c_char, value: *mut c_char) -> c_int;
}

/// The guest's `__system_property_get`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `__system_property_get` takes: the pointers are the guest's own, and this function only forwards them.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "sysv64" fn __system_property_get(
    name: *const c_char,
    value: *mut c_char,
) -> c_int {
    anyandroid_c___system_property_get_impl(name, value)
}

#[cfg(windows)]
extern "C" {
    #[link_name = "anyandroid_c_android_set_abort_message"]
    fn anyandroid_c_android_set_abort_message_impl(msg: *const c_char);
}

/// The guest's `android_set_abort_message`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `android_set_abort_message` takes: the pointers are the guest's own, and this function only forwards them.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "sysv64" fn android_set_abort_message(msg: *const c_char) {
    anyandroid_c_android_set_abort_message_impl(msg)
}

#[cfg(windows)]
extern "C" {
    #[link_name = "anyandroid_c___android_log_write"]
    fn anyandroid_c___android_log_write_impl(
        prio: c_int,
        tag: *const c_char,
        text: *const c_char,
    ) -> c_int;
}

/// The guest's `__android_log_write`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `__android_log_write` takes: the pointers are the guest's own, and this function only forwards them.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "sysv64" fn __android_log_write(
    prio: c_int,
    tag: *const c_char,
    text: *const c_char,
) -> c_int {
    anyandroid_c___android_log_write_impl(prio, tag, text)
}

#[cfg(windows)]
extern "C" {
    #[link_name = "anyandroid_c___android_log_vprint"]
    fn anyandroid_c___android_log_vprint_impl(
        prio: c_int,
        tag: *const c_char,
        fmt: *const c_char,
        ap: *mut c_void,
    ) -> c_int;
}

/// The guest's `__android_log_vprint`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `__android_log_vprint` takes: the pointers are the guest's own, and this function only forwards them.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "sysv64" fn __android_log_vprint(
    prio: c_int,
    tag: *const c_char,
    fmt: *const c_char,
    ap: *mut c_void,
) -> c_int {
    anyandroid_c___android_log_vprint_impl(prio, tag, fmt, ap)
}

extern "C" {
    #[link_name = "anyandroid_c___strlen_chk"]
    fn anyandroid_c___strlen_chk_impl(s: *const c_char, bound: usize) -> usize;
}

/// The guest's `__strlen_chk`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `__strlen_chk` takes: the pointers are the guest's own, and this function only forwards them.
#[no_mangle]
pub unsafe extern "sysv64" fn __strlen_chk(s: *const c_char, bound: usize) -> usize {
    anyandroid_c___strlen_chk_impl(s, bound)
}

extern "C" {
    #[link_name = "anyandroid_c_strlcpy"]
    fn anyandroid_c_strlcpy_impl(d: *mut c_char, s: *const c_char, n: usize) -> usize;
}

/// The guest's `strlcpy`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `strlcpy` takes: the pointers are the guest's own, and this function only forwards them.
#[no_mangle]
pub unsafe extern "sysv64" fn strlcpy(d: *mut c_char, s: *const c_char, n: usize) -> usize {
    anyandroid_c_strlcpy_impl(d, s, n)
}

extern "C" {
    #[link_name = "anyandroid_c_strlcat"]
    fn anyandroid_c_strlcat_impl(d: *mut c_char, s: *const c_char, n: usize) -> usize;
}

/// The guest's `strlcat`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `strlcat` takes: the pointers are the guest's own, and this function only forwards them.
#[no_mangle]
pub unsafe extern "sysv64" fn strlcat(d: *mut c_char, s: *const c_char, n: usize) -> usize {
    anyandroid_c_strlcat_impl(d, s, n)
}

extern "C" {
    #[link_name = "anyandroid_c___strlcpy_chk"]
    fn anyandroid_c___strlcpy_chk_impl(
        d: *mut c_char,
        s: *const c_char,
        n: usize,
        bound: usize,
    ) -> usize;
}

/// The guest's `__strlcpy_chk`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `__strlcpy_chk` takes: the pointers are the guest's own, and this function only forwards them.
#[no_mangle]
pub unsafe extern "sysv64" fn __strlcpy_chk(
    d: *mut c_char,
    s: *const c_char,
    n: usize,
    bound: usize,
) -> usize {
    anyandroid_c___strlcpy_chk_impl(d, s, n, bound)
}

extern "C" {
    #[link_name = "anyandroid_c_wcslcpy"]
    fn anyandroid_c_wcslcpy_impl(d: *mut i32, s: *const i32, n: usize) -> usize;
}

/// The guest's `wcslcpy`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `wcslcpy` takes: the pointers are the guest's own, and this function only forwards them.
#[no_mangle]
pub unsafe extern "sysv64" fn wcslcpy(d: *mut i32, s: *const i32, n: usize) -> usize {
    anyandroid_c_wcslcpy_impl(d, s, n)
}

extern "C" {
    #[link_name = "anyandroid_c_wcslcat"]
    fn anyandroid_c_wcslcat_impl(d: *mut i32, s: *const i32, n: usize) -> usize;
}

/// The guest's `wcslcat`, forwarded to the C implementation under the host's own convention.
///
/// # Safety
/// The caller passes what `wcslcat` takes: the pointers are the guest's own, and this function only forwards them.
#[no_mangle]
pub unsafe extern "sysv64" fn wcslcat(d: *mut i32, s: *const i32, n: usize) -> usize {
    anyandroid_c_wcslcat_impl(d, s, n)
}
