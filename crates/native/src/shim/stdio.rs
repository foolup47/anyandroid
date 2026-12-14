//! Bionic's stdio, answered by the loader: the `__sF` array, the FILE layout, and the calls on top of it
//! (docs/DECISIONS.md entry 92).
//!
//! Entry 90 forwarded this family to the host, which was safe while `FILE` was an opaque handle the host
//! created and consumed. This bundle makes the loader own the layout instead, because the object imports
//! `__sF`: the address of an array of three Bionic FILE objects that it indexes itself. A pointer to the
//! host's `FILE` cannot be at that address, and the host cannot be handed ours, so the host's stdio stops
//! answering these calls and the shim does. The struct is Bionic's (`super::bionic`), the host side is a
//! registry keyed by the FILE's address, and no host `FILE` ever reaches the object.
//!
//! What a call does here is either exact or refused. Nothing in this module returns success and does less
//! than the call means: `setvbuf` and `setbuf` are refused in `super::refuse`, because a caller-supplied
//! buffer is not honoured yet and returning 0 for it would be the lie this table exists to prevent.

use core::ffi::{c_int, c_void};
use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::{Mutex, MutexGuard};

use super::bionic::{self, BionicFile, Sbuf};
use super::{Entry, DATA, FILE};

/// `__SLBF`, line buffered (`libc/stdio/local.h` line 146).
const SLBF: c_int = 0x0001;
/// `__SNBF`, unbuffered (line 147).
const SNBF: c_int = 0x0002;
/// `__SRD`, the last operation was a read (line 150).
const SRD: c_int = 0x0004;
/// `__SWR`, the last operation was a write (line 151).
const SWR: c_int = 0x0008;
/// `__SRW`, opened for reading and writing (line 152).
const SRW: c_int = 0x0010;
/// `__SEOF`, found EOF (line 153).
const SEOF: c_int = 0x0020;
/// `__SERR`, found an error (line 154).
const SERR: c_int = 0x0040;

/// The buffer the shim keeps on the host side, for reads and for writes.
const BUFFER: usize = 4096;

/// EBADF, which is what a second `fclose` and a `fileno` on a closed stream answer with.
const EBADF: c_int = 9;
/// EINVAL.
const EINVAL: c_int = 22;
/// ESPIPE, which is what a seek on a stream that is not a file answers with.
const ESPIPE: c_int = 29;

/// The host side of one `FILE`: everything the Bionic struct has no field for, and everything that is a
/// fact about the host rather than a promise about the layout. Keyed by the FILE's address.
struct HostFile {
    /// The descriptor `fileno` reports, which is the host's own on Linux and the shim's number on Windows.
    fd: c_int,
    sink: Sink,
    readable: bool,
    writable: bool,
    /// The logical position: what `ftell` answers, including bytes still in the write buffer.
    pos: u64,
    /// The buffer: the shim's own memory, or the caller's when `setvbuf` gave one.
    buf: Buffer,
    /// The bytes in the buffer that are still meaningful: pending writes, or unread bytes from `rpos`.
    len: usize,
    /// How many of the buffer's bytes a read has already consumed.
    rpos: usize,
    /// Whether the buffer holds bytes waiting to be written rather than bytes read and not yet consumed.
    /// One buffer serves both directions, as it does in Bionic, and this is what says which.
    writing: bool,
    pushback: Option<u8>,
    line_buffered: bool,
    eof: bool,
    error: bool,
    closed: bool,
}

/// The memory a stream buffers in. `setvbuf` can hand the shim the caller's own buffer, and then the bytes
/// go there and nowhere else: an implementation that accepted the buffer and buffered somewhere else would
/// be answering a call it did not do.
enum Buffer {
    /// The shim's own memory, sized when the stream is opened or when `setvbuf` asked for a size.
    Own(Vec<u8>),
    /// The caller's memory and its size, which `setvbuf` was given.
    Caller(CallerBuffer),
}

/// The caller's buffer, as `setvbuf` handed it over. It is `Send` because the buffer belongs to the stream
/// and is touched only while the registry's lock is held, which is the same rule Bionic's stdio keeps with
/// the lock in its `__sfileext`.
struct CallerBuffer(*mut u8, usize);

// SAFETY: see above: no one touches the caller's memory except under `REGISTRY`'s lock.
unsafe impl Send for CallerBuffer {}

impl Buffer {
    fn cap(&self) -> usize {
        match self {
            Buffer::Own(v) => v.len(),
            Buffer::Caller(CallerBuffer(_, n)) => *n,
        }
    }

    fn as_slice(&self) -> &[u8] {
        match self {
            Buffer::Own(v) => &v[..],
            // SAFETY: the caller gave this pointer and this size to `setvbuf`, and stdio's contract is
            // that the buffer stays valid and untouched by the caller until the stream is closed.
            Buffer::Caller(CallerBuffer(p, n)) => unsafe { core::slice::from_raw_parts(*p, *n) },
        }
    }

    fn as_mut_slice(&mut self) -> &mut [u8] {
        match self {
            Buffer::Own(v) => &mut v[..],
            // SAFETY: as above; this is the buffer the caller asked the stream to use.
            Buffer::Caller(CallerBuffer(p, n)) => unsafe {
                core::slice::from_raw_parts_mut(*p, *n)
            },
        }
    }
}

/// Where the bytes actually go.
enum Sink {
    Stdin,
    Stdout,
    Stderr,
    File(std::fs::File),
    /// A stream that has been closed: it answers no more calls.
    Closed,
}

impl Sink {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Sink::Stdin => std::io::stdin().read(buf),
            Sink::File(file) => file.read(buf),
            _ => Err(std::io::Error::from(std::io::ErrorKind::Unsupported)),
        }
    }

    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Sink::Stdout => {
                let mut out = std::io::stdout();
                out.write_all(buf)?;
                out.flush()?;
                Ok(buf.len())
            }
            Sink::Stderr => {
                let mut err = std::io::stderr();
                err.write_all(buf)?;
                err.flush()?;
                Ok(buf.len())
            }
            Sink::File(file) => file.write(buf),
            _ => Err(std::io::Error::from(std::io::ErrorKind::Unsupported)),
        }
    }

    fn seek(&mut self, from: SeekFrom) -> std::io::Result<u64> {
        match self {
            Sink::File(file) => file.seek(from),
            _ => Err(std::io::Error::from(std::io::ErrorKind::Unsupported)),
        }
    }

    fn close(&mut self) {
        *self = Sink::Closed;
    }
}

/// Every FILE the shim owns, and whether the three standard streams have been filled in yet.
struct Registry {
    seeded: bool,
    files: Vec<(usize, HostFile)>,
}

static REGISTRY: Mutex<Registry> = Mutex::new(Registry {
    seeded: false,
    files: Vec::new(),
});

#[cfg(windows)]
static NEXT_FD: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(3);

fn lock() -> MutexGuard<'static, Registry> {
    REGISTRY.lock().unwrap_or_else(|e| e.into_inner())
}

/// Write bytes to one of the shim's own streams, for an entry that formats into a buffer first. `index` is
/// Bionic's: 0 is stdin, 1 stdout, 2 stderr.
pub fn write_stream(index: usize, bytes: &[u8]) {
    let mut reg = lock();
    reg.ensure();
    // SAFETY: `index` is one of the three streams the array holds.
    let fp = unsafe { bionic::stream(index) };
    if let Some(hf) = reg.find(fp as usize) {
        push_bytes(hf, fp, bytes);
    }
}

/// Write out whatever one of the shim's own streams still holds, and answer whether it all reached the host.
/// `printf` calls this after it writes, because nothing here implements `exit`, and a stream still holding
/// bytes when the process ends would lose them.
pub fn flush_stream(index: usize) -> bool {
    let mut reg = lock();
    reg.ensure();
    // SAFETY: `index` is one of the three streams the array holds.
    let fp = unsafe { bionic::stream(index) };
    match reg.find(fp as usize) {
        Some(hf) => flush(hf, fp) == 0,
        None => true,
    }
}

/// Fill in `__sF` before anything can read it.
///
/// The table is built before the object is loaded, and the object may read `__sF`'s fields in its own
/// start-up code, before it makes a single call into the shim, so the array has to be ready when the name
/// is handed over rather than on the first call. `shim::table()` calls this; every entry here also seeds
/// lazily, so a caller that builds a table by hand still gets a filled array.
/// The `stdout`, `stderr` and `stdin` variables a glibc-built guest imports. Each is a `FILE *` in the guest's data,
/// and what it must hold is the address of this shim's own `__sF` entry for that stream: a guest that reads the
/// variable and writes through it then reaches the shim's stdio, and its bytes land where `__sF[1]` and `__sF[2]` send
/// them - the host's stdout and stderr - rather than nowhere (docs/DECISIONS.md entry 403).
static STDOUT_SLOT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static STDERR_SLOT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static STDIN_SLOT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The address of one of those variables, which is what a relocation against `stderr` is written with.
fn stream_variable(index: usize) -> usize {
    match index {
        0 => core::ptr::addr_of!(STDIN_SLOT) as usize,
        1 => core::ptr::addr_of!(STDOUT_SLOT) as usize,
        _ => core::ptr::addr_of!(STDERR_SLOT) as usize,
    }
}

pub fn init() {
    let mut reg = lock();
    reg.ensure();
    // The three variables point at this shim's `__sF` entries, so a guest that writes through one writes to the
    // stream the shim already sends to the host.
    for (index, slot) in [
        (0usize, &STDIN_SLOT),
        (1usize, &STDOUT_SLOT),
        (2usize, &STDERR_SLOT),
    ] {
        let file = unsafe { super::bionic::stream(index) } as usize;
        slot.store(file, std::sync::atomic::Ordering::Relaxed);
    }
}

impl Registry {
    /// Fill in `__sF[0..3]` the first time any call arrives: the flags Bionic sets at start-up, the
    /// descriptor each stream has, and the host side in the registry.
    fn ensure(&mut self) {
        if self.seeded {
            return;
        }
        self.seeded = true;
        for i in 0..3usize {
            // SAFETY: `i` is below the array's length, and the address is the array's own.
            let fp = unsafe { bionic::stream(i) };
            let (flags, line_buffered) = match i {
                0 => (SRD, false),
                1 => (SWR | SLBF, true),
                _ => (SWR | SNBF, false),
            };
            // SAFETY: the pointer is the array's own element.
            unsafe {
                (*fp).flags = flags;
                (*fp).file = i as c_int;
                (*fp).cookie = fp as *mut c_void;
                (*fp).bf = Sbuf {
                    base: core::ptr::null_mut(),
                    size: 0,
                };
            }
            let sink = match i {
                0 => Sink::Stdin,
                1 => Sink::Stdout,
                _ => Sink::Stderr,
            };
            self.files.push((
                fp as usize,
                HostFile {
                    fd: i as c_int,
                    sink,
                    readable: i == 0,
                    writable: i != 0,
                    pos: 0,
                    buf: Buffer::Own(if i == 2 { Vec::new() } else { vec![0; BUFFER] }),
                    len: 0,
                    rpos: 0,
                    writing: false,
                    pushback: None,
                    line_buffered,
                    eof: false,
                    error: false,
                    closed: false,
                },
            ));
        }
    }

    fn find(&mut self, fp: usize) -> Option<&mut HostFile> {
        self.files
            .iter_mut()
            .find(|(at, _)| *at == fp)
            .map(|(_, hf)| hf)
    }
}

/// Set or clear one of Bionic's flag bits in the struct the object reads.
///
/// # Safety
/// `fp` must be a FILE this shim owns.
unsafe fn flag(fp: *mut BionicFile, bit: c_int, on: bool) {
    let f = unsafe { &mut *fp };
    if on {
        f.flags |= bit;
    } else {
        f.flags &= !bit;
    }
}

/// Mirror the logical position into `_unused_0`, the field Bionic used to call `_offset`.
///
/// # Safety
/// `fp` must be a FILE this shim owns.
unsafe fn mirror_offset(fp: *mut BionicFile, pos: u64) {
    unsafe { (*fp).unused_0 = pos as i64 };
}

/// Set the host's `errno`, which the object reads back through `__errno`.
///
/// # Safety
/// Nothing: it writes the calling thread's own `errno` through the shim's `__errno`.
unsafe fn set_errno(value: c_int) {
    unsafe { *super::own::__errno() = value };
}

/// Write the buffer out, and answer 0 or -1 as `fflush` does.
fn flush(hf: &mut HostFile, fp: *mut BionicFile) -> c_int {
    if !hf.writing {
        hf.len = 0;
        hf.rpos = 0;
        return 0;
    }
    let mut off = 0;
    while off < hf.len {
        let end = hf.len;
        match hf.sink.write(&hf.buf.as_slice()[off..end]) {
            Ok(0) | Err(_) => {
                hf.error = true;
                // SAFETY: the caller passes a FILE this shim owns.
                unsafe { flag(fp, SERR, true) };
                hf.len = 0;
                return -1;
            }
            Ok(n) => off += n,
        }
    }
    hf.len = 0;
    0
}

/// Read into `dst` through the buffer, answering the bytes read. An unbuffered stream reads straight into
/// the caller's memory, which is what `setvbuf(_, _, _IONBF, _)` asks for.
fn read_into(hf: &mut HostFile, fp: *mut BionicFile, dst: &mut [u8]) -> usize {
    if hf.writing {
        flush(hf, fp);
        hf.writing = false;
        hf.len = 0;
        hf.rpos = 0;
    }
    let mut done = 0usize;
    while done < dst.len() {
        if hf.rpos < hf.len {
            let avail = hf.len - hf.rpos;
            let take = avail.min(dst.len() - done);
            dst[done..done + take].copy_from_slice(&hf.buf.as_slice()[hf.rpos..hf.rpos + take]);
            hf.rpos += take;
            done += take;
            continue;
        }
        let cap = hf.buf.cap();
        if cap == 0 {
            match hf.sink.read(&mut dst[done..]) {
                Ok(0) => {
                    hf.eof = true;
                    // SAFETY: the caller passes a FILE this shim owns.
                    unsafe { flag(fp, SEOF, true) };
                    break;
                }
                Ok(n) => {
                    done += n;
                    continue;
                }
                Err(_) => {
                    hf.error = true;
                    unsafe { flag(fp, SERR, true) };
                    break;
                }
            }
        }
        match hf.sink.read(&mut hf.buf.as_mut_slice()[..cap]) {
            Ok(0) => {
                hf.eof = true;
                // SAFETY: the caller passes a FILE this shim owns.
                unsafe { flag(fp, SEOF, true) };
                break;
            }
            Ok(n) => {
                hf.len = n;
                hf.rpos = 0;
            }
            Err(_) => {
                hf.error = true;
                unsafe { flag(fp, SERR, true) };
                break;
            }
        }
    }
    done
}

/// One byte from the stream, or -1 with EOF set.
fn take_byte(hf: &mut HostFile, fp: *mut BionicFile) -> c_int {
    if let Some(b) = hf.pushback.take() {
        return b as c_int;
    }
    let mut one = [0u8; 1];
    if read_into(hf, fp, &mut one) == 1 {
        hf.pos += 1;
        one[0] as c_int
    } else {
        -1
    }
}

/// Append to the buffer, flushing when it is full and after a newline on a line-buffered stream.
fn push_bytes(hf: &mut HostFile, fp: *mut BionicFile, bytes: &[u8]) -> usize {
    if !hf.writing {
        // Switching from reading to writing discards what the read buffer still held, which is what
        // Bionic does too: the stream's position is the host's, and the unread bytes are gone.
        hf.writing = true;
        hf.len = 0;
        hf.rpos = 0;
    }
    let cap = hf.buf.cap();
    if cap == 0 {
        let mut off = 0;
        while off < bytes.len() {
            match hf.sink.write(&bytes[off..]) {
                Ok(0) | Err(_) => {
                    hf.error = true;
                    // SAFETY: the caller passes a FILE this shim owns.
                    unsafe { flag(fp, SERR, true) };
                    break;
                }
                Ok(n) => {
                    off += n;
                    hf.pos += n as u64;
                }
            }
        }
        // SAFETY: the caller passes a FILE this shim owns.
        unsafe { mirror_offset(fp, hf.pos) };
        return off;
    }
    let mut off = 0;
    while off < bytes.len() {
        let room = cap - hf.len;
        let take = room.min(bytes.len() - off);
        hf.buf.as_mut_slice()[hf.len..hf.len + take].copy_from_slice(&bytes[off..off + take]);
        hf.len += take;
        off += take;
        hf.pos += take as u64;
        if hf.len == cap {
            flush(hf, fp);
        }
    }
    if hf.line_buffered && bytes.contains(&b'\n') {
        flush(hf, fp);
    }
    // SAFETY: the caller passes a FILE this shim owns.
    unsafe { mirror_offset(fp, hf.pos) };
    off
}

/// `FILE *fopen(const char*, const char*)`: the shim's own FILE, never the host's.
///
/// # Safety
/// The two pointers must be NUL-terminated strings, as the call's signature says.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn fopen(path: *const i8, mode: *const i8) -> *mut c_void {
    if path.is_null() || mode.is_null() {
        unsafe { set_errno(EINVAL) };
        return core::ptr::null_mut();
    }
    let path = unsafe { std::ffi::CStr::from_ptr(path) }
        .to_string_lossy()
        .into_owned();
    let mode = unsafe { std::ffi::CStr::from_ptr(mode) }
        .to_string_lossy()
        .into_owned();
    let Some((readable, writable, append, truncate)) = parse_mode(&mode) else {
        unsafe { set_errno(EINVAL) };
        return core::ptr::null_mut();
    };
    let mut options = std::fs::OpenOptions::new();
    options.read(readable);
    if writable || append {
        options.write(true);
    }
    if truncate {
        options.truncate(true);
    }
    if append {
        options.append(true);
    } else if truncate {
        options.create(true);
    }
    let file = match options.open(&path) {
        Ok(f) => f,
        Err(e) => {
            unsafe { set_errno(e.raw_os_error().unwrap_or(5)) };
            return core::ptr::null_mut();
        }
    };
    let mut file = file;
    let pos = if append {
        file.seek(SeekFrom::End(0)).unwrap_or(0)
    } else {
        0
    };
    #[cfg(unix)]
    let fd = {
        use std::os::fd::AsRawFd;
        file.as_raw_fd()
    };
    #[cfg(windows)]
    let fd = NEXT_FD.fetch_add(1, std::sync::atomic::Ordering::Relaxed);

    let mut flags = 0;
    if readable && writable {
        flags |= SRW;
    } else if readable {
        flags |= SRD;
    } else {
        flags |= SWR;
    }

    let boxed = Box::new(bionic::ZERO);
    let fp = Box::into_raw(boxed);
    // SAFETY: the box was just created, so the pointer is valid and this is its only owner.
    unsafe {
        (*fp).flags = flags;
        (*fp).file = fd;
        (*fp).cookie = fp as *mut c_void;
        (*fp).bf = Sbuf {
            base: core::ptr::null_mut(),
            size: 0,
        };
    }
    let mut reg = lock();
    reg.ensure();
    reg.files.push((
        fp as usize,
        HostFile {
            fd,
            sink: Sink::File(file),
            readable,
            writable,
            pos,
            buf: Buffer::Own(vec![0; BUFFER]),
            len: 0,
            rpos: 0,
            writing: false,
            pushback: None,
            line_buffered: false,
            eof: false,
            error: false,
            closed: false,
        },
    ));
    fp as *mut c_void
}

/// The six modes C defines, and what each one opens with: (read, write, append, truncate).
fn parse_mode(mode: &str) -> Option<(bool, bool, bool, bool)> {
    let mut chars = mode.chars().filter(|c| !matches!(c, 'b' | 't' | 'e'));
    let base = chars.next()?;
    let plus = chars.next() == Some('+');
    if chars.next().is_some() {
        return None;
    }
    Some(match (base, plus) {
        ('r', false) => (true, false, false, false),
        ('r', true) => (true, true, false, false),
        ('w', false) => (false, true, false, true),
        ('w', true) => (true, true, false, true),
        ('a', false) => (false, true, true, false),
        ('a', true) => (true, true, true, false),
        _ => return None,
    })
}

/// `int setvbuf(FILE*, char*, int, size_t)`: 0, with the stream buffering in the memory it was given.
///
/// The caller's buffer is used as the buffer, not copied and not ignored: `_IOFBF` and `_IOLBF` with a
/// non-null `buf` put the stream's bytes in the caller's memory, `_IONBF` drops the buffer entirely, and a
/// null `buf` asks for the shim's own memory of that size, which is what Bionic allocates too.
///
/// # Safety
/// A non-null `buf` must point at `size` writable bytes that stay valid until the stream is closed.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn setvbuf(
    fp: *mut c_void,
    buf: *mut i8,
    mode: c_int,
    size: usize,
) -> c_int {
    let mut reg = lock();
    reg.ensure();
    let Some(hf) = reg.find(fp as usize) else {
        unsafe { set_errno(EBADF) };
        return -1;
    };
    if hf.closed {
        unsafe { set_errno(EBADF) };
        return -1;
    }
    if flush(hf, fp as *mut BionicFile) != 0 {
        return -1;
    }
    match mode {
        // _IONBF
        2 => {
            hf.buf = Buffer::Own(Vec::new());
            hf.line_buffered = false;
        }
        // _IOFBF and _IOLBF
        0 | 1 => {
            hf.line_buffered = mode == 1;
            hf.buf = if buf.is_null() {
                Buffer::Own(vec![0; size.max(1)])
            } else {
                Buffer::Caller(CallerBuffer(buf as *mut u8, size))
            };
        }
        _ => {
            unsafe { set_errno(EINVAL) };
            return -1;
        }
    }
    hf.len = 0;
    hf.rpos = 0;
    hf.writing = false;
    // SAFETY: the caller passes a FILE this shim owns.
    unsafe {
        flag(fp as *mut BionicFile, SLBF, hf.line_buffered);
        flag(fp as *mut BionicFile, SNBF, mode == 2);
    }
    0
}

/// `void setbuf(FILE*, char*)`: the whole-buffer form of `setvbuf`, which is how the header defines it.
///
/// # Safety
/// A non-null `buf` must point at `BUFFER` writable bytes that stay valid until the stream is closed.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn setbuf(fp: *mut c_void, buf: *mut i8) {
    if buf.is_null() {
        unsafe { setvbuf(fp, core::ptr::null_mut(), 2, 0) };
    } else {
        unsafe { setvbuf(fp, buf, 0, BUFFER) };
    }
}

/// `int fclose(FILE*)`: flush, close, and answer -1 with EBADF the second time.
///
/// # Safety
/// `fp` must be a FILE this shim returned, or null.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn fclose(fp: *mut c_void) -> c_int {
    let mut reg = lock();
    reg.ensure();
    let Some(hf) = reg.find(fp as usize) else {
        unsafe { set_errno(EBADF) };
        return -1;
    };
    if hf.closed {
        unsafe { set_errno(EBADF) };
        return -1;
    }
    let rc = flush(hf, fp as *mut BionicFile);
    hf.closed = true;
    hf.sink.close();
    rc
}

/// `size_t fread(void*, size_t, size_t, FILE*)`: items read, with EOF set at the end.
///
/// # Safety
/// The destination must have room for `size * n` bytes, as the call's signature says.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn fread(
    ptr: *mut c_void,
    size: usize,
    n: usize,
    fp: *mut c_void,
) -> usize {
    if size == 0 || n == 0 || ptr.is_null() {
        return 0;
    }
    let mut reg = lock();
    reg.ensure();
    let Some(hf) = reg.find(fp as usize) else {
        return 0;
    };
    if hf.closed || !hf.readable {
        hf.error = true;
        unsafe { flag(fp as *mut BionicFile, SERR, true) };
        return 0;
    }
    let total = size.saturating_mul(n);
    // SAFETY: the caller promises room for `total` bytes at `ptr`.
    let dst = unsafe { core::slice::from_raw_parts_mut(ptr as *mut u8, total) };
    let done = read_into(hf, fp as *mut BionicFile, dst);
    hf.pos += done as u64;
    unsafe { mirror_offset(fp as *mut BionicFile, hf.pos) };
    done / size
}

/// `size_t fwrite(const void*, size_t, size_t, FILE*)`: items written.
///
/// # Safety
/// The source must hold `size * n` readable bytes, as the call's signature says.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn fwrite(
    ptr: *const c_void,
    size: usize,
    n: usize,
    fp: *mut c_void,
) -> usize {
    if size == 0 || n == 0 || ptr.is_null() {
        return 0;
    }
    let mut reg = lock();
    reg.ensure();
    let Some(hf) = reg.find(fp as usize) else {
        return 0;
    };
    if hf.closed || !hf.writable {
        hf.error = true;
        unsafe { flag(fp as *mut BionicFile, SERR, true) };
        return 0;
    }
    let total = size.saturating_mul(n);
    // SAFETY: the caller promises `total` readable bytes at `ptr`.
    let bytes = unsafe { core::slice::from_raw_parts(ptr as *const u8, total) };
    let written = push_bytes(hf, fp as *mut BionicFile, bytes);
    written / size
}

/// `int fflush(FILE*)`: 0, or -1 if the write failed. A null pointer flushes every stream.
///
/// # Safety
/// `fp` must be a FILE this shim returned, or null.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn fflush(fp: *mut c_void) -> c_int {
    let mut reg = lock();
    reg.ensure();
    if fp.is_null() {
        let mut rc = 0;
        for (at, hf) in reg.files.iter_mut() {
            if !hf.closed {
                rc |= flush(hf, *at as *mut BionicFile);
            }
        }
        return rc;
    }
    let Some(hf) = reg.find(fp as usize) else {
        unsafe { set_errno(EBADF) };
        return -1;
    };
    if hf.closed {
        unsafe { set_errno(EBADF) };
        return -1;
    }
    flush(hf, fp as *mut BionicFile)
}

/// `int feof(FILE*)`: non-zero when the stream's EOF flag is set.
///
/// # Safety
/// `fp` must be a FILE this shim returned, or null.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn feof(fp: *mut c_void) -> c_int {
    let mut reg = lock();
    reg.ensure();
    match reg.find(fp as usize) {
        Some(hf) if hf.eof => 1,
        _ => 0,
    }
}

/// `int ferror(FILE*)`: non-zero when the stream's error flag is set.
///
/// # Safety
/// `fp` must be a FILE this shim returned, or null.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn ferror(fp: *mut c_void) -> c_int {
    let mut reg = lock();
    reg.ensure();
    match reg.find(fp as usize) {
        Some(hf) if hf.error => 1,
        _ => 0,
    }
}

/// `void clearerr(FILE*)`: both flags cleared.
///
/// # Safety
/// `fp` must be a FILE this shim returned, or null.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn clearerr(fp: *mut c_void) {
    let mut reg = lock();
    reg.ensure();
    if let Some(hf) = reg.find(fp as usize) {
        hf.eof = false;
        hf.error = false;
        // SAFETY: the caller passes a FILE this shim owns.
        unsafe {
            flag(fp as *mut BionicFile, SEOF, false);
            flag(fp as *mut BionicFile, SERR, false);
        }
    }
}

/// `int fgetc(FILE*)`: one byte, or -1 with EOF set.
///
/// # Safety
/// `fp` must be a FILE this shim returned, or null.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn fgetc(fp: *mut c_void) -> c_int {
    let mut reg = lock();
    reg.ensure();
    let Some(hf) = reg.find(fp as usize) else {
        return -1;
    };
    if hf.closed || !hf.readable {
        hf.error = true;
        unsafe { flag(fp as *mut BionicFile, SERR, true) };
        return -1;
    }
    let b = take_byte(hf, fp as *mut BionicFile);
    unsafe { mirror_offset(fp as *mut BionicFile, hf.pos) };
    b
}

/// `int ungetc(int, FILE*)`: push one byte back.
///
/// # Safety
/// `fp` must be a FILE this shim returned, or null.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn ungetc(c: c_int, fp: *mut c_void) -> c_int {
    if c == -1 {
        return -1;
    }
    let mut reg = lock();
    reg.ensure();
    let Some(hf) = reg.find(fp as usize) else {
        return -1;
    };
    if hf.closed || !hf.readable || hf.pushback.is_some() {
        return -1;
    }
    hf.pushback = Some(c as u8);
    hf.eof = false;
    unsafe { flag(fp as *mut BionicFile, SEOF, false) };
    c & 0xff
}

/// `int fputc(int, FILE*)`: the byte written, or -1.
///
/// # Safety
/// `fp` must be a FILE this shim returned, or null.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn fputc(c: c_int, fp: *mut c_void) -> c_int {
    let byte = [c as u8];
    let mut reg = lock();
    reg.ensure();
    let Some(hf) = reg.find(fp as usize) else {
        return -1;
    };
    if hf.closed || !hf.writable {
        hf.error = true;
        unsafe { flag(fp as *mut BionicFile, SERR, true) };
        return -1;
    }
    if push_bytes(hf, fp as *mut BionicFile, &byte) == 1 {
        c & 0xff
    } else {
        -1
    }
}

/// `int fputs(const char*, FILE*)`: 0, or -1.
///
/// # Safety
/// `s` must be a NUL-terminated string, as the call's signature says.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn fputs(s: *const i8, fp: *mut c_void) -> c_int {
    if s.is_null() {
        return -1;
    }
    let text = unsafe { std::ffi::CStr::from_ptr(s) }.to_bytes();
    let mut reg = lock();
    reg.ensure();
    let Some(hf) = reg.find(fp as usize) else {
        return -1;
    };
    if hf.closed || !hf.writable {
        hf.error = true;
        unsafe { flag(fp as *mut BionicFile, SERR, true) };
        return -1;
    }
    if push_bytes(hf, fp as *mut BionicFile, text) == text.len() {
        0
    } else {
        -1
    }
}

/// `int puts(const char*)`: the string and its newline on `stdout`.
///
/// # Safety
/// `s` must be a NUL-terminated string, as the call's signature says.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn puts(s: *const i8) -> c_int {
    let mut reg = lock();
    reg.ensure();
    drop(reg);
    // SAFETY: index 1 is stdout, which is inside the array `bionic` owns.
    let fp = unsafe { bionic::stream(1) } as *mut c_void;
    if unsafe { fputs(s, fp) } < 0 {
        return -1;
    }
    if unsafe { fputc(b'\n' as c_int, fp) } < 0 {
        return -1;
    }
    0
}

/// `char *fgets(char*, int, FILE*)`: the line read, or null at EOF with nothing read.
///
/// # Safety
/// `s` must have room for `n` bytes, as the call's signature says.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn fgets(s: *mut i8, n: c_int, fp: *mut c_void) -> *mut i8 {
    if s.is_null() || n <= 0 {
        return core::ptr::null_mut();
    }
    let mut reg = lock();
    reg.ensure();
    let Some(hf) = reg.find(fp as usize) else {
        return core::ptr::null_mut();
    };
    if hf.closed || !hf.readable {
        hf.error = true;
        unsafe { flag(fp as *mut BionicFile, SERR, true) };
        return core::ptr::null_mut();
    }
    let mut written = 0usize;
    let limit = (n as usize) - 1;
    while written < limit {
        let b = take_byte(hf, fp as *mut BionicFile);
        if b < 0 {
            break;
        }
        // SAFETY: the caller promises room for `n` bytes at `s`, and `written` is below `n - 1`.
        unsafe { *s.add(written) = b as i8 };
        written += 1;
        if b == b'\n' as c_int {
            break;
        }
    }
    unsafe { mirror_offset(fp as *mut BionicFile, hf.pos) };
    if written == 0 {
        return core::ptr::null_mut();
    }
    // SAFETY: `written` is below `n`, so the terminator is inside the caller's buffer.
    unsafe { *s.add(written) = 0 };
    s
}

/// `int fseek(FILE*, long, int)`: 0, and EOF cleared. Answers -1 on a stream that is not a file.
///
/// # Safety
/// `fp` must be a FILE this shim returned, or null.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn fseek(fp: *mut c_void, off: i64, whence: c_int) -> c_int {
    let mut reg = lock();
    reg.ensure();
    let Some(hf) = reg.find(fp as usize) else {
        unsafe { set_errno(EBADF) };
        return -1;
    };
    if hf.closed {
        unsafe { set_errno(EBADF) };
        return -1;
    }
    if flush(hf, fp as *mut BionicFile) != 0 {
        return -1;
    }
    let from = match whence {
        0 => {
            if off < 0 {
                unsafe { set_errno(EINVAL) };
                return -1;
            }
            SeekFrom::Start(off as u64)
        }
        1 => {
            let target = (hf.pos as i64).saturating_add(off);
            if target < 0 {
                unsafe { set_errno(EINVAL) };
                return -1;
            }
            SeekFrom::Start(target as u64)
        }
        2 => SeekFrom::End(off),
        _ => {
            unsafe { set_errno(EINVAL) };
            return -1;
        }
    };
    match hf.sink.seek(from) {
        Ok(pos) => {
            hf.pos = pos;
            hf.rpos = 0;
            hf.len = 0;
            hf.writing = false;
            hf.pushback = None;
            hf.eof = false;
            // SAFETY: the caller passes a FILE this shim owns.
            unsafe {
                flag(fp as *mut BionicFile, SEOF, false);
                mirror_offset(fp as *mut BionicFile, hf.pos);
            }
            0
        }
        Err(_) => {
            unsafe { set_errno(ESPIPE) };
            -1
        }
    }
}

/// `long ftell(FILE*)`: the logical position, including bytes still buffered for writing.
///
/// # Safety
/// `fp` must be a FILE this shim returned, or null.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn ftell(fp: *mut c_void) -> i64 {
    let mut reg = lock();
    reg.ensure();
    match reg.find(fp as usize) {
        Some(hf) if !hf.closed => hf.pos as i64,
        _ => {
            unsafe { set_errno(EBADF) };
            -1
        }
    }
}

/// `void rewind(FILE*)`: back to the start, with both flags cleared.
///
/// # Safety
/// `fp` must be a FILE this shim returned, or null.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn rewind(fp: *mut c_void) {
    unsafe {
        fseek(fp, 0, 0);
        clearerr(fp);
    }
}

/// `int fileno(FILE*)`: the descriptor, or -1 with EBADF on a closed stream.
///
/// # Safety
/// `fp` must be a FILE this shim returned, or null.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn fileno(fp: *mut c_void) -> c_int {
    let mut reg = lock();
    reg.ensure();
    match reg.find(fp as usize) {
        Some(hf) if !hf.closed => hf.fd,
        _ => {
            unsafe { set_errno(EBADF) };
            -1
        }
    }
}

/// `int remove(const char*)`: the file removed, or -1.
///
/// # Safety
/// `path` must be a NUL-terminated string, as the call's signature says.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn remove(path: *const i8) -> c_int {
    if path.is_null() {
        return -1;
    }
    let path = unsafe { std::ffi::CStr::from_ptr(path) }
        .to_string_lossy()
        .into_owned();
    match std::fs::remove_file(&path) {
        Ok(()) => 0,
        Err(e) => {
            unsafe { set_errno(e.raw_os_error().unwrap_or(5)) };
            -1
        }
    }
}

/// `int rename(const char*, const char*)`: 0, or -1.
///
/// # Safety
/// Both pointers must be NUL-terminated strings, as the call's signature says.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn rename(from: *const i8, to: *const i8) -> c_int {
    if from.is_null() || to.is_null() {
        return -1;
    }
    let from = unsafe { std::ffi::CStr::from_ptr(from) }
        .to_string_lossy()
        .into_owned();
    let to = unsafe { std::ffi::CStr::from_ptr(to) }
        .to_string_lossy()
        .into_owned();
    match std::fs::rename(&from, &to) {
        Ok(()) => 0,
        Err(e) => {
            unsafe { set_errno(e.raw_os_error().unwrap_or(5)) };
            -1
        }
    }
}

/// The names in this module: the array Bionic exports, and the calls that work on it.
pub fn entries() -> Vec<Entry> {
    let f = |name: &'static str, addr: usize, shape: super::Shape| Entry { name, addr, shape };
    vec![
        f("__sF", bionic::sf_address(), DATA),
        f("stdin", stream_variable(0), DATA),
        f("stdout", stream_variable(1), DATA),
        f("stderr", stream_variable(2), DATA),
        f("fopen", fopen as *const () as usize, FILE),
        f("fclose", fclose as *const () as usize, FILE),
        f("fread", fread as *const () as usize, FILE),
        f("fwrite", fwrite as *const () as usize, FILE),
        f("fflush", fflush as *const () as usize, FILE),
        f("feof", feof as *const () as usize, FILE),
        f("ferror", ferror as *const () as usize, FILE),
        f("clearerr", clearerr as *const () as usize, FILE),
        f("fgetc", fgetc as *const () as usize, FILE),
        f("ungetc", ungetc as *const () as usize, FILE),
        f("fputc", fputc as *const () as usize, FILE),
        f("fputs", fputs as *const () as usize, FILE),
        f("fgets", fgets as *const () as usize, FILE),
        f("puts", puts as *const () as usize, FILE),
        f("fseek", fseek as *const () as usize, FILE),
        f("ftell", ftell as *const () as usize, FILE),
        f("rewind", rewind as *const () as usize, FILE),
        f("fileno", fileno as *const () as usize, FILE),
        f("setvbuf", setvbuf as *const () as usize, FILE),
        f("setbuf", setbuf as *const () as usize, FILE),
        f("remove", remove as *const () as usize, super::STRINGS),
        f("rename", rename as *const () as usize, super::STRINGS),
    ]
}
