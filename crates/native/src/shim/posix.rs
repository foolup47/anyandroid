//! The names the shim forwards on a host whose C library has them and whose types the object and the host
//! lay out the same way (docs/DECISIONS.md entry 90).
//!
//! This module is the Linux side of the table. Every name here is a POSIX or GNU name that the MSVC C
//! runtime does not have, or a name whose width depends on the host's `long`, or a name that takes a
//! `wchar_t` or a `locale_t` the two hosts spell differently. On Windows those names are in
//! `super::refuse` with the measurement that makes them unsafe, and the probe prints that list there.
//!
//! Each wrapper declares the host's function in its own body, so the name in the table is the name the
//! object asks for and the call underneath is the host's own, through the host's convention.

use core::ffi::{c_int, c_void};

use super::{Entry, BUFFERS, C23, DLFIND, HANDLE, LOCALE, PHDR, SCALARS, STAMP, STRINGS, WIDE};

macro_rules! bind {
    ($name:ident ( $($a:ident : $t:ty),* $(,)? ) -> $r:ty) => {
        #[allow(clippy::missing_safety_doc)]
        pub unsafe extern "sysv64" fn $name($($a: $t),*) -> $r {
            extern "C" {
                fn $name($($a: $t),*) -> $r;
            }
            unsafe { $name($($a),*) }
        }
    };
    ($name:ident ( $($a:ident : $t:ty),* $(,)? )) => {
        #[allow(clippy::missing_safety_doc)]
        pub unsafe extern "sysv64" fn $name($($a: $t),*) {
            extern "C" {
                fn $name($($a: $t),*);
            }
            unsafe { $name($($a),*) }
        }
    };
}

// The string and stdlib names the C standard does not require and every Linux C library has.
bind!(memrchr(s: *const c_void, c: c_int, n: usize) -> *mut c_void);
bind!(strnlen(s: *const i8, n: usize) -> usize);
bind!(strdup(s: *const i8) -> *mut i8);
bind!(strcasecmp(a: *const i8, b: *const i8) -> c_int);
bind!(strncasecmp(a: *const i8, b: *const i8, n: usize) -> c_int);
bind!(strerror_r(e: c_int, buf: *mut i8, n: usize) -> *mut i8);
bind!(__ctype_get_mb_cur_max() -> usize);
bind!(posix_memalign(out: *mut *mut c_void, align: usize, n: usize) -> c_int);
bind!(realpath(path: *const i8, out: *mut i8) -> *mut i8);
bind!(basename(path: *mut i8) -> *mut i8);
bind!(dirname(path: *mut i8) -> *mut i8);

// The `long` family: safe here because this host's `long` is 8 bytes, which is what Bionic's is.
bind!(strtol(s: *const i8, end: *mut *mut i8, base: c_int) -> i64);
bind!(strtoul(s: *const i8, end: *mut *mut i8, base: c_int) -> u64);

/// The C23 forms of the `strto*` family, which glibc 2.38 and later export under their own names and which a guest
/// built against those headers imports instead of the plain ones (docs/DECISIONS.md entry 408).
///
/// The family is six names and not a name per bundle: `__isoc23_strtol`, `__isoc23_strtoul`, `__isoc23_strtoll`,
/// `__isoc23_strtoull`, `__isoc23_strtoimax` and `__isoc23_strtoumax`. Each is answered with the host's own plain
/// function, which is the same call with the same arguments and the same answer except for one difference that is
/// stated rather than hidden: the C23 form also accepts a `0b` binary prefix when the base is 0 or 2, and the plain
/// host function does not. A guest that relies on that prefix gets a value it did not ask for, which is why this is
/// recorded here and in the shape's own words.
macro_rules! isoc23 {
    ($name:ident -> $host:ident, $ret:ty) => {
        #[allow(clippy::missing_safety_doc)]
        pub unsafe extern "sysv64" fn $name(s: *const i8, end: *mut *mut i8, base: c_int) -> $ret {
            extern "C" {
                fn $host(s: *const i8, end: *mut *mut i8, base: c_int) -> $ret;
            }
            unsafe { $host(s, end, base) }
        }
    };
}
isoc23!(__isoc23_strtol -> strtol, i64);
isoc23!(__isoc23_strtoul -> strtoul, u64);
isoc23!(__isoc23_strtoll -> strtoll, i64);
isoc23!(__isoc23_strtoull -> strtoull, u64);
isoc23!(__isoc23_strtoimax -> strtoimax, i64);
isoc23!(__isoc23_strtoumax -> strtoumax, u64);
bind!(labs(x: i64) -> i64);
bind!(lround(x: f64) -> i64);
bind!(lroundf(x: f32) -> i64);

// The unistd basics.
bind!(close(fd: c_int) -> c_int);
bind!(read(fd: c_int, buf: *mut c_void, n: usize) -> isize);
bind!(write(fd: c_int, buf: *const c_void, n: usize) -> isize);
bind!(pread(fd: c_int, buf: *mut c_void, n: usize, off: i64) -> isize);
bind!(pwrite(fd: c_int, buf: *const c_void, n: usize, off: i64) -> isize);
bind!(ftruncate(fd: c_int, len: i64) -> c_int);
bind!(fsync(fd: c_int) -> c_int);
bind!(dup(fd: c_int) -> c_int);
bind!(chdir(path: *const i8) -> c_int);
bind!(getcwd(buf: *mut i8, n: usize) -> *mut i8);
bind!(geteuid() -> u32);
bind!(getpid() -> c_int);
bind!(unlink(path: *const i8) -> c_int);
bind!(unlinkat(dir: c_int, path: *const i8, flags: c_int) -> c_int);
bind!(truncate(path: *const i8, len: i64) -> c_int);
bind!(symlink(target: *const i8, link: *const i8) -> c_int);
bind!(link(from: *const i8, to: *const i8) -> c_int);
bind!(readlink(path: *const i8, buf: *mut i8, n: usize) -> isize);
bind!(pathconf(path: *const i8, name: c_int) -> i64);
bind!(sysconf(name: c_int) -> i64);
bind!(sched_yield() -> c_int);
bind!(usleep(usec: u32) -> c_int);
bind!(raise(sig: c_int) -> c_int);
bind!(waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int);
bind!(fork() -> c_int);
bind!(execvp(file: *const i8, argv: *const *const i8) -> c_int);

// The clocks and the memory calls: scalars in, caller-owned buffers out.
bind!(clock_gettime(clock: c_int, out: *mut c_void) -> c_int);
bind!(gettimeofday(tv: *mut c_void, tz: *mut c_void) -> c_int);
bind!(nanosleep(req: *const c_void, rem: *mut c_void) -> c_int);
bind!(mmap(addr: usize, len: usize, prot: c_int, flags: c_int, fd: c_int, off: i64) -> *mut c_void);
bind!(munmap(addr: usize, len: usize) -> c_int);
bind!(mprotect(addr: usize, len: usize, prot: c_int) -> c_int);

// Files, directories by name, and the scalar half of sys/stat.h.
bind!(mkdir(path: *const i8, mode: u32) -> c_int);
bind!(fchmod(fd: c_int, mode: u32) -> c_int);
bind!(fchmodat(dir: c_int, path: *const i8, mode: u32, flags: c_int) -> c_int);
bind!(utimensat(dir: c_int, path: *const i8, times: *const c_void, flags: c_int) -> c_int);

// The handles the caller only passes back.
bind!(dlopen(path: *const i8, mode: c_int) -> *mut c_void);
bind!(dlsym(handle: *mut c_void, name: *const i8) -> *mut c_void);
bind!(dlclose(handle: *mut c_void) -> c_int);
bind!(dlerror() -> *mut i8);
bind!(fdopen(fd: c_int, mode: *const i8) -> *mut c_void);
bind!(fseeko(f: *mut c_void, off: i64, whence: c_int) -> c_int);
bind!(ftello(f: *mut c_void) -> i64);
bind!(fileno(f: *mut c_void) -> c_int);
bind!(fseek(f: *mut c_void, off: i64, whence: c_int) -> c_int);
bind!(ftell(f: *mut c_void) -> i64);
bind!(__open_2(path: *const i8, flags: c_int) -> c_int);

/// `ssize_t __read_chk(int fd, void *buf, size_t n, size_t buflen)`: the check is the point of the call,
/// and it is a comparison followed by the read the object would have made anyway.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn __read_chk(fd: c_int, buf: i64, n: i64, buflen: i64) -> isize {
    if n as usize > buflen as usize {
        super::own::fail(
            "__read_chk",
            &format!("{n} bytes into a buffer of {buflen}"),
        );
    }
    unsafe { read(fd, buf as *mut c_void, n as usize) }
}

// The locale objects, as the opaque handles they are.
bind!(newlocale(mask: c_int, name: *const i8, base: *mut c_void) -> *mut c_void);
bind!(uselocale(loc: *mut c_void) -> *mut c_void);
bind!(freelocale(loc: *mut c_void));
bind!(strcoll_l(a: *const i8, b: *const i8, loc: *mut c_void) -> c_int);
bind!(strxfrm_l(dst: *mut i8, src: *const i8, n: usize, loc: *mut c_void) -> usize);
bind!(strtoll_l(s: *const i8, end: *mut *mut i8, base: c_int, loc: *mut c_void) -> i64);
bind!(strtoull_l(s: *const i8, end: *mut *mut i8, base: c_int, loc: *mut c_void) -> u64);

// The wide-character basics: safe here because this host's wchar_t is 4 bytes, which is what Bionic's is.
bind!(wcslen(s: *const i32) -> usize);
bind!(wmemchr(s: *const i32, c: i32, n: usize) -> *mut i32);
bind!(wmemcmp(a: *const i32, b: *const i32, n: usize) -> c_int);
bind!(mbrtowc(pwc: *mut i32, s: *const i8, n: usize, ps: *mut c_void) -> usize);
bind!(wcrtomb(s: *mut i8, wc: i32, ps: *mut c_void) -> usize);
bind!(mbsrtowcs(dst: *mut i32, src: *mut *const i8, n: usize, ps: *mut c_void) -> usize);
bind!(
    wcsnrtombs(dst: *mut i8, src: *mut *const i32, nwc: usize, n: usize, ps: *mut c_void) -> usize
);
bind!(
    mbsnrtowcs(dst: *mut i32, src: *mut *const i8, n: usize, len: usize, ps: *mut c_void) -> usize
);
bind!(mbtowc(pwc: *mut i32, s: *const i8, n: usize) -> c_int);
bind!(mbrlen(s: *const i8, n: usize, ps: *mut c_void) -> usize);
bind!(btowc(c: c_int) -> c_int);
bind!(wctob(wc: i32) -> c_int);
bind!(wcstol(s: *const i32, end: *mut *mut i32, base: c_int) -> i64);
bind!(wcstoul(s: *const i32, end: *mut *mut i32, base: c_int) -> u64);
bind!(wcstoll(s: *const i32, end: *mut *mut i32, base: c_int) -> i64);
bind!(wcstoull(s: *const i32, end: *mut *mut i32, base: c_int) -> u64);
bind!(wcstof(s: *const i32, end: *mut *mut i32) -> f32);
bind!(wcstod(s: *const i32, end: *mut *mut i32) -> f64);
bind!(wcscoll_l(a: *const i32, b: *const i32, loc: *mut c_void) -> c_int);
bind!(wcsxfrm_l(dst: *mut i32, src: *const i32, n: usize, loc: *mut c_void) -> usize);
bind!(iswalpha_l(wc: u32, loc: *mut c_void) -> c_int);
bind!(iswblank_l(wc: u32, loc: *mut c_void) -> c_int);
bind!(iswcntrl_l(wc: u32, loc: *mut c_void) -> c_int);
bind!(iswdigit_l(wc: u32, loc: *mut c_void) -> c_int);
bind!(iswlower_l(wc: u32, loc: *mut c_void) -> c_int);
bind!(iswprint_l(wc: u32, loc: *mut c_void) -> c_int);
bind!(iswpunct_l(wc: u32, loc: *mut c_void) -> c_int);
bind!(iswspace_l(wc: u32, loc: *mut c_void) -> c_int);
bind!(iswupper_l(wc: u32, loc: *mut c_void) -> c_int);
bind!(iswxdigit_l(wc: u32, loc: *mut c_void) -> c_int);
bind!(towlower_l(wc: u32, loc: *mut c_void) -> u32);
bind!(towupper_l(wc: u32, loc: *mut c_void) -> u32);

// The last few, which are in no family above.
bind!(sincos(x: f64, s: *mut f64, c: *mut f64));
bind!(sincosf(x: f32, s: *mut f32, c: *mut f32));
bind!(eventfd(init: u32, flags: c_int) -> c_int);
bind!(eventfd_read(fd: c_int, out: *mut u64) -> c_int);
bind!(eventfd_write(fd: c_int, value: u64) -> c_int);
bind!(inotify_init1(flags: c_int) -> c_int);
bind!(inotify_add_watch(fd: c_int, path: *const i8, mask: u32) -> c_int);
bind!(sendfile(out: c_int, inp: c_int, off: *mut i64, n: usize) -> isize);
bind!(if_nametoindex(name: *const i8) -> u32);
bind!(inet_addr(s: *const i8) -> u32);
bind!(inet_ntoa(addr: u32) -> *mut i8);
bind!(inet_pton(family: c_int, src: *const i8, dst: *mut c_void) -> c_int);
bind!(inet_ntop(family: c_int, src: *const c_void, dst: *mut i8, n: usize) -> *const i8);

macro_rules! table {
    ($( ($name:literal, $f:path, $shape:expr) ),* $(,)?) => {
        vec![ $( Entry { name: $name, addr: $f as *const () as usize, shape: $shape } ),* ]
    };
}

pub fn entries() -> Vec<Entry> {
    table![
        ("memrchr", memrchr, BUFFERS),
        ("strnlen", strnlen, STRINGS),
        ("strdup", strdup, STRINGS),
        ("strcasecmp", strcasecmp, STRINGS),
        ("strncasecmp", strncasecmp, STRINGS),
        ("strerror_r", strerror_r, STRINGS),
        ("__ctype_get_mb_cur_max", __ctype_get_mb_cur_max, SCALARS),
        ("posix_memalign", posix_memalign, SCALARS),
        ("realpath", realpath, STRINGS),
        ("basename", basename, STRINGS),
        ("dirname", dirname, STRINGS),
        ("strtol", strtol, STRINGS),
        ("strtoul", strtoul, STRINGS),
        ("labs", labs, SCALARS),
        ("lround", lround, SCALARS),
        ("lroundf", lroundf, SCALARS),
        ("close", close, SCALARS),
        ("read", read, BUFFERS),
        ("write", write, BUFFERS),
        ("pread", pread, BUFFERS),
        ("pwrite", pwrite, BUFFERS),
        ("ftruncate", ftruncate, SCALARS),
        ("fsync", fsync, SCALARS),
        ("dup", dup, SCALARS),
        ("chdir", chdir, STRINGS),
        ("getcwd", getcwd, BUFFERS),
        ("geteuid", geteuid, SCALARS),
        ("getpid", getpid, SCALARS),
        ("unlink", unlink, STRINGS),
        ("unlinkat", unlinkat, STRINGS),
        ("truncate", truncate, STRINGS),
        ("symlink", symlink, STRINGS),
        ("link", link, STRINGS),
        ("readlink", readlink, BUFFERS),
        ("pathconf", pathconf, STRINGS),
        ("sysconf", sysconf, SCALARS),
        ("sched_yield", sched_yield, SCALARS),
        ("usleep", usleep, SCALARS),
        ("raise", raise, SCALARS),
        ("waitpid", waitpid, SCALARS),
        ("fork", fork, SCALARS),
        ("execvp", execvp, STRINGS),
        ("clock_gettime", clock_gettime, STAMP),
        ("gettimeofday", gettimeofday, STAMP),
        ("nanosleep", nanosleep, STAMP),
        ("mmap", mmap, HANDLE),
        ("munmap", munmap, HANDLE),
        ("mprotect", mprotect, HANDLE),
        ("mkdir", mkdir, STRINGS),
        ("fchmod", fchmod, SCALARS),
        ("fchmodat", fchmodat, STRINGS),
        ("utimensat", utimensat, STRINGS),
        ("dlopen", dlopen, HANDLE),
        ("dlsym", dlsym, HANDLE),
        ("dlclose", dlclose, HANDLE),
        ("dlerror", dlerror, HANDLE),
        ("dl_iterate_phdr", dl_iterate_phdr, PHDR),
        ("secure_getenv", secure_getenv, STRINGS),
        ("_dl_find_object", _dl_find_object, DLFIND),
        ("__isoc23_strtol", __isoc23_strtol, C23),
        ("__isoc23_strtoul", __isoc23_strtoul, C23),
        ("__isoc23_strtoll", __isoc23_strtoll, C23),
        ("__isoc23_strtoull", __isoc23_strtoull, C23),
        ("__isoc23_strtoimax", __isoc23_strtoimax, C23),
        ("__isoc23_strtoumax", __isoc23_strtoumax, C23),
        ("fdopen", fdopen, HANDLE),
        ("fseeko", fseeko, HANDLE),
        ("ftello", ftello, HANDLE),
        ("fileno", fileno, HANDLE),
        ("fseek", fseek, HANDLE),
        ("ftell", ftell, HANDLE),
        ("__open_2", __open_2, STRINGS),
        ("__read_chk", __read_chk, BUFFERS),
        ("newlocale", newlocale, LOCALE),
        ("uselocale", uselocale, LOCALE),
        ("freelocale", freelocale, LOCALE),
        ("strcoll_l", strcoll_l, LOCALE),
        ("strxfrm_l", strxfrm_l, LOCALE),
        ("strtoll_l", strtoll_l, LOCALE),
        ("strtoull_l", strtoull_l, LOCALE),
        ("wcslen", wcslen, WIDE),
        ("wmemchr", wmemchr, WIDE),
        ("wmemcmp", wmemcmp, WIDE),
        ("mbrtowc", mbrtowc, WIDE),
        ("wcrtomb", wcrtomb, WIDE),
        ("mbsrtowcs", mbsrtowcs, WIDE),
        ("wcsnrtombs", wcsnrtombs, WIDE),
        ("mbsnrtowcs", mbsnrtowcs, WIDE),
        ("mbtowc", mbtowc, WIDE),
        ("mbrlen", mbrlen, WIDE),
        ("btowc", btowc, WIDE),
        ("wctob", wctob, WIDE),
        ("wcstol", wcstol, WIDE),
        ("wcstoul", wcstoul, WIDE),
        ("wcstoll", wcstoll, WIDE),
        ("wcstoull", wcstoull, WIDE),
        ("wcstof", wcstof, WIDE),
        ("wcstod", wcstod, WIDE),
        ("wcscoll_l", wcscoll_l, WIDE),
        ("wcsxfrm_l", wcsxfrm_l, WIDE),
        ("iswalpha_l", iswalpha_l, WIDE),
        ("iswblank_l", iswblank_l, WIDE),
        ("iswcntrl_l", iswcntrl_l, WIDE),
        ("iswdigit_l", iswdigit_l, WIDE),
        ("iswlower_l", iswlower_l, WIDE),
        ("iswprint_l", iswprint_l, WIDE),
        ("iswpunct_l", iswpunct_l, WIDE),
        ("iswspace_l", iswspace_l, WIDE),
        ("iswupper_l", iswupper_l, WIDE),
        ("iswxdigit_l", iswxdigit_l, WIDE),
        ("towlower_l", towlower_l, WIDE),
        ("towupper_l", towupper_l, WIDE),
        ("sincos", sincos, STAMP),
        ("sincosf", sincosf, STAMP),
        ("eventfd", eventfd, SCALARS),
        ("eventfd_read", eventfd_read, SCALARS),
        ("eventfd_write", eventfd_write, SCALARS),
        ("inotify_init1", inotify_init1, SCALARS),
        ("inotify_add_watch", inotify_add_watch, STRINGS),
        ("sendfile", sendfile, SCALARS),
        ("if_nametoindex", if_nametoindex, STRINGS),
        ("inet_addr", inet_addr, STRINGS),
        ("inet_ntoa", inet_ntoa, STRINGS),
        ("inet_pton", inet_pton, STRINGS),
        ("inet_ntop", inet_ntop, STRINGS),
    ]
}

/// `char *secure_getenv(const char *name)`: the host's own `getenv`.
///
/// The difference between this and `getenv` is that a program running with elevated privilege gets nothing here. This
/// shim runs as the user's own process with the user's own environment, so the answer is the host's `getenv` answer,
/// and what that means is stated rather than hidden: a guest that would get nothing under a setuid program gets the
/// value here (docs/DECISIONS.md entry 409).
///
/// # Safety
///
/// `name` must be NUL-terminated; the returned pointer belongs to the host's environment and must not be freed.
pub unsafe extern "sysv64" fn secure_getenv(name: *const i8) -> *mut i8 {
    extern "C" {
        fn getenv(name: *const i8) -> *mut i8;
    }
    unsafe { getenv(name) }
}

/// `struct dl_find_object` as `/usr/include/dlfcn.h` declares it on this host, at the offsets it gives its fields
/// (lines 200 to 218 of that header, read when this was written): flags, map start, map end, link map, the exception
/// handling data, then seven reserved words. The header guards two more fields, `dlfo_eh_dbase` and `dlfo_eh_count`, on
/// macros that come from `bits/dl_find_object.h`, which this host does not install; they are inside the reserved words
/// here and are zeroed with them, and entry 416 says so rather than pretending the layout is the same everywhere.
#[repr(C)]
pub struct DlFindObject {
    pub dlfo_flags: u64,
    pub dlfo_map_start: usize,
    pub dlfo_map_end: usize,
    pub dlfo_link_map: usize,
    pub dlfo_eh_frame: usize,
    pub dlfo_reserved: [u64; 7],
}

/// `int _dl_find_object(void *address, struct dl_find_object *result)`: found for an address inside an object this
/// loader mapped, and not-found for anything else (docs/DECISIONS.md entry 416).
///
/// Why it is found now and was not-found in entry 409: libgcc 12 and later ask this before they look for a frame's
/// unwind information, and on a host whose libgcc is built around that call a not-found answer can mean no frame table
/// is found at all rather than a fallback. The answer is scoped to this loader's own objects: an address outside them
/// still gets -1, so nothing about the host's own program changes.
///
/// What is filled: `dlfo_flags` 0, `dlfo_map_start` and `dlfo_map_end` from the object's load segments, `dlfo_link_map`
/// 0 because this loader has no link map to hand over, and `dlfo_eh_frame` from the object's `PT_GNU_EH_FRAME`, which is
/// the pointer a reader of this struct wants. Everything else is zero.
///
/// # Safety
///
/// `result` must point at a `struct dl_find_object` the caller owns; this writes it when the address is found.
pub unsafe extern "sysv64" fn _dl_find_object(
    address: *mut c_void,
    result: *mut DlFindObject,
) -> c_int {
    let at = address as usize;
    for (base, _, phdr, phnum) in crate::phdr_modules() {
        if phnum == 0 || result.is_null() {
            continue;
        }
        let mut low = usize::MAX;
        let mut high = 0usize;
        let mut eh_frame = 0usize;
        for index in 0..phnum {
            let entry = (phdr + index * 56) as *const u8;
            let kind = unsafe { std::ptr::read_unaligned(entry as *const u32) };
            let vaddr = unsafe { std::ptr::read_unaligned(entry.add(16) as *const u64) } as usize;
            let memsz = unsafe { std::ptr::read_unaligned(entry.add(40) as *const u64) } as usize;
            if kind == 1 {
                low = low.min(base + vaddr);
                high = high.max(base + vaddr + memsz);
            }
            if kind == 0x6474_e550 {
                eh_frame = base + vaddr;
            }
        }
        if low == usize::MAX || at < low || at >= high {
            continue;
        }
        unsafe {
            (*result).dlfo_flags = 0;
            (*result).dlfo_map_start = low;
            (*result).dlfo_map_end = high;
            (*result).dlfo_link_map = 0;
            (*result).dlfo_eh_frame = eh_frame;
            (*result).dlfo_reserved = [0; 7];
        }
        return 0;
    }
    -1
}

/// The struct a `dl_iterate_phdr` callback is handed, in the order and at the offsets glibc's `<link.h>` gives
/// its fields: the load bias, the object's name, its program headers and how many, then the four fields glibc
/// added for its own bookkeeping (docs/DECISIONS.md entry 404).
///
/// An unwinder reads exactly the first four: it compares the program counter with the object's load segments
/// and looks for `PT_GNU_EH_FRAME` among the program headers. A wrong bias here does not fail, it unwinds in
/// the wrong place, so the bias is the one this loader wrote into the module's relocations and nothing else.
#[repr(C)]
pub struct DlPhdrInfo {
    pub dlpi_addr: usize,
    pub dlpi_name: *const i8,
    pub dlpi_phdr: *const u8,
    pub dlpi_phnum: u16,
    pub dlpi_adds: u64,
    pub dlpi_subs: u64,
    pub dlpi_tls_modid: usize,
    pub dlpi_tls_data: *mut c_void,
}

/// Walk the objects this loader registered, calling the object's own callback once per object.
///
/// The callback is the guest's code and runs under the guest's convention, so it is declared `sysv64` rather
/// than `C`: on a Windows host `C` would be the Windows convention and the guest's argument registers would
/// not be the ones it reads. A null callback walks nothing and returns 0, as glibc does. A callback that
/// returns non-zero stops the walk and its value is this call's value; otherwise the walk returns 0.
///
/// What the walk covers: every module this loader registered, in the order it registered them, each under the
/// name it registered. There is no entry for the process's own main object, because that object is this host's
/// program and not one this loader mapped: `dlpi_name` is the empty string for a main object in the ABI, and a
/// guest here is never the main object, so no entry carries an empty name (entry 404).
///
/// # Safety
///
/// The callback is the caller's code and is called once per mapped object with a pointer to a struct that lives
/// for that one call; a callback that keeps `dlpi_name` or `dlpi_phdr` past its return reads memory this function
/// no longer owns. The pointers are the module's real load bias and program headers, so a callback that writes
/// through them writes into the loaded object.
pub unsafe extern "sysv64" fn dl_iterate_phdr(
    callback: Option<unsafe extern "sysv64" fn(*mut DlPhdrInfo, usize, usize) -> c_int>,
    data: usize,
) -> c_int {
    let Some(callback) = callback else { return 0 };
    // Only objects this loader mapped: a module registered as a stand-in for a name the process provides from
    // its own code has no load bias and no program headers, and handing an unwinder a zero bias with no program
    // headers would put an object in its walk that is not there. It is not skipped silently: entry 404 says the
    // walk covers mapped objects only.
    let modules: Vec<_> = crate::phdr_modules()
        .into_iter()
        .filter(|(_, _, _, phnum)| *phnum > 0)
        .collect();
    // The names have to outlive the walk: a callback may keep the pointer for as long as it is called, and the
    // bytes have to be NUL-terminated because that is what `dlpi_name` is.
    let names: Vec<Vec<u8>> = modules
        .iter()
        .map(|(_, name, _, _)| {
            let mut bytes = name.as_bytes().to_vec();
            bytes.push(0);
            bytes
        })
        .collect();
    for (index, (base, _, phdr, phnum)) in modules.iter().enumerate() {
        let mut info = DlPhdrInfo {
            dlpi_addr: *base,
            dlpi_name: names[index].as_ptr() as *const i8,
            dlpi_phdr: *phdr as *const u8,
            dlpi_phnum: *phnum as u16,
            dlpi_adds: modules.len() as u64,
            dlpi_subs: 0,
            dlpi_tls_modid: 0,
            dlpi_tls_data: core::ptr::null_mut(),
        };
        // Three arguments, not two: glibc's callback takes the struct, the size of the struct and the caller's own
        // pointer. Calling it with two put the caller's pointer in the size slot and left the third argument holding
        // whatever the register happened to have, which is what a guest's unwinder dereferenced (entry 406).
        let answer = unsafe { callback(&mut info, core::mem::size_of::<DlPhdrInfo>(), data) };
        if answer != 0 {
            return answer;
        }
    }
    0
}
