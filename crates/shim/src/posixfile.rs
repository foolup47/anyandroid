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
pub unsafe extern "C" fn anyandroid_open(path: *const u8, flags: c_int, mode: c_int) -> c_int {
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
pub unsafe extern "C" fn anyandroid_close(fd: c_int) -> c_int {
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
pub unsafe extern "C" fn anyandroid_read(fd: c_int, buf: *mut c_void, count: usize) -> isize {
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

/// `write`, aliased to `write` in the DLL's export table.
///
/// # Safety
///
/// `buf` must point at `count` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn anyandroid_write(fd: c_int, buf: *const c_void, count: usize) -> isize {
    let Some(count) = msvc_write_count(count) else {
        println!(
            "shim: anyandroid_write: a count of {count} byte(s) does not fit _write's unsigned int, so it was refused rather than truncated"
        );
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
pub unsafe extern "C" fn anyandroid_strdup(text: *const u8) -> *mut u8 {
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

    /// A flag word the table knows nothing about comes back as untranslated, not as zero.
    #[test]
    fn an_unknown_bit_is_reported() {
        let (_, untranslated) = msvc_open_flags(0x4000_0000);
        assert_eq!(untranslated, 0x4000_0000);
    }
}
