//! The stdio family, behind the opaque `FILE *` (docs/DECISIONS.md entry 90).
//!
//! `FILE` is the shape that makes these safe: the object gets a pointer from `fopen` and hands it back to
//! the same family, and never looks inside it. Both hosts' `FILE` are different objects with different
//! layouts, and that does not matter here for the same reason it does not matter to the object's own
//! source: nobody on the object's side dereferences it. What is refused is everything in this family that
//! takes a variable argument list, because a fixed trampoline cannot forward an argument list it cannot
//! see (see `super::refuse`).

use core::ffi::{c_int, c_void};

use super::{Entry, FILE};

mod host {
    use core::ffi::{c_int, c_void};
    extern "C" {
        pub fn fopen(path: *const i8, mode: *const i8) -> *mut c_void;
        pub fn fclose(f: *mut c_void) -> c_int;
        pub fn fread(p: *mut c_void, size: usize, n: usize, f: *mut c_void) -> usize;
        pub fn fwrite(p: *const c_void, size: usize, n: usize, f: *mut c_void) -> usize;
        pub fn fflush(f: *mut c_void) -> c_int;
        pub fn feof(f: *mut c_void) -> c_int;
        pub fn ferror(f: *mut c_void) -> c_int;
        pub fn clearerr(f: *mut c_void);
        pub fn fputc(c: c_int, f: *mut c_void) -> c_int;
        pub fn fputs(s: *const i8, f: *mut c_void) -> c_int;
        pub fn fgets(s: *mut i8, n: c_int, f: *mut c_void) -> *mut i8;
        pub fn puts(s: *const i8) -> c_int;
        pub fn remove(path: *const i8) -> c_int;
        pub fn rename(from: *const i8, to: *const i8) -> c_int;
        pub fn setvbuf(f: *mut c_void, buf: *mut i8, mode: c_int, size: usize) -> c_int;
        pub fn setbuf(f: *mut c_void, buf: *mut i8);
    }
}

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

bind!(fopen(path: *const i8, mode: *const i8) -> *mut c_void);
bind!(fclose(f: *mut c_void) -> c_int);
bind!(fread(p: *mut c_void, size: usize, n: usize, f: *mut c_void) -> usize);
bind!(fwrite(p: *const c_void, size: usize, n: usize, f: *mut c_void) -> usize);
bind!(fflush(f: *mut c_void) -> c_int);
bind!(feof(f: *mut c_void) -> c_int);
bind!(ferror(f: *mut c_void) -> c_int);
bind!(clearerr(f: *mut c_void));
bind!(fputc(c: c_int, f: *mut c_void) -> c_int);
bind!(fputs(s: *const i8, f: *mut c_void) -> c_int);
bind!(fgets(s: *mut i8, n: c_int, f: *mut c_void) -> *mut i8);
bind!(puts(s: *const i8) -> c_int);
bind!(remove(path: *const i8) -> c_int);
bind!(rename(from: *const i8, to: *const i8) -> c_int);
bind!(setvbuf(f: *mut c_void, buf: *mut i8, mode: c_int, size: usize) -> c_int);
bind!(setbuf(f: *mut c_void, buf: *mut i8));

/// The names in this module. The table in `super::crt` lists them with the `FILE` shape.
pub fn entries() -> Vec<Entry> {
    let _ = FILE;
    Vec::new()
}
