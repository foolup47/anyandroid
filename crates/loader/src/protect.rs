//! Per-page protection, which is the unit both hosts change protection in.
//!
//! An ELF states its protections per page: `PT_LOAD` flags on 4 KB segment boundaries, `PT_GNU_RELRO` as a page
//! range to make read-only after relocation, and W^X as a rule about which pages may be both writable and
//! executable. Windows reserves at 64 KB, and that figure is the *allocation* granularity, not the unit of a
//! protection change: `VirtualAlloc`'s page says a reserved address "is rounded down to the nearest multiple of
//! the allocation granularity" while the pages a commit allocates "include all pages containing one or more bytes
//! in the range" (https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-virtualalloc), and
//! `VirtualProtect`'s page names `lpAddress` as "the address of the starting page of the region of pages whose
//! access protection attributes are to be changed" and `dwSize` "in bytes", the affected region being "all pages
//! containing one or more bytes in the range from the lpAddress parameter to (lpAddress+dwSize)"
//! (https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-virtualprotect). So a 4 KB page
//! inside a 64 KB reservation can be given its own protection on both hosts, and this module no longer computes a
//! union per region: it records one intent per page and hands the platform one change per page.
//!
//! What it used to do, and what it cost, is measured rather than argued: entry 304's probe found every page of a
//! region read-write-execute whatever the ELF asked, because the loader protected whole regions with the last
//! answer that region was given. Entry 305 records the change and the measurement that the pages now hold what
//! the ELF asked for.

use std::collections::BTreeMap;

/// The page size an ELF's protections are expressed in, and the unit of a protection change on both hosts.
pub const PAGE: u64 = 0x1000;
/// Windows allocation granularity: the unit a *reservation* is rounded to. Not the unit of a protection change.
pub const GRANULARITY: u64 = 0x10000;
/// Pages per allocation-granularity region.
pub const PAGES_PER_REGION: usize = (GRANULARITY / PAGE) as usize;

/// The protection of a page, named the way the question is asked rather than the way the platform numbers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protect {
    /// Nothing may be read, written or executed.
    NoAccess,
    /// Read and execute.
    ExecuteRead,
    /// Read only.
    ReadOnly,
    /// Read and write.
    ReadWrite,
    /// Read, write and execute.
    ExecuteReadWrite,
}

impl std::fmt::Display for Protect {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Protect::NoAccess => "no-access",
            Protect::ExecuteRead => "read-execute",
            Protect::ReadOnly => "read-only",
            Protect::ReadWrite => "read-write",
            Protect::ExecuteReadWrite => "read-write-execute",
        };
        formatter.write_str(name)
    }
}

/// Why a protection request was refused. The only refusal left is the range, and it names nothing: it is
/// checked before a page is touched, so the tracker is unchanged by definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// `address + size` does not fit in a `u64`, which a parsed object can ask for by accident or on purpose.
    RangeOverflow { address: u64, size: u64 },
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::RangeOverflow { address, size } => {
                write!(
                    formatter,
                    "0x{:x} plus {} bytes does not fit in a 64-bit address",
                    address, size
                )
            }
        }
    }
}

impl std::error::Error for Error {}

/// What one `want` call did: the platform changes it needs, one per page whose protection moved.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub changes: Vec<Change>,
}

/// One protection change the platform has to be told about: a page, and what to give it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    /// The page's address, aligned to `PAGE`.
    pub page: u64,
    /// The protection to give that page alone.
    pub protect: Protect,
}

/// One 64 KB region's bookkeeping: what each page was asked for, and what each page was last told.
#[derive(Debug, Clone)]
struct Region {
    /// What each page in the region was asked for. `None` means the page was never named.
    pages: [Option<Protect>; PAGES_PER_REGION],
    /// What the platform was last told for each page, one page at a time.
    told: [Option<Protect>; PAGES_PER_REGION],
}

impl Region {
    fn new() -> Region {
        Region {
            pages: [None; PAGES_PER_REGION],
            told: [None; PAGES_PER_REGION],
        }
    }
}

/// The intended protection of every 4 KB page the loader has named, and what each page was told.
#[derive(Debug, Default)]
pub struct Tracker {
    regions: BTreeMap<u64, Region>,
}

impl Tracker {
    pub fn new() -> Tracker {
        Tracker::default()
    }

    /// Record that `address .. address + size` should have `protect`, and return the page changes that makes
    /// true. An unaligned range covers only the pages it touches: the pages outside the range keep what they
    /// were given, and the pages inside it are changed one at a time rather than as a region.
    pub fn want(&mut self, address: u64, size: u64, protect: Protect) -> Result<Outcome, Error> {
        if size == 0 {
            return Ok(Outcome::default());
        }
        // A parsed object's p_vaddr and p_memsz are not ours, so the range is checked before a page is named:
        // in debug the unchecked form panics on a malformed object and in release it wraps to a plausible
        // wrong page.
        let end = address
            .checked_add(size)
            .ok_or(Error::RangeOverflow { address, size })?;
        let first = address / PAGE;
        let last = (end - 1) / PAGE;
        let mut outcome = Outcome::default();
        for page in first..=last {
            let region_base = page * PAGE / GRANULARITY * GRANULARITY;
            let index = (page * PAGE % GRANULARITY / PAGE) as usize;
            let at = page * PAGE;
            let region = self.regions.entry(region_base).or_insert_with(Region::new);
            region.pages[index] = Some(protect);
            if region.told[index] != Some(protect) {
                region.told[index] = Some(protect);
                outcome.changes.push(Change { page: at, protect });
            }
        }
        Ok(outcome)
    }

    /// What the page containing `address` was asked for, if it was ever named.
    pub fn intended(&self, address: u64) -> Option<Protect> {
        let region = self.regions.get(&(address / GRANULARITY * GRANULARITY))?;
        region.pages[(address % GRANULARITY / PAGE) as usize]
    }

    /// What the platform was last told for the page containing `address`.
    pub fn hardware(&self, address: u64) -> Option<Protect> {
        let region = self.regions.get(&(address / GRANULARITY * GRANULARITY))?;
        region.told[(address % GRANULARITY / PAGE) as usize]
    }

    /// Every page the tracker has named, with what it was asked for and what it was told.
    pub fn pages(&self) -> impl Iterator<Item = (u64, Protect, Option<Protect>)> + '_ {
        self.regions.iter().flat_map(|(base, region)| {
            region
                .pages
                .iter()
                .enumerate()
                .filter_map(move |(index, page)| {
                    page.map(|protect| (base + index as u64 * PAGE, protect, region.told[index]))
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Protect, Tracker, GRANULARITY, PAGE};

    #[test]
    fn two_pages_in_one_region_each_get_what_they_asked_for() {
        let mut tracker = Tracker::new();
        let outcome = tracker.want(0x1000, PAGE, Protect::ReadOnly).unwrap();
        assert_eq!(outcome.changes.len(), 1);
        assert_eq!(outcome.changes[0].page, 0x1000);
        assert_eq!(tracker.hardware(0x1000), Some(Protect::ReadOnly));
        let outcome = tracker.want(0x2000, PAGE, Protect::ReadWrite).unwrap();
        assert_eq!(outcome.changes.len(), 1);
        assert_eq!(
            outcome.changes[0].page, 0x2000,
            "the change names the page it is for, not the region the page is in"
        );
        assert_eq!(
            tracker.hardware(0x1000),
            Some(Protect::ReadOnly),
            "the neighbour's change does not move this page"
        );
        assert_eq!(tracker.intended(0x1000), Some(Protect::ReadOnly));
        assert_eq!(tracker.intended(0x2000), Some(Protect::ReadWrite));
        assert_eq!(tracker.hardware(0x2000), Some(Protect::ReadWrite));
    }

    #[test]
    fn text_and_data_in_one_region_keep_their_own_protections() {
        let mut tracker = Tracker::new();
        tracker.want(0x1000, PAGE, Protect::ExecuteRead).unwrap();
        let second = tracker.want(0x2000, PAGE, Protect::ReadWrite).unwrap();
        assert_eq!(second.changes.len(), 1);
        assert_eq!(second.changes[0].page, 0x2000);
        assert_eq!(second.changes[0].protect, Protect::ReadWrite);
        assert_eq!(tracker.hardware(0x1000), Some(Protect::ExecuteRead));
        assert_eq!(tracker.hardware(0x2000), Some(Protect::ReadWrite));
        for (at, intended, told) in tracker.pages() {
            assert_eq!(
                Some(intended),
                told,
                "page 0x{at:x} was asked for {intended} and told {told:?}"
            );
        }
    }

    #[test]
    fn a_relro_page_is_read_only_while_the_page_beside_it_stays_writable() {
        let mut tracker = Tracker::new();
        tracker.want(0x1000, PAGE, Protect::ReadWrite).unwrap();
        tracker.want(0x2000, PAGE, Protect::ReadOnly).unwrap();
        assert_eq!(tracker.intended(0x2000), Some(Protect::ReadOnly));
        assert_eq!(
            tracker.hardware(0x2000),
            Some(Protect::ReadOnly),
            "the relro page is told read-only, and its neighbour being writable does not change that"
        );
        assert_eq!(tracker.hardware(0x1000), Some(Protect::ReadWrite));
    }

    #[test]
    fn a_repeated_request_for_what_a_page_already_holds_reports_no_change() {
        let mut tracker = Tracker::new();
        assert_eq!(
            tracker
                .want(0x1000, PAGE, Protect::ReadWrite)
                .unwrap()
                .changes
                .len(),
            1
        );
        assert!(
            tracker
                .want(0x1000, PAGE, Protect::ReadWrite)
                .unwrap()
                .changes
                .is_empty(),
            "the page already holds it, so the platform is not called again"
        );
        let outcome = tracker
            .want(GRANULARITY, PAGE, Protect::ExecuteRead)
            .unwrap();
        assert_eq!(outcome.changes.len(), 1);
        assert_eq!(outcome.changes[0].page, GRANULARITY);
        assert_eq!(outcome.changes[0].protect, Protect::ExecuteRead);
    }

    #[test]
    fn a_range_that_crosses_a_region_boundary_yields_one_change_per_page() {
        let mut tracker = Tracker::new();
        let outcome = tracker
            .want(GRANULARITY - PAGE, 2 * PAGE, Protect::ExecuteRead)
            .unwrap();
        assert_eq!(outcome.changes.len(), 2);
        assert_eq!(outcome.changes[0].page, GRANULARITY - PAGE);
        assert_eq!(outcome.changes[1].page, GRANULARITY);
        assert_eq!(
            tracker.intended(GRANULARITY - PAGE),
            Some(Protect::ExecuteRead)
        );
        assert_eq!(tracker.intended(GRANULARITY), Some(Protect::ExecuteRead));
        assert_eq!(tracker.intended(GRANULARITY + PAGE), None);
    }

    #[test]
    fn a_no_access_page_does_not_change_its_neighbour() {
        let mut tracker = Tracker::new();
        tracker.want(0x1000, PAGE, Protect::ReadOnly).unwrap();
        let outcome = tracker.want(0x2000, PAGE, Protect::NoAccess).unwrap();
        assert_eq!(outcome.changes.len(), 1);
        assert_eq!(outcome.changes[0].protect, Protect::NoAccess);
        assert_eq!(tracker.hardware(0x1000), Some(Protect::ReadOnly));
        assert_eq!(tracker.hardware(0x2000), Some(Protect::NoAccess));
    }

    #[test]
    fn a_range_that_would_wrap_is_refused_and_names_nothing() {
        let mut tracker = Tracker::new();
        let refused = tracker.want(u64::MAX - PAGE, 2 * PAGE, Protect::ReadWrite);
        match refused {
            Err(super::Error::RangeOverflow { address, size }) => {
                assert_eq!(address, u64::MAX - PAGE);
                assert_eq!(size, 2 * PAGE);
            }
            other => panic!("expected a range overflow, got {:?}", other),
        }
        assert_eq!(tracker.hardware(u64::MAX - PAGE), None, "nothing was named");
    }

    #[test]
    fn an_empty_range_changes_nothing() {
        let mut tracker = Tracker::new();
        assert!(tracker
            .want(0x1000, 0, Protect::ReadWrite)
            .unwrap()
            .changes
            .is_empty());
        assert_eq!(tracker.hardware(0x1000), None);
    }

    #[test]
    fn every_named_page_is_told_exactly_what_it_was_asked_for() {
        let mut tracker = Tracker::new();
        tracker.want(0x1000, PAGE, Protect::ExecuteRead).unwrap();
        tracker.want(0x2000, PAGE, Protect::ReadOnly).unwrap();
        tracker.want(0x3000, PAGE, Protect::ReadWrite).unwrap();
        let pages: Vec<_> = tracker.pages().collect();
        assert_eq!(pages.len(), 3);
        for (at, intended, told) in pages {
            assert_eq!(Some(intended), told, "page 0x{at:x}");
        }
    }
}
