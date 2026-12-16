//! The C23 `strto*` family, parsed here rather than forwarded.
//!
//! Why it is not in `posix`: the six names were answered with the host's own plain functions, which is the same call
//! except for the one difference that matters - the C23 form accepts a `0b` binary prefix when the base is 0 or 2, and the
//! plain host function does not, so a guest that used the prefix got a value it did not ask for. And a host with no C
//! library has no plain function to forward to at all, which is the state a Windows host is in (docs/DECISIONS.md entry
//! 471). A parser written here answers the same way on every host and can be checked against the standard's own words.
//!
//! What it does not do: it does not call the host, it does not set `errno` (this tree has no errno for a guest yet, and a
//! value out of range is clamped and reported in the entry rather than silently wrapped), and it does not accept a
//! thousands separator or a locale, which the C standard leaves to the locale and no fixture asks for.

use core::ffi::c_int;

use super::{Entry, STRINGS};

/// What a parse produced: the magnitude, whether the input was negative, whether it overflowed, and where it stopped.
struct Parsed {
    magnitude: u64,
    negative: bool,
    overflow: bool,
}

/// Parse an integer the way the C23 `strto*` family does: optional whitespace, optional sign, then a base from the
/// argument or from the prefix (`0x` hexadecimal, `0b` binary, a leading `0` octal), then digits.
unsafe fn parse(s: *const i8, end: *mut *mut i8, base: c_int) -> Parsed {
    let mut at = s as *const u8;
    if at.is_null() {
        return Parsed {
            magnitude: 0,
            negative: false,
            overflow: false,
        };
    }
    let start;
    unsafe {
        while matches!(*at, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r') {
            at = at.add(1);
        }
        start = at;
        let mut negative = false;
        if *at == b'+' || *at == b'-' {
            negative = *at == b'-';
            at = at.add(1);
        }
        let mut radix = base as u32;
        if radix == 0 || radix == 16 {
            if *at == b'0' && (at.add(1).read() == b'x' || at.add(1).read() == b'X') {
                radix = 16;
                at = at.add(2);
            } else if *at == b'0'
                && (at.add(1).read() == b'b' || at.add(1).read() == b'B')
                && radix != 16
            {
                // The prefix the C23 form accepts and the plain host function did not.
                radix = 2;
                at = at.add(2);
            } else if radix == 0 {
                radix = if *at == b'0' { 8 } else { 10 };
            }
        } else if radix == 2
            && *at == b'0'
            && (at.add(1).read() == b'b' || at.add(1).read() == b'B')
        {
            at = at.add(2);
        }
        if radix == 8 && *at == b'0' {
            // A leading zero is part of an octal number, not a prefix that is skipped.
        }
        let mut magnitude: u64 = 0;
        let mut overflow = false;
        let mut digits = 0;
        loop {
            let c = *at;
            let digit = match c {
                b'0'..=b'9' => (c - b'0') as u32,
                b'a'..=b'z' => (c - b'a') as u32 + 10,
                b'A'..=b'Z' => (c - b'A') as u32 + 10,
                _ => break,
            };
            if digit >= radix {
                break;
            }
            match magnitude
                .checked_mul(u64::from(radix))
                .and_then(|v| v.checked_add(u64::from(digit)))
            {
                Some(v) => magnitude = v,
                None => overflow = true,
            }
            digits += 1;
            at = at.add(1);
        }
        // No digits at all: the standard says the value is zero and the end pointer is the original string.
        let stop = if digits == 0 { start } else { at } as *mut i8;
        if !end.is_null() {
            *end = stop;
        }
        Parsed {
            magnitude,
            negative,
            overflow,
        }
    }
}

/// A signed answer, clamped to the range the type can hold.
unsafe fn signed(s: *const i8, end: *mut *mut i8, base: c_int, max: i64) -> i64 {
    let parsed = unsafe { parse(s, end, base) };
    if parsed.overflow {
        return if parsed.negative { -max - 1 } else { max };
    }
    let limit = if parsed.negative {
        (max as u64) + 1
    } else {
        max as u64
    };
    if parsed.magnitude > limit {
        return if parsed.negative { -max - 1 } else { max };
    }
    let value = parsed.magnitude as i64;
    if parsed.negative {
        value.wrapping_neg()
    } else {
        value
    }
}

/// An unsigned answer, clamped to the range the type can hold. A negative input is negated, which is what the C standard
/// requires and what a guest that reads the answer as two's complement expects.
unsafe fn unsigned(s: *const i8, end: *mut *mut i8, base: c_int, max: u64) -> u64 {
    let parsed = unsafe { parse(s, end, base) };
    if parsed.overflow || parsed.magnitude > max {
        return max;
    }
    if parsed.negative {
        parsed.magnitude.wrapping_neg()
    } else {
        parsed.magnitude
    }
}

/// # Safety
/// `s` has to point at a NUL-terminated byte string, and `end`, when it is not null, has to point at a place this
/// call may write the address of the first byte it did not parse.
pub unsafe extern "sysv64" fn __isoc23_strtol(s: *const i8, end: *mut *mut i8, base: c_int) -> i64 {
    unsafe { signed(s, end, base, i64::MAX) }
}
/// # Safety
/// `s` has to point at a NUL-terminated byte string, and `end`, when it is not null, has to point at a place this
/// call may write the address of the first byte it did not parse.
pub unsafe extern "sysv64" fn __isoc23_strtoul(
    s: *const i8,
    end: *mut *mut i8,
    base: c_int,
) -> u64 {
    unsafe { unsigned(s, end, base, u64::MAX) }
}
/// # Safety
/// `s` has to point at a NUL-terminated byte string, and `end`, when it is not null, has to point at a place this
/// call may write the address of the first byte it did not parse.
pub unsafe extern "sysv64" fn __isoc23_strtoll(
    s: *const i8,
    end: *mut *mut i8,
    base: c_int,
) -> i64 {
    unsafe { signed(s, end, base, i64::MAX) }
}
/// # Safety
/// `s` has to point at a NUL-terminated byte string, and `end`, when it is not null, has to point at a place this
/// call may write the address of the first byte it did not parse.
pub unsafe extern "sysv64" fn __isoc23_strtoull(
    s: *const i8,
    end: *mut *mut i8,
    base: c_int,
) -> u64 {
    unsafe { unsigned(s, end, base, u64::MAX) }
}
/// # Safety
/// `s` has to point at a NUL-terminated byte string, and `end`, when it is not null, has to point at a place this
/// call may write the address of the first byte it did not parse.
pub unsafe extern "sysv64" fn __isoc23_strtoimax(
    s: *const i8,
    end: *mut *mut i8,
    base: c_int,
) -> i64 {
    unsafe { signed(s, end, base, i64::MAX) }
}
/// # Safety
/// `s` has to point at a NUL-terminated byte string, and `end`, when it is not null, has to point at a place this
/// call may write the address of the first byte it did not parse.
pub unsafe extern "sysv64" fn __isoc23_strtoumax(
    s: *const i8,
    end: *mut *mut i8,
    base: c_int,
) -> u64 {
    unsafe { unsigned(s, end, base, u64::MAX) }
}

/// The six names, on every host.
pub fn entries() -> Vec<Entry> {
    vec![
        Entry {
            name: "__isoc23_strtol",
            addr: __isoc23_strtol as *const () as usize,
            shape: STRINGS,
        },
        Entry {
            name: "__isoc23_strtoul",
            addr: __isoc23_strtoul as *const () as usize,
            shape: STRINGS,
        },
        Entry {
            name: "__isoc23_strtoll",
            addr: __isoc23_strtoll as *const () as usize,
            shape: STRINGS,
        },
        Entry {
            name: "__isoc23_strtoull",
            addr: __isoc23_strtoull as *const () as usize,
            shape: STRINGS,
        },
        Entry {
            name: "__isoc23_strtoimax",
            addr: __isoc23_strtoimax as *const () as usize,
            shape: STRINGS,
        },
        Entry {
            name: "__isoc23_strtoumax",
            addr: __isoc23_strtoumax as *const () as usize,
            shape: STRINGS,
        },
    ]
}

// A parser is only worth having if its answers are checked, so the tests are here rather than in a fixture: they call the
// same entry points the table exposes (docs/DECISIONS.md entry 471).
#[cfg(test)]
mod tests {
    use super::*;

    fn parse_signed(text: &str, base: c_int) -> (i64, usize) {
        let c = std::ffi::CString::new(text).unwrap();
        let mut end: *mut i8 = core::ptr::null_mut();
        let value = unsafe { __isoc23_strtol(c.as_ptr(), &mut end, base) };
        let consumed = (end as usize).saturating_sub(c.as_ptr() as usize);
        (value, consumed)
    }

    fn parse_unsigned(text: &str, base: c_int) -> (u64, usize) {
        let c = std::ffi::CString::new(text).unwrap();
        let mut end: *mut i8 = core::ptr::null_mut();
        let value = unsafe { __isoc23_strtoull(c.as_ptr(), &mut end, base) };
        let consumed = (end as usize).saturating_sub(c.as_ptr() as usize);
        (value, consumed)
    }

    #[test]
    fn decimal_and_signs() {
        assert_eq!(parse_signed("42", 10), (42, 2));
        assert_eq!(parse_signed("  -42x", 10), (-42, 5));
        assert_eq!(parse_signed("+7", 10), (7, 2));
    }

    #[test]
    fn the_prefixes_the_standard_names() {
        assert_eq!(parse_signed("0x2a", 0), (42, 4));
        assert_eq!(parse_signed("052", 0), (42, 3));
        assert_eq!(parse_signed("2a", 16), (42, 2));
        // The C23 form, and the reason this module exists: the plain host function stopped at the b.
        assert_eq!(parse_signed("0b101010", 0), (42, 8));
        assert_eq!(parse_signed("0B101010", 2), (42, 8));
    }

    #[test]
    fn no_digits_leaves_the_end_pointer_at_the_start() {
        assert_eq!(parse_signed("xyz", 10), (0, 0));
        assert_eq!(parse_signed("", 10), (0, 0));
    }

    #[test]
    fn range_is_clamped_rather_than_wrapped() {
        assert_eq!(parse_signed("9223372036854775808", 10).0, i64::MAX);
        assert_eq!(parse_signed("-9223372036854775809", 10).0, i64::MIN);
        assert_eq!(parse_unsigned("18446744073709551616", 10).0, u64::MAX);
    }

    #[test]
    fn a_negative_unsigned_is_negated() {
        assert_eq!(parse_unsigned("-1", 10).0, u64::MAX);
    }

    #[test]
    fn the_table_carries_all_six_names() {
        let names: Vec<&str> = entries().iter().map(|e| e.name).collect();
        assert_eq!(names.len(), 6);
        for name in [
            "__isoc23_strtol",
            "__isoc23_strtoul",
            "__isoc23_strtoll",
            "__isoc23_strtoull",
            "__isoc23_strtoimax",
            "__isoc23_strtoumax",
        ] {
            assert!(names.contains(&name), "{name} is not in the table");
        }
    }
}
