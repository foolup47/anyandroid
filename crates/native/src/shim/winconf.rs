//! `sysconf`, answered on Windows for the two names this tree has measured, and refused for the rest (docs/DECISIONS.md
//! entry 724).
//!
//! Why this exists: the measured object calls `sysconf` from two places, both found by disassembling it - `std::thread::
//! hardware_concurrency` with bionic's `_SC_NPROCESSORS_ONLN` (97) at 0xd64c94, and a page-size site with `_SC_PAGESIZE`
//! (39) at 0x6ad1dd. On Windows the name was bound to a refusal, so the object's start-up code stopped at the first call and
//! the chain probe named `sysconf@LIBC` on 721, 722 and 723. A name that answers with a plausible wrong number is worse than
//! one that refuses - `hardware_concurrency` returning a wrong count silently under-sizes every pool built from it, and a
//! wrong page size turns every size calculation into an arithmetic error that faults somewhere else - so only the two names
//! with a measured caller and a correct Win32 answer are answered here, and the rest still refuse and say which.

use super::Entry;
#[cfg(windows)]
use super::SCALARS;

/// bionic's `_SC_PAGESIZE`.
pub const SC_PAGESIZE: i32 = 39;
/// bionic's `_SC_NPROCESSORS_CONF`.
pub const SC_NPROCESSORS_CONF: i32 = 96;
/// bionic's `_SC_NPROCESSORS_ONLN`, which is what `std::thread::hardware_concurrency` asks for.
pub const SC_NPROCESSORS_ONLN: i32 = 97;

/// The answer for one `_SC_` code, given this host's page size and processor count.
///
/// A pure function so the mapping can be tested on a host that has no Win32 calls at all: the two values come from the
/// caller, and the test drives them with numbers of its own rather than with whatever the machine has.
pub fn answer(name: i32, page_size: u64, processors: u32) -> Option<i64> {
    match name {
        SC_PAGESIZE => Some(page_size as i64),
        // Windows has no offline processors: every processor the group reports can run, so the configured and the online
        // counts are the same number and both names get it.
        SC_NPROCESSORS_CONF | SC_NPROCESSORS_ONLN => Some(processors as i64),
        _ => None,
    }
}

/// The `_SC_` codes this module answers, for a row to compare against what the object asks for.
pub fn answered() -> &'static [i32] {
    &[SC_PAGESIZE, SC_NPROCESSORS_CONF, SC_NPROCESSORS_ONLN]
}

#[cfg(windows)]
mod call {
    use super::answer;

    #[repr(C)]
    struct SystemInfo {
        processor_architecture: u16,
        reserved: u16,
        page_size: u32,
        minimum_application_address: *mut core::ffi::c_void,
        maximum_application_address: *mut core::ffi::c_void,
        active_processor_mask: usize,
        number_of_processors: u32,
        processor_type: u32,
        allocation_granularity: u32,
        processor_level: u16,
        processor_revision: u16,
    }

    extern "system" {
        fn GetSystemInfo(info: *mut SystemInfo);
        fn GetActiveProcessorCount(group: u16) -> u32;
    }

    /// `ALL_PROCESSOR_GROUPS`, the only group mask Win32 accepts for "every group".
    const ALL_PROCESSOR_GROUPS: u16 = 0xFFFF;

    /// `sysconf` as the guest calls it: the two measured codes answer from Win32, everything else refuses with the code.
    ///
    /// # Safety
    ///
    /// The caller is the loader, calling through a guest's relocation: it guarantees the signature the guest's object
    /// declares for `sysconf` (one `c_int`, one 64-bit return) and that the call is made on the guest's thread. This
    /// function reads only Win32 values and writes no memory the caller owns.
    ///
    /// `GetActiveProcessorCount` rather than `GetSystemInfo`'s `dwNumberOfProcessors` for the processor count: the latter is
    /// capped at 64 and would under-report on a machine with more, which is the wrong direction for a pool sizing itself
    /// from it.
    pub unsafe extern "sysv64" fn sysconf(name: i32) -> i64 {
        let mut info = SystemInfo {
            processor_architecture: 0,
            reserved: 0,
            page_size: 0,
            minimum_application_address: core::ptr::null_mut(),
            maximum_application_address: core::ptr::null_mut(),
            active_processor_mask: 0,
            number_of_processors: 0,
            processor_type: 0,
            allocation_granularity: 0,
            processor_level: 0,
            processor_revision: 0,
        };
        GetSystemInfo(&mut info);
        let processors = GetActiveProcessorCount(ALL_PROCESSOR_GROUPS);
        match answer(name, info.page_size as u64, processors) {
            Some(value) => value,
            None => super::super::own::fail(
                "sysconf",
                &format!(
                    "sysconf({name}) is not one of the codes this shim answers on this platform: {answered:?} are answered from Win32 and every other code refuses rather than returning a plausible wrong number",
                    answered = super::answered()
                ),
            ),
        }
    }
}

#[cfg(windows)]
pub fn entries() -> Vec<Entry> {
    vec![Entry {
        name: "sysconf",
        addr: call::sysconf as *const () as usize,
        shape: SCALARS,
    }]
}

#[cfg(not(windows))]
pub fn entries() -> Vec<Entry> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_measured_codes_answer_from_the_numbers_given() {
        // Deliberately not the plausible constants: 4096 and 8 are what a hardcoded answer would return, so a shim that
        // ignored both arguments would pass a test written with them. These are values nothing else in the tree uses, and a
        // hardcode of either constant reds here (docs/DECISIONS.md entry 725).
        assert_eq!(answer(SC_PAGESIZE, 8192, 3), Some(8192));
        assert_eq!(answer(SC_NPROCESSORS_ONLN, 8192, 3), Some(3));
        assert_eq!(answer(SC_NPROCESSORS_CONF, 8192, 3), Some(3));
        // And the other direction: a different pair gives different answers, so the function is not returning one value.
        assert_eq!(answer(SC_PAGESIZE, 65536, 96), Some(65536));
        assert_eq!(answer(SC_NPROCESSORS_ONLN, 65536, 96), Some(96));
    }

    #[test]
    fn a_code_this_platform_does_not_answer_refuses_rather_than_returning_a_number() {
        // `_SC_OPEN_MAX` and `_SC_CLK_TCK` are codes a real object asks for; neither has an answer here, and a plausible
        // wrong one is the failure this test exists to prevent.
        assert_eq!(answer(4, 4096, 8), None);
        assert_eq!(answer(2, 4096, 8), None);
    }

    #[test]
    fn the_answered_codes_are_the_ones_the_object_asks_for() {
        // 97 is `std::thread::hardware_concurrency` at 0xd64c94 and 39 is the page-size site at 0x6ad1dd, both measured on
        // the pinned object rather than taken from a header.
        assert!(answered().contains(&97));
        assert!(answered().contains(&39));
    }
}
