//! The POSIX locale family on Windows: the C locale, answered, and every other name refused (docs/DECISIONS.md entry 727).
//!
//! Why this exists: the measured object calls `newlocale` from its start-up path, and on Windows the name was bound to a
//! refusal, so the chain probe named `newlocale@LIBC` and the guest never started. The MSVC C runtime has no locale objects
//! at all, so there are three possible answers and only one of them is honest: refuse the whole family (the guest stops),
//! invent a locale (a Bionic-shaped object by another name, carrying data this platform does not have), or answer for the one
//! locale this platform really does have, which is the C locale, and refuse every other name. This is the third.
//!
//! What a guest gets, exactly: `newlocale` returns a handle for "C", "POSIX" and the empty string, and refuses every other
//! name with a line naming what is accepted and why. `uselocale` sets and returns that handle per thread. `freelocale`
//! accepts the handle it issued and reports one it did not. `strcoll_l`, `strxfrm_l`, `strtoll_l` and `strtoull_l` delegate
//! to the same calls without the `_l`, which is exactly right when the only locale is C: the C locale's collation is byte
//! order and its number parsing is the plain one.
//!
//! The semantic limit, stated here rather than in a footnote: **a program that asks for a locale other than C gets a refusal
//! it can act on, not a silent C and not a process death.** Bionic would give it the locale it asked for, or fall back for a
//! name it does not have. This shim has no locale data to give, so it returns the failure POSIX defines - a null handle and
//! an errno - and says on stderr which three names it does accept and why. Aborting would conflate two different things:
//! "this shim has no locale data for that name", which is an argument the shim cannot honour and a guest may recover from,
//! and "this call must never be made", which is what the trap mechanism is for. They should not look the same, and with a
//! null return the next Windows run tells us whether the object checks the failure and falls back - the guest doing the
//! right thing - or dereferences zero, which is the guest's bug and worth knowing separately from ours.

use super::Entry;

/// The names that select the C locale. Case matters: POSIX names are case-sensitive and "c" is not "C".
pub fn accepts(name: &[u8]) -> bool {
    matches!(name, b"C" | b"POSIX" | b"")
}

/// The one handle this shim issues. A static, so a guest that frees it cannot make the shim hand out freed memory.
static C_LOCALE: u8 = 0;

/// The address of the C locale handle, which is the only value `newlocale` returns and `uselocale` accepts.
pub fn c_locale() -> usize {
    &C_LOCALE as *const u8 as usize
}

/// Is this a handle the shim issued? Zero is not, because a null locale means "the current one" and is not a handle.
pub fn is_ours(handle: usize) -> bool {
    handle != 0 && handle == c_locale()
}

/// `ENOENT`: the errno a refusal sets for a locale name this platform does not have.
pub const ENOENT: i32 = 2;
/// `EINVAL`: the errno a refusal sets for a null locale name, which is not a name at all.
pub const EINVAL: i32 = 22;

/// The errno a refusal sets, or `None` when the name is accepted.
///
/// A pure function so the choice can be tested on a host with no Win32 calls: the two codes are distinct on purpose, and a
/// refusal that set one code for both would pass a test that only checked that some code was set.
pub fn refusal_errno(name: Option<&[u8]>) -> Option<i32> {
    match name {
        Some(bytes) if accepts(bytes) => None,
        Some(_) => Some(ENOENT),
        None => Some(EINVAL),
    }
}

/// The names this shim accepts, for a refusal line to name them.
pub fn accepted() -> &'static [&'static str] {
    &["C", "POSIX", ""]
}

#[cfg(windows)]
mod call {
    use super::{accepted, c_locale, is_ours, refusal_errno};
    use core::ffi::{c_char, c_int, c_void};
    use std::cell::Cell;

    thread_local! {
        /// The current locale for this thread. The C locale is the initial value, which is what a guest gets before it
        /// calls `uselocale` at all.
        static CURRENT: Cell<usize> = const { Cell::new(0) };
    }

    extern "C" {
        /// The MSVC CRT's per-thread errno, the same slot `own::__errno` hands the guest.
        fn _errno() -> *mut c_int;
        fn strcoll(a: *const c_char, b: *const c_char) -> c_int;
        fn strxfrm(dst: *mut c_char, src: *const c_char, n: usize) -> usize;
        fn strtoll(s: *const c_char, end: *mut *mut c_char, base: c_int) -> i64;
        fn strtoull(s: *const c_char, end: *mut *mut c_char, base: c_int) -> u64;
    }

    /// Set the host's errno for this thread. A refusal is a return value here, not an abort: see the module note.
    fn set_errno(code: i32) {
        // SAFETY: `_errno` returns this thread's errno slot, which the CRT owns and which lives as long as the thread.
        unsafe { *_errno() = code }
    }

    /// Report a refusal on stderr without ending the process, and set its errno.
    fn refuse(what: &str, detail: &str, code: i32) {
        eprintln!("shim: {what}: {detail}");
        set_errno(code);
    }

    /// The bytes of a C string, or `None` when the pointer is null.
    ///
    /// # Safety
    ///
    /// The caller passes a pointer the guest's object handed to this shim, so it is readable up to its terminator for the
    /// duration of the call, which is what a C string argument is.
    unsafe fn name_bytes<'a>(name: *const c_char) -> Option<&'a [u8]> {
        if name.is_null() {
            return None;
        }
        let mut len = 0usize;
        while *name.add(len) != 0 {
            len += 1;
        }
        Some(core::slice::from_raw_parts(name as *const u8, len))
    }

    /// `locale_t newlocale(int, const char *, locale_t)`.
    ///
    /// # Safety
    ///
    /// The caller is the loader, calling through a guest's relocation: it guarantees the signature the guest's object
    /// declares and that the name is a readable C string. This function writes no memory the caller owns.
    pub unsafe extern "sysv64" fn newlocale(
        _category: c_int,
        name: *const c_char,
        _base: *mut c_void,
    ) -> *mut c_void {
        let bytes = name_bytes(name);
        match refusal_errno(bytes) {
            None => c_locale() as *mut c_void,
            Some(code) => {
                match bytes {
                    Some(bytes) => refuse(
                        "newlocale",
                        &format!(
                            "the locale name {:?} is not one this platform has, so this returns a null locale rather than the C locale: only {accepted:?} are accepted, because this platform has no locale data to give and a made-up locale would be a Bionic-shaped object by another name",
                            String::from_utf8_lossy(bytes),
                            accepted = accepted()
                        ),
                        code,
                    ),
                    None => refuse(
                        "newlocale",
                        "the locale name was a null pointer, so this returns a null locale and sets EINVAL",
                        code,
                    ),
                }
                core::ptr::null_mut()
            }
        }
    }

    /// `locale_t uselocale(locale_t)`: a null argument asks for the current handle, which is how the family is queried.
    ///
    /// # Safety
    ///
    /// The caller is the loader, calling through a guest's relocation. The handle is compared and stored, never
    /// dereferenced.
    pub unsafe extern "sysv64" fn uselocale(loc: *mut c_void) -> *mut c_void {
        if loc.is_null() {
            let current = CURRENT.with(|c| c.get());
            return if current == 0 {
                c_locale() as *mut c_void
            } else {
                current as *mut c_void
            };
        }
        if !is_ours(loc as usize) {
            refuse(
                "uselocale",
                &format!(
                    "the handle {loc:p} is not one this shim issued, so this returns a null locale and sets EINVAL: the only handle is {ours:p}, and a handle the shim did not issue is a locale it cannot describe",
                    loc = loc,
                    ours = c_locale() as *mut c_void
                ),
                super::EINVAL,
            );
            return core::ptr::null_mut();
        }
        let previous = CURRENT.with(|c| c.replace(loc as usize));
        if previous == 0 {
            c_locale() as *mut c_void
        } else {
            previous as *mut c_void
        }
    }

    /// `void freelocale(locale_t)`: the C locale handle is a static, so there is nothing to release. A handle the shim did
    /// not issue is reported rather than freed, because the alternative is freeing memory this shim does not own.
    ///
    /// # Safety
    ///
    /// The caller is the loader, calling through a guest's relocation. The handle is compared, never dereferenced.
    pub unsafe extern "sysv64" fn freelocale(loc: *mut c_void) {
        if !is_ours(loc as usize) {
            eprintln!(
                "shim: freelocale: the handle {loc:p} is not one this shim issued, so it was not released: the only handle is {ours:p} and it is a static",
                loc = loc,
                ours = c_locale() as *mut c_void
            );
        }
    }

    /// `int strcoll_l(const char *, const char *, locale_t)`: the C locale's collation is byte order, so this is `strcoll`.
    ///
    /// # Safety
    ///
    /// The caller is the loader, calling through a guest's relocation: it guarantees both pointers are readable C strings.
    pub unsafe extern "sysv64" fn strcoll_l(
        a: *const c_char,
        b: *const c_char,
        loc: *mut c_void,
    ) -> c_int {
        if !is_ours(loc as usize) {
            // Not ours, so there is no locale to describe - but the only behaviour this shim has is the C locale's,
            // which is the plain call, and a delegate that aborted would turn a bad handle into a dead process
            // (see the module note).
            eprintln!(
                "shim: strcoll_l: the handle {loc:p} is not one this shim issued; the call goes through as the C locale's, which is the only locale this shim has",
                loc = loc
            );
        }
        strcoll(a, b)
    }

    /// `size_t strxfrm_l(char *, const char *, size_t, locale_t)`: as `strcoll_l`, this is `strxfrm`.
    ///
    /// # Safety
    ///
    /// The caller is the loader, calling through a guest's relocation: it guarantees `src` is a readable C string and that
    /// `dst` has room for `n` bytes, which is what the guest passed.
    pub unsafe extern "sysv64" fn strxfrm_l(
        dst: *mut c_char,
        src: *const c_char,
        n: usize,
        loc: *mut c_void,
    ) -> usize {
        if !is_ours(loc as usize) {
            // Not ours, so there is no locale to describe - but the only behaviour this shim has is the C locale's,
            // which is the plain call, and a delegate that aborted would turn a bad handle into a dead process
            // (see the module note).
            eprintln!(
                "shim: strxfrm_l: the handle {loc:p} is not one this shim issued; the call goes through as the C locale's, which is the only locale this shim has",
                loc = loc
            );
        }
        strxfrm(dst, src, n)
    }

    /// `long long strtoll_l(const char *, char **, int, locale_t)`: the C locale parses numbers plainly, so this is
    /// `strtoll`.
    ///
    /// # Safety
    ///
    /// The caller is the loader, calling through a guest's relocation: it guarantees `s` is a readable C string and `end`
    /// is either null or writable.
    pub unsafe extern "sysv64" fn strtoll_l(
        s: *const c_char,
        end: *mut *mut c_char,
        base: c_int,
        loc: *mut c_void,
    ) -> i64 {
        if !is_ours(loc as usize) {
            // Not ours, so there is no locale to describe - but the only behaviour this shim has is the C locale's,
            // which is the plain call, and a delegate that aborted would turn a bad handle into a dead process
            // (see the module note).
            eprintln!(
                "shim: strtoll_l: the handle {loc:p} is not one this shim issued; the call goes through as the C locale's, which is the only locale this shim has",
                loc = loc
            );
        }
        strtoll(s, end, base)
    }

    /// `unsigned long long strtoull_l(const char *, char **, int, locale_t)`: as `strtoll_l`, this is `strtoull`.
    ///
    /// # Safety
    ///
    /// The caller is the loader, calling through a guest's relocation: it guarantees `s` is a readable C string and `end`
    /// is either null or writable.
    pub unsafe extern "sysv64" fn strtoull_l(
        s: *const c_char,
        end: *mut *mut c_char,
        base: c_int,
        loc: *mut c_void,
    ) -> u64 {
        if !is_ours(loc as usize) {
            // Not ours, so there is no locale to describe - but the only behaviour this shim has is the C locale's,
            // which is the plain call, and a delegate that aborted would turn a bad handle into a dead process
            // (see the module note).
            eprintln!(
                "shim: strtoull_l: the handle {loc:p} is not one this shim issued; the call goes through as the C locale's, which is the only locale this shim has",
                loc = loc
            );
        }
        strtoull(s, end, base)
    }
}

#[cfg(windows)]
pub fn entries() -> Vec<Entry> {
    vec![
        Entry {
            name: "newlocale",
            addr: call::newlocale as *const () as usize,
            shape: super::STRINGS,
        },
        Entry {
            name: "uselocale",
            addr: call::uselocale as *const () as usize,
            shape: super::SCALARS,
        },
        Entry {
            name: "freelocale",
            addr: call::freelocale as *const () as usize,
            shape: super::SCALARS,
        },
        Entry {
            name: "strcoll_l",
            addr: call::strcoll_l as *const () as usize,
            shape: super::STRINGS,
        },
        Entry {
            name: "strxfrm_l",
            addr: call::strxfrm_l as *const () as usize,
            shape: super::BUFFERS,
        },
        Entry {
            name: "strtoll_l",
            addr: call::strtoll_l as *const () as usize,
            shape: super::STRINGS,
        },
        Entry {
            name: "strtoull_l",
            addr: call::strtoull_l as *const () as usize,
            shape: super::STRINGS,
        },
    ]
}

#[cfg(not(windows))]
pub fn entries() -> Vec<Entry> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_c_locale_names_are_accepted_and_nothing_else_is() {
        // The three accepted spellings are the ones POSIX and bionic both accept for the C locale. The refusals are the
        // point of this test: a function that accepted everything would pass a test that only checked "C", which is the
        // shape of mistake entry 725 fixed in the sysconf test.
        assert!(accepts(b"C"));
        assert!(accepts(b"POSIX"));
        assert!(accepts(b""));
        assert!(!accepts(b"fr_FR"));
        assert!(!accepts(b"en_US.UTF-8"));
        assert!(!accepts(b"c"));
        assert!(!accepts(b"C.UTF-8"));
        assert!(!accepts(b"POSIX "));
    }

    #[test]
    fn the_handle_is_the_shims_own_and_nothing_else_is() {
        // A handle the shim did not issue must not be treated as its own: this is what makes freelocale refuse rather than
        // free, and uselocale refuse rather than store a pointer it cannot describe.
        assert!(is_ours(c_locale()));
        assert!(!is_ours(0));
        assert!(!is_ours(c_locale() + 1));
        assert!(!is_ours(c_locale() - 1));
        // And a plausible-looking pointer is still not ours, which is the case a "trust the guest" shim would get wrong.
        assert!(!is_ours(0x1000));
    }

    #[test]
    fn a_refusal_is_a_return_value_with_the_errno_posix_names() {
        // The design point this test carries: a locale name this platform does not have is an argument the shim cannot
        // honour, so it returns a null handle and sets ENOENT. A null name is not a name at all, so it sets EINVAL. The two
        // codes are asserted to differ, because one code for both would pass a test that only asked whether one was set.
        assert_eq!(refusal_errno(Some(b"C")), None);
        assert_eq!(refusal_errno(Some(b"POSIX")), None);
        assert_eq!(refusal_errno(Some(b"")), None);
        assert_eq!(refusal_errno(Some(b"fr_FR")), Some(ENOENT));
        assert_eq!(refusal_errno(Some(b"c")), Some(ENOENT));
        assert_eq!(refusal_errno(None), Some(EINVAL));
        assert_ne!(ENOENT, EINVAL);
        assert_eq!(ENOENT, 2);
        assert_eq!(EINVAL, 22);
    }

    #[test]
    fn the_accepted_list_is_the_one_the_refusal_names() {
        // The refusal line tells a caller what is accepted. If the list and the predicate disagree, the refusal is a lie.
        for name in accepted() {
            assert!(
                accepts(name.as_bytes()),
                "{name:?} is named as accepted and is refused"
            );
        }
        assert_eq!(accepted().len(), 3);
    }
}
