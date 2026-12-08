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
//! right, and so a probe can compare the two and print both. W^X is preserved where it can be: the union
//! never adds write to a page that asked for execute and never adds execute to a page that asked for write,
//! because a region whose pages disagree that far is refused instead of widened.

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

    /// The union of two pages' intents, which is the least a region can allow and still allow both. It is
    /// refused when the two disagree about write against execute, because a region cannot honour both and
    /// widening either way would be the loader deciding a policy question the ELF already answered.
    pub fn union(self, other: Protect) -> Result<Protect, Conflict> {
        if self == other {
            return Ok(self);
        }
        if !self.readable() || !other.readable() {
            return Ok(if self.readable() { self } else { other });
        }
        let write = self.writable() || other.writable();
        let execute = self.executable() || other.executable();
        match (write, execute) {
            (false, false) => Ok(Protect::ReadOnly),
            (false, true) => Ok(Protect::ExecuteRead),
            (true, false) => Ok(Protect::ReadWrite),
            (true, true) => Err(Conflict {
                left: self,
                right: other,
            }),
        }
    }
}

/// Two pages in one region that ask for write and execute separately: the region cannot honour both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Conflict {
    pub left: Protect,
    pub right: Protect,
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

    fn union(&self) -> Result<Option<Protect>, Conflict> {
        let mut union: Option<Protect> = None;
        for page in self.pages.iter().flatten() {
            union = Some(match union {
                None => *page,
                Some(current) => current.union(*page)?,
            });
        }
        Ok(union)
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
    pub fn want(
        &mut self,
        address: u64,
        size: u64,
        protect: Protect,
    ) -> Result<Vec<Change>, Conflict> {
        if size == 0 {
            return Ok(Vec::new());
        }
        let first = address / PAGE;
        let last = (address + size - 1) / PAGE;
        let mut previous: Vec<(u64, usize, Option<Protect>)> = Vec::new();
        let mut touched: Vec<u64> = Vec::new();
        for page in first..=last {
            let region_base = page * PAGE / GRANULARITY * GRANULARITY;
            let index = (page * PAGE % GRANULARITY / PAGE) as usize;
            let entry = self.regions.entry(region_base).or_insert_with(Region::new);
            previous.push((region_base, index, entry.pages[index]));
            entry.pages[index] = Some(protect);
            if !touched.contains(&region_base) {
                touched.push(region_base);
            }
        }
        let mut changes = Vec::new();
        for region_base in &touched {
            let region = self
                .regions
                .get(region_base)
                .expect("the region was just inserted");
            match region.union() {
                Ok(union) => {
                    let union = union.expect("a touched region has at least one page");
                    if Some(union) != region.hardware {
                        changes.push(Change {
                            region: *region_base,
                            protect: union,
                        });
                    }
                }
                Err(conflict) => {
                    // A refused call leaves the tracker as it was, so a caller that handles the error is not
                    // left with half a policy applied.
                    for (region, index, was) in previous {
                        if let Some(entry) = self.regions.get_mut(&region) {
                            entry.pages[index] = was;
                        }
                    }
                    return Err(conflict);
                }
            }
        }
        for change in &changes {
            if let Some(region) = self.regions.get_mut(&change.region) {
                region.hardware = Some(change.protect);
            }
        }
        Ok(changes)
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
        let changes = tracker.want(0x1000, PAGE, Protect::ReadOnly).unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(tracker.hardware(0x1000), Some(Protect::ReadOnly));
        let changes = tracker.want(0x2000, PAGE, Protect::ReadWrite).unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(tracker.hardware(0x1000), Some(Protect::ReadWrite));
        assert_eq!(tracker.intended(0x1000), Some(Protect::ReadOnly));
        assert_eq!(tracker.intended(0x2000), Some(Protect::ReadWrite));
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
                .len(),
            1
        );
        assert!(
            tracker
                .want(0x2000, PAGE, Protect::ReadOnly)
                .unwrap()
                .is_empty(),
            "the union did not move, so the hardware is not called"
        );
        assert!(tracker
            .want(0x3000, PAGE, Protect::ReadOnly)
            .unwrap()
            .is_empty());
        let changes = tracker
            .want(GRANULARITY, PAGE, Protect::ExecuteRead)
            .unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].region, GRANULARITY);
        assert_eq!(changes[0].protect, Protect::ExecuteRead);
    }

    #[test]
    fn a_range_that_crosses_a_region_boundary_yields_one_change_per_region() {
        let mut tracker = Tracker::new();
        let changes = tracker
            .want(GRANULARITY - PAGE, 2 * PAGE, Protect::ExecuteRead)
            .unwrap();
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].region, 0);
        assert_eq!(changes[1].region, GRANULARITY);
        assert_eq!(
            tracker.intended(GRANULARITY - PAGE),
            Some(Protect::ExecuteRead)
        );
        assert_eq!(tracker.intended(GRANULARITY), Some(Protect::ExecuteRead));
        assert_eq!(tracker.intended(GRANULARITY + PAGE), None);
    }

    #[test]
    fn write_against_execute_in_one_region_is_refused_rather_than_widened() {
        let mut tracker = Tracker::new();
        tracker.want(0x1000, PAGE, Protect::ReadWrite).unwrap();
        let refused = tracker.want(0x2000, PAGE, Protect::ExecuteRead);
        assert!(refused.is_err());
        assert_eq!(
            tracker.intended(0x2000),
            None,
            "a refused call leaves the tracker as it was"
        );
        assert_eq!(tracker.hardware(0x1000), Some(Protect::ReadWrite));
    }

    #[test]
    fn a_no_access_page_does_not_widen_its_neighbour() {
        let mut tracker = Tracker::new();
        tracker.want(0x1000, PAGE, Protect::ReadOnly).unwrap();
        let changes = tracker.want(0x2000, PAGE, Protect::NoAccess).unwrap();
        assert!(changes.is_empty());
        assert_eq!(tracker.hardware(0x2000), Some(Protect::ReadOnly));
    }

    #[test]
    fn an_empty_range_changes_nothing() {
        let mut tracker = Tracker::new();
        assert!(tracker
            .want(0x1000, 0, Protect::ReadWrite)
            .unwrap()
            .is_empty());
        assert_eq!(tracker.hardware(0x1000), None);
    }
}
