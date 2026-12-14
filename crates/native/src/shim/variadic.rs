//! The variadic entries, with the object's argument list rebuilt and handed to the host (entry 97).
//!
//! The object calls `snprintf(buf, n, fmt, ...)` under the System V AMD64 convention: integer arguments in
//! `rdi`, `rsi`, `rdx`, `rcx`, `r8`, `r9`, floating-point arguments in `xmm0`..`xmm7`, the rest on the stack
//! above the return address (System V Application Binary Interface, AMD64 Architecture Processor Supplement,
//! section 3.2.3, "Parameter Passing"). A `va_list` there is `struct { unsigned gp_offset; unsigned
//! fp_offset; void *overflow_arg_area; void *reg_save_area; }` (section 3.5.7), and the register save area
//! it points at is six eight-byte general registers followed by eight sixteen-byte vector registers, 176
//! bytes.
//!
//! Each variadic entry is an assembly stub: it saves those fourteen registers into a save area on its own
//! frame, builds the `va_list`, and calls the Rust forward. The save area is 176 bytes at `rbp-224`, the
//! `va_list` is 24 bytes at `rbp-48`, the general registers sit at offsets 0..47 and the vector registers at
//! 48..175, and `gp_offset` starts at eight times the entry's named integer arguments.
//!
//! On this host the object's `va_list` and the host's are the same structure, so the forward is the host's
//! own `vsnprintf`. On Windows they are not: the Microsoft x64 convention has no register save area, and its
//! `va_list` is a pointer into an eight-byte-slot array, so building one from this save area means knowing
//! every argument's type first. That conversion is not in this stage and the forward says so.

// Every function here is an ABI entry point or the forward behind one: the object calls it with the
// arguments its own convention lays out, on memory the object owns, so the contract is the convention's and
// it is written once here rather than repeated on each entry.

use super::{Entry, VARIADIC};

/// The `va_list` the object's convention describes.
#[repr(C)]
pub struct VaListTag {
    pub gp_offset: u32,
    pub fp_offset: u32,
    pub overflow_arg_area: *mut u8,
    pub reg_save_area: *mut u8,
}

/// The save area's size: six general registers and eight vector registers.
pub const SAVE_AREA: usize = 6 * 8 + 8 * 16;
/// The general registers a stub records.
pub const GENERAL_REGISTERS: usize = 6;
/// The vector registers a stub records.
pub const VECTOR_REGISTERS: usize = 8;
/// Where the vector registers start, which is the `va_list`'s first `fp_offset`.
pub const FP_START: u32 = (GENERAL_REGISTERS * 8) as u32;
/// Where the `va_list` itself sits in the stub's frame.
pub const VA_LIST_AT: usize = 48;

/// The buffer the `printf` forward starts with. It grows until the formatter says the text fits, so no line
/// is cut and the returned length is the length that reached the stream.
pub const FORMAT_BUFFER_START: usize = 512;

/// The buffer `__android_log_print` formats into, which is the device's own: liblog's `LOG_BUF_SIZE` is 1024
/// (`liblog/logger_write.cpp`, android-14.0.0_r1), and a device cuts a longer line there.
pub const LOG_BUF_SIZE: usize = 1024;

/// The stub's instruction sequence: the object's convention, and the same instructions on either object
/// format.
macro_rules! stub_body {
    ($sym:literal, $gp:literal, $forward:literal, $keep:literal) => {
        concat!(
            $sym,
            ":\n",
            "  push %rbp\n",
            "  mov %rsp, %rbp\n",
            "  sub $224, %rsp\n",
            "  mov %rdi, -224(%rbp)\n",
            "  mov %rsi, -216(%rbp)\n",
            "  mov %rdx, -208(%rbp)\n",
            "  mov %rcx, -200(%rbp)\n",
            "  mov %r8,  -192(%rbp)\n",
            "  mov %r9,  -184(%rbp)\n",
            "  movaps %xmm0, -176(%rbp)\n",
            "  movaps %xmm1, -160(%rbp)\n",
            "  movaps %xmm2, -144(%rbp)\n",
            "  movaps %xmm3, -128(%rbp)\n",
            "  movaps %xmm4, -112(%rbp)\n",
            "  movaps %xmm5,  -96(%rbp)\n",
            "  movaps %xmm6,  -80(%rbp)\n",
            "  movaps %xmm7,  -64(%rbp)\n",
            "  movl $",
            $gp,
            ", -48(%rbp)\n",
            "  movl $48, -44(%rbp)\n",
            "  lea 16(%rbp), %rax\n",
            "  mov %rax, -40(%rbp)\n",
            "  lea -224(%rbp), %rax\n",
            "  mov %rax, -32(%rbp)\n",
            $keep,
            "  lea -48(%rbp), %rcx\n",
            "  call ",
            $forward,
            "\n",
            "  leave\n",
            "  ret\n",
        )
    };
}

/// `.type` and `.size` are ELF assembler directives. The msvc target assembles into COFF, whose assembler
/// rejects both ("expected absolute expression" for `.type`, "unknown directive" for `.size`), so they are
/// emitted only where the object format is ELF; the instructions between them are the same on either format
/// (docs/DECISIONS.md entry 100).
#[cfg(not(target_os = "windows"))]
macro_rules! stub {
    ($sym:literal, $gp:literal, $forward:literal) => {
        stub!($sym, $gp, $forward, "");
    };
    ($sym:literal, $gp:literal, $forward:literal, $keep:literal) => {
        core::arch::global_asm!(
            concat!(
                ".globl ",
                $sym,
                "\n",
                ".type ",
                $sym,
                ", @function\n",
                stub_body!($sym, $gp, $forward, $keep),
                ".size ",
                $sym,
                ", .-",
                $sym,
                "\n",
            ),
            options(att_syntax)
        );
    };
}

/// The same stub on an object format that has no `.type` or `.size`: the symbol is still global, so the
/// object's call reaches it.
#[cfg(target_os = "windows")]
macro_rules! stub {
    ($sym:literal, $gp:literal, $forward:literal) => {
        stub!($sym, $gp, $forward, "");
    };
    ($sym:literal, $gp:literal, $forward:literal, $keep:literal) => {
        core::arch::global_asm!(
            concat!(
                ".globl ",
                $sym,
                "\n",
                stub_body!($sym, $gp, $forward, $keep),
            ),
            options(att_syntax)
        );
    };
}

stub!("__shim_variadic_snprintf", "24", "__shim_forward_snprintf");
stub!("__shim_variadic_printf", "8", "__shim_forward_printf");
stub!(
    "__shim_variadic_android_log_print",
    "24",
    "__shim_forward_android_log_print"
);
// `int __sprintf_chk(char *s, int flag, size_t slen, const char *fmt, ...)`: four named arguments, so the format
// arrives in `rcx`, which is the register the va_list is built in. The stub moves it to `r8` before it takes `rcx`
// for the list, and the forward reads its arguments in that order (docs/DECISIONS.md entry 406).
stub!(
    "__shim_variadic_sprintf_chk",
    "32",
    "__shim_forward_sprintf_chk",
    "  mov %rcx, %r8\n"
);

extern "sysv64" {
    fn __shim_variadic_sprintf_chk();
    fn __shim_variadic_snprintf();
    fn __shim_variadic_printf();
    fn __shim_variadic_android_log_print();
}

/// `int snprintf(char *, size_t, const char *, ...)`: the three named arguments, then the object's list.
///
/// # Safety
///
/// `buf` must point at `n` writable bytes and `fmt` must be NUL-terminated; `ap` must be a `va_list` for that format
/// built by the object's own convention, which is what this walks.
#[no_mangle]
pub unsafe extern "sysv64" fn __shim_forward_snprintf(
    buf: *mut u8,
    n: usize,
    fmt: *const u8,
    ap: *mut VaListTag,
) -> i32 {
    forward_vsnprintf(buf, n, fmt, ap)
}

/// `int __sprintf_chk(char *, int, size_t, const char *, ...)`: the fortify form of `sprintf`, with the destination's
/// size and the fortify flag ahead of the format. The flag says what the caller's compiler knew about the buffer and
/// is not read here; the size is, because it is what bounds the write. The forward takes the list in `rcx` and the
/// format in `r8` in that order, which is the order the stub leaves them in.
///
/// # Safety
///
/// `buf` must point at `slen` writable bytes and `fmt` must be NUL-terminated; `ap` must be a `va_list` for that
/// format built by the object's own convention, which is what this walks.
#[no_mangle]
pub unsafe extern "sysv64" fn __shim_forward_sprintf_chk(
    buf: *mut u8,
    _flag: i32,
    slen: usize,
    ap: *mut VaListTag,
    fmt: *const u8,
) -> i32 {
    forward_vsnprintf(buf, slen, fmt, ap)
}

/// `int printf(const char *, ...)`: one named argument.
///
/// # Safety
///
/// `buf` must point at `n` writable bytes and `fmt` must be NUL-terminated; `ap` must be a `va_list` for that format
/// built by the object's own convention, which is what this walks.
#[no_mangle]
pub unsafe extern "sysv64" fn __shim_forward_printf(
    fmt: *const u8,
    _unused1: usize,
    _unused2: usize,
    ap: *mut VaListTag,
) -> i32 {
    let (n, bytes) = match format_growing(fmt, ap) {
        Ok(v) => v,
        Err(e) => return e,
    };
    super::stdio::write_stream(1, &bytes);
    // A device holds these bytes in the stream until the buffer fills or `fflush` runs, and flushes them at
    // `exit`; nothing here implements `exit`, so the forward writes them out itself rather than leaving a
    // tail to be lost.
    super::stdio::flush_stream(1);
    n
}

/// `int __android_log_print(int prio, const char *tag, const char *fmt, ...)`: the line is formatted the
/// same way and written where this project's log already goes.
///
/// # Safety
///
/// `buf` must point at `n` writable bytes and `fmt` must be NUL-terminated; `ap` must be a `va_list` for that format
/// built by the object's own convention, which is what this walks.
#[no_mangle]
pub unsafe extern "sysv64" fn __shim_forward_android_log_print(
    prio: i32,
    tag: *const u8,
    fmt: *const u8,
    ap: *mut VaListTag,
) -> i32 {
    let mut buf = vec![0u8; LOG_BUF_SIZE];
    let n = forward_vsnprintf(buf.as_mut_ptr(), buf.len(), fmt, ap);
    let len = if n < 0 {
        0
    } else {
        (n as usize).min(LOG_BUF_SIZE - 1)
    };
    let tag = if tag.is_null() {
        String::new()
    } else {
        let mut bytes = Vec::new();
        let mut p = tag;
        while *p != 0 && bytes.len() < 64 {
            bytes.push(*p);
            p = p.add(1);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let letter = match prio {
        2 => 'V',
        3 => 'D',
        4 => 'I',
        5 => 'W',
        6 => 'E',
        7 => 'F',
        _ => 'I',
    };
    let text = String::from_utf8_lossy(&buf[..len]);
    let line = format!(
        "{letter}({:>5}): {tag}: {}",
        prio,
        text.trim_end_matches('\n')
    );
    super::stdio::write_stream(2, format!("{line}\n").as_bytes());
    // liblog's `__android_log_print` returns 1, not the length it formatted: a device reports that it wrote
    // the line, and this returns what a device returns.
    1
}

/// Format through the host, growing the buffer until the formatter reports the text fits. The descriptor is
/// copied for each attempt, because walking the list advances it.
///
/// A null `ap` is only valid for a format with no conversion, which never reads the list; the row uses that
/// to measure the growth on its own.
///
/// # Safety
///
/// `fmt` must be a NUL-terminated format string, and `ap` must describe a `va_list` built for that format by the
/// caller's own convention: this walks it as the object's convention describes, so a list built for a different
/// target's layout is read wrongly. A null `ap` is valid only for a format with no conversion.
#[cfg(unix)]
pub unsafe fn format_growing(fmt: *const u8, ap: *mut VaListTag) -> Result<(i32, Vec<u8>), i32> {
    let saved = if ap.is_null() {
        VaListTag {
            gp_offset: 0,
            fp_offset: FP_START,
            overflow_arg_area: core::ptr::null_mut(),
            reg_save_area: core::ptr::null_mut(),
        }
    } else {
        VaListTag {
            gp_offset: (*ap).gp_offset,
            fp_offset: (*ap).fp_offset,
            overflow_arg_area: (*ap).overflow_arg_area,
            reg_save_area: (*ap).reg_save_area,
        }
    };
    let mut cap = FORMAT_BUFFER_START;
    loop {
        let mut buf = vec![0u8; cap];
        let mut attempt = VaListTag {
            gp_offset: saved.gp_offset,
            fp_offset: saved.fp_offset,
            overflow_arg_area: saved.overflow_arg_area,
            reg_save_area: saved.reg_save_area,
        };
        let n = forward_vsnprintf(buf.as_mut_ptr(), buf.len(), fmt, &mut attempt);
        if n < 0 {
            return Err(n);
        }
        let n = n as usize;
        if n < cap {
            buf.truncate(n);
            return Ok((n as i32, buf));
        }
        cap = n + 1;
    }
}

/// Whether the forward behind these stubs refuses on this host, which is the same question as whether the
/// `va_list` the object's convention builds is the structure the host's formatter reads. The probes ask this
/// before they call one of these names, so a call that would end the process is run in a child instead
/// (docs/DECISIONS.md entry 102).
pub fn forward_refuses() -> bool {
    cfg!(not(unix))
}

/// The same path `printf` uses, on a format with no arguments, so the row can show that a line longer than
/// any fixed buffer comes back whole.
#[cfg(unix)]
pub fn format_literal(text: &[u8]) -> (i32, Vec<u8>) {
    let mut fmt = text.to_vec();
    fmt.push(0);
    // SAFETY: `fmt` is NUL-terminated and holds no conversion, so the formatter never reads the list, and
    // the list pointer is null for that reason.
    unsafe { format_growing(fmt.as_ptr(), core::ptr::null_mut()).unwrap_or((-1, Vec::new())) }
}

/// On a host whose `va_list` is a pointer into an eight-byte slot array rather than the register save area the
/// object's convention describes, there is nothing to build the host's list from without knowing every
/// argument's type first, so a call that reaches this fails with that reason. It is defined on every target so
/// the crate builds there: a host that cannot honour the call should refuse it at the call, not fail to
/// compile.
///
/// # Safety
///
/// `fmt` must be a NUL-terminated format string and `ap` must be a `va_list` for it. This target refuses the call
/// rather than reading the list, so nothing is dereferenced here; the contract is stated because a caller on a
/// platform where the list cannot be rebuilt has no other way to know the call is refused rather than answered.
#[cfg(not(unix))]
pub unsafe fn format_growing(fmt: *const u8, ap: *mut VaListTag) -> Result<(i32, Vec<u8>), i32> {
    Err(forward_vsnprintf(core::ptr::null_mut(), 0, fmt, ap))
}

#[cfg(unix)]
unsafe fn forward_vsnprintf(buf: *mut u8, n: usize, fmt: *const u8, ap: *mut VaListTag) -> i32 {
    extern "C" {
        fn vsnprintf(buf: *mut u8, n: usize, fmt: *const u8, ap: *mut VaListTag) -> i32;
    }
    vsnprintf(buf, n, fmt, ap)
}

#[cfg(not(unix))]
unsafe fn forward_vsnprintf(_buf: *mut u8, _n: usize, _fmt: *const u8, _ap: *mut VaListTag) -> i32 {
    super::own::fail(
        "variadic forward",
        "this host's va_list is a pointer into an eight-byte slot array, not the register save area the object's convention describes, and building one means knowing every argument's type first: that conversion is not in this stage",
    )
}

/// `int vsnprintf(char *, size_t, const char *, va_list)`: the object built the list, and on this host it is
/// the same structure the host's own function reads.
///
/// # Safety
///
/// `buf` must point at `n` writable bytes and `fmt` must be NUL-terminated; `ap` must be a `va_list` for that format
/// built by the object's own convention, which is what this walks.
pub unsafe extern "sysv64" fn vsnprintf(
    buf: *mut u8,
    n: usize,
    fmt: *const u8,
    ap: *mut VaListTag,
) -> i32 {
    forward_vsnprintf(buf, n, fmt, ap)
}

/// `int vsprintf(char *, const char *, va_list)`.
///
/// # Safety
///
/// `buf` must point at `n` writable bytes and `fmt` must be NUL-terminated; `ap` must be a `va_list` for that format
/// built by the object's own convention, which is what this walks.
pub unsafe extern "sysv64" fn vsprintf(buf: *mut u8, fmt: *const u8, ap: *mut VaListTag) -> i32 {
    #[cfg(unix)]
    {
        extern "C" {
            #[link_name = "vsprintf"]
            fn host_vsprintf(buf: *mut u8, fmt: *const u8, ap: *mut VaListTag) -> i32;
        }
        host_vsprintf(buf, fmt, ap)
    }
    #[cfg(not(unix))]
    {
        let _ = (buf, fmt, ap);
        super::own::fail(
            "vsprintf",
            "this host's va_list is a different structure, and the conversion is not in this stage",
        )
    }
}

/// The names this module answers.
pub fn entries() -> Vec<Entry> {
    vec![
        Entry {
            name: "snprintf",
            addr: __shim_variadic_snprintf as *const () as usize,
            shape: VARIADIC,
        },
        Entry {
            name: "printf",
            addr: __shim_variadic_printf as *const () as usize,
            shape: VARIADIC,
        },
        Entry {
            name: "__sprintf_chk",
            addr: __shim_variadic_sprintf_chk as *const () as usize,
            shape: VARIADIC,
        },
        Entry {
            name: "__android_log_print",
            addr: __shim_variadic_android_log_print as *const () as usize,
            shape: VARIADIC,
        },
        Entry {
            name: "vsnprintf",
            addr: vsnprintf as *const () as usize,
            shape: VARIADIC,
        },
        Entry {
            name: "vsprintf",
            addr: vsprintf as *const () as usize,
            shape: VARIADIC,
        },
    ]
}
