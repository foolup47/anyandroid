//! Per-page protection over a 64 KB allocation granularity.
//!
//! An ELF states its protections per page: `PT_LOAD` flags on 4 KB segment boundaries, `PT_GNU_RELRO` as a
//! page range to make read-only after relocation, and W^X as a rule about which pages may be both writable
//! and executable. Windows commits and protects memory at 64 KB allocation granularity, and a
//! `VirtualProtect` call that does not name a whole 64 KB region either fails or changes the protection of
//! pages the caller never named. So the loader keeps the intended protection of every 4 KB page and gives
//! the hardware the union of the pages in each 64 KB region, which is the emulation docs/PLAN-M6.md's A1
//! asks for rather than a rounding-down that would silently widen what a page allows.
//!
//! What the union costs is stated here so a caller cannot miss it: a read-only page next to a writable one
//! in the same region is readable *and writable* at the hardware, because the hardware has one protection
//! per region. The intent is kept per page so the loader's own answer to "what should this page be" is
//! right, and so a probe can compare the two and print both.
//!
//! A region that needs both write and execute is widened to read-write-execute and the widening is returned,
//! because that is what the union is and because every real object has text and data within one region: a
//! refusal there would be a loader that cannot load (docs/DECISIONS.md entry 120). What the caller must not do
//! is widen silently, so a widening is part of `want`'s return value rather than something to ask for
//! afterwards.

use std::collections::BTreeMap;

/// The page size an ELF's protections are expressed in.
pub const PAGE: u64 = 0x1000;
/// Windows allocation granularity: the unit a protection change has to name.
pub const GRANULARITY: u64 = 0x10000;
/// Pages per allocation-granularity region.
pub const PAGES_PER_REGION: usize = (GRANULARITY / PAGE) as usize;

/// The protection of a page or a region, named the way the question is asked rather than the way the
/// platform numbers it.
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

impl Protect {
    fn readable(self) -> bool {
        self != Protect::NoAccess
    }

    fn writable(self) -> bool {
        matches!(self, Protect::ReadWrite | Protect::ExecuteReadWrite)
    }

    fn executable(self) -> bool {
        matches!(self, Protect::ExecuteRead | Protect::ExecuteReadWrite)
    }

    /// The union of two pages' intents: the least protection that allows both. `ReadWrite` with `ExecuteRead`
    /// is `ExecuteReadWrite`, which is the widening a 64 KB region pays for holding text and data.
    pub fn union(self, other: Protect) -> Protect {
        if self == other {
            return self;
        }
        if !self.readable() || !other.readable() {
            return if self.readable() { self } else { other };
        }
        match (
            self.writable() || other.writable(),
            self.executable() || other.executable(),
        ) {
            (false, false) => Protect::ReadOnly,
            (false, true) => Protect::ExecuteRead,
            (true, false) => Protect::ReadWrite,
            (true, true) => Protect::ExecuteReadWrite,
        }
    }
}

/// A region that holds a protection neither of its pages asked for, with the pages that forced it. This is
/// printed on every load, because a load that widens silently is the failure entry 119 named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Widening {
    /// The 64 KB region's base address.
    pub region: u64,
    /// One page that forced it, and what it asked for.
    pub left: (u64, Protect),
    /// The other page that forced it.
    pub right: (u64, Protect),
    /// What the region is given as a result.
    pub protect: Protect,
}

impl std::fmt::Display for Widening {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "region 0x{:x} widened to {}: page 0x{:x} asked for {} and page 0x{:x} asked for {}",
            self.region, self.protect, self.left.0, self.left.1, self.right.0, self.right.1
        )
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

/// What one `want` call did: the hardware changes it needs, and every widening it produced.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub changes: Vec<Change>,
    pub widenings: Vec<Widening>,
}

/// One protection change the hardware has to be told about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    /// The 64 KB region's base address.
    pub region: u64,
    /// The protection to give the whole region.
    pub protect: Protect,
}

/// One 64 KB region's bookkeeping.
#[derive(Debug, Clone)]
struct Region {
    /// What each page in the region was asked for. `None` means the page was never named.
    pages: [Option<Protect>; PAGES_PER_REGION],
    /// What the hardware was last told for the region.
    hardware: Option<Protect>,
}

impl Region {
    fn new() -> Region {
        Region {
            pages: [None; PAGES_PER_REGION],
            hardware: None,
        }
    }

    fn union(&self, region_base: u64) -> (Option<Protect>, Vec<Widening>) {
        let mut merged: Option<Protect> = None;
        // The lowest-addressed page that asked for write and the lowest-addressed one that asked for execute,
        // each with its own intent. Naming them from the array rather than from the running union is the point:
        // the running union is what the region ends up with, and a page printed with it would be told it asked
        // for something it did not ask for.
        let mut writable: Option<(u64, Protect)> = None;
        let mut executable: Option<(u64, Protect)> = None;
        for (index, page) in self.pages.iter().enumerate() {
            let Some(protect) = *page else { continue };
            let address = region_base + index as u64 * PAGE;
            merged = Some(match merged {
                None => protect,
                Some(union) => union.union(protect),
            });
            if protect.writable() && writable.is_none() {
                writable = Some((address, protect));
            }
            if protect.executable() && executable.is_none() {
                executable = Some((address, protect));
            }
        }
        let mut widenings = Vec::new();
        if let (Some(protect), Some(left), Some(right)) = (merged, executable, writable) {
            // Neither page asked for the region's protection on its own, so the region holds one nobody asked
            // for and the two pages that forced it are named with what each of them did ask for.
            if left.1 != protect && right.1 != protect {
                widenings.push(Widening {
                    region: region_base,
                    left,
                    right,
                    protect,
                });
            }
        }
        (merged, widenings)
    }
}

/// The intended protection of every 4 KB page the loader has named, and what each 64 KB region was told.
#[derive(Debug, Default)]
pub struct Tracker {
    regions: BTreeMap<u64, Region>,
}

impl Tracker {
    pub fn new() -> Tracker {
        Tracker::default()
    }

    /// Record that `address .. address + size` should have `protect`, and return the hardware changes that
    /// makes true. An unaligned range covers only the pages it touches, which is the point of keeping the
    /// intent per page: the pages outside the range keep what they were given.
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
        let mut touched: Vec<u64> = Vec::new();
        for page in first..=last {
            let region_base = page * PAGE / GRANULARITY * GRANULARITY;
            let index = (page * PAGE % GRANULARITY / PAGE) as usize;
            let entry = self.regions.entry(region_base).or_insert_with(Region::new);
            entry.pages[index] = Some(protect);
            if !touched.contains(&region_base) {
                touched.push(region_base);
            }
        }
        let mut outcome = Outcome::default();
        for region_base in &touched {
            let region = self
                .regions
                .get(region_base)
                .expect("the region was just inserted");
            let (union, widenings) = region.union(*region_base);
            outcome.widenings.extend(widenings);
            if let Some(union) = union {
                if Some(union) != region.hardware {
                    outcome.changes.push(Change {
                        region: *region_base,
                        protect: union,
                    });
                }
            }
        }
        for change in &outcome.changes {
            if let Some(region) = self.regions.get_mut(&change.region) {
                region.hardware = Some(change.protect);
            }
        }
        Ok(outcome)
    }

    /// What the page containing `address` was asked for, if it was ever named.
    pub fn intended(&self, address: u64) -> Option<Protect> {
        let region = self.regions.get(&(address / GRANULARITY * GRANULARITY))?;
        region.pages[(address % GRANULARITY / PAGE) as usize]
    }

    /// What the hardware was last told for the region containing `address`.
    pub fn hardware(&self, address: u64) -> Option<Protect> {
        self.regions
            .get(&(address / GRANULARITY * GRANULARITY))?
            .hardware
    }

    /// Every region the tracker knows about, with the protection the hardware holds there.
    pub fn regions(&self) -> impl Iterator<Item = (u64, Protect)> + '_ {
        self.regions
            .iter()
            .filter_map(|(base, region)| region.hardware.map(|protect| (*base, protect)))
    }
}

#[cfg(test)]
mod tests {
    use super::{Protect, Tracker, GRANULARITY, PAGE};

    #[test]
    fn two_pages_in_one_region_get_the_union_and_keep_their_own_intent() {
        let mut tracker = Tracker::new();
        let outcome = tracker.want(0x1000, PAGE, Protect::ReadOnly).unwrap();
        assert_eq!(outcome.changes.len(), 1);
        assert!(
            outcome.widenings.is_empty(),
            "read-only and read-write need no protection neither asked for"
        );
        assert_eq!(tracker.hardware(0x1000), Some(Protect::ReadOnly));
        let outcome = tracker.want(0x2000, PAGE, Protect::ReadWrite).unwrap();
        assert_eq!(outcome.changes.len(), 1);
        assert!(outcome.widenings.is_empty());
        assert_eq!(tracker.hardware(0x1000), Some(Protect::ReadWrite));
        assert_eq!(tracker.intended(0x1000), Some(Protect::ReadOnly));
        assert_eq!(tracker.intended(0x2000), Some(Protect::ReadWrite));
    }

    #[test]
    fn text_and_data_in_one_region_widen_it_and_the_widening_names_both_pages() {
        let mut tracker = Tracker::new();
        let first = tracker.want(0x1000, PAGE, Protect::ExecuteRead).unwrap();
        assert!(first.widenings.is_empty());
        let second = tracker.want(0x2000, PAGE, Protect::ReadWrite).unwrap();
        assert_eq!(second.changes.len(), 1);
        assert_eq!(second.changes[0].protect, Protect::ExecuteReadWrite);
        assert_eq!(second.widenings.len(), 1);
        let widening = second.widenings[0];
        assert_eq!(widening.region, 0);
        assert_eq!(widening.left, (0x1000, Protect::ExecuteRead));
        assert_eq!(widening.right, (0x2000, Protect::ReadWrite));
        assert_eq!(widening.protect, Protect::ExecuteReadWrite);
        assert_eq!(
            widening.to_string(),
            "region 0x0 widened to read-write-execute: page 0x1000 asked for read-execute and page 0x2000 asked for read-write"
        );
        assert_eq!(
            tracker.intended(0x1000),
            Some(Protect::ExecuteRead),
            "the intent is not widened with the region"
        );
        assert_eq!(tracker.hardware(0x1000), Some(Protect::ExecuteReadWrite));
    }

    #[test]
    fn a_relro_page_keeps_its_intent_while_the_region_is_writable() {
        let mut tracker = Tracker::new();
        tracker.want(0x1000, PAGE, Protect::ReadWrite).unwrap();
        tracker.want(0x2000, PAGE, Protect::ReadOnly).unwrap();
        assert_eq!(tracker.intended(0x2000), Some(Protect::ReadOnly));
        assert_eq!(tracker.hardware(0x2000), Some(Protect::ReadWrite));
    }

    #[test]
    fn a_second_call_over_the_same_region_reports_no_change_when_the_union_holds() {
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
                .want(0x2000, PAGE, Protect::ReadOnly)
                .unwrap()
                .changes
                .is_empty(),
            "the union did not move, so the hardware is not called"
        );
        let outcome = tracker
            .want(GRANULARITY, PAGE, Protect::ExecuteRead)
            .unwrap();
        assert_eq!(outcome.changes.len(), 1);
        assert_eq!(outcome.changes[0].region, GRANULARITY);
        assert_eq!(outcome.changes[0].protect, Protect::ExecuteRead);
    }

    #[test]
    fn a_range_that_crosses_a_region_boundary_yields_one_change_per_region() {
        let mut tracker = Tracker::new();
        let outcome = tracker
            .want(GRANULARITY - PAGE, 2 * PAGE, Protect::ExecuteRead)
            .unwrap();
        assert_eq!(outcome.changes.len(), 2);
        assert_eq!(outcome.changes[0].region, 0);
        assert_eq!(outcome.changes[1].region, GRANULARITY);
        assert_eq!(
            tracker.intended(GRANULARITY - PAGE),
            Some(Protect::ExecuteRead)
        );
        assert_eq!(tracker.intended(GRANULARITY), Some(Protect::ExecuteRead));
        assert_eq!(tracker.intended(GRANULARITY + PAGE), None);
    }

    #[test]
    fn a_no_access_page_does_not_widen_its_neighbour() {
        let mut tracker = Tracker::new();
        tracker.want(0x1000, PAGE, Protect::ReadOnly).unwrap();
        let outcome = tracker.want(0x2000, PAGE, Protect::NoAccess).unwrap();
        assert!(outcome.changes.is_empty());
        assert!(outcome.widenings.is_empty());
        assert_eq!(tracker.hardware(0x2000), Some(Protect::ReadOnly));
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
    fn a_widening_names_each_page_by_what_it_asked_for_and_not_by_the_running_union() {
        let mut tracker = Tracker::new();
        tracker
            .want(0x1000, 0x1000, Protect::ExecuteRead)
            .expect("execute-read is allowed");
        tracker
            .want(0x2000, 0x1000, Protect::ReadOnly)
            .expect("read-only is allowed");
        let outcome = tracker
            .want(0x3000, 0x1000, Protect::ReadWrite)
            .expect("read-write is allowed");
        assert_eq!(outcome.widenings.len(), 1, "one region, one widening");
        assert_eq!(
            outcome.widenings[0].to_string(),
            "region 0x0 widened to read-write-execute: page 0x1000 asked for read-execute and page 0x3000 asked for read-write",
            "the middle page asked for read-only and is not named as if it had asked for execute"
        );
    }
}
