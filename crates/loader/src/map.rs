//! Placing an object in memory and making its relocations true.
//!
//! The platform is behind [`Memory`] so that everything except the platform calls can be tested without one:
//! the mapping, the relocation arithmetic, the RELRO pass and the order of the constructors are all decided
//! here, and a fake that records what it was told is enough to check them. The base is chosen by the caller's
//! `Memory`, never assumed, because docs/PLAN-M6.md's A1 counts a load that only works where the image happens
//! to land as a failure.

use crate::elf::{self, Object, Relocation, Segment, PT_LOAD};
use crate::protect::{self, Protect, Tracker};

/// The memory a load needs, and the only thing the platform has to provide.
pub trait Memory {
    /// Reserve `size` bytes at a base of the provider's choosing and return that base.
    fn reserve(&mut self, size: u64) -> Result<u64, Error>;
    /// Copy `bytes` to `at`, which must be inside the reservation.
    fn write(&mut self, at: u64, bytes: &[u8]) -> Result<(), Error>;
    /// Read `into.len()` bytes from `at`, so the loader can see what its own relocations wrote.
    fn read(&self, at: u64, into: &mut [u8]) -> Result<(), Error>;
    /// Give `at .. at + size` the protection `protect`. `at` and `size` are allocation-granularity aligned,
    /// because that is the only shape a platform call can take.
    fn protect(&mut self, at: u64, size: u64, protect: Protect) -> Result<(), Error>;
}

#[derive(Debug)]
pub enum Error {
    Elf(elf::Error),
    Protect(protect::Error),
    /// The object has no `PT_LOAD` segment, so there is nothing to map.
    NoLoadSegments,
    /// A segment's virtual range does not fit in a 64-bit address once the base is added.
    AddressOverflow {
        vaddr: u64,
        size: u64,
    },
    /// The load bias plus an address the object names does not fit in a 64-bit address.
    BiasOverflow {
        base: u64,
        vaddr: u64,
    },
    /// A symbol's address plus a relocation's signed addend does not fit in a 64-bit address.
    AddendOverflow {
        base: u64,
        addend: i64,
    },
    /// A relocation names a symbol the caller's resolver does not know.
    Unresolved(String),
    /// The object carries a thread-local relocation, and there is no thread pointer to resolve it against.
    ThreadLocalRelocation,
    /// A page the object asked to make read-only could not be reached.
    RelroOutsideTheImage {
        vaddr: u64,
        size: u64,
    },
    /// The platform refused a call the load needed.
    Platform {
        call: &'static str,
        code: i64,
    },
    /// A read, a write or a protection change named memory this load did not reserve.
    NotReserved {
        at: u64,
        size: u64,
    },
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Elf(error) => write!(formatter, "{}", error),
            Error::Protect(error) => write!(formatter, "{}", error),
            Error::NoLoadSegments => write!(formatter, "the object has no PT_LOAD segment"),
            Error::ThreadLocalRelocation => write!(
                formatter,
                "a TPOFF64 relocation needs a thread pointer, and the thread-local layout is A0's subject rather than this loader's"
            ),
            Error::AddressOverflow { vaddr, size } => {
                write!(
                    formatter,
                    "0x{:x} plus {} bytes does not fit in a 64-bit address",
                    vaddr, size
                )
            }
            Error::AddendOverflow { base, addend } => write!(
                formatter,
                "0x{:x} plus the addend {} does not fit in a 64-bit address",
                base, addend
            ),
            Error::BiasOverflow { base, vaddr } => write!(
                formatter,
                "the load bias 0x{:x} plus the address 0x{:x} does not fit in a 64-bit address",
                base, vaddr
            ),
            Error::Unresolved(name) => write!(
                formatter,
                "the object imports {} and it was not resolved",
                name
            ),
            Error::RelroOutsideTheImage { vaddr, size } => {
                write!(
                    formatter,
                    "PT_GNU_RELRO at 0x{:x} plus {} bytes is outside every PT_LOAD",
                    vaddr, size
                )
            }
            Error::Platform { call, code } => {
                write!(formatter, "the platform's {} failed with code {}", call, code)
            }
            Error::NotReserved { at, size } => write!(
                formatter,
                "0x{:x} plus {} bytes is outside the reservation",
                at, size
            ),
        }
    }
}

impl std::error::Error for Error {}

impl From<elf::Error> for Error {
    fn from(error: elf::Error) -> Error {
        Error::Elf(error)
    }
}

impl From<protect::Error> for Error {
    fn from(error: protect::Error) -> Error {
        Error::Protect(error)
    }
}

/// A loaded object: where it landed, what has to run, and the protection bookkeeping the caller can ask about.
pub struct Loaded {
    pub base: u64,
    pub init: Option<u64>,
    pub init_array: Vec<u64>,
    pub protections: Tracker,
}

/// Map the object's `PT_LOAD` segments at their `p_vaddr`, apply every relocation, then make `PT_GNU_RELRO`
/// read-only through the tracker. `resolve` answers for the names the object imports.
/// The load bias plus an address the object names, refusing a sum that does not fit rather than wrapping to a
/// plausible wrong address.
fn bias(base: u64, vaddr: u64) -> Result<u64, Error> {
    base.checked_add(vaddr)
        .ok_or(Error::BiasOverflow { base, vaddr })
}

/// A symbol's address plus a relocation's signed addend, refused when the sum does not fit rather than wrapped
/// to a plausible wrong address. Two's complement, done in two directions so no signed intermediate is formed.
fn signed(base: u64, addend: i64) -> Result<u64, Error> {
    let sum = if addend >= 0 {
        base.checked_add(addend as u64)
    } else {
        base.checked_sub(addend.unsigned_abs())
    };
    sum.ok_or(Error::AddendOverflow { base, addend })
}

pub fn load(
    object: &Object,
    memory: &mut impl Memory,
    resolve: &dyn Fn(&str) -> Option<u64>,
) -> Result<Loaded, Error> {
    let loads: Vec<&Segment> = object
        .segments
        .iter()
        .filter(|segment| segment.kind == PT_LOAD)
        .collect();
    if loads.is_empty() {
        return Err(Error::NoLoadSegments);
    }
    let span = loads
        .iter()
        .map(|segment| {
            segment
                .vaddr
                .checked_add(segment.memsz)
                .ok_or(Error::AddressOverflow {
                    vaddr: segment.vaddr,
                    size: segment.memsz,
                })
        })
        .collect::<Result<Vec<u64>, Error>>()?
        .into_iter()
        .max()
        .unwrap_or(0);
    let span = span.checked_add(0xffff).ok_or(Error::AddressOverflow {
        vaddr: 0,
        size: span,
    })? & !0xffff;
    let base = memory.reserve(span.max(0x10000))?;

    let mut protections = Tracker::new();
    // The protections are applied after the copy and the relocations, not as each segment is placed: the first
    // `PT_LOAD` of an ordinary object is read-only, its neighbour is writable, and a platform call taken in
    // segment order would make a page read-only before the next segment was copied into it. The tracker is
    // asked as each segment is placed, so the intent per page is recorded in the order it happens; only the
    // platform calls wait.
    let mut changes: Vec<(u64, Protect)> = Vec::new();
    for segment in &loads {
        let from = segment.offset as usize;
        let to = segment
            .offset
            .checked_add(segment.filesz)
            .ok_or(elf::Error::RangeOverflow {
                at: segment.offset,
                size: segment.filesz,
            })? as usize;
        let bytes = object.bytes.get(from..to).ok_or(elf::Error::TooShort {
            at: segment.offset,
            wanted: segment.filesz as usize,
        })?;
        let at = bias(base, segment.vaddr)?;
        memory.write(at, bytes)?;
        // The copy, printed when a probe asks for it. The Windows run that reddened on a byte could say that the mapped
        // contents differed and nothing about which copy wrote them, so the numbers a reader needs are printed here rather
        // than inferred from the symptom: the file range, the destination, the page it falls in inside the reservation, how
        // far into that page it starts, and the two congruences the plan's A1 is about - the ELF's 4 KB page and Windows'
        // 64 KB granule (docs/DECISIONS.md entry 683). A destination one page off is what "the byte the previous page
        // holds" looks like, and these numbers say whether that is what happened.
        if std::env::var_os("ANYANDROID_TRACE_COPY").is_some() {
            eprintln!(
                "loader copy: segment vaddr {:#x} file[0x{:x}..0x{:x}] {} byte(s) -> {:#x} = base {:#x} + {:#x}, page {} of the reservation, {} byte(s) into that page, offset mod 4096 {} vaddr mod 4096 {}, offset mod 65536 {} vaddr mod 65536 {}",
                segment.vaddr,
                from,
                to,
                segment.filesz,
                at,
                base,
                segment.vaddr,
                at.saturating_sub(base) / 4096,
                at.saturating_sub(base) % 4096,
                segment.offset % 4096,
                segment.vaddr % 4096,
                segment.offset % 65536,
                segment.vaddr % 65536
            );
        }
        let outcome = protections.want(at, segment.memsz, segment.protect())?;
        for change in outcome.changes {
            changes.push((change.page, change.protect));
        }
    }

    for relocation in &object.relocations {
        let at = bias(base, relocation.at())?;
        let value = match relocation {
            Relocation::Relative { addend, .. } => bias(base, *addend)?,
            Relocation::Absolute { name, addend, .. } => {
                signed(symbol_address(object, base, resolve, name)?, *addend)?
            }
            Relocation::Symbol { name, .. } => symbol_address(object, base, resolve, name)?,
            Relocation::ModuleId { .. } => 1,
            Relocation::ModuleOffset { name, addend, .. } => {
                signed(symbol_value(object, name)?, *addend)?
            }
            Relocation::ThreadPointerOffset { .. } => return Err(Error::ThreadLocalRelocation),
            // A descriptor is two words and needs a thread's block; this mapper has none, and it refuses rather
            // than writing a slot that would read as a resolved variable at offset zero (docs/DECISIONS.md entry 206).
            Relocation::Descriptor { .. } => return Err(Error::ThreadLocalRelocation),
        };
        memory.write(at, &value.to_le_bytes())?;
        // The relocations, printed in the same form as the copies and behind the same variable. A probe that compares the
        // mapped bytes against the file's bytes is comparing against the unrelocated file, so the slots a relocation wrote
        // are bytes it must not compare - and without this list a reader cannot tell which of the two wrote a byte
        // (docs/DECISIONS.md entry 685).
        if std::env::var_os("ANYANDROID_TRACE_COPY").is_some() {
            eprintln!(
                "loader reloc: at {:#x} = base {:#x} + {:#x}, page {} of the reservation, value {:#018x}",
                at,
                base,
                relocation.at(),
                at.saturating_sub(base) / 4096,
                value
            );
        }
    }

    if let Some(relro) = object.relro() {
        let inside = loads.iter().any(|segment| {
            let segment_end = segment.vaddr.checked_add(segment.memsz);
            let relro_end = relro.vaddr.checked_add(relro.memsz);
            relro.vaddr >= segment.vaddr
                && relro_end.is_some()
                && segment_end.is_some()
                && relro_end <= segment_end
        });
        if !inside {
            return Err(Error::RelroOutsideTheImage {
                vaddr: relro.vaddr,
                size: relro.memsz,
            });
        }
        let outcome = protections.want(bias(base, relro.vaddr)?, relro.memsz, Protect::ReadOnly)?;
        for change in outcome.changes {
            changes.push((change.page, change.protect));
        }
    }

    // One call per page, with the protection that page ended at: the last change the tracker reported for it.
    // The unit is `PAGE` on both hosts - `mprotect`'s range and `VirtualProtect`'s region are both page-granular
    // inside a 64 KB reservation (docs/DECISIONS.md entry 305) - so a page the ELF makes read-only is read-only
    // even when the page beside it is writable and executable.
    let mut final_changes: Vec<(u64, Protect)> = Vec::new();
    for (page, protect) in changes {
        match final_changes.iter_mut().find(|(seen, _)| *seen == page) {
            Some(slot) => slot.1 = protect,
            None => final_changes.push((page, protect)),
        }
    }
    for (page, protect) in final_changes {
        memory.protect(page, protect::PAGE, protect)?;
    }

    let init = object.init().map(|at| base + at);
    let mut init_array = Vec::new();
    if let Some((at, size)) = object.init_array() {
        for index in 0..size / 8 {
            // Read back out of the mapped image, not out of the file: a relocation may have written the slot.
            let mut word = [0u8; 8];
            memory.read(base + at + index * 8, &mut word)?;
            let value = u64::from_le_bytes(word);
            if value != 0 {
                init_array.push(value);
            }
        }
    }
    Ok(Loaded {
        base,
        init,
        init_array,
        protections,
    })
}

fn symbol_value(object: &Object, name: &str) -> Result<u64, Error> {
    object
        .symbol(name)
        .map(|symbol| symbol.value)
        .ok_or_else(|| Error::Unresolved(name.to_string()))
}

fn symbol_address(
    object: &Object,
    base: u64,
    resolve: &dyn Fn(&str) -> Option<u64>,
    name: &str,
) -> Result<u64, Error> {
    if let Some(symbol) = object.symbol(name) {
        return Ok(base + symbol.value);
    }
    resolve(name).ok_or_else(|| Error::Unresolved(name.to_string()))
}

#[cfg(test)]
mod tests {
    use super::{load, Error, Memory};
    use crate::elf::Object;
    use crate::protect::Protect;

    const BASE: u64 = 0x1000_0000;

    /// A reservation the test owns, so the mapping is checked without a platform under it.
    struct Fake {
        bytes: Vec<u8>,
        protects: Vec<(u64, u64, Protect)>,
        /// Every call the loader made, in order, so a test can ask whether a protection was applied before a
        /// write that needed it.
        ops: Vec<String>,
    }

    impl Fake {
        fn new() -> Fake {
            Fake {
                bytes: Vec::new(),
                protects: Vec::new(),
                ops: Vec::new(),
            }
        }

        fn word(&self, vaddr: u64) -> u64 {
            let at = vaddr as usize;
            let mut word = [0u8; 8];
            word.copy_from_slice(&self.bytes[at..at + 8]);
            u64::from_le_bytes(word)
        }
    }

    impl Memory for Fake {
        fn reserve(&mut self, size: u64) -> Result<u64, Error> {
            self.bytes = vec![0u8; size as usize];
            Ok(BASE)
        }

        fn write(&mut self, at: u64, bytes: &[u8]) -> Result<(), Error> {
            self.ops.push(format!("write 0x{:x} {}", at, bytes.len()));
            let start = (at - BASE) as usize;
            self.bytes[start..start + bytes.len()].copy_from_slice(bytes);
            Ok(())
        }

        fn read(&self, at: u64, into: &mut [u8]) -> Result<(), Error> {
            let start = (at - BASE) as usize;
            into.copy_from_slice(&self.bytes[start..start + into.len()]);
            Ok(())
        }

        fn protect(&mut self, at: u64, size: u64, protect: Protect) -> Result<(), Error> {
            self.ops.push(format!("protect 0x{:x} {}", at, protect));
            self.protects.push((at, size, protect));
            Ok(())
        }
    }

    fn put(bytes: &mut [u8], at: usize, value: u64, width: usize) {
        for index in 0..width {
            bytes[at + index] = (value >> (8 * index)) as u8;
        }
    }

    fn header(bytes: &mut [u8], phnum: u64) {
        bytes[0..4].copy_from_slice(b"\x7fELF");
        bytes[4] = 2;
        bytes[5] = 1;
        put(bytes, 0x10, 3, 2);
        put(bytes, 0x12, 62, 2);
        put(bytes, 0x20, 64, 8);
        put(bytes, 0x36, 56, 2);
        put(bytes, 0x38, phnum, 2);
    }

    #[allow(clippy::too_many_arguments)]
    fn program_header(
        bytes: &mut [u8],
        index: usize,
        kind: u64,
        flags: u64,
        offset: u64,
        vaddr: u64,
        filesz: u64,
        memsz: u64,
    ) {
        let at = 64 + index * 56;
        put(bytes, at, kind, 4);
        put(bytes, at + 4, flags, 4);
        put(bytes, at + 8, offset, 8);
        put(bytes, at + 16, vaddr, 8);
        put(bytes, at + 32, filesz, 8);
        put(bytes, at + 40, memsz, 8);
    }

    /// A shared object with two `PT_LOAD` segments, a RELRO page inside the writable one, one RELATIVE, one
    /// JUMP_SLOT and one RELATIVE on a constructor slot, one defined and one imported symbol, and two
    /// constructors. Its text and its data are in the same 64 KB region, which is the shape that measured the
    /// refusal in entry 119 and the region-wide widening entries 120 and 304 recorded; entry 305 is the fix.
    fn sample() -> Vec<u8> {
        let mut bytes = vec![0u8; 0x2400];
        header(&mut bytes, 4);
        program_header(&mut bytes, 0, 1, 5, 0x1000, 0x1000, 0x100, 0x100);
        program_header(&mut bytes, 1, 1, 6, 0x2000, 0x2000, 0x200, 0x2000);
        program_header(&mut bytes, 2, 0x6474_e552, 4, 0x2000, 0x2000, 0x10, 0x10);
        program_header(&mut bytes, 3, 2, 4, 0x2200, 0x2200, 0x100, 0x100);

        for byte in bytes[0x1000..0x1100].iter_mut() {
            *byte = 0xaa;
        }
        put(&mut bytes, 0x1020, 0x1040, 8);
        put(&mut bytes, 0x1028, 0, 8);

        // strtab: "\0answer\0external\0"
        bytes[0x2090..0x2090 + 17].copy_from_slice(b"\0answer\0external\0");
        // symtab: null, a defined function at 0x1000, an import
        put(&mut bytes, 0x2040 + 24, 1, 4);
        bytes[0x2040 + 24 + 4] = 0x12;
        put(&mut bytes, 0x2040 + 24 + 6, 1, 2);
        put(&mut bytes, 0x2040 + 24 + 8, 0x1000, 8);
        put(&mut bytes, 0x2040 + 24 + 16, 4, 8);
        put(&mut bytes, 0x2040 + 48, 8, 4);
        bytes[0x2040 + 48 + 4] = 0x12;
        // hash: one bucket, three chains
        put(&mut bytes, 0x20c0, 1, 4);
        put(&mut bytes, 0x20c4, 3, 4);
        // rela: a RELATIVE at 0x2000 and a JUMP_SLOT on the import at 0x2008
        put(&mut bytes, 0x20e0, 0x2000, 8);
        put(&mut bytes, 0x20e0 + 8, 8, 8);
        put(&mut bytes, 0x20e0 + 16, 0x10, 8);
        put(&mut bytes, 0x20e8 + 16, 0x2008, 8);
        put(&mut bytes, 0x20e8 + 24, (2 << 32) | 7, 8);
        put(&mut bytes, 0x2110, 0x1020, 8);
        put(&mut bytes, 0x2118, 8, 8);
        put(&mut bytes, 0x2120, 0x1040, 8);

        let dynamic: [(u64, u64); 11] = [
            (4, 0x20c0),
            (5, 0x2090),
            (6, 0x2040),
            (11, 24),
            (7, 0x20e0),
            (8, 72),
            (9, 24),
            (12, 0x1010),
            (25, 0x1020),
            (27, 16),
            (0, 0),
        ];
        for (index, (tag, value)) in dynamic.iter().enumerate() {
            put(&mut bytes, 0x2200 + index * 16, *tag, 8);
            put(&mut bytes, 0x2208 + index * 16, *value, 8);
        }
        bytes
    }

    fn resolve_external(name: &str) -> Option<u64> {
        match name {
            "external" => Some(0xdead_beef),
            _ => None,
        }
    }

    #[test]
    fn the_segments_land_at_their_vaddr_and_the_relocations_are_true() {
        let object = Object::parse(sample()).expect("the sample parses");
        let mut memory = Fake::new();
        let loaded = load(&object, &mut memory, &resolve_external).expect("the sample loads");
        assert_eq!(loaded.base, BASE);
        assert_eq!(&memory.bytes[0x1000..0x1004], &[0xaa, 0xaa, 0xaa, 0xaa]);
        assert_eq!(
            memory.word(0x2000),
            BASE + 0x10,
            "the RELATIVE relocation is base plus its addend"
        );
        assert_eq!(
            memory.word(0x2008),
            0xdead_beef,
            "the JUMP_SLOT holds the resolver's address"
        );
        assert_eq!(loaded.init, Some(BASE + 0x1010));
        assert_eq!(
            loaded.init_array,
            vec![BASE + 0x1040],
            "the array is read back out of the mapped image"
        );
    }

    #[test]
    fn the_relro_page_is_read_only_while_its_region_holds_a_writable_page() {
        let object = Object::parse(sample()).expect("the sample parses");
        let mut memory = Fake::new();
        let loaded = load(&object, &mut memory, &resolve_external).expect("the sample loads");
        let relro = BASE + 0x2000;
        assert_eq!(loaded.protections.intended(relro), Some(Protect::ReadOnly));
        assert_eq!(
            loaded.protections.hardware(relro),
            Some(Protect::ReadOnly),
            "the relro page is told read-only, and the writable page beside it does not change that"
        );
        assert_eq!(
            memory
                .protects
                .iter()
                .filter(|(at, _, _)| *at == relro)
                .count(),
            1,
            "the relro page is handed to the platform on its own, once"
        );
        assert!(
            memory
                .protects
                .iter()
                .all(|(_, size, _)| *size == crate::protect::PAGE),
            "every protection change names one page, never a region"
        );
    }

    #[test]
    fn an_unresolved_import_is_refused_by_name() {
        let object = Object::parse(sample()).expect("the sample parses");
        let mut memory = Fake::new();
        match load(&object, &mut memory, &|_| None) {
            Err(Error::Unresolved(name)) => assert_eq!(name, "external"),
            Err(other) => panic!("expected an unresolved import, got {}", other),
            Ok(_) => panic!("expected an unresolved import, and the object loaded instead"),
        }
    }

    #[test]
    fn a_relocation_kind_the_loader_does_not_apply_is_refused_by_name() {
        let mut bytes = sample();
        put(&mut bytes, 0x20e0 + 8, 99, 8);
        match Object::parse(bytes) {
            Err(crate::elf::Error::UnsupportedRelocation { kind, at, .. }) => {
                assert_eq!(kind, 99);
                assert_eq!(at, 0x2000);
            }
            Err(other) => panic!("expected a refused relocation, got {}", other),
            Ok(_) => panic!("expected a refused relocation, and the file parsed instead"),
        }
    }

    #[test]
    fn every_segment_is_copied_before_any_protection_is_applied() {
        let object = Object::parse(sample()).expect("the sample parses");
        let mut memory = Fake::new();
        let loaded = load(&object, &mut memory, &resolve_external).expect("the sample loads");
        let first_protect = memory
            .ops
            .iter()
            .position(|op| op.starts_with("protect"))
            .expect("the load protects the region it wrote into");
        assert!(
            memory.ops[..first_protect]
                .iter()
                .all(|op| op.starts_with("write")),
            "a protection applied before the copy makes a region read-only before the segment beside it is \
             written, which is the fault the first real load produced: {:?}",
            memory.ops
        );
        assert!(
            memory.protects.len() > 1,
            "one call per page, not one per region: a region-wide call is what entry 304 measured"
        );
        let mut pages: Vec<u64> = memory.protects.iter().map(|(at, _, _)| *at).collect();
        pages.sort_unstable();
        pages.dedup();
        assert_eq!(
            pages.len(),
            memory.protects.len(),
            "a page is protected once, with the protection it ended at"
        );
        for (at, _, protect) in &memory.protects {
            assert_eq!(
                Some(*protect),
                loaded.protections.hardware(*at),
                "page 0x{at:x} was told {protect} and the tracker records something else"
            );
        }
    }
}
