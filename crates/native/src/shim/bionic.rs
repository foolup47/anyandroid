//! Bionic's `FILE`, in the layout its header defines, so the loader can own `__sF` (docs/DECISIONS.md
//! entry 92).
//!
//! Nothing here is copied from Bionic: the type is our own Rust struct, and every field carries the line of
//! the header that justifies it, read at tag `android-14.0.0_r1`. The header a program built for an API
//! below 24 includes is `libc/include/bits/struct_file.h`, which declares the struct opaque as
//! `char __private[152]` on LP64 (lines 36-42), so 152 bytes is the size the object expects. The fields
//! that fill those bytes are the ones `libc/stdio/local.h` defines (lines 52-109), and the two agree: the
//! row prints the size of this type, the constant below, and the size the object's own compiler computed,
//! and fails if any of the three disagrees.

use core::ffi::{c_int, c_void};

/// `struct __sbuf { unsigned char* _base; size_t _size; }` — `libc/stdio/local.h` lines 52-59. `_size` is
/// a `size_t` on LP64 (lines 54-55) and an `int` on 32-bit, so this type is the LP64 one.
#[repr(C)]
pub struct Sbuf {
    /// `unsigned char* _base` — line 53.
    pub base: *mut u8,
    /// `size_t _size` — line 55.
    pub size: usize,
}

/// `struct __sFILE`, field for field, in the order `libc/stdio/local.h` lines 61-109 give it.
#[repr(C)]
pub struct BionicFile {
    /// `unsigned char* _p` — line 62. The shim keeps its buffer in the registry, not here.
    pub p: *mut u8,
    /// `int _r` — line 63.
    pub r: c_int,
    /// `int _w` — line 64.
    pub w: c_int,
    /// `int _flags` — line 66: an `int` on LP64, a `short` on 32-bit (lines 65-71).
    pub flags: c_int,
    /// `int _file` — line 67: the file descriptor, which is what this field means in Bionic.
    pub file: c_int,
    /// `struct __sbuf _bf` — line 72.
    pub bf: Sbuf,
    /// `int _lbfsize` — line 73.
    pub lbfsize: c_int,
    /// `void* _cookie` — line 79: Bionic passes it to the io functions; ours is the FILE's own address.
    pub cookie: *mut c_void,
    /// `int (*_close)(void*)` — line 80: a function pointer this shim does not use.
    pub close: *mut c_void,
    /// `int (*_read)(void*, char*, int)` — line 81.
    pub read: *mut c_void,
    /// `fpos_t (*_seek)(void*, fpos_t, int)` — line 82.
    pub seek: *mut c_void,
    /// `int (*_write)(void*, const char*, int)` — line 83.
    pub write: *mut c_void,
    /// `struct __sbuf _ext` — line 86: the extension block, which this shim does not have.
    pub ext: Sbuf,
    /// `unsigned char* _up` — line 88.
    pub up: *mut u8,
    /// `int _ur` — line 89.
    pub ur: c_int,
    /// `unsigned char _ubuf[3]` — line 92.
    pub ubuf: [u8; 3],
    /// `unsigned char _nbuf[1]` — line 93.
    pub nbuf: [u8; 1],
    /// `struct __sbuf _lb` — line 96.
    pub lb: Sbuf,
    /// `int _blksize` — line 99.
    pub blksize: c_int,
    /// `fpos_t _unused_0` — line 101, which was the `_offset` field: the shim mirrors its position here,
    /// which is the meaning the field had.
    pub unused_0: i64,
}

/// The size the object's compiler computes for `struct __sFILE` on LP64: `char __private[152]`
/// (`libc/include/bits/struct_file.h` line 38), which is the sum of the fields above.
pub const BIONIC_FILE_SIZE: usize = 152;

const _: () = assert!(core::mem::size_of::<BionicFile>() == BIONIC_FILE_SIZE);
const _: () = assert!(core::mem::align_of::<BionicFile>() == core::mem::size_of::<*const u8>());

/// The array Bionic exports as `__sF[3]`: stdin, stdout and stderr, in that order
/// (`libc/include/stdio.h` lines 74-76, `#define stdout (&__sF[1])`).
static mut SF: [BionicFile; 3] = [ZERO; 3];

/// The same struct with every field zero, which is what the array starts as.
pub const ZERO: BionicFile = BionicFile {
    p: core::ptr::null_mut(),
    r: 0,
    w: 0,
    flags: 0,
    file: 0,
    bf: Sbuf {
        base: core::ptr::null_mut(),
        size: 0,
    },
    lbfsize: 0,
    cookie: core::ptr::null_mut(),
    close: core::ptr::null_mut(),
    read: core::ptr::null_mut(),
    seek: core::ptr::null_mut(),
    write: core::ptr::null_mut(),
    ext: Sbuf {
        base: core::ptr::null_mut(),
        size: 0,
    },
    up: core::ptr::null_mut(),
    ur: 0,
    ubuf: [0; 3],
    nbuf: [0; 1],
    lb: Sbuf {
        base: core::ptr::null_mut(),
        size: 0,
    },
    blksize: 0,
    unused_0: 0,
};

/// The address of the array, which is what the `__sF` entry in the table answers with: the object takes
/// this address and indexes it, so pointer identity is the contract.
pub fn sf_address() -> usize {
    core::ptr::addr_of_mut!(SF).cast::<BionicFile>() as usize
}

/// One of the three standard streams, by index, for the registry to fill in.
///
/// # Safety
/// `i` must be below 3, which is the only way this is called.
pub unsafe fn stream(i: usize) -> *mut BionicFile {
    unsafe { core::ptr::addr_of_mut!(SF).cast::<BionicFile>().add(i) }
}

/// The struct's fields, their offsets and their sizes, so a reader can check the layout instead of
/// trusting it: `offset_of!` reads the type, not a number written down next to it.
pub fn layout() -> Vec<(&'static str, usize, usize)> {
    macro_rules! field {
        ($name:literal, $f:ident, $t:ty) => {
            (
                $name,
                core::mem::offset_of!(BionicFile, $f),
                core::mem::size_of::<$t>(),
            )
        };
    }
    vec![
        field!("_p", p, *mut u8),
        field!("_r", r, c_int),
        field!("_w", w, c_int),
        field!("_flags", flags, c_int),
        field!("_file", file, c_int),
        field!("_bf", bf, Sbuf),
        field!("_lbfsize", lbfsize, c_int),
        field!("_cookie", cookie, *mut c_void),
        field!("_close", close, *mut c_void),
        field!("_read", read, *mut c_void),
        field!("_seek", seek, *mut c_void),
        field!("_write", write, *mut c_void),
        field!("_ext", ext, Sbuf),
        field!("_up", up, *mut u8),
        field!("_ur", ur, c_int),
        field!("_ubuf", ubuf, [u8; 3]),
        field!("_nbuf", nbuf, [u8; 1]),
        field!("_lb", lb, Sbuf),
        field!("_blksize", blksize, c_int),
        field!("_unused_0", unused_0, i64),
    ]
}
