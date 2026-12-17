//! Symbol tables, hash tables and symbol versions (docs/DECISIONS.md entry 87).
//!
//! A module is described by this struct once and read through it everywhere: the loader's own exported
//! symbols, the symbols another module resolves against it, and the version each reference names. Two
//! hash tables are read here because a real NDK-built object carries only `DT_GNU_HASH`, and a fixture
//! built the way this repository used to build them carries only `DT_HASH`.
//!
//! Nothing here maps memory or writes anything: it reads an image the loader has already mapped.

use std::fmt;

/// The dynamic tags this module reads. The rest are the loader's business.
pub const DT_HASH: i64 = 4;
pub const DT_STRTAB: i64 = 5;
pub const DT_SYMTAB: i64 = 6;
pub const DT_SYMENT: i64 = 11;
pub const DT_VERSYM: i64 = 0x6fff_fff0;
pub const DT_VERDEF: i64 = 0x6fff_fffc;
pub const DT_VERNEED: i64 = 0x6fff_fffe;
pub const DT_GNU_HASH: i64 = 0x6fff_fef5;

/// Symbol types this crate can answer for.
pub const STT_OBJECT: u8 = 1;
pub const STT_FUNC: u8 = 2;
pub const STT_TLS: u8 = 6;

/// Symbol bindings, the high four bits of `st_info`. The resolver distinguishes the global and weak
/// ones because ELF gives them different answers when nothing defines the name (docs/DECISIONS.md
/// entry 126): a global reference the process cannot satisfy fails the load, and a weak one resolves to
/// zero because the object itself said it can do without it.
pub const STB_LOCAL: u8 = 0;
pub const STB_GLOBAL: u8 = 1;
pub const STB_WEAK: u8 = 2;

/// The binding of a symbol, from `st_info`'s high four bits.
pub fn binding_of(st_info: u8) -> u8 {
    st_info >> 4
}

/// Which hash table the module carries, and the numbers it was read with. A module has one or the other
/// in practice; when it has both, the loader reads `DT_GNU_HASH`, which is what a real object is built
/// with, and says so.
#[derive(Debug, Clone, Copy)]
pub enum Hash {
    Sysv {
        nchain: usize,
    },
    Gnu {
        at: u64,
        nbuckets: usize,
        symoffset: usize,
        bloom: usize,
        shift: u32,
    },
}

impl fmt::Display for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Hash::Sysv { nchain } => write!(f, "DT_HASH (sysv), {nchain} symbols"),
            Hash::Gnu {
                nbuckets,
                symoffset,
                bloom,
                shift,
                ..
            } => write!(
                f,
                "DT_GNU_HASH (gnu), {nbuckets} buckets, symoffset {symoffset}, {bloom} bloom words, shift {shift}"
            ),
        }
    }
}

impl Hash {
    /// The name the report uses for the table a lookup went through.
    pub fn kind(&self) -> &'static str {
        match self {
            Hash::Sysv { .. } => "sysv hash",
            Hash::Gnu { .. } => "gnu hash",
        }
    }
}

/// One symbol, as `DT_SYMTAB` describes it.
#[derive(Debug, Clone)]
pub struct Sym {
    pub name: String,
    pub ty: u8,
    /// `st_size`: the extent of the symbol in the object, which for a function is how many bytes it occupies.
    pub size: u64,
    /// `st_info`'s high four bits: `STB_GLOBAL`, `STB_WEAK` or something else. A weak reference and a
    /// global one are the same name with different consequences when nothing defines it.
    pub bind: u8,
    pub value: u64,
    /// `st_shndx`: 0 means the symbol is undefined in this object and only names something it imports,
    /// which is the difference between a definition and a reference.
    pub shndx: u16,
}

/// A symbol the module defines, with the version it is defined at.
#[derive(Debug, Clone)]
pub struct Found {
    pub index: usize,
    pub value: u64,
    /// `st_size`, which is the extent of a function in the object's own symbol table. A probe that wants to say which
    /// frame it is looking at needs this rather than a window it chose (docs/DECISIONS.md entry 433).
    pub size: u64,
    pub ty: u8,
    /// The version name, when the module has version definitions and this symbol carries one.
    pub version: Option<String>,
    /// Whether this is the default version of the name (the `@@` one, whose versym index is not hidden).
    pub default: bool,
}

/// A loaded module as the resolver sees it: where it is, how to read its symbols, and its versions.
#[derive(Clone)]
pub struct Module {
    pub id: u64,
    /// `DT_SONAME` when the file has one, and the path it was loaded from otherwise. This is the name
    /// another object's `DT_NEEDED` has to match.
    pub name: String,
    pub path: String,
    pub base: usize,
    /// Where this module's program headers are in this process, and how many: what a `dl_iterate_phdr`
    /// callback is handed as `dlpi_phdr` and `dlpi_phnum`, and where an unwinder looks for `PT_GNU_EH_FRAME`
    /// (docs/DECISIONS.md entry 404).
    pub phdr: usize,
    pub phnum: usize,
    pub tls_block: usize,
    pub symtab: u64,
    pub strtab: u64,
    pub syment: usize,
    pub hash: Hash,
    pub versym: Option<u64>,
    pub verdef: Option<u64>,
    pub verneed: Option<u64>,
}

impl Module {
    fn u16_at(&self, at: u64) -> u16 {
        unsafe { std::ptr::read_unaligned((self.base + at as usize) as *const u16) }
    }

    fn u32_at(&self, at: u64) -> u32 {
        unsafe { std::ptr::read_unaligned((self.base + at as usize) as *const u32) }
    }

    fn u64_at(&self, at: u64) -> u64 {
        unsafe { std::ptr::read_unaligned((self.base + at as usize) as *const u64) }
    }

    /// The string at `offset` in `DT_STRTAB`.
    pub fn string(&self, offset: u64) -> String {
        let at = (self.base + self.strtab as usize + offset as usize) as *const i8;
        let mut len = 0usize;
        unsafe {
            while *at.add(len) != 0 {
                len += 1;
            }
            String::from_utf8_lossy(std::slice::from_raw_parts(at as *const u8, len)).into_owned()
        }
    }

    /// The symbol at `index` in `DT_SYMTAB`.
    pub fn sym(&self, index: usize) -> Sym {
        let at = self.base + self.symtab as usize + index * self.syment;
        let st_name = unsafe { std::ptr::read_unaligned(at as *const u32) } as u64;
        let st_info = unsafe { std::ptr::read_unaligned((at as *const u8).add(4)) };
        let st_shndx = unsafe { std::ptr::read_unaligned((at as *const u16).add(3)) };
        let st_value = unsafe { std::ptr::read_unaligned((at as *const u64).add(1)) };
        let st_size = unsafe { std::ptr::read_unaligned((at as *const u64).add(2)) };
        Sym {
            name: if st_name == 0 {
                String::new()
            } else {
                self.string(st_name)
            },
            size: st_size,
            ty: st_info & 0xf,
            bind: binding_of(st_info),
            value: st_value,
            shndx: st_shndx,
        }
    }

    /// The versym index for a symbol: 0 or 1 means "no version", and the high bit means "not the
    /// default version of this name".
    pub fn versym_index(&self, index: usize) -> Option<u16> {
        let at = self.versym?;
        Some(self.u16_at(at + index as u64 * 2))
    }

    /// The version a *definition* carries, from `DT_VERDEF`.
    fn defined_version(&self, index: usize) -> Option<String> {
        let raw = self.versym_index(index)?;
        let want = raw & 0x7fff;
        if want < 2 {
            return None;
        }
        let at = self.verdef?;
        let mut entry = at;
        loop {
            let vd_ndx = self.u16_at(entry + 4) & 0x7fff;
            let vd_cnt = self.u16_at(entry + 6);
            let vd_aux = self.u32_at(entry + 12) as u64;
            let vd_next = self.u32_at(entry + 16) as u64;
            if vd_ndx == want && vd_cnt > 0 {
                let name_off = self.u32_at(entry + vd_aux) as u64;
                return Some(self.string(name_off));
            }
            if vd_next == 0 {
                return None;
            }
            entry += vd_next;
        }
    }

    /// The version a *reference* names, from `DT_VERNEED`: what this object asked the module to provide.
    pub fn needed_version(&self, index: usize) -> Option<String> {
        let raw = self.versym_index(index)?;
        let want = raw & 0x7fff;
        if want < 2 {
            return None;
        }
        let at = self.verneed?;
        let mut entry = at;
        loop {
            let vn_cnt = self.u16_at(entry + 2);
            let vn_aux = self.u32_at(entry + 8) as u64;
            let vn_next = self.u32_at(entry + 12) as u64;
            let mut aux = entry + vn_aux;
            for _ in 0..vn_cnt {
                let vna_other = self.u16_at(aux + 6) & 0x7fff;
                let vna_name = self.u32_at(aux + 8) as u64;
                let vna_next = self.u32_at(aux + 12) as u64;
                if vna_other == want {
                    return Some(self.string(vna_name));
                }
                if vna_next == 0 {
                    break;
                }
                aux += vna_next;
            }
            if vn_next == 0 {
                return None;
            }
            entry += vn_next;
        }
    }

    /// The symbols whose name matches, as dynsym indexes.
    fn candidates(&self, name: &str) -> Vec<usize> {
        match self.hash {
            Hash::Sysv { nchain } => (0..nchain)
                .filter(|i| {
                    let s = self.sym(*i);
                    s.shndx != 0 && s.name == name
                })
                .collect(),
            Hash::Gnu {
                at,
                nbuckets,
                symoffset,
                bloom,
                shift,
            } => {
                let h = gnu_hash(name);
                let bloom_at = at + 16;
                let word = self.u64_at(bloom_at + (h as usize / 64 % bloom) as u64 * 8);
                let mask = (1u64 << (h % 64)) | (1u64 << ((h >> shift) % 64));
                if word & mask != mask {
                    return Vec::new();
                }
                let buckets_at = bloom_at + bloom as u64 * 8;
                let chain_at = buckets_at + nbuckets as u64 * 4;
                let mut index =
                    self.u32_at(buckets_at + (h as usize % nbuckets) as u64 * 4) as usize;
                let mut out = Vec::new();
                if index < symoffset {
                    return out;
                }
                loop {
                    let chain = self.u32_at(chain_at + (index - symoffset) as u64 * 4);
                    if chain | 1 == h | 1 && self.sym(index).shndx != 0 {
                        out.push(index);
                    }
                    if chain & 1 != 0 {
                        break;
                    }
                    index += 1;
                }
                out
            }
        }
    }

    fn found(&self, index: usize) -> Found {
        let sym = self.sym(index);
        let raw = self.versym_index(index).unwrap_or(1);
        Found {
            index,
            value: sym.value,
            size: sym.size,
            ty: sym.ty,
            version: self.defined_version(index),
            default: raw & 0x8000 == 0,
        }
    }

    /// The definition of `name` this module exports, ignoring versions: an unversioned one if there is
    /// one, and otherwise the default version. This is what a caller inside the process asks for.
    pub fn find(&self, name: &str) -> Option<Found> {
        let candidates = self.candidates(name);
        for i in &candidates {
            let f = self.found(*i);
            if f.version.is_none() {
                return Some(f);
            }
        }
        candidates
            .iter()
            .map(|i| self.found(*i))
            .find(|f| f.default)
    }

    /// The definition of `name` that satisfies a reference carrying `version`, by the rule a dynamic
    /// linker uses: a versioned reference matches only the same version, and an unversioned reference
    /// matches an unversioned definition or the default version.
    pub fn find_for(&self, name: &str, version: Option<&str>) -> Option<Found> {
        let candidates = self.candidates(name);
        for i in &candidates {
            let f = self.found(*i);
            let ok = match version {
                Some(v) => f.version.as_deref() == Some(v),
                None => f.version.is_none() || f.default,
            };
            if ok {
                return Some(f);
            }
        }
        None
    }

    /// The definition of `name` at any version, default or not.
    ///
    /// An object's own reference binds to its own definition even when that definition carries a non-default version,
    /// which is what a version script produces for a symbol the image exports at one hidden version and calls itself: the
    /// shim defines `wcslcpy@LIBC` and calls `wcslcpy`. `find` answers the unversioned or default definition, which is the
    /// right question for another object asking, and the wrong one for the image asking about itself
    /// (docs/DECISIONS.md entry 505).
    pub fn find_any(&self, name: &str) -> Option<Found> {
        self.candidates(name)
            .first()
            .map(|index| self.found(*index))
    }

    /// Whether this module defines `name` at any version, for the message when a version is missing.
    pub fn knows(&self, name: &str) -> bool {
        !self.candidates(name).is_empty()
    }
}

/// The `DT_GNU_HASH` hash: 32-bit, djb2 with a multiply by 33.
pub fn gnu_hash(name: &str) -> u32 {
    let mut h: u32 = 5381;
    for b in name.bytes() {
        h = h.wrapping_mul(33).wrapping_add(b as u32);
    }
    h
}
