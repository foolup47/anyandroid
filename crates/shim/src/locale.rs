//! Locale handles, in bionic's shape.
//!
//! Measured, not assumed: `libc++` calls `newlocale`, hands the handle back to `uselocale`, and frees it with
//! `freelocale`. It never dereferences the handle and never passes it into `std::locale` machinery that expects
//! glibc's layout (docs/NATIVE_SHIM_SPIKE.md, 3.2). So the handle is a four-byte object of ours, and the locale
//! data a guest would get from glibc is not modelled at all, because nothing on this path asks for it.

/// bionic's `locale_t`: a pointer to a small object. The object is ours and carries no state a caller can read.
static HANDLE: u8 = 0;

#[no_mangle]
pub extern "sysv64" fn newlocale(_category: i32, _name: *const i8, _base: *mut u8) -> *mut u8 {
    &HANDLE as *const u8 as *mut u8
}

#[no_mangle]
pub extern "sysv64" fn duplocale(_l: *mut u8) -> *mut u8 {
    &HANDLE as *const u8 as *mut u8
}

#[no_mangle]
pub extern "sysv64" fn freelocale(_l: *mut u8) -> i32 {
    0
}

#[no_mangle]
pub extern "sysv64" fn uselocale(_l: *mut u8) -> *mut u8 {
    &HANDLE as *const u8 as *mut u8
}

#[no_mangle]
pub extern "sysv64" fn setlocale(_category: i32, _name: *const i8) -> *mut i8 {
    c"C".as_ptr() as *mut i8
}

#[repr(C)]
pub struct Lconv {
    decimal_point: *const i8,
    thousands_sep: *const i8,
    grouping: *const i8,
    int_curr_symbol: *const i8,
    currency_symbol: *const i8,
    mon_decimal_point: *const i8,
    mon_thousands_sep: *const i8,
    mon_grouping: *const i8,
    positive_sign: *const i8,
    negative_sign: *const i8,
    int_frac_digits: i8,
    frac_digits: i8,
    p_cs_precedes: i8,
    p_sep_by_space: i8,
    n_cs_precedes: i8,
    n_sep_by_space: i8,
    p_sign_posn: i8,
    n_sign_posn: i8,
    int_p_cs_precedes: i8,
    int_p_sep_by_space: i8,
    int_n_cs_precedes: i8,
    int_n_sep_by_space: i8,
    int_p_sign_posn: i8,
    int_n_sign_posn: i8,
}

unsafe impl Sync for Lconv {}

static LCONV: Lconv = Lconv {
    decimal_point: c".".as_ptr(),
    thousands_sep: c"".as_ptr(),
    grouping: c"".as_ptr(),
    int_curr_symbol: c"".as_ptr(),
    currency_symbol: c"".as_ptr(),
    mon_decimal_point: c"".as_ptr(),
    mon_thousands_sep: c"".as_ptr(),
    mon_grouping: c"".as_ptr(),
    positive_sign: c"".as_ptr(),
    negative_sign: c"".as_ptr(),
    int_frac_digits: 127,
    frac_digits: 127,
    p_cs_precedes: 127,
    p_sep_by_space: 127,
    n_cs_precedes: 127,
    n_sep_by_space: 127,
    p_sign_posn: 127,
    n_sign_posn: 127,
    int_p_cs_precedes: 127,
    int_p_sep_by_space: 127,
    int_n_cs_precedes: 127,
    int_n_sep_by_space: 127,
    int_p_sign_posn: 127,
    int_n_sign_posn: 127,
};

#[no_mangle]
pub extern "sysv64" fn localeconv() -> *const Lconv {
    &LCONV
}
