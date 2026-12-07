//! ELF64 x86_64 parsing: enough of the file to load it, and no more.
//!
//! The gate loads one object, and the point of the loader is that every number in it is ours rather than a
//! platform library's, so this parses the file itself: the program headers, the dynamic section, the symbol
//! table and the relocations. A relocation kind or an import the loader does not know is an error here, not a
//! guess there, so an object it cannot load is refused by name before anything is mapped.

use crate::tls::Layout;

pub const PT_LOAD: u32 = 1;
pub const PT_DYNAMIC: u32 = 2;
pub const PT_TLS: u32 = 7;

#[cfg_attr(not(windows), allow(dead_code))]
pub const PF_X: u32 = 1;
#[cfg_attr(not(windows), allow(dead_code))]
pub const PF_W: u32 = 2;
#[allow(dead_code)]
pub const PF_R: u32 = 4;

pub const STT_TLS: u8 = 6;

/// The one module id this loader registers. A guest asks for it through the DTPMOD64 value the loader writes.
#[cfg_attr(not(windows), allow(dead_code))]
pub const MODULE: usize = 1;

const DT_NULL: i64 = 0;
const DT_NEEDED: i64 = 1;
const DT_PLTRELSZ: i64 = 2;
const DT_HASH: i64 = 4;
const DT_STRTAB: i64 = 5;
const DT_SYMTAB: i64 = 6;
const DT_RELA: i64 = 7;
const DT_RELASZ: i64 = 8;
const DT_RELAENT: i64 = 9;
const DT_SYMENT: i64 = 11;
const DT_INIT: i64 = 12;
const DT_PLTREL: i64 = 20;
const DT_JMPREL: i64 = 23;
const DT_INIT_ARRAY: i64 = 25;
const DT_INIT_ARRAYSZ: i64 = 27;
const DT_REL: i64 = 17;
const DT_RELSZ: i64 = 18;

const R_X86_64_64: u32 = 1;
const R_X86_64_GLOB_DAT: u32 = 6;
const R_X86_64_JUMP_SLOT: u32 = 7;
const R_X86_64_RELATIVE: u32 = 8;
const R_X86_64_DTPMOD64: u32 = 16;
const R_X86_64_DTPOFF64: u32 = 17;
const R_X86_64_TPOFF64: u32 = 18;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    pub kind: u32,
    pub flags: u32,
    pub offset: u64,
    pub vaddr: u64,
    pub filesz: u64,
    pub memsz: u64,
    pub align: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub value: u64,
    pub size: u64,
    pub kind: u8,
    pub defined: bool,
}

/// One relocation, as the loader will apply it. The variants are the kinds the loader implements, so a file
/// carrying anything else does not parse: the refusal is in one place, before a byte is mapped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Relocation {
    /// `*at = base + addend`
    Relative { at: u64, addend: u64 },
    /// `*at = symbol + addend`
    Absolute { at: u64, name: String, addend: i64 },
    /// `*at = symbol`
    Symbol { at: u64, name: String },
    /// `*at = module id`
    ModuleId { at: u64 },
    /// `*at = symbol's offset inside its TLS block + addend`
    ModuleOffset { at: u64, name: String, addend: i64 },
    /// `*at = symbol's offset from the thread pointer + addend`
    ThreadPointerOffset { at: u64, name: String, addend: i64 },
}

impl Relocation {
    pub fn kind(&self) -> &'static str {
        match self {
            Relocation::Relative { .. } => "relative",
            Relocation::Absolute { .. } => "64",
            Relocation::Symbol { .. } => "symbol",
            Relocation::ModuleId { .. } => "dtpmod64",
            Relocation::ModuleOffset { .. } => "dtpoff64",
            Relocation::ThreadPointerOffset { .. } => "tpoff64",
        }
    }

    pub fn at(&self) -> u64 {
        match self {
            Relocation::Relative { at, .. }
            | Relocation::Absolute { at, .. }
            | Relocation::Symbol { at, .. }
            | Relocation::ModuleId { at }
            | Relocation::ModuleOffset { at, .. }
            | Relocation::ThreadPointerOffset { at, .. } => *at,
        }
    }

    /// The symbol this relocation names, if it names one.
    pub fn name(&self) -> Option<&str> {
        match self {
            Relocation::Absolute { name, .. }
            | Relocation::Symbol { name, .. }
            | Relocation::ModuleOffset { name, .. }
            | Relocation::ThreadPointerOffset { name, .. } => Some(name),
            _ => None,
        }
    }
}

pub struct Object {
    /// The file, kept so the loader can copy each segment out of it.
    pub bytes: Vec<u8>,
    pub segments: Vec<Segment>,
    pub dynamic: Vec<(i64, u64)>,
    pub symbols: Vec<Symbol>,
    pub relocations: Vec<Relocation>,
}

fn slice(bytes: &[u8], at: u64, len: usize) -> Result<&[u8], String> {
    let start = usize::try_from(at).map_err(|_| format!("offset {} is past the end of the file", at))?;
    let end = start
        .checked_add(len)
        .ok_or_else(|| format!("offset {} plus {} overflows", at, len))?;
    bytes
        .get(start..end)
        .ok_or_else(|| format!("offset {} plus {} runs past the end of the file", at, len))
}

fn u16_at(bytes: &[u8], at: u64) -> Result<u64, String> {
    let b = slice(bytes, at, 2)?;
    Ok(u16::from_le_bytes([b[0], b[1]]) as u64)
}

fn u32_at(bytes: &[u8], at: u64) -> Result<u64, String> {
    let b = slice(bytes, at, 4)?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as u64)
}

fn u64_at(bytes: &[u8], at: u64) -> Result<u64, String> {
    let b = slice(bytes, at, 8)?;
    let mut v = [0u8; 8];
    v.copy_from_slice(b);
    Ok(u64::from_le_bytes(v))
}

impl Object {
    pub fn parse(bytes: Vec<u8>) -> Result<Object, String> {
        if slice(&bytes, 0, 4)? != b"\x7fELF" {
            return Err("not an ELF file".to_string());
        }
        if bytes[4] != 2 {
            return Err(format!("ELF class {} is not 64-bit", bytes[4]));
        }
        if bytes[5] != 1 {
            return Err(format!("ELF data encoding {} is not little-endian", bytes[5]));
        }
        let machine = u16_at(&bytes, 0x12)?;
        if machine != 62 {
            return Err(format!("e_machine {} is not x86_64 (62)", machine));
        }
        let kind = u16_at(&bytes, 0x10)?;
        if kind != 3 {
            return Err(format!("e_type {} is not ET_DYN (3): this loader loads shared objects", kind));
        }
        let phoff = u64_at(&bytes, 0x20)?;
        let phentsize = u16_at(&bytes, 0x36)?;
        let phnum = u16_at(&bytes, 0x38)?;
        if phentsize != 56 {
            return Err(format!("e_phentsize {} is not 56", phentsize));
        }
        let mut segments = Vec::new();
        for index in 0..phnum {
            let at = phoff + index * phentsize;
            segments.push(Segment {
                kind: u32_at(&bytes, at)?.try_into().unwrap_or(u32::MAX),
                flags: u32_at(&bytes, at + 4)?.try_into().unwrap_or(0),
                offset: u64_at(&bytes, at + 8)?,
                vaddr: u64_at(&bytes, at + 16)?,
                filesz: u64_at(&bytes, at + 32)?,
                memsz: u64_at(&bytes, at + 40)?,
                align: u64_at(&bytes, at + 48)?,
            });
        }
        let mut object = Object {
            bytes,
            segments,
            dynamic: Vec::new(),
            symbols: Vec::new(),
            relocations: Vec::new(),
        };
        object.parse_dynamic()?;
        object.parse_symbols()?;
        object.parse_relocations()?;
        Ok(object)
    }

    fn parse_dynamic(&mut self) -> Result<(), String> {
        let segment = self
            .segments
            .iter()
            .find(|s| s.kind == PT_DYNAMIC)
            .copied()
            .ok_or_else(|| "no PT_DYNAMIC: there is no dynamic section to load".to_string())?;
        let mut at = segment.offset;
        let end = segment.offset + segment.filesz;
        while at + 16 <= end {
            let tag = u64_at(&self.bytes, at)? as i64;
            let value = u64_at(&self.bytes, at + 8)?;
            if tag == DT_NULL {
                break;
            }
            self.dynamic.push((tag, value));
            at += 16;
        }
        for unwanted in [DT_REL, DT_RELSZ] {
            if self.dynamic.iter().any(|(tag, _)| *tag == unwanted) {
                return Err(format!(
                    "DT_{} is present and this loader reads RELA relocations only",
                    if unwanted == DT_REL { "REL" } else { "RELSZ" }
                ));
            }
        }
        Ok(())
    }

    pub fn dynamic_value(&self, tag: i64) -> Option<u64> {
        self.dynamic.iter().find(|(t, _)| *t == tag).map(|(_, v)| *v)
    }

    pub fn needed(&self) -> Vec<String> {
        let mut names = Vec::new();
        for (tag, value) in &self.dynamic {
            if *tag != DT_NEEDED {
                continue;
            }
            if let Some(name) = self.string_at(self.dynamic_value(DT_STRTAB).unwrap_or(0), *value) {
                names.push(name);
            }
        }
        names
    }

    /// The file offset of a virtual address, through the segment that maps it.
    pub fn file_offset(&self, vaddr: u64) -> Option<u64> {
        self.segments
            .iter()
            .find(|s| s.kind == PT_LOAD && vaddr >= s.vaddr && vaddr < s.vaddr + s.filesz)
            .map(|s| s.offset + (vaddr - s.vaddr))
    }

    pub fn string_at(&self, strtab: u64, index: u64) -> Option<String> {
        let at = self.file_offset(strtab.checked_add(index)?)?;
        let bytes = self.bytes.get(at as usize..)?;
        let end = bytes.iter().position(|b| *b == 0)?;
        Some(String::from_utf8_lossy(&bytes[..end]).into_owned())
    }

    fn parse_symbols(&mut self) -> Result<(), String> {
        let symtab = self
            .dynamic_value(DT_SYMTAB)
            .ok_or_else(|| "no DT_SYMTAB: the object carries no dynamic symbol table".to_string())?;
        let strtab = self
            .dynamic_value(DT_STRTAB)
            .ok_or_else(|| "no DT_STRTAB".to_string())?;
        let syment = self.dynamic_value(DT_SYMENT).unwrap_or(24);
        if syment != 24 {
            return Err(format!("DT_SYMENT {} is not 24", syment));
        }
        let hash = self
            .dynamic_value(DT_HASH)
            .ok_or_else(|| "no DT_HASH: this loader reads the System V hash table for the symbol count, and a GNU-hash-only object is refused by name rather than guessed at".to_string())?;
        let count = u32_at(&self.bytes, hash + 4)?;
        for index in 0..count {
            let at = symtab + index * syment;
            let name_index = u32_at(&self.bytes, at)?;
            let info = slice(&self.bytes, at + 4, 1)?[0];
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

    fn parse_relocations(&mut self) -> Result<(), String> {
        let relaent = self.dynamic_value(DT_RELAENT).unwrap_or(24);
        if relaent != 24 {
            return Err(format!("DT_RELAENT {} is not 24", relaent));
        }
        let mut tables: Vec<(u64, u64)> = Vec::new();
        if let (Some(at), Some(size)) = (self.dynamic_value(DT_RELA), self.dynamic_value(DT_RELASZ)) {
            tables.push((at, size));
        }
        if let (Some(at), Some(size)) = (self.dynamic_value(DT_JMPREL), self.dynamic_value(DT_PLTRELSZ)) {
            let kind = self.dynamic_value(DT_PLTREL).unwrap_or(7);
            if kind != 7 {
                return Err(format!("DT_PLTREL {} is not DT_RELA (7)", kind));
            }
            tables.push((at, size));
        }
        for (table, size) in tables {
            let mut at = table;
            let end = table + size;
            while at + 24 <= end {
                let offset = u64_at(&self.bytes, at)?;
                let info = u64_at(&self.bytes, at + 8)?;
                let addend = u64_at(&self.bytes, at + 16)? as i64;
                let kind = (info & 0xffff_ffff) as u32;
                let symbol_index = (info >> 32) as usize;
                let name = self
                    .symbols
                    .get(symbol_index)
                    .map(|s| s.name.clone())
                    .unwrap_or_default();
                let relocation = match kind {
                    R_X86_64_RELATIVE => Relocation::Relative { at: offset, addend: addend as u64 },
                    R_X86_64_64 => Relocation::Absolute { at: offset, name, addend },
                    R_X86_64_GLOB_DAT | R_X86_64_JUMP_SLOT => Relocation::Symbol { at: offset, name },
                    R_X86_64_DTPMOD64 => Relocation::ModuleId { at: offset },
                    R_X86_64_DTPOFF64 => Relocation::ModuleOffset { at: offset, name, addend },
                    R_X86_64_TPOFF64 => Relocation::ThreadPointerOffset { at: offset, name, addend },
                    other => {
                        return Err(format!(
                            "relocation type {} at 0x{:x} ({}) is one this loader does not apply",
                            other, offset, name
                        ))
                    }
                };
                self.relocations.push(relocation);
                at += 24;
            }
        }
        Ok(())
    }

    pub fn tls_segment(&self) -> Option<Segment> {
        self.segments.iter().find(|s| s.kind == PT_TLS).copied()
    }

    pub fn tls_layout(&self) -> Option<Layout> {
        self.tls_segment()
            .map(|s| Layout { memsz: s.memsz, align: s.align })
    }

    pub fn tls_symbols(&self) -> Vec<&Symbol> {
        self.symbols
            .iter()
            .filter(|s| s.kind == STT_TLS && s.defined && !s.name.is_empty())
            .collect()
    }

    pub fn symbol(&self, name: &str) -> Option<&Symbol> {
        self.symbols.iter().find(|s| s.defined && s.name == name)
    }

    /// Every symbol the object imports, by name, in the order the symbol table has them.
    pub fn imports(&self) -> Vec<String> {
        self.symbols
            .iter()
            .filter(|s| !s.defined && !s.name.is_empty())
            .map(|s| s.name.clone())
            .collect()
    }

    pub fn init(&self) -> Option<u64> {
        self.dynamic_value(DT_INIT)
    }

    pub fn init_array(&self) -> Option<(u64, u64)> {
        match (self.dynamic_value(DT_INIT_ARRAY), self.dynamic_value(DT_INIT_ARRAYSZ)) {
            (Some(at), Some(size)) => Some((at, size)),
            _ => None,
        }
    }
}
