//! Reading an ELF64 x86_64 shared object far enough to load it, and refusing anything else by name.
//!
//! Every refusal is a named error rather than a default: a relocation kind this loader does not apply, a
//! symbol it cannot resolve, a `DT_REL` table where it reads `RELA`, a GNU-hash-only object where it reads the
//! System V hash for the symbol count. docs/PLAN-M6.md's A1 lists a load that only works when the image
//! happens to land where we guessed as a failure, so the base is a parameter everywhere and no address is
//! assumed.

use crate::protect::Protect;

pub const PT_LOAD: u32 = 1;
pub const PT_DYNAMIC: u32 = 2;
pub const PT_TLS: u32 = 7;
pub const PT_GNU_RELRO: u32 = 0x6474_e552;

pub const PF_X: u32 = 1;
pub const PF_W: u32 = 2;
pub const PF_R: u32 = 4;

pub const STT_TLS: u8 = 6;

const DT_NULL: i64 = 0;
const DT_PLTRELSZ: i64 = 2;
const DT_HASH: i64 = 4;
const DT_STRTAB: i64 = 5;
const DT_SYMTAB: i64 = 6;
const DT_RELA: i64 = 7;
const DT_RELASZ: i64 = 8;
const DT_RELAENT: i64 = 9;
const DT_SYMENT: i64 = 11;
const DT_INIT: i64 = 12;
const DT_REL: i64 = 17;
const DT_RELSZ: i64 = 18;
const DT_PLTREL: i64 = 20;
const DT_JMPREL: i64 = 23;
const DT_INIT_ARRAY: i64 = 25;
const DT_INIT_ARRAYSZ: i64 = 27;

const R_X86_64_64: u32 = 1;
const R_X86_64_GLOB_DAT: u32 = 6;
const R_X86_64_JUMP_SLOT: u32 = 7;
const R_X86_64_RELATIVE: u32 = 8;
const R_X86_64_DTPMOD64: u32 = 16;
const R_X86_64_DTPOFF64: u32 = 17;
const R_X86_64_TPOFF64: u32 = 18;

// The AArch64 kinds this parser maps. They are the ones a shared object of ours carries: an absolute word, the
// two symbol slots the dynamic linker fills, a base-relative word, and the three thread-local kinds.
const R_AARCH64_ABS64: u32 = 257;
const R_AARCH64_GLOB_DAT: u32 = 1025;
const R_AARCH64_JUMP_SLOT: u32 = 1026;
const R_AARCH64_RELATIVE: u32 = 1027;
const R_AARCH64_TLSDESC: u32 = 1031;
const R_AARCH64_TLS_DTPMOD: u32 = 1028;
const R_AARCH64_TLS_DTPREL: u32 = 1029;
const R_AARCH64_TLS_TPREL: u32 = 1030;

/// The machine a shared object was built for. Parsing knows both; executing knows one, so the callers that
/// execute keep asking for `Object::parse`, which accepts x86_64 only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Machine {
    X86_64,
    AArch64,
}

impl Machine {
    pub fn elf_number(self) -> u16 {
        match self {
            Machine::X86_64 => 62,
            Machine::AArch64 => 183,
        }
    }

    pub fn from_elf_number(number: u16) -> Option<Machine> {
        match number {
            62 => Some(Machine::X86_64),
            183 => Some(Machine::AArch64),
            _ => None,
        }
    }
}

/// What went wrong while reading the file. Each variant names the thing that was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    TooShort { at: u64, wanted: usize },
    NotElf,
    Class(u8),
    Encoding(u8),
    Machine(u16),
    Type(u16),
    ProgramHeaderSize(u64),
    NoDynamicSection,
    NoSymbolTable,
    NoStringTable,
    NoSystemVHash,
    SymbolEntrySize(u64),
    RelaEntrySize(u64),
    RelTablePresent,
    PltRelIsNotRela(u64),
    UnsupportedRelocation { kind: u32, at: u64, name: String },
    MissingTlsContext { at: u64, name: String },
    UnknownImport { name: String },
    NotMapped { at: u64 },
    RangeOverflow { at: u64, size: u64 },
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::TooShort { at, wanted } => write!(formatter, "the file ends before offset 0x{:x} ({} bytes)", at, wanted),
            Error::NotElf => write!(formatter, "not an ELF file"),
            Error::Class(class) => write!(formatter, "ELF class {} is not 64-bit", class),
            Error::Encoding(encoding) => write!(formatter, "ELF data encoding {} is not little-endian", encoding),
            Error::Machine(machine) => write!(formatter, "e_machine {} is not x86_64 (62)", machine),
            Error::Type(kind) => write!(formatter, "e_type {} is not ET_DYN (3)", kind),
            Error::ProgramHeaderSize(size) => write!(formatter, "e_phentsize {} is not 56", size),
            Error::NoDynamicSection => write!(formatter, "no PT_DYNAMIC: there is nothing to load"),
            Error::NoSymbolTable => write!(formatter, "no DT_SYMTAB: the object carries no dynamic symbol table"),
            Error::NoStringTable => write!(formatter, "no DT_STRTAB"),
            Error::NoSystemVHash => write!(formatter, "no DT_HASH: this loader reads the System V hash table for the symbol count, so a GNU-hash-only object is refused rather than guessed at"),
            Error::SymbolEntrySize(size) => write!(formatter, "DT_SYMENT {} is not 24", size),
            Error::RelaEntrySize(size) => write!(formatter, "DT_RELAENT {} is not 24", size),
            Error::RelTablePresent => write!(formatter, "DT_REL is present and this loader reads RELA relocations only"),
            Error::PltRelIsNotRela(kind) => write!(formatter, "DT_PLTREL {} is not DT_RELA (7)", kind),
            Error::RangeOverflow { at, size } => write!(
                formatter,
                "0x{:x} plus {} bytes does not fit in a 64-bit address",
                at, size
            ),
            Error::NotMapped { at } => write!(
                formatter,
                "virtual address 0x{at:x} is not inside any loadable segment, so it has no file offset"
            ),
            Error::UnknownImport { name } => write!(
                formatter,
                "a binding was supplied for {name}, which this object does not import"
            ),
            Error::MissingTlsContext { at, name } => write!(
                formatter,
                "the thread-local descriptor at 0x{:x} ({}) needs a thread's TLS block, and this image was not given one",
                at, name
            ),
            Error::UnsupportedRelocation { kind, at, name } => write!(
                formatter,
                "relocation type {} at 0x{:x} ({}) is one this loader does not apply",
                kind, at, name
            ),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub kind: u32,
    pub flags: u32,
    pub offset: u64,
    pub vaddr: u64,
    pub filesz: u64,
    pub memsz: u64,
    pub align: u64,
}

impl Segment {
    /// The protection the segment's flags ask for. A segment with no flags at all is not given execute.
    pub fn protect(&self) -> Protect {
        match (self.flags & PF_W != 0, self.flags & PF_X != 0) {
            (true, true) => Protect::ExecuteReadWrite,
            (true, false) => Protect::ReadWrite,
            (false, true) => Protect::ExecuteRead,
            (false, false) => Protect::ReadOnly,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub value: u64,
    pub size: u64,
    pub kind: u8,
    pub defined: bool,
}

/// One relocation, as the loader will apply it. The variants are the kinds it implements, so a file carrying
/// anything else fails to parse and is refused by name before a byte is mapped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Relocation {
    Relative {
        at: u64,
        addend: u64,
    },
    Absolute {
        at: u64,
        name: String,
        addend: i64,
    },
    Symbol {
        at: u64,
        name: String,
    },
    ModuleId {
        at: u64,
    },
    ModuleOffset {
        at: u64,
        name: String,
        addend: i64,
    },
    ThreadPointerOffset {
        at: u64,
        name: String,
        addend: i64,
    },
    /// A thread-local descriptor: a slot of two words, a resolver and an argument. The loader does not have a
    /// thread, so it can only write the static form, and only when the caller supplies the block offset.
    Descriptor {
        at: u64,
        name: String,
        addend: i64,
    },
}

impl Relocation {
    /// The address the relocation writes to, as the object states it.
    /// How many bytes a relocation writes. One place, because a probe that excludes a relocated byte has to exclude the
    /// bytes the loader actually wrote: every variant is written as a `u64` in `map.rs`, so this is 8 for all of them, and
    /// a variant that ever writes fewer bytes changes this rather than a window in a probe (docs/DECISIONS.md entry 685).
    pub fn width(&self) -> u64 {
        8
    }

    pub fn at(&self) -> u64 {
        match self {
            Relocation::Relative { at, .. }
            | Relocation::Absolute { at, .. }
            | Relocation::Symbol { at, .. }
            | Relocation::ModuleId { at }
            | Relocation::ModuleOffset { at, .. }
            | Relocation::ThreadPointerOffset { at, .. }
            | Relocation::Descriptor { at, .. } => *at,
        }
    }

    /// The symbol the relocation names, if it names one.
    pub fn name(&self) -> Option<&str> {
        match self {
            Relocation::Absolute { name, .. }
            | Relocation::Symbol { name, .. }
            | Relocation::ModuleOffset { name, .. }
            | Relocation::ThreadPointerOffset { name, .. }
            | Relocation::Descriptor { name, .. } => Some(name),
            Relocation::Relative { .. } | Relocation::ModuleId { .. } => None,
        }
    }
}

pub struct Object {
    pub bytes: Vec<u8>,
    /// The machine the file was built for, as its header says.
    pub machine: Machine,
    /// `e_entry`: the address the file asks to be entered at.
    pub entry: u64,
    pub segments: Vec<Segment>,
    pub dynamic: Vec<(i64, u64)>,
    pub symbols: Vec<Symbol>,
    pub relocations: Vec<Relocation>,
}

fn bytes_at(bytes: &[u8], at: u64, len: usize) -> Result<&[u8], Error> {
    let start = usize::try_from(at).map_err(|_| Error::TooShort { at, wanted: len })?;
    let end = start
        .checked_add(len)
        .ok_or(Error::TooShort { at, wanted: len })?;
    bytes
        .get(start..end)
        .ok_or(Error::TooShort { at, wanted: len })
}

fn u16_at(bytes: &[u8], at: u64) -> Result<u64, Error> {
    let slice = bytes_at(bytes, at, 2)?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]) as u64)
}

fn u32_at(bytes: &[u8], at: u64) -> Result<u64, Error> {
    let slice = bytes_at(bytes, at, 4)?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]) as u64)
}

fn u64_at(bytes: &[u8], at: u64) -> Result<u64, Error> {
    let slice = bytes_at(bytes, at, 8)?;
    let mut value = [0u8; 8];
    value.copy_from_slice(slice);
    Ok(u64::from_le_bytes(value))
}

impl Object {
    /// Parse a shared object built for x86_64. Every caller that loads or executes keeps using this, so a file
    /// for another machine is refused here rather than half understood.
    pub fn parse(bytes: Vec<u8>) -> Result<Object, Error> {
        let object = Object::parse_any(bytes)?;
        if object.machine != Machine::X86_64 {
            return Err(Error::Machine(object.machine.elf_number()));
        }
        Ok(object)
    }

    /// Parse a shared object for either machine this crate knows how to read.
    pub fn parse_any(bytes: Vec<u8>) -> Result<Object, Error> {
        if bytes_at(&bytes, 0, 4)? != b"\x7fELF" {
            return Err(Error::NotElf);
        }
        if bytes[4] != 2 {
            return Err(Error::Class(bytes[4]));
        }
        if bytes[5] != 1 {
            return Err(Error::Encoding(bytes[5]));
        }
        let kind = u16_at(&bytes, 0x10)?;
        if kind != 3 {
            return Err(Error::Type(kind as u16));
        }
        let machine_number = u16_at(&bytes, 0x12)?;
        let machine = Machine::from_elf_number(machine_number as u16)
            .ok_or(Error::Machine(machine_number as u16))?;
        let entry = u64_at(&bytes, 0x18)?;
        let phoff = u64_at(&bytes, 0x20)?;
        let phentsize = u16_at(&bytes, 0x36)?;
        let phnum = u16_at(&bytes, 0x38)?;
        if phentsize != 56 {
            return Err(Error::ProgramHeaderSize(phentsize));
        }
        let mut segments = Vec::new();
        for index in 0..phnum {
            let at = index
                .checked_mul(phentsize)
                .and_then(|offset| phoff.checked_add(offset))
                .ok_or(Error::RangeOverflow {
                    at: phoff,
                    size: phentsize,
                })?;
            segments.push(Segment {
                kind: u32_at(&bytes, at)? as u32,
                flags: u32_at(&bytes, at + 4)? as u32,
                offset: u64_at(&bytes, at + 8)?,
                vaddr: u64_at(&bytes, at + 16)?,
                filesz: u64_at(&bytes, at + 32)?,
                memsz: u64_at(&bytes, at + 40)?,
                align: u64_at(&bytes, at + 48)?,
            });
        }
        let mut object = Object {
            bytes,
            machine,
            entry,
            segments,
            dynamic: Vec::new(),
            symbols: Vec::new(),
            relocations: Vec::new(),
        };
        object.read_dynamic()?;
        object.read_symbols()?;
        object.read_relocations()?;
        Ok(object)
    }

    fn read_dynamic(&mut self) -> Result<(), Error> {
        let segment = self
            .segments
            .iter()
            .find(|segment| segment.kind == PT_DYNAMIC)
            .copied()
            .ok_or(Error::NoDynamicSection)?;
        let mut at = segment.offset;
        let end = segment
            .offset
            .checked_add(segment.filesz)
            .ok_or(Error::RangeOverflow {
                at: segment.offset,
                size: segment.filesz,
            })?;
        // `end - at` rather than `at + 16`: the sum cannot wrap when it is the bound that is checked.
        while end.saturating_sub(at) >= 16 {
            let tag = u64_at(&self.bytes, at)? as i64;
            let value = u64_at(&self.bytes, at + 8)?;
            if tag == DT_NULL {
                break;
            }
            self.dynamic.push((tag, value));
            at += 16;
        }
        if self
            .dynamic
            .iter()
            .any(|(tag, _)| *tag == DT_REL || *tag == DT_RELSZ)
        {
            return Err(Error::RelTablePresent);
        }
        Ok(())
    }

    pub fn dynamic_value(&self, tag: i64) -> Option<u64> {
        self.dynamic
            .iter()
            .find(|(found, _)| *found == tag)
            .map(|(_, value)| *value)
    }

    /// The file offset a virtual address maps to, through the segment that holds it.
    pub fn file_offset(&self, vaddr: u64) -> Option<u64> {
        self.segments
            .iter()
            .find(|segment| {
                segment.kind == PT_LOAD
                    && vaddr >= segment.vaddr
                    && segment
                        .vaddr
                        .checked_add(segment.filesz)
                        .is_some_and(|end| vaddr < end)
            })
            .and_then(|segment| segment.offset.checked_add(vaddr - segment.vaddr))
    }

    fn string_at(&self, strtab: u64, index: u64) -> Option<String> {
        let at = self.file_offset(strtab.checked_add(index)?)?;
        let bytes = self.bytes.get(at as usize..)?;
        let end = bytes.iter().position(|byte| *byte == 0)?;
        Some(String::from_utf8_lossy(&bytes[..end]).into_owned())
    }

    fn read_symbols(&mut self) -> Result<(), Error> {
        let symtab = self.dynamic_value(DT_SYMTAB).ok_or(Error::NoSymbolTable)?;
        let strtab = self.dynamic_value(DT_STRTAB).ok_or(Error::NoStringTable)?;
        let syment = self.dynamic_value(DT_SYMENT).unwrap_or(24);
        if syment != 24 {
            return Err(Error::SymbolEntrySize(syment));
        }
        let hash = self.dynamic_value(DT_HASH).ok_or(Error::NoSystemVHash)?;
        // Every address in the dynamic section is a virtual address, and a virtual address is only a file
        // offset when the segment holding it starts at the same place in both. The B3 fixture's tables live in
        // a segment that does not, which is how this was found: the count was read from the middle of the file
        // and the run stopped on a short read.
        let hash_at = self
            .file_offset(hash)
            .ok_or(Error::NotMapped { at: hash })?;
        let count = u32_at(&self.bytes, hash_at + 4)?;
        for index in 0..count {
            let symbol_at = symtab + index * syment;
            let at = self
                .file_offset(symbol_at)
                .ok_or(Error::NotMapped { at: symbol_at })?;
            let name_index = u32_at(&self.bytes, at)?;
            let info = bytes_at(&self.bytes, at + 4, 1)?[0];
            let shndx = u16_at(&self.bytes, at + 6)?;
            let value = u64_at(&self.bytes, at + 8)?;
            let size = u64_at(&self.bytes, at + 16)?;
            let name = if name_index == 0 {
                String::new()
            } else {
                self.string_at(strtab, name_index).unwrap_or_default()
            };
            self.symbols.push(Symbol {
                name,
                value,
                size,
                kind: info & 0xf,
                defined: shndx != 0,
            });
        }
        Ok(())
    }

    fn read_relocations(&mut self) -> Result<(), Error> {
        let relaent = self.dynamic_value(DT_RELAENT).unwrap_or(24);
        if relaent != 24 {
            return Err(Error::RelaEntrySize(relaent));
        }
        let mut tables: Vec<(u64, u64)> = Vec::new();
        if let (Some(at), Some(size)) = (self.dynamic_value(DT_RELA), self.dynamic_value(DT_RELASZ))
        {
            tables.push((at, size));
        }
        if let (Some(at), Some(size)) = (
            self.dynamic_value(DT_JMPREL),
            self.dynamic_value(DT_PLTRELSZ),
        ) {
            let kind = self.dynamic_value(DT_PLTREL).unwrap_or(7);
            if kind != 7 {
                return Err(Error::PltRelIsNotRela(kind));
            }
            tables.push((at, size));
        }
        for (table, size) in tables {
            // The table's address is a virtual address, so it goes through the segment that holds it, the same
            // way the hash table and the symbol table do above.
            let mut at = self
                .file_offset(table)
                .ok_or(Error::NotMapped { at: table })?;
            let end = table
                .checked_add(size)
                .ok_or(Error::RangeOverflow { at: table, size })?
                .checked_sub(table - at)
                .ok_or(Error::RangeOverflow { at: table, size })?;
            while end.saturating_sub(at) >= 24 {
                let offset = u64_at(&self.bytes, at)?;
                let info = u64_at(&self.bytes, at + 8)?;
                let addend = u64_at(&self.bytes, at + 16)? as i64;
                let kind = (info & 0xffff_ffff) as u32;
                let symbol = (info >> 32) as usize;
                let name = self
                    .symbols
                    .get(symbol)
                    .map(|symbol| symbol.name.clone())
                    .unwrap_or_default();
                let relocation = match (self.machine, kind) {
                    (Machine::AArch64, R_AARCH64_RELATIVE) => Relocation::Relative {
                        at: offset,
                        addend: addend as u64,
                    },
                    (Machine::AArch64, R_AARCH64_ABS64) => Relocation::Absolute {
                        at: offset,
                        name,
                        addend,
                    },
                    (Machine::AArch64, R_AARCH64_GLOB_DAT)
                    | (Machine::AArch64, R_AARCH64_JUMP_SLOT) => {
                        Relocation::Symbol { at: offset, name }
                    }
                    (Machine::AArch64, R_AARCH64_TLS_DTPMOD) => Relocation::ModuleId { at: offset },
                    (Machine::AArch64, R_AARCH64_TLS_DTPREL) => Relocation::ModuleOffset {
                        at: offset,
                        name,
                        addend,
                    },
                    (Machine::AArch64, R_AARCH64_TLSDESC) => Relocation::Descriptor {
                        at: offset,
                        name,
                        addend,
                    },
                    (Machine::AArch64, R_AARCH64_TLS_TPREL) => Relocation::ThreadPointerOffset {
                        at: offset,
                        name,
                        addend,
                    },
                    (Machine::AArch64, other) => {
                        return Err(Error::UnsupportedRelocation {
                            kind: other,
                            at: offset,
                            name,
                        })
                    }
                    (Machine::X86_64, kind) => match kind {
                        R_X86_64_RELATIVE => Relocation::Relative {
                            at: offset,
                            addend: addend as u64,
                        },
                        R_X86_64_64 => Relocation::Absolute {
                            at: offset,
                            name,
                            addend,
                        },
                        R_X86_64_GLOB_DAT | R_X86_64_JUMP_SLOT => {
                            Relocation::Symbol { at: offset, name }
                        }
                        R_X86_64_DTPMOD64 => Relocation::ModuleId { at: offset },
                        R_X86_64_DTPOFF64 => Relocation::ModuleOffset {
                            at: offset,
                            name,
                            addend,
                        },
                        R_X86_64_TPOFF64 => Relocation::ThreadPointerOffset {
                            at: offset,
                            name,
                            addend,
                        },
                        other => {
                            return Err(Error::UnsupportedRelocation {
                                kind: other,
                                at: offset,
                                name,
                            })
                        }
                    },
                };
                self.relocations.push(relocation);
                at += 24;
            }
        }
        Ok(())
    }

    pub fn tls_segment(&self) -> Option<Segment> {
        self.segments
            .iter()
            .find(|segment| segment.kind == PT_TLS)
            .copied()
    }

    pub fn relro(&self) -> Option<Segment> {
        self.segments
            .iter()
            .find(|segment| segment.kind == PT_GNU_RELRO)
            .copied()
    }

    pub fn tls_symbols(&self) -> Vec<&Symbol> {
        self.symbols
            .iter()
            .filter(|symbol| symbol.kind == STT_TLS && symbol.defined && !symbol.name.is_empty())
            .collect()
    }

    pub fn symbol(&self, name: &str) -> Option<&Symbol> {
        self.symbols
            .iter()
            .find(|symbol| symbol.defined && symbol.name == name)
    }

    pub fn imports(&self) -> Vec<String> {
        self.symbols
            .iter()
            .filter(|symbol| !symbol.defined && !symbol.name.is_empty())
            .map(|symbol| symbol.name.clone())
            .collect()
    }

    pub fn init(&self) -> Option<u64> {
        self.dynamic_value(DT_INIT)
    }

    pub fn init_array(&self) -> Option<(u64, u64)> {
        match (
            self.dynamic_value(DT_INIT_ARRAY),
            self.dynamic_value(DT_INIT_ARRAYSZ),
        ) {
            (Some(at), Some(size)) => Some((at, size)),
            _ => None,
        }
    }
}
