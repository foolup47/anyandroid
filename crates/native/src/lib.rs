//! Loading an x86_64 ELF shared object into this process and calling into it (docs/DECISIONS.md
//! entry 82).
//!
//! What it does, and only this: read the header and the program headers, map the `PT_LOAD` segments,
//! apply the relocations the test object needs, find an exported symbol, and let the caller call it.
//!
//! What it refuses, and the refusal is part of the contract: any relocation other than the two below
//! is an error that names its type and offset; there is no Bionic, no JNI, no ARM, no Android object,
//! and no dynamic linker for a second module. It is the first increment of 6a and it is additive:
//! nothing in the product path calls it.

pub mod sys;

use std::fmt;

const PT_LOAD: u32 = 1;
const PT_DYNAMIC: u32 = 2;
const PT_TLS: u32 = 7;

const DT_NULL: i64 = 0;
const DT_RELA: i64 = 7;
const DT_RELASZ: i64 = 8;
const DT_RELAENT: i64 = 9;
const DT_HASH: i64 = 4;
const DT_STRTAB: i64 = 5;
const DT_SYMTAB: i64 = 6;
const DT_SYMENT: i64 = 11;

const R_X86_64_NONE: u32 = 0;
const R_X86_64_RELATIVE: u32 = 8;
const R_X86_64_TPOFF64: u32 = 18;

/// Symbol types this crate can answer for.
pub const STT_OBJECT: u8 = 1;
pub const STT_FUNC: u8 = 2;
pub const STT_TLS: u8 = 6;

/// How the object's own code is called, on every host.
///
/// The object is an x86_64 ELF file, so its code follows the System V ABI whatever host loaded it: the
/// first integer argument is read from `%rdi` and the result comes back in `%rax`. A Windows host's
/// own convention (`extern "C"` there) passes the first argument in `%rcx`, so a call typed that way
/// hands the object whatever `%rdi` happened to hold — the defect entry 83 records, which printed a
/// Windows heap address where the value written to the thread-local should have been.
///
/// These two types are the boundary, and they are the crate's because the ABI is the object's, not the
/// host's: every call into a loaded object goes through one of them, and the compiler moves the
/// argument into `%rdi`, saves the registers a System V callee may clobber but a Windows caller expects
/// preserved, and restores them. On a Linux host this is the convention `extern "C"` already names.
pub type SysV0 = unsafe extern "sysv64" fn() -> i64;
pub type SysV1 = unsafe extern "sysv64" fn(i64) -> i64;

#[derive(Debug)]
pub enum LoadError {
    NotElf(String),
    Unsupported(String),
    Relocation { kind: u32, offset: u64 },
    Symbol(String),
    System(String),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::NotElf(m) => write!(f, "not an x86_64 ELF shared object: {m}"),
            LoadError::Unsupported(m) => write!(f, "unsupported: {m}"),
            LoadError::Relocation { kind, offset } => write!(
                f,
                "relocation type {kind} at offset {offset:#x} is not one this loader handles"
            ),
            LoadError::Symbol(m) => write!(f, "symbol: {m}"),
            LoadError::System(m) => write!(f, "system: {m}"),
        }
    }
}

impl std::error::Error for LoadError {}

/// One `PT_LOAD` segment, as the file declares it and as it was mapped.
#[derive(Debug, Clone, Copy)]
pub struct Segment {
    pub index: usize,
    pub vaddr: u64,
    pub offset: u64,
    pub filesz: u64,
    pub memsz: u64,
    pub prot: u32,
    pub mapped_at: usize,
}

/// The `PT_TLS` segment: the image a new thread's block starts from.
#[derive(Debug, Clone, Copy)]
pub struct Tls {
    pub vaddr: u64,
    pub filesz: u64,
    pub memsz: u64,
    pub align: u64,
}

/// A loaded object: the address space it owns, the segments in it, and its thread-local block.
pub struct Image {
    pub path: String,
    pub bytes: usize,
    pub base: usize,
    pub size: usize,
    pub segments: Vec<Segment>,
    pub tls: Option<Tls>,
    /// The allocated thread-local block for this module, and the thread pointer it implies.
    pub tls_block: usize,
    pub tls_tp: usize,
    /// The dynamic section's virtual address, and the values read from it, for the report.
    pub dynamic: Vec<(i64, u64)>,
    /// Every relocation that was applied, as (type, offset), so the report can count them by type.
    pub relocations: Vec<(u32, u64)>,
}

impl Image {
    /// Load `data` (the object's bytes) and map it. `path` is only for messages and the report.
    pub fn load(path: &str, data: Vec<u8>) -> Result<Image, LoadError> {
        let bytes = data.len();
        let (phoff, phnum) = check_header(&data)?;
        let mut loads: Vec<(u32, u64, u64, u64, u64, u64)> = Vec::new(); // flags, off, vaddr, filesz, memsz, align
        let mut dynamic: Option<(u64, u64)> = None;
        let mut tls: Option<Tls> = None;
        for i in 0..phnum {
            let at = phoff + i * 56;
            let p_type = u32_at(&data, at)?;
            let p_flags = u32_at(&data, at + 4)?;
            let p_offset = u64_at(&data, at + 8)?;
            let p_vaddr = u64_at(&data, at + 16)?;
            let p_filesz = u64_at(&data, at + 32)?;
            let p_memsz = u64_at(&data, at + 40)?;
            let p_align = u64_at(&data, at + 48)?;
            match p_type {
                PT_LOAD => loads.push((p_flags, p_offset, p_vaddr, p_filesz, p_memsz, p_align)),
                PT_DYNAMIC => dynamic = Some((p_vaddr, p_memsz)),
                PT_TLS => {
                    tls = Some(Tls {
                        vaddr: p_vaddr,
                        filesz: p_filesz,
                        memsz: p_memsz,
                        align: p_align,
                    })
                }
                _ => {}
            }
        }
        if loads.is_empty() {
            return Err(LoadError::NotElf("no PT_LOAD segment".into()));
        }

        // One contiguous reservation covering every segment, so the object keeps its own layout.
        let page = 4096usize;
        let lo = loads
            .iter()
            .map(|l| (l.2 as usize) & !(page - 1))
            .min()
            .unwrap();
        let hi = loads
            .iter()
            .map(|l| sys::align_up((l.2 + l.4) as usize, page))
            .max()
            .unwrap();
        let size = hi - lo;
        let reserved = sys::reserve(size).map_err(LoadError::System)?;
        let base = reserved - lo;

        // Commit each segment writable, copy its file bytes, and leave the rest zero.
        let mut segments = Vec::new();
        for (index, (flags, off, vaddr, filesz, memsz, _align)) in loads.iter().enumerate() {
            let start = (*vaddr as usize) & !(page - 1);
            let end = sys::align_up((*vaddr + *memsz) as usize, page);
            sys::map_at(base + start, end - start, sys::PROT_READ | sys::PROT_WRITE)
                .map_err(LoadError::System)?;
            let dst = (base + *vaddr as usize) as *mut u8;
            let src = *off as usize;
            if *filesz > 0 {
                let take = (*filesz as usize).min(data.len().saturating_sub(src));
                if take < *filesz as usize {
                    return Err(LoadError::NotElf(format!(
                        "segment {index} needs {filesz} bytes at file offset {off}, the file has {}",
                        data.len().saturating_sub(src)
                    )));
                }
                unsafe { std::ptr::copy_nonoverlapping(data.as_ptr().add(src), dst, take) };
            }
            segments.push(Segment {
                index,
                vaddr: *vaddr,
                offset: *off,
                filesz: *filesz,
                memsz: *memsz,
                prot: prot_from_flags(*flags),
                mapped_at: base + *vaddr as usize,
            });
        }

        let mut image = Image {
            path: path.to_string(),
            bytes,
            base,
            size,
            segments,
            tls,
            tls_block: 0,
            tls_tp: 0,
            dynamic: Vec::new(),
            relocations: Vec::new(),
        };

        // The dynamic section, and the relocations it points at.
        if let Some((dvaddr, dsize)) = dynamic {
            let mut entries = Vec::new();
            let mut at = (image.base + dvaddr as usize) as *const u8;
            let mut left = dsize as usize;
            while left >= 16 {
                let tag = unsafe { std::ptr::read_unaligned(at as *const i64) };
                let val = unsafe { std::ptr::read_unaligned((at as *const u64).add(1)) };
                entries.push((tag, val));
                if tag == DT_NULL {
                    break;
                }
                at = unsafe { at.add(16) };
                left -= 16;
            }
            image.dynamic = entries;
            image.relocate()?;
        }

        // The thread-local block: this module's own image, and the thread pointer it implies.
        if let Some(t) = image.tls {
            // Variant II: the module's block sits below the thread pointer, and the thread pointer is
            // 16-byte aligned, so the block's start is derived from the thread pointer and not the
            // other way round. The relocation's offset is measured from the same place: the size used
            // here is the size used in relocate().
            let tls_size = sys::align_up(t.memsz as usize, (t.align as usize).max(1));
            let raw = sys::alloc(tls_size + 64).map_err(LoadError::System)?;
            let tp = sys::align_up(raw + tls_size, 16);
            let data_start = tp - tls_size;
            let src = (image.base + t.vaddr as usize) as *const u8;
            unsafe {
                std::ptr::copy_nonoverlapping(src, data_start as *mut u8, t.filesz as usize);
            }
            image.tls_block = data_start;
            image.tls_tp = tp;
        }

        // Now that the relocations are written, give each segment the protection it asked for.
        for s in &image.segments {
            let start = (s.vaddr as usize) & !(page - 1);
            let end = sys::align_up((s.vaddr + s.memsz) as usize, page);
            sys::protect(image.base + start, end - start, s.prot).map_err(LoadError::System)?;
        }
        Ok(image)
    }

    fn dynamic_value(&self, tag: i64) -> Option<u64> {
        self.dynamic
            .iter()
            .find(|(t, _)| *t == tag)
            .map(|(_, v)| *v)
    }

    /// Apply the relocations the object carries, and refuse every type this loader does not handle.
    fn relocate(&mut self) -> Result<(), LoadError> {
        let rela = match self.dynamic_value(DT_RELA) {
            Some(v) => v,
            None => return Ok(()),
        };
        let relasz = self.dynamic_value(DT_RELASZ).unwrap_or(0);
        let relaent = self.dynamic_value(DT_RELAENT).unwrap_or(24) as usize;
        let symtab = self.dynamic_value(DT_SYMTAB).unwrap_or(0);
        let syment = self.dynamic_value(DT_SYMENT).unwrap_or(24) as usize;
        let tls_size = match self.tls {
            Some(t) => sys::align_up(t.memsz as usize, (t.align as usize).max(1)),
            None => 0,
        };
        if relaent < 24 {
            return Err(LoadError::Unsupported(format!(
                "DT_RELAENT {relaent} is smaller than the 24-byte Elf64_Rela"
            )));
        }
        let count = (relasz as usize) / relaent;
        for i in 0..count {
            let at = self.base + rela as usize + i * relaent;
            let r_offset = unsafe { std::ptr::read_unaligned(at as *const u64) };
            let r_info = unsafe { std::ptr::read_unaligned((at as *const u64).add(1)) };
            let r_addend = unsafe { std::ptr::read_unaligned((at as *const i64).add(2)) };
            let kind = (r_info & 0xffff_ffff) as u32;
            let sym = (r_info >> 32) as usize;
            let where_ = (self.base + r_offset as usize) as *mut u64;
            self.relocations.push((kind, r_offset));
            match kind {
                R_X86_64_NONE => {}
                R_X86_64_RELATIVE => unsafe {
                    std::ptr::write_unaligned(
                        where_,
                        (self.base as u64).wrapping_add(r_addend as u64),
                    )
                },
                R_X86_64_TPOFF64 => {
                    if self.tls.is_none() {
                        return Err(LoadError::Unsupported(format!(
                            "a TPOFF64 relocation at {r_offset:#x} but the object has no PT_TLS"
                        )));
                    }
                    let sym_at = self.base + symtab as usize + sym * syment;
                    let st_value =
                        unsafe { std::ptr::read_unaligned((sym_at as *const u64).add(1)) };
                    // A TLS symbol's st_value is its offset inside the module's thread-local block,
                    // not a virtual address (ELF gABI, "Symbol Values"). Variant II puts the block
                    // below the thread pointer, so the offset the code uses is negative.
                    let tpoff = st_value as i64 - tls_size as i64;
                    unsafe {
                        std::ptr::write_unaligned(where_, (tpoff.wrapping_add(r_addend)) as u64)
                    };
                }
                other => {
                    return Err(LoadError::Relocation {
                        kind: other,
                        offset: r_offset,
                    })
                }
            }
        }
        Ok(())
    }

    /// Find an exported symbol by name, using the SysV hash table for the symbol count.
    ///
    /// The address is the one to call: the load base plus `st_value` for a function or object, and the
    /// thread-local block plus the symbol's offset inside it for a `TLS` symbol.
    pub fn symbol(&self, name: &str) -> Result<(usize, u8), LoadError> {
        let hash = self.dynamic_value(DT_HASH).ok_or_else(|| {
            LoadError::Unsupported("no DT_HASH: this loader has no GNU-hash reader".into())
        })?;
        let symtab = self
            .dynamic_value(DT_SYMTAB)
            .ok_or_else(|| LoadError::NotElf("no DT_SYMTAB".into()))?;
        let strtab = self
            .dynamic_value(DT_STRTAB)
            .ok_or_else(|| LoadError::NotElf("no DT_STRTAB".into()))?;
        let syment = self.dynamic_value(DT_SYMENT).unwrap_or(24) as usize;
        let nchain =
            unsafe { std::ptr::read_unaligned((self.base + hash as usize + 4) as *const u32) }
                as usize;
        for i in 0..nchain {
            let at = self.base + symtab as usize + i * syment;
            let st_name = unsafe { std::ptr::read_unaligned(at as *const u32) } as usize;
            let st_info = unsafe { std::ptr::read_unaligned((at as *const u8).add(4)) };
            let st_value = unsafe { std::ptr::read_unaligned((at as *const u64).add(1)) };
            if st_name == 0 {
                continue;
            }
            let name_at = (self.base + strtab as usize + st_name) as *const i8;
            let mut len = 0usize;
            unsafe {
                while *name_at.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(name_at as *const u8, len);
                if slice == name.as_bytes() {
                    let ty = st_info & 0xf;
                    let addr = if ty == STT_TLS {
                        if self.tls.is_none() {
                            return Err(LoadError::Symbol(format!(
                                "{name} is TLS but there is no PT_TLS"
                            )));
                        }
                        self.tls_block + st_value as usize
                    } else {
                        self.base + st_value as usize
                    };
                    return Ok((addr, ty));
                }
            }
        }
        Err(LoadError::Symbol(format!(
            "{name} is not exported by this object"
        )))
    }

    /// The address of an exported function that takes no argument, typed with the object's own
    /// calling convention (`SysV0`), which is the only way this crate lets its code be called.
    pub fn entry0(&self, name: &str) -> Result<SysV0, LoadError> {
        Ok(unsafe { std::mem::transmute::<usize, SysV0>(self.function(name)?) })
    }

    /// The address of an exported function that takes one integer argument (`SysV1`).
    pub fn entry1(&self, name: &str) -> Result<SysV1, LoadError> {
        Ok(unsafe { std::mem::transmute::<usize, SysV1>(self.function(name)?) })
    }

    fn function(&self, name: &str) -> Result<usize, LoadError> {
        let (at, ty) = self.symbol(name)?;
        if ty != STT_FUNC {
            return Err(LoadError::Symbol(format!(
                "{name} is st_info type {ty}, not a function, so it is not an entry point"
            )));
        }
        Ok(at)
    }

    /// The value stored at a symbol's address, for a `STT_OBJECT` or `TLS` symbol.
    pub fn read_u64(&self, addr: usize) -> u64 {
        unsafe { std::ptr::read_unaligned(addr as *const u64) }
    }
}

fn check_header(d: &[u8]) -> Result<(usize, usize), LoadError> {
    if d.len() < 64 || &d[0..4] != b"\x7fELF" {
        return Err(LoadError::NotElf("no ELF magic".into()));
    }
    if d[4] != 2 {
        return Err(LoadError::NotElf(format!(
            "class {} (this loader reads 64-bit only)",
            d[4]
        )));
    }
    if d[5] != 1 {
        return Err(LoadError::NotElf(format!(
            "data encoding {} (little-endian only)",
            d[5]
        )));
    }
    let e_type = u16_at(d, 16)?;
    if e_type != 3 {
        return Err(LoadError::NotElf(format!(
            "e_type {e_type} (a shared object is 3)"
        )));
    }
    let e_machine = u16_at(d, 18)?;
    if e_machine != 62 {
        return Err(LoadError::NotElf(format!(
            "e_machine {e_machine} (x86_64 is 62)"
        )));
    }
    let phoff = u64_at(d, 32)? as usize;
    let phentsize = u16_at(d, 54)? as usize;
    if phentsize < 56 {
        return Err(LoadError::NotElf(format!(
            "e_phentsize {phentsize} is too small"
        )));
    }
    let phnum = u16_at(d, 56)? as usize;
    if phoff + phnum * phentsize > d.len() {
        return Err(LoadError::NotElf(
            "the program headers run past the end of the file".into(),
        ));
    }
    Ok((phoff, phnum))
}

fn prot_from_flags(f: u32) -> u32 {
    let mut p = 0;
    if f & 4 != 0 {
        p |= sys::PROT_READ;
    }
    if f & 2 != 0 {
        p |= sys::PROT_WRITE;
    }
    if f & 1 != 0 {
        p |= sys::PROT_EXEC;
    }
    p
}

fn u16_at(d: &[u8], at: usize) -> Result<u16, LoadError> {
    d.get(at..at + 2)
        .map(|b| u16::from_le_bytes(b.try_into().unwrap()))
        .ok_or_else(|| LoadError::NotElf(format!("read past the end at {at}")))
}

fn u32_at(d: &[u8], at: usize) -> Result<u32, LoadError> {
    d.get(at..at + 4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .ok_or_else(|| LoadError::NotElf(format!("read past the end at {at}")))
}

fn u64_at(d: &[u8], at: usize) -> Result<u64, LoadError> {
    d.get(at..at + 8)
        .map(|b| u64::from_le_bytes(b.try_into().unwrap()))
        .ok_or_else(|| LoadError::NotElf(format!("read past the end at {at}")))
}
