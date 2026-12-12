//! The standard streams, as bionic-shaped data of our own rather than host `FILE*`s.
//!
//! The measurement that decided this (docs/NATIVE_SHIM_SPIKE.md, 3.3): the stream pointer a guest passes is equal
//! to none of the objects a shim exports when those objects are host `FILE*`s, it is not a glibc `FILE`, and a copy
//! relocation freezes whatever the shim's data segment holds at load time, before any constructor can assign it. So
//! the streams are data of ours with the descriptor where bionic keeps it, and the calls are implemented over the
//! descriptor.
//!
//! The visible layout, and what a guest sees when it reads a field we did not model, is the decision written down
//! in docs/NATIVE_SHIM_PLAN.md section 4: the fields bionic's headers expose are modelled, the rest reads as zero,
//! and a change to this layout gets a row and a line in docs/DECISIONS.md.

use crate::forward::host_write;

/// bionic's `FILE` is 152 bytes on a 64-bit target. The fields a guest can see are the ones its headers expose; the
/// rest is ours and reads as zero.
#[repr(C)]
pub struct File {
    /// 0: read pointer
    pub p: *mut u8,
    /// 8: read count
    pub r: i32,
    /// 12: write count
    pub w: i32,
    /// 16: flags
    pub flags: i16,
    /// 18: the descriptor, where bionic puts it
    pub file: i16,
    /// 24: buffer base
    pub bf_base: *mut u8,
    /// 32: buffer size
    pub bf_size: i32,
    /// 36: line buffered size
    pub lbfsize: i32,
    /// 40..152: the rest of bionic's struct, not modelled
    opaque: [u8; 112],
}

const FILE_SIZE: usize = 152;
const _: () = assert!(std::mem::size_of::<File>() == FILE_SIZE);

impl File {
    const fn stream(fd: i16) -> File {
        File {
            p: std::ptr::null_mut(),
            r: 0,
            w: 0,
            flags: 0,
            file: fd,
            bf_base: std::ptr::null_mut(),
            bf_size: 0,
            lbfsize: 0,
            opaque: [0; 112],
        }
    }
}

/// bionic's static stream array: `FILE __sF[3]`, which is what a guest that was compiled against bionic's headers
/// actually reaches, and the reason a guest passed a stream this shim did not recognise. The three named streams
/// point into this array, so there is one object per descriptor and no second one to write through.
#[no_mangle]
pub static mut __sF: [File; 3] = [File::stream(0), File::stream(1), File::stream(2)];

/// The three stream objects, exported as data so a copy relocation resolves to something real.
#[no_mangle]
pub static mut stdin: *mut File = &raw mut __sF as *mut File;
#[no_mangle]
pub static mut stdout: *mut File = unsafe { &raw mut __sF[1] };
#[no_mangle]
pub static mut stderr: *mut File = unsafe { &raw mut __sF[2] };

/// The descriptor a stream stands for, or -1 when this is not one of our objects.
unsafe fn fd_of(stream: *mut File) -> i32 {
    if stream.is_null() {
        return -1;
    }
    let f = &*stream;
    for i in 0..3 {
        let slot: *mut File = unsafe { (&raw mut __sF).cast::<File>().add(i) };
        if std::ptr::eq(stream, slot) {
            return i as i32;
        }
    }
    let _ = &f;
    // Not one of ours: a guest's own object. We cannot know its descriptor, and guessing one would be a plausible
    // wrong value, so this is a trap rather than a fallback.
    let _ = f;
    crate::trap::trap("stream not owned by this shim")
}

#[no_mangle]
pub unsafe extern "C" fn fwrite(
    ptr: *const u8,
    size: usize,
    nmemb: usize,
    stream: *mut File,
) -> usize {
    let fd = fd_of(stream);
    if fd < 0 || size == 0 || nmemb == 0 {
        return 0;
    }
    let total = size.saturating_mul(nmemb);
    let mut done = 0usize;
    while done < total {
        let n = host_write(fd, ptr.add(done), total - done);
        if n <= 0 {
            break;
        }
        done += n as usize;
    }
    done.checked_div(size).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn fputs(s: *const u8, stream: *mut File) -> i32 {
    if s.is_null() {
        return -1;
    }
    let mut len = 0usize;
    while *s.add(len) != 0 {
        len += 1;
    }
    let wrote = fwrite(s, 1, len, stream);
    if wrote == len {
        0
    } else {
        -1
    }
}

#[no_mangle]
pub unsafe extern "C" fn fputc(c: i32, stream: *mut File) -> i32 {
    let byte = (c & 0xff) as u8;
    let wrote = fwrite(&byte, 1, 1, stream);
    if wrote == 1 {
        c & 0xff
    } else {
        -1
    }
}

#[no_mangle]
pub unsafe extern "C" fn fflush(stream: *mut File) -> i32 {
    if stream.is_null() {
        // Flushing everything is legal in C and there is nothing buffered here: every write went straight to the
        // descriptor.
        return 0;
    }
    let _ = fd_of(stream);
    0
}

#[no_mangle]
pub unsafe extern "C" fn feof(_stream: *mut File) -> i32 {
    0
}

#[no_mangle]
pub unsafe extern "C" fn ferror(_stream: *mut File) -> i32 {
    0
}

/// The layout a guest sees, for the row that asserts it.
#[allow(dead_code)]
pub const VISIBLE_FIELDS: [(&str, usize, usize); 4] =
    [("p", 0, 8), ("r", 8, 4), ("flags", 16, 2), ("file", 18, 2)];

/// The size of the object this shim calls a `FILE`, for the row that compares `&__sF[2]` against `stderr`. The row
/// reads the stride from here rather than from a literal so a layout change fails it for the right reason.
#[no_mangle]
pub extern "C" fn shim_file_size() -> usize {
    std::mem::size_of::<File>()
}
