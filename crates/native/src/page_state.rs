//! What a Windows page's `State` and `Protect` say about reading it (docs/DECISIONS.md entry 549).
//!
//! The first version of the page walk classified with a hand-written list of protections that omitted `PAGE_EXECUTE_READ`
//! (0x20), so it called the whole of `.text` unreadable, skipped every page and reported a hole covering the entire range - a
//! manufactured finding. The classifier lives here, against the documented constants, so a test can hold it rather than a
//! comment: `PAGE_NOACCESS` and `PAGE_GUARD` are unreadable because an access to them faults, and every other protection is
//! readable.

/// `MEM_COMMIT`: the page is committed and can be accessed.
pub const MEM_COMMIT: u32 = 0x1000;
/// `PAGE_NOACCESS`: any access faults.
pub const PAGE_NOACCESS: u32 = 0x01;
/// `PAGE_GUARD`: the first access to the page faults, whatever the rest of the protection says.
pub const PAGE_GUARD: u32 = 0x100;

/// A protection bit's documented name, for the line a run prints.
pub fn protection_name(protect: u32) -> &'static str {
    // The documented values are the low byte: 0x01 NOACCESS, 0x02 READONLY, 0x04 READWRITE, 0x08 WRITECOPY, 0x10 EXECUTE,
    // 0x20 EXECUTE_READ, 0x40 EXECUTE_READWRITE, 0x80 EXECUTE_WRITECOPY. The first version of this table used 0x03..0x08 for the
    // execute protections, which is a different numbering, and its own test caught it (docs/DECISIONS.md entry 549).
    match protect & 0xff {
        0x01 => "PAGE_NOACCESS",
        0x02 => "PAGE_READONLY",
        0x04 => "PAGE_READWRITE",
        0x08 => "PAGE_WRITECOPY",
        0x10 => "PAGE_EXECUTE",
        0x20 => "PAGE_EXECUTE_READ",
        0x40 => "PAGE_EXECUTE_READWRITE",
        0x80 => "PAGE_EXECUTE_WRITECOPY",
        _ => "an undocumented protection",
    }
}

/// Whether a page can be read, and why - both from the documented constants rather than a list of favourites.
pub fn classify(state: u32, protect: u32) -> (bool, String) {
    let committed = state & MEM_COMMIT != 0;
    let no_access = protect & 0xff == PAGE_NOACCESS;
    let guard = protect & PAGE_GUARD != 0;
    let readable = committed && !no_access && !guard;
    let why = format!(
        "state {state:#x} ({}) protect {protect:#x} ({}), {}",
        if committed {
            "MEM_COMMIT"
        } else {
            "NOT committed"
        },
        protection_name(protect),
        if !committed {
            "so not readable"
        } else if no_access {
            "PAGE_NOACCESS, so not readable"
        } else if guard {
            "PAGE_GUARD, so an access faults and it is not readable"
        } else {
            "so readable"
        }
    );
    (readable, why)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_documented_readable_protection_is_readable() {
        for protect in [0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80] {
            let (readable, why) = classify(MEM_COMMIT, protect);
            assert!(readable, "{protect:#x} should be readable: {why}");
        }
    }

    #[test]
    fn no_access_and_guard_are_not_readable() {
        assert!(!classify(MEM_COMMIT, PAGE_NOACCESS).0);
        assert!(
            !classify(MEM_COMMIT, 0x120).0,
            "PAGE_GUARD plus PAGE_EXECUTE_READ faults on access"
        );
        assert!(!classify(MEM_COMMIT, PAGE_GUARD | 0x02).0);
    }

    #[test]
    fn an_uncommitted_page_is_not_readable_whatever_its_protection() {
        assert!(
            !classify(0x2000, 0x20).0,
            "MEM_RESERVE with PAGE_EXECUTE_READ is not readable"
        );
        assert!(
            !classify(0x10000, 0x04).0,
            "MEM_FREE with PAGE_READWRITE is not readable"
        );
    }

    #[test]
    fn the_line_names_the_constant_rather_than_only_its_value() {
        let (_, why) = classify(MEM_COMMIT, 0x20);
        assert!(why.contains("PAGE_EXECUTE_READ"), "{why}");
        assert!(why.contains("MEM_COMMIT"), "{why}");
    }
}
