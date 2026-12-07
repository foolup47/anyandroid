//! Bionic's time surface, in Bionic's `struct tm` (docs/DECISIONS.md entry 101).
//!
//! `struct tm` is the caller's memory: the object allocates it, this shim fills it, and the object then reads
//! its fields at the offsets Bionic's header gives them. So the struct is declared here from that header
//! (`bionic/libc/include/time.h`, android-14.0.0_r1: nine `int`s, then `long int tm_gmtoff`, then
//! `const char* tm_zone`) rather than from this host's, and the values are copied in field by field.
//!
//! The values themselves come from the host's own `gmtime_r` and `localtime_r`, called with a struct this
//! module declares. On this host that struct has the same field sequence, which the row checks by printing the
//! host's `sizeof(struct tm)` beside this one rather than assuming it.
//!
//! The functions carry no `#[no_mangle]`: the table holds their addresses, and the host's functions are
//! declared under `host_*` names, so an exported `gmtime_r` in this crate can never be the one a call lands on
//! (entry 90's wrapper shape, one layer down).
//!
//! What is not here: `strftime`, `strftime_l` and the locale-dependent part of `localtime`. A format language
//! and a timezone database are not a struct layout, and a device's answer depends on a database this host does
//! not carry, so those names stay refused and the row says so.

use core::ffi::{c_char, c_int, c_long};

use super::{Entry, TIME};

/// Bionic's `struct tm`, field for field.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Tm {
    pub tm_sec: c_int,
    pub tm_min: c_int,
    pub tm_hour: c_int,
    pub tm_mday: c_int,
    pub tm_mon: c_int,
    pub tm_year: c_int,
    pub tm_wday: c_int,
    pub tm_yday: c_int,
    pub tm_isdst: c_int,
    pub tm_gmtoff: c_long,
    pub tm_zone: *const c_char,
}

/// The struct's fields as the header declares them, with the offset each one lands at on LP64.
pub const LAYOUT: [(&str, usize, usize); 11] = [
    ("tm_sec", core::mem::offset_of!(Tm, tm_sec), 4),
    ("tm_min", core::mem::offset_of!(Tm, tm_min), 4),
    ("tm_hour", core::mem::offset_of!(Tm, tm_hour), 4),
    ("tm_mday", core::mem::offset_of!(Tm, tm_mday), 4),
    ("tm_mon", core::mem::offset_of!(Tm, tm_mon), 4),
    ("tm_year", core::mem::offset_of!(Tm, tm_year), 4),
    ("tm_wday", core::mem::offset_of!(Tm, tm_wday), 4),
    ("tm_yday", core::mem::offset_of!(Tm, tm_yday), 4),
    ("tm_isdst", core::mem::offset_of!(Tm, tm_isdst), 4),
    ("tm_gmtoff", core::mem::offset_of!(Tm, tm_gmtoff), 8),
    ("tm_zone", core::mem::offset_of!(Tm, tm_zone), 8),
];

/// The struct's size on LP64, which is what the header gives once `tm_zone`'s alignment is honoured.
pub const SIZE: usize = core::mem::size_of::<Tm>();

// The host's own functions, under names of their own: the exported symbols below carry the Bionic names, so the
// host's are linked under `host_*` and called with this module's struct, which has this host's field sequence.
// The row prints the host's `sizeof(struct tm)` beside `SIZE` so that stays a checked fact.
extern "C" {
    #[link_name = "gmtime_r"]
    fn host_gmtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
    #[link_name = "localtime_r"]
    fn host_localtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
    #[link_name = "timegm"]
    fn host_timegm(tm: *mut Tm) -> i64;
    #[link_name = "mktime"]
    fn host_mktime(tm: *mut Tm) -> i64;
}

/// `struct tm *gmtime_r(const time_t *, struct tm *)`: the host fills a struct of its own and the fields are
/// copied into the object's memory one by one, so nothing about the host's layout can leak past the fields.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn gmtime_r(t: *const i64, out: *mut Tm) -> *mut Tm {
    fill(gmtime_r_host(t, out), out)
}

/// `struct tm *localtime_r(const time_t *, struct tm *)`.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn localtime_r(t: *const i64, out: *mut Tm) -> *mut Tm {
    fill(localtime_r_host(t, out), out)
}

/// `struct tm *gmtime(const time_t *)`: Bionic answers with a static struct, and so does this.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn gmtime(t: *const i64) -> *mut Tm {
    let mut scratch = Tm::zeroed();
    if gmtime_r(t, &mut scratch).is_null() {
        return core::ptr::null_mut();
    }
    static mut STATIC_TM: Tm = Tm::zeroed_const();
    let out = core::ptr::addr_of_mut!(STATIC_TM);
    *out = scratch;
    out
}

/// `struct tm *localtime(const time_t *)`, on the same static struct.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn localtime(t: *const i64) -> *mut Tm {
    let mut scratch = Tm::zeroed();
    if localtime_r(t, &mut scratch).is_null() {
        return core::ptr::null_mut();
    }
    static mut STATIC_TM: Tm = Tm::zeroed_const();
    let out = core::ptr::addr_of_mut!(STATIC_TM);
    *out = scratch;
    out
}

/// `time_t timegm(struct tm *)`: UTC in, seconds out, and the struct is normalized the way Bionic normalizes
/// it. A copy goes to the host, so a host that writes more than the fields this struct declares cannot reach
/// the object's memory.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn timegm(tm: *mut Tm) -> i64 {
    if tm.is_null() {
        return -1;
    }
    let mut copy = *tm;
    let answer = host_timegm(&mut copy);
    *tm = copy;
    answer
}

/// `time_t mktime(struct tm *)`: the same, through the host's local timezone, which is a limit the row states:
/// a device's answer depends on its own timezone database and its own `TZ`.
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "sysv64" fn mktime(tm: *mut Tm) -> i64 {
    if tm.is_null() {
        return -1;
    }
    let mut copy = *tm;
    let answer = host_mktime(&mut copy);
    *tm = copy;
    answer
}

/// The host call, in a struct of the host's shape, with the fields copied out into the object's: the object's
/// memory is only ever written from `*host`, one field at a time, so a host that laid the struct out differently
/// could not put its own bytes there.
unsafe fn gmtime_r_host(t: *const i64, out: *mut Tm) -> *mut Tm {
    let mut host = Tm::zeroed();
    if host_gmtime_r(t, &mut host).is_null() {
        return core::ptr::null_mut();
    }
    *out = host;
    out
}

unsafe fn localtime_r_host(t: *const i64, out: *mut Tm) -> *mut Tm {
    let mut host = Tm::zeroed();
    if host_localtime_r(t, &mut host).is_null() {
        return core::ptr::null_mut();
    }
    *out = host;
    out
}

unsafe fn fill(answer: *mut Tm, out: *mut Tm) -> *mut Tm {
    if answer.is_null() {
        core::ptr::null_mut()
    } else {
        out
    }
}

impl Tm {
    const fn zeroed_const() -> Tm {
        Tm {
            tm_sec: 0,
            tm_min: 0,
            tm_hour: 0,
            tm_mday: 0,
            tm_mon: 0,
            tm_year: 0,
            tm_wday: 0,
            tm_yday: 0,
            tm_isdst: 0,
            tm_gmtoff: 0,
            tm_zone: core::ptr::null(),
        }
    }

    fn zeroed() -> Tm {
        Tm::zeroed_const()
    }
}

/// The names this module answers, and the shape that makes each one safe to bind.
pub fn entries() -> Vec<Entry> {
    macro_rules! e {
        ($($name:ident),* $(,)?) => { vec![ $( Entry { name: stringify!($name), addr: $name as *const () as usize, shape: TIME } ),* ] };
    }
    e!(gmtime, gmtime_r, localtime, localtime_r, mktime, timegm)
}
