//! `open`, `close` and `read`: names this shim cannot define, because the Rust runtime owns them.
//!
//! `build.rs`'s `RUNTIME_SYMBOLS` lists `open`, `close` and `read`, and a crate may not define a name the runtime already
//! defines - the compiler refuses the definition, not just the export. On the ELF side that costs nothing: the names the
//! version script aliases forward with `jmp name@PLT` and the loader binds them against the host. On Windows the DLL carries
//! only what the crate implements, so these three are names a guest asks for and nothing answers (docs/DECISIONS.md entry
//! 537). The fix is an alias in the DLL's export table to a function of ours with a different name, and these are those
//! functions.
//!
//! Why a translation and not a rename: bionic's `O_CREAT` is 0x40 and MSVC's `_O_CREAT` is 0x100; bionic's `O_EXCL` is 0x80
//! and MSVC's `_O_EXCL` is 0x400; bionic's `O_APPEND` is 0x400 and MSVC's `_O_APPEND` is 0x8. A wrapper that passed the
//! flag word through unchanged would open or create the wrong thing while looking right, and so would a rename with the same
//! signature - the numbers differ, so the call has to be translated bit by bit, and the table below is the translation.

use core::ffi::{c_int, c_void};

/// bionic's `O_WRONLY`, which is MSVC's `_O_WRONLY` as well: the two access modes agree, and only the bits around them move.
/// The access mode is the low two bits, so the translation passes it through rather than naming it bit by bit.
pub const O_WRONLY: c_int = 0x1;
pub const O_RDWR: c_int = 0x2;
pub const O_CREAT: c_int = 0x40;
pub const O_EXCL: c_int = 0x80;
pub const O_TRUNC: c_int = 0x200;
pub const O_APPEND: c_int = 0x400;
pub const O_NONBLOCK: c_int = 0x800;
pub const O_CLOEXEC: c_int = 0x80000;

const _O_CREAT: c_int = 0x100;
const _O_EXCL: c_int = 0x400;
const _O_TRUNC: c_int = 0x200;
const _O_APPEND: c_int = 0x8;
const _O_NOINHERIT: c_int = 0x80;
const _O_BINARY: c_int = 0x8000;

/// Translate bionic's `open` flags into MSVC's `_open` flags, and return the bits with no MSVC counterpart beside them.
///
/// The access mode is the low two bits and the two systems agree on it, so it passes through. Every other bit this shim
/// knows is mapped; `O_NONBLOCK` has no `_open` equivalent at all, so it is returned as an untranslated bit rather than
/// silently dropped - a caller that asked for a non-blocking open has to be able to see that it did not get one.
pub fn msvc_open_flags(flags: c_int) -> (c_int, c_int) {
    let mut out = flags & 0x3;
    let mut untranslated = 0;
    let table = [
        (O_CREAT, _O_CREAT),
        (O_EXCL, _O_EXCL),
        (O_TRUNC, _O_TRUNC),
        (O_APPEND, _O_APPEND),
        (O_CLOEXEC, _O_NOINHERIT),
    ];
    let mut known = 0x3;
    for (bionic, msvc) in table {
        known |= bionic;
        if flags & bionic != 0 {
            out |= msvc;
        }
    }
    // Text mode is the MSVC default and bionic has no bit for it, so it is stated rather than left to the CRT's default.
    out |= _O_BINARY;
    untranslated |= flags & !known;
    (out, untranslated)
}

/// `open`, as a guest calls it: `anyandroid_open` in this crate, aliased to `open` in the DLL's export table.
///
/// # Safety
///
/// `path` must be a NUL-terminated string, and `mode` is read only when `O_CREAT` is set, as `open(2)` specifies.
#[no_mangle]
pub unsafe extern "sysv64" fn anyandroid_open(path: *const u8, flags: c_int, mode: c_int) -> c_int {
    let (msvc, untranslated) = msvc_open_flags(flags);
    if untranslated != 0 {
        println!(
            "shim: anyandroid_open: bionic flag bit(s) {untranslated:#x} have no _open counterpart and were dropped"
        );
    }
    open_msvc(path, msvc, mode)
}

#[cfg(windows)]
unsafe fn open_msvc(path: *const u8, flags: c_int, mode: c_int) -> c_int {
    extern "C" {
        fn _open(path: *const u8, flags: c_int, mode: c_int) -> c_int;
    }
    _open(path, flags, mode)
}

/// Not reachable off Windows: the ELF side binds these three names to the host's own definitions through the version
/// script, and this crate's staticlib carries no such export. A body that refuses says so rather than pretending.
#[cfg(not(windows))]
unsafe fn open_msvc(_path: *const u8, _flags: c_int, _mode: c_int) -> c_int {
    -1
}

/// `close`, aliased to `close` in the DLL's export table. The descriptor numbering is the CRT's on both sides, so there is
/// nothing to translate.
///
/// # Safety
///
/// `fd` is a descriptor the caller opened.
#[no_mangle]
pub unsafe extern "sysv64" fn anyandroid_close(fd: c_int) -> c_int {
    close_msvc(fd)
}

#[cfg(windows)]
unsafe fn close_msvc(fd: c_int) -> c_int {
    extern "C" {
        fn _close(fd: c_int) -> c_int;
    }
    _close(fd)
}

#[cfg(not(windows))]
unsafe fn close_msvc(_fd: c_int) -> c_int {
    -1
}

/// `read`, aliased to `read` in the DLL's export table.
///
/// # Safety
///
/// `buf` must point at `count` writable bytes.
#[no_mangle]
pub unsafe extern "sysv64" fn anyandroid_read(fd: c_int, buf: *mut c_void, count: usize) -> isize {
    read_msvc(fd, buf, count)
}

#[cfg(windows)]
unsafe fn read_msvc(fd: c_int, buf: *mut c_void, count: usize) -> isize {
    extern "C" {
        fn _read(fd: c_int, buf: *mut c_void, count: u32) -> c_int;
    }
    // `_read` takes an unsigned int count and returns an int, so a count past `u32::MAX` is refused rather than truncated
    // into a smaller read that would look like a short one.
    if count > u32::MAX as usize {
        return -1;
    }
    _read(fd, buf, count as u32) as isize
}

#[cfg(not(windows))]
unsafe fn read_msvc(_fd: c_int, _buf: *mut c_void, _count: usize) -> isize {
    -1
}

/// The count `_write` can take: bionic's `write` takes a `size_t` and returns `ssize_t`, MSVC's `_write` takes an
/// `unsigned int` and returns `int`. A count past `u32::MAX` is refused rather than truncated into a smaller write that the
/// caller would read as a short write, and a return is widened rather than narrowed (docs/DECISIONS.md entry 541).
pub fn msvc_write_count(count: usize) -> Option<u32> {
    if count > u32::MAX as usize {
        None
    } else {
        Some(count as u32)
    }
}

/// The allocator entry points, wrapped rather than left to whatever the platform answers.
///
/// A guest's `malloc` has to be the shim's, because a guest allocator that comes from wherever the platform happens to answer
/// is a heap mismatch waiting to happen: the pointer is freed by a different family than the one that made it. These wrap the
/// CRT's own allocator, so there is still one heap - the pointers are the CRT's and `free`, `realloc` and `calloc` come from
/// the same family - while the entry point is ours (docs/DECISIONS.md entry 543). The calls go through this image's import
/// table, not through the export alias, so there is no recursion: an alias in the export table is not a definition of the name
/// inside the image.
///
/// # Safety
///
/// These have `malloc`'s contract: a pointer returned by one is freed by `anyandroid_free`, and the sizes passed to
/// `anyandroid_realloc` are the ones the block was allocated with.
#[no_mangle]
pub unsafe extern "sysv64" fn anyandroid_malloc(size: usize) -> *mut c_void {
    malloc_crt(size)
}

/// `free`, aliased to `free` in the DLL's export table: the block has to come from the same allocator family, and it does -
/// `anyandroid_malloc` and this both end at the CRT's own (docs/DECISIONS.md entry 543).
///
/// # Safety
///
/// `pointer` must be one `anyandroid_malloc`, `anyandroid_realloc` or `anyandroid_calloc` returned, and not already freed.
#[no_mangle]
pub unsafe extern "sysv64" fn anyandroid_free(pointer: *mut c_void) {
    free_crt(pointer)
}

/// `realloc`, aliased to `realloc` in the DLL's export table: the CRT's own, so the block keeps its heap
/// (docs/DECISIONS.md entry 543).
///
/// # Safety
///
/// `pointer` must be a block this family allocated, or null, and `size` is the new size in bytes.
#[no_mangle]
pub unsafe extern "sysv64" fn anyandroid_realloc(pointer: *mut c_void, size: usize) -> *mut c_void {
    realloc_crt(pointer, size)
}

/// `calloc`, aliased to `calloc` in the DLL's export table: the CRT's own, which zeroes what it returns
/// (docs/DECISIONS.md entry 543).
///
/// # Safety
///
/// `count * size` must not overflow: the CRT refuses an impossible pair by returning null, which is the contract a guest
/// already expects from `calloc`.
#[no_mangle]
pub unsafe extern "sysv64" fn anyandroid_calloc(count: usize, size: usize) -> *mut c_void {
    calloc_crt(count, size)
}

#[cfg(windows)]
unsafe fn malloc_crt(size: usize) -> *mut c_void {
    extern "C" {
        fn malloc(size: usize) -> *mut c_void;
    }
    malloc(size)
}

#[cfg(windows)]
unsafe fn free_crt(pointer: *mut c_void) {
    extern "C" {
        fn free(pointer: *mut c_void);
    }
    free(pointer)
}

#[cfg(windows)]
unsafe fn realloc_crt(pointer: *mut c_void, size: usize) -> *mut c_void {
    extern "C" {
        fn realloc(pointer: *mut c_void, size: usize) -> *mut c_void;
    }
    realloc(pointer, size)
}

#[cfg(windows)]
unsafe fn calloc_crt(count: usize, size: usize) -> *mut c_void {
    extern "C" {
        fn calloc(count: usize, size: usize) -> *mut c_void;
    }
    calloc(count, size)
}

/// Not reachable off Windows: the ELF side binds these names through the version script and the shim's own implementations.
#[cfg(not(windows))]
unsafe fn malloc_crt(_size: usize) -> *mut c_void {
    core::ptr::null_mut()
}
#[cfg(not(windows))]
unsafe fn free_crt(_pointer: *mut c_void) {}
#[cfg(not(windows))]
unsafe fn realloc_crt(_pointer: *mut c_void, _size: usize) -> *mut c_void {
    core::ptr::null_mut()
}
#[cfg(not(windows))]
unsafe fn calloc_crt(_count: usize, _size: usize) -> *mut c_void {
    core::ptr::null_mut()
}

/// `write`, aliased to `write` in the DLL's export table.
///
/// # Safety
///
/// `buf` must point at `count` readable bytes.
#[no_mangle]
pub unsafe extern "sysv64" fn anyandroid_write(
    fd: c_int,
    buf: *const c_void,
    count: usize,
) -> isize {
    let Some(count) = msvc_write_count(count) else {
        println!(
            "shim: anyandroid_write: a count of {count} byte(s) does not fit _write's unsigned int, so it was refused rather than truncated"
        );
        // A refusal a caller can see: -1 with errno set, not -1 with whatever errno happened to hold
        // (docs/DECISIONS.md entry 542).
        set_errno(EINVAL);
        return -1;
    };
    write_msvc(fd, buf, count)
}

#[cfg(windows)]
unsafe fn write_msvc(fd: c_int, buf: *const c_void, count: u32) -> isize {
    extern "C" {
        fn _write(fd: c_int, buf: *const c_void, count: u32) -> c_int;
    }
    _write(fd, buf, count) as isize
}

#[cfg(not(windows))]
unsafe fn write_msvc(_fd: c_int, _buf: *const c_void, _count: u32) -> isize {
    -1
}

/// `strdup`, aliased to `strdup` in the DLL's export table. Both sides return a `malloc`'d copy, so there is nothing to
/// translate but the name - and the copy is freed by the same CRT that made it, which is why the alias is safe where a
/// wrapper around a different allocator would not be.
///
/// # Safety
///
/// `text` must be a NUL-terminated string.
#[no_mangle]
pub unsafe extern "sysv64" fn anyandroid_strdup(text: *const u8) -> *mut u8 {
    strdup_msvc(text)
}

#[cfg(windows)]
unsafe fn strdup_msvc(text: *const u8) -> *mut u8 {
    extern "C" {
        fn _strdup(text: *const u8) -> *mut u8;
    }
    _strdup(text)
}

#[cfg(not(windows))]
unsafe fn strdup_msvc(_text: *const u8) -> *mut u8 {
    core::ptr::null_mut()
}

/// The shim's own errno, which is the host's: `__errno` is the bionic spelling of `__errno_location` on the ELF side and of
/// `_errno` on Windows (docs/DECISIONS.md entry 542). A path that returns a failure sets it, because a bionic caller reads it.
///
/// # Safety
///
/// Calls into the C the shim already carries; the pointer it returns is the thread's own errno cell.
unsafe fn set_errno(value: c_int) {
    let cell = errno_cell();
    if !cell.is_null() {
        *cell = value;
    }
}

/// The thread's errno cell, asked of the platform's own accessor rather than of the shim's guest-facing `__errno`.
///
/// `__errno` is a bionic name this shim exports for a guest, and it lives in the C the DLL links - so a Rust test that called
/// it would have an undefined symbol, because the test links no C. Under Windows the accessor is `_errno`, under ELF it is
/// `__errno_location`, and both are in the C library this process already has (docs/DECISIONS.md entry 543).
#[cfg(windows)]
unsafe fn errno_cell() -> *mut c_int {
    extern "C" {
        fn _errno() -> *mut c_int;
    }
    _errno()
}

#[cfg(not(windows))]
unsafe fn errno_cell() -> *mut c_int {
    extern "C" {
        fn __errno_location() -> *mut c_int;
    }
    __errno_location()
}

/// `EINVAL`, as bionic numbers it.
pub const EINVAL: c_int = 22;
pub const EIO: c_int = 5;
pub const EAGAIN: c_int = 11;
pub const EACCES: c_int = 13;
pub const EADDRINUSE: c_int = 98;
pub const ETIMEDOUT: c_int = 110;
pub const ECONNREFUSED: c_int = 111;
pub const EINPROGRESS: c_int = 115;

/// A WinSock error as bionic's `errno`.
///
/// This is the translation that is silently wrong if it is skipped: bionic's callers read `errno` and check it against
/// bionic's numbers, and a WSA code left anywhere else tells them nothing. The mapping is by name where WinSock and bionic
/// agree on the meaning, and `EIO` for a code with no bionic counterpart rather than a number guessed at
/// (docs/DECISIONS.md entry 542).
pub fn errno_from_wsa(wsa: c_int) -> c_int {
    // WinSock's codes, as its headers number them.
    const WSAEACCES: c_int = 10013;
    const WSAEADDRINUSE: c_int = 10048;
    const WSAETIMEDOUT: c_int = 10060;
    const WSAECONNREFUSED: c_int = 10061;
    const WSAEWOULDBLOCK: c_int = 10035;
    const WSAEINPROGRESS: c_int = 10036;
    match wsa {
        WSAEACCES => EACCES,
        WSAEADDRINUSE => EADDRINUSE,
        WSAETIMEDOUT => ETIMEDOUT,
        WSAECONNREFUSED => ECONNREFUSED,
        // bionic's EAGAIN is what a non-blocking call reports, and WinSock spells the same condition WSAEWOULDBLOCK.
        WSAEWOULDBLOCK => EAGAIN,
        WSAEINPROGRESS => EINPROGRESS,
        _ => EIO,
    }
}

/// `WSADATA`, in the field order `winsock2.h` uses under `_WIN64`.
///
/// That order is not the one every reader expects: the 32-bit header puts `szDescription` and `szSystemStatus` before
/// `iMaxSockets`, `iMaxUdpDg` and `lpVendorInfo`, and the struct is 408 bytes either way - so a size assertion cannot see a
/// wrong order, and every field after `wHighVersion` would be silently mislabelled in a struct WinSock writes. The offsets are
/// asserted in the tests below, which is the check the size cannot make (docs/DECISIONS.md entry 542).
#[repr(C)]
pub struct WsaData {
    pub version: u16,
    pub high_version: u16,
    pub max_sockets: u16,
    pub max_udp_dg: u16,
    pub vendor_info: *mut u8,
    pub description: [u8; 257],
    pub system_status: [u8; 129],
}

// The size the header states. It pins the extent, not the order; the offsets test pins the order.
const _: () = assert!(core::mem::size_of::<WsaData>() == 408);

/// Start WinSock once for this process, and report whether it started.
#[cfg(windows)]
fn wsastartup_once() -> bool {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    static mut OK: bool = false;
    unsafe {
        ONCE.call_once(|| {
            extern "system" {
                fn WSAStartup(version: u16, data: *mut WsaData) -> c_int;
            }
            let mut data = WsaData {
                version: 0,
                high_version: 0,
                description: [0; 257],
                system_status: [0; 129],
                max_sockets: 0,
                max_udp_dg: 0,
                vendor_info: core::ptr::null_mut(),
            };
            // 2.2, the version every WinSock since Windows 95 answers.
            OK = WSAStartup(0x0202, &mut data) == 0;
        });
        OK
    }
}

/// `socket`, as a guest calls it. WinSock has no `_socket`: the call is WinSock's own, its failure is `INVALID_SOCKET` rather
/// than `-1`, and its error is in `WSAGetLastError` rather than in `errno` - so the return and the error are both translated
/// here (docs/DECISIONS.md entry 542).
///
/// # Safety
///
/// A plain C call; the three arguments are passed through unchanged.
#[no_mangle]
pub unsafe extern "sysv64" fn anyandroid_socket(
    domain: c_int,
    kind: c_int,
    protocol: c_int,
) -> c_int {
    socket_wsa(domain, kind, protocol)
}

#[cfg(windows)]
unsafe fn socket_wsa(domain: c_int, kind: c_int, protocol: c_int) -> c_int {
    if !wsastartup_once() {
        set_errno(EIO);
        return -1;
    }
    extern "system" {
        fn socket(domain: c_int, kind: c_int, protocol: c_int) -> usize;
        fn WSAGetLastError() -> c_int;
    }
    // A `SOCKET` is a `UINT_PTR` - 64 bits on this target - and the return here is a `c_int`, so the handle is truncated by
    // contract. It works because the handles this CRT hands out are small, and a future `connect` or `send` wrapper has to
    // map the int back rather than assume it is a file descriptor: a reader who takes it for one writes the bug this
    // comment exists to prevent (docs/DECISIONS.md entry 542).
    let handle = socket(domain, kind, protocol);
    // INVALID_SOCKET is (SOCKET)(~0), which is usize::MAX here.
    if handle == usize::MAX {
        let wsa = WSAGetLastError();
        println!("shim: anyandroid_socket: WinSock refused with {wsa}, reported to the caller as errno {}", errno_from_wsa(wsa));
        set_errno(errno_from_wsa(wsa));
        return -1;
    }
    // A `SOCKET` is a `UINT_PTR` - 64 bits on this target - and this function returns a `c_int`, so the handle is truncated
    // by contract. It works because the handles this CRT hands out are small. A future `connect`, `send` or `recv` wrapper
    // has to map the int back to the SOCKET it came from rather than assume it is a file descriptor: a reader who takes it
    // for one writes the bug this comment exists to prevent (docs/DECISIONS.md entry 542).
    handle as c_int
}

#[cfg(not(windows))]
unsafe fn socket_wsa(_domain: c_int, _kind: c_int, _protocol: c_int) -> c_int {
    set_errno(EIO);
    -1
}

/// `inet_pton`, aliased to `inet_pton` in the DLL's export table. WinSock has the same function with the same three-value
/// return (1 converted, 0 not a valid address, -1 with an error), so the call passes through and the error is translated into
/// `errno` where bionic's caller will look for it.
///
/// # Safety
///
/// `src` must be a NUL-terminated string and `dst` must have room for the address family's size.
#[no_mangle]
pub unsafe extern "sysv64" fn anyandroid_inet_pton(
    af: c_int,
    src: *const u8,
    dst: *mut c_void,
) -> c_int {
    inet_pton_wsa(af, src, dst)
}

#[cfg(windows)]
unsafe fn inet_pton_wsa(af: c_int, src: *const u8, dst: *mut c_void) -> c_int {
    if !wsastartup_once() {
        set_errno(EIO);
        return -1;
    }
    extern "system" {
        fn inet_pton(af: c_int, src: *const u8, dst: *mut c_void) -> c_int;
        fn WSAGetLastError() -> c_int;
    }
    let rc = inet_pton(af, src, dst);
    if rc < 0 {
        set_errno(errno_from_wsa(WSAGetLastError()));
    }
    rc
}

#[cfg(not(windows))]
unsafe fn inet_pton_wsa(_af: c_int, _src: *const u8, _dst: *mut c_void) -> c_int {
    set_errno(EIO);
    -1
}

/// `inet_ntop`, aliased the same way: WinSock's returns the buffer on success and null with `WSAGetLastError` on failure.
///
/// # Safety
///
/// `dst` must have room for `size` bytes.
#[no_mangle]
pub unsafe extern "sysv64" fn anyandroid_inet_ntop(
    af: c_int,
    src: *const c_void,
    dst: *mut u8,
    size: usize,
) -> *const u8 {
    inet_ntop_wsa(af, src, dst, size)
}

#[cfg(windows)]
unsafe fn inet_ntop_wsa(af: c_int, src: *const c_void, dst: *mut u8, size: usize) -> *const u8 {
    if !wsastartup_once() {
        set_errno(EIO);
        return core::ptr::null();
    }
    extern "system" {
        fn inet_ntop(af: c_int, src: *const c_void, dst: *mut u8, size: usize) -> *const u8;
        fn WSAGetLastError() -> c_int;
    }
    let rc = inet_ntop(af, src, dst, size);
    if rc.is_null() {
        set_errno(errno_from_wsa(WSAGetLastError()));
    }
    rc
}

#[cfg(not(windows))]
unsafe fn inet_ntop_wsa(_af: c_int, _src: *const c_void, _dst: *mut u8, _size: usize) -> *const u8 {
    set_errno(EIO);
    core::ptr::null()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The three bits whose numbers differ between the two systems, one at a time: this is the defect the wrapper exists
    /// for, and a test that only ever sets `O_CREAT` would pass with a table that dropped `O_EXCL`.
    #[test]
    fn the_bits_that_differ_are_translated_one_by_one() {
        assert_eq!(msvc_open_flags(O_CREAT).0 & _O_CREAT, _O_CREAT);
        assert_eq!(
            msvc_open_flags(O_CREAT).0 & 0x40,
            0,
            "bionic's bit cannot survive as itself"
        );
        assert_eq!(msvc_open_flags(O_EXCL).0 & _O_EXCL, _O_EXCL);
        assert_eq!(msvc_open_flags(O_APPEND).0 & _O_APPEND, _O_APPEND);
        assert_eq!(msvc_open_flags(O_CLOEXEC).0 & _O_NOINHERIT, _O_NOINHERIT);
        assert_eq!(msvc_open_flags(O_TRUNC).0 & _O_TRUNC, _O_TRUNC);
    }

    /// The combination the round trip uses: `O_CREAT | O_WRONLY | O_TRUNC` has to become `_O_CREAT | _O_WRONLY | _O_TRUNC`,
    /// and nothing else.
    #[test]
    fn the_round_trip_flags_translate_to_the_msvc_three() {
        let (msvc, untranslated) = msvc_open_flags(O_CREAT | O_WRONLY | O_TRUNC);
        assert_eq!(untranslated, 0);
        assert_eq!(msvc & 0x3, O_WRONLY, "the access mode passes through");
        assert_eq!(msvc & _O_CREAT, _O_CREAT);
        assert_eq!(msvc & _O_TRUNC, _O_TRUNC);
        assert_eq!(msvc & _O_EXCL, 0, "a bit nobody asked for cannot appear");
        assert_eq!(msvc & _O_APPEND, 0);
    }

    /// `O_NONBLOCK` has no `_open` counterpart, and the caller is told rather than the bit being dropped in silence.
    #[test]
    fn a_bit_with_no_counterpart_is_returned_rather_than_dropped() {
        let (_, untranslated) = msvc_open_flags(O_RDWR | O_NONBLOCK);
        assert_eq!(untranslated, O_NONBLOCK);
    }

    /// The MSVC constants themselves, against their literals rather than against each other.
    ///
    /// The tests above compare with the same constants the table uses, so a table wired to the wrong constant still passes -
    /// if `_O_APPEND` were declared `0x400` and `O_APPEND` mapped to it, every one of them would be green. These are the
    /// numbers MSVC documents, written as numbers: a wrong declaration reds here, and that is the last place in this table
    /// where a wrong value can hide (docs/DECISIONS.md entry 538).
    #[test]
    fn the_msvc_constants_are_the_literals_msvc_documents() {
        assert_eq!(_O_CREAT, 0x100);
        assert_eq!(_O_EXCL, 0x400);
        assert_eq!(_O_TRUNC, 0x200);
        assert_eq!(_O_APPEND, 0x8);
        assert_eq!(_O_NOINHERIT, 0x80);
        assert_eq!(_O_BINARY, 0x8000);
    }

    /// The hazard the translation exists to prevent, stated as a test: bionic's `O_CREAT` is `0x40`, and on MSVC `0x40` is
    /// `_O_TEMPORARY`, which deletes the file when the last descriptor for it closes. A pass-through wrapper would create
    /// files and silently remove them - not a wrong flag, a deleted file.
    #[test]
    fn bionics_o_creat_is_msvcs_delete_on_close_and_must_not_pass_through() {
        const _O_TEMPORARY: c_int = 0x40;
        assert_eq!(O_CREAT, _O_TEMPORARY, "the two numbers are the same number");
        let (msvc, _) = msvc_open_flags(O_CREAT | O_WRONLY | O_TRUNC);
        assert_eq!(
            msvc & _O_TEMPORARY,
            0,
            "a translated O_CREAT must not leave MSVC's delete-on-close bit set"
        );
    }

    /// The width check the two wrappers exist for: a count that fits passes through unchanged, and one that does not is
    /// refused rather than truncated into a short write the caller would believe.
    #[test]
    fn a_write_count_that_does_not_fit_is_refused_rather_than_truncated() {
        assert_eq!(msvc_write_count(0), Some(0));
        assert_eq!(msvc_write_count(1 << 20), Some(1 << 20));
        assert_eq!(msvc_write_count(u32::MAX as usize), Some(u32::MAX));
        assert_eq!(msvc_write_count(u32::MAX as usize + 1), None);
    }

    /// The `WSADATA` offsets, which is the check a size assertion cannot make: both orders are 408 bytes, and a wrong one
    /// mislabels every field after `wHighVersion` in a struct WinSock fills in. These are the `_WIN64` offsets, and putting
    /// the 32-bit order back reds here (docs/DECISIONS.md entry 542).
    #[test]
    fn the_wsadata_offsets_are_the_win64_order() {
        use core::mem::offset_of;
        assert_eq!(offset_of!(WsaData, version), 0);
        assert_eq!(offset_of!(WsaData, high_version), 2);
        assert_eq!(offset_of!(WsaData, max_sockets), 4);
        assert_eq!(offset_of!(WsaData, max_udp_dg), 6);
        assert_eq!(offset_of!(WsaData, vendor_info), 8);
        assert_eq!(offset_of!(WsaData, description), 16);
        assert_eq!(offset_of!(WsaData, system_status), 273);
        assert_eq!(core::mem::size_of::<WsaData>(), 408);
    }

    /// `set_errno` round-trips through the same accessor a caller uses, which is the property a guest depends on and the one
    /// a refactor can break silently: the value goes in and comes back out of the thread's own errno cell
    /// (docs/DECISIONS.md entry 543).
    #[test]
    fn set_errno_round_trips_through_the_accessor_a_caller_uses() {
        unsafe {
            set_errno(0);
            assert_eq!(*errno_cell(), 0);
            set_errno(EINVAL);
            assert_eq!(*errno_cell(), EINVAL);
            set_errno(ETIMEDOUT);
            assert_eq!(*errno_cell(), ETIMEDOUT);
            set_errno(0);
        }
    }

    /// The WinSock translation, code by code: this is the mapping that is silently wrong if it is skipped, and a test that
    /// only checked one code would pass with a table that mapped everything to EIO.
    #[test]
    fn winsock_errors_translate_to_bionic_errno() {
        assert_eq!(errno_from_wsa(10013), EACCES);
        assert_eq!(errno_from_wsa(10048), EADDRINUSE);
        assert_eq!(errno_from_wsa(10060), ETIMEDOUT);
        assert_eq!(errno_from_wsa(10061), ECONNREFUSED);
        assert_eq!(errno_from_wsa(10035), EAGAIN);
        assert_eq!(errno_from_wsa(10036), EINPROGRESS);
        assert_eq!(
            errno_from_wsa(0),
            EIO,
            "a code with no counterpart is EIO, not a guessed number"
        );
        assert_eq!(errno_from_wsa(10000), EIO);
    }

    /// The bionic numbers themselves, against their literals rather than against each other.
    #[test]
    fn the_bionic_errno_literals_are_the_documented_ones() {
        assert_eq!(EINVAL, 22);
        assert_eq!(EIO, 5);
        assert_eq!(EAGAIN, 11);
        assert_eq!(EACCES, 13);
        assert_eq!(EADDRINUSE, 98);
        assert_eq!(ETIMEDOUT, 110);
        assert_eq!(ECONNREFUSED, 111);
        assert_eq!(EINPROGRESS, 115);
    }

    /// A flag word the table knows nothing about comes back as untranslated, not as zero.
    #[test]
    fn an_unknown_bit_is_reported() {
        let (_, untranslated) = msvc_open_flags(0x4000_0000);
        assert_eq!(untranslated, 0x4000_0000);
    }
}
