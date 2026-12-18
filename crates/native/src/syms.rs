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
pub struct ElfModule {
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
    /// The tables this image's symbols are read through, as one value. Private, and set only by the loader that read them,
    /// so no code outside this module can hand an image tables it did not read - which is the field an image without tables
    /// used to be able to carry (docs/DECISIONS.md entries 529 and 530).
    tables: ElfTables,
}

/// An ELF image's dynamic tables: the symbol table, the string table, the entry size and the hash table its lookups go
/// through, with the version tables when it has them.
///
/// One value rather than seven fields, because the seven are one fact: an image that has some of them has none of them. The
/// fields are private and there is one constructor, so a table set can only be built with a hash table in it - there is no
/// state that means "no table" (docs/DECISIONS.md entry 530).
#[derive(Debug, Clone, Copy)]
pub struct ElfTables {
    symtab: u64,
    strtab: u64,
    syment: usize,
    hash: Hash,
    versym: Option<u64>,
    verdef: Option<u64>,
    verneed: Option<u64>,
}

impl ElfTables {
    /// The tables a load read. Crate-visible, so the state "an ELF image with tables" cannot be built outside this crate
    /// at all, which is what makes "the whole state is inside the crate" true rather than nearly true
    /// (docs/DECISIONS.md entry 531).
    pub(crate) fn new(
        symtab: u64,
        strtab: u64,
        syment: usize,
        hash: Hash,
        versym: Option<u64>,
        verdef: Option<u64>,
        verneed: Option<u64>,
    ) -> ElfTables {
        ElfTables {
            symtab,
            strtab,
            syment,
            hash,
            versym,
            verdef,
            verneed,
        }
    }

    /// The hash table lookups in this image go through.
    pub fn hash(&self) -> &Hash {
        &self.hash
    }
}

impl ElfModule {
    /// An image as the loader knows it before its dynamic section has been read: no tables, and not registrable until it
    /// has them. `set_tables` is the only way in, and `Module::elf` refuses an image that has not been through it
    /// (docs/DECISIONS.md entry 530).
    pub(crate) fn new(
        id: u64,
        name: String,
        path: String,
        base: usize,
        phdr: usize,
        phnum: usize,
    ) -> ElfModule {
        ElfModule {
            id,
            name,
            path,
            base,
            phdr,
            phnum,
            tls_block: 0,
            tables: ElfTables::new(0, 0, 0, Hash::Sysv { nchain: 0 }, None, None, None),
        }
    }

    /// The tables this image's symbols are read through, set by the loader that read them.
    pub(crate) fn set_tables(&mut self, tables: ElfTables) {
        self.tables = tables;
    }

    /// The tables this image's symbols are read through, for a report that says which hash table a lookup went through.
    pub fn tables(&self) -> &ElfTables {
        &self.tables
    }

    /// Whether this image has tables a lookup could go through.
    fn has_tables(&self) -> bool {
        let table = match self.tables.hash {
            Hash::Sysv { nchain } => nchain > 0,
            Hash::Gnu {
                nbuckets, bloom, ..
            } => nbuckets > 0 && bloom > 0,
        };
        self.tables.symtab != 0 && self.tables.strtab != 0 && self.tables.syment != 0 && table
    }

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
        let at = (self.base + self.tables.strtab as usize + offset as usize) as *const i8;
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
        let at = self.base + self.tables.symtab as usize + index * self.tables.syment;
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
        let at = self.tables.versym?;
        Some(self.u16_at(at + index as u64 * 2))
    }

    /// The version a *definition* carries, from `DT_VERDEF`.
    fn defined_version(&self, index: usize) -> Option<String> {
        let raw = self.versym_index(index)?;
        let want = raw & 0x7fff;
        if want < 2 {
            return None;
        }
        let at = self.tables.verdef?;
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
        let at = self.tables.verneed?;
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
        match self.tables.hash {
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

/// A definition found in a module, as an address this process can use.
///
/// One type for both image kinds because the resolver's question is the same on both - what address does this name have
/// here - and the answer's provenance is the module's own fact, not the resolver's (docs/DECISIONS.md entry 529).
#[derive(Debug, Clone)]
pub struct Located {
    /// The address to call or read: the module's base plus the symbol's value for an ELF definition, the thread-local
    /// block plus its offset for a TLS one, and the address the host loader gave for a PE export.
    pub address: usize,
    /// `st_size` for an ELF definition, which is the extent of the symbol in the object. A PE export directory carries no
    /// size, so a PE definition is zero here rather than a number nothing measured.
    pub size: u64,
}

/// A name a PE image exports, with the address the host loader gave for it.
#[derive(Debug, Clone)]
pub struct PeExport {
    pub name: String,
    /// What `GetProcAddress` answered for the name. A forwarder names another module instead of an address in this image,
    /// so it is not one of these: the count of names the directory listed is kept beside the list.
    pub address: usize,
}

/// A PE image as the resolver sees it: the handle the host loader returned, the base the image is mapped at, and the
/// exports read from its export directory (docs/DECISIONS.md entry 529).
///
/// A PE image has no symbol table and no hash table, so this is the whole of what a lookup can consult, and the record it
/// produces says so rather than borrowing the ELF wording: the mechanism a PE lookup went through is its export directory.
#[derive(Debug, Clone)]
pub struct PeModule {
    pub id: u64,
    /// The name this module answers to in another object's `DT_NEEDED`: the file's own name, and each soname it is
    /// registered under is a copy of this entry with that name.
    pub name: String,
    pub path: String,
    /// The handle `LoadLibraryW` returned, which on this platform is also the address the image is mapped at.
    pub handle: usize,
    pub base: usize,
    /// Every name in the export directory that has an address in this image, in the order the directory lists them.
    pub exports: Vec<PeExport>,
    /// How many names the directory listed, forwarders included. Beside `exports.len()` so a record can say how many names
    /// the image listed and how many of them it answers for (docs/DECISIONS.md entry 529).
    pub listed: usize,
    /// Every forwarder this load could not resolve, one line each, naming the target string and which of the four causes it
    /// was: the module absent, the name absent in that module, a string with no dot, or an empty `GetProcAddress`. The
    /// difference between `listed` and `exports.len()` is one number covering all four, and a number is not an instrument
    /// (docs/DECISIONS.md entry 536).
    pub unresolved_forwarders: Vec<String>,
}

impl PeModule {
    /// The definition of `name` in this image.
    ///
    /// A versioned reference gets nothing here, and that is the honest answer: a PE image has no version nodes, so a
    /// reference that carries a version is asking for something this image cannot state. The caller records the name as
    /// answered with the version not honoured, which is what it does for every module whose definitions carry no versions.
    pub fn located(&self, name: &str, version: Option<&str>) -> Option<Located> {
        if version.is_some() {
            return None;
        }
        self.exports
            .iter()
            .find(|e| e.name == name)
            .map(|e| Located {
                address: e.address,
                size: 0,
            })
    }

    /// Whether this image exports `name` at all, for the message when nothing resolves it.
    pub fn knows(&self, name: &str) -> bool {
        self.exports.iter().any(|e| e.name == name)
    }
}

/// One entry in the module registry.
///
/// Three things a name can be, and they are not interchangeable: an ELF image whose symbols are read through the tables
/// its dynamic section points at, a PE image whose names are read through the export directory the host loader mapped, and
/// a name this process stands in for with no image behind it at all (docs/DECISIONS.md entry 529).
///
/// The third variant is why the first two are a type rather than a struct with zeroed fields: a placeholder used to be an
/// ELF module with `base 0` and an empty hash table, which is a module that cannot answer anything and looks like one that
/// could. An ELF module is admitted through [`Module::elf`], which refuses one whose tables are missing, so the only way to
/// register a name with no image is to say so.
#[derive(Clone)]
pub struct Module(ModuleKind);

/// What a registry entry is. Private, so no code outside this module can make an ELF entry without going through
/// [`Module::elf`]: the variant is not reachable, only the gate is (docs/DECISIONS.md entry 530).
#[derive(Clone)]
enum ModuleKind {
    Elf(ElfModule),
    Pe(PeModule),
    /// A name with no image: every reference that matches it falls through to the host's table.
    Named {
        id: u64,
        name: String,
    },
}

impl Module {
    /// An ELF image as a registry entry, refused when it has no symbol table to look anything up in.
    pub fn elf(info: ElfModule) -> Result<Module, String> {
        if !info.has_tables() {
            return Err(format!(
                "the module {} has DT_SYMTAB {:#x}, DT_STRTAB {:#x} and DT_SYMENT {}, and a hash table with {} entries in it, so it is not registered: a lookup in it could not answer anything",
                info.name,
                info.tables.symtab,
                info.tables.strtab,
                info.tables.syment,
                match info.tables.hash {
                    Hash::Sysv { nchain } => nchain,
                    Hash::Gnu { nbuckets, .. } => nbuckets,
                }
            ));
        }
        Ok(Module(ModuleKind::Elf(info)))
    }

    /// A PE image as a registry entry: the handle the host loader returned and the export table it mapped. There is
    /// nothing to check here that the load has not established (docs/DECISIONS.md entry 529).
    pub fn pe(image: PeModule) -> Module {
        Module(ModuleKind::Pe(image))
    }

    /// A name this process stands in for.
    pub fn named(id: u64, name: &str) -> Module {
        Module(ModuleKind::Named {
            id,
            name: name.to_string(),
        })
    }

    pub fn id(&self) -> u64 {
        match &self.0 {
            ModuleKind::Elf(m) => m.id,
            ModuleKind::Pe(m) => m.id,
            ModuleKind::Named { id, .. } => *id,
        }
    }

    pub fn name(&self) -> &str {
        match &self.0 {
            ModuleKind::Elf(m) => &m.name,
            ModuleKind::Pe(m) => &m.name,
            ModuleKind::Named { name, .. } => name,
        }
    }

    /// Register this module under another name: the same image answering a second soname.
    pub fn renamed(&self, name: &str) -> Module {
        let mut copy = self.clone();
        match &mut copy.0 {
            ModuleKind::Elf(m) => m.name = name.to_string(),
            ModuleKind::Pe(m) => m.name = name.to_string(),
            ModuleKind::Named { name: at, .. } => *at = name.to_string(),
        }
        copy
    }

    /// The address this process has for `name`, when this module defines it.
    pub fn located(&self, name: &str, version: Option<&str>) -> Option<Located> {
        match &self.0 {
            ModuleKind::Elf(m) => m.located(name, version),
            ModuleKind::Pe(m) => m.located(name, version),
            ModuleKind::Named { .. } => None,
        }
    }

    /// Whether this module defines `name` at any version, for the message when nothing resolves it.
    pub fn knows(&self, name: &str) -> bool {
        match &self.0 {
            ModuleKind::Elf(m) => m.knows(name),
            ModuleKind::Pe(m) => m.knows(name),
            ModuleKind::Named { .. } => false,
        }
    }

    /// Where the image is mapped, or 0 for a name with no image behind it.
    pub fn base(&self) -> usize {
        match &self.0 {
            ModuleKind::Elf(m) => m.base,
            ModuleKind::Pe(m) => m.base,
            ModuleKind::Named { .. } => 0,
        }
    }

    /// Whether an image is behind this name.
    pub fn has_image(&self) -> bool {
        !matches!(self.0, ModuleKind::Named { .. })
    }

    /// The thread-local block this module's TLS symbols are answered from, for an ELF image that has one.
    pub fn tls_block(&self) -> Option<usize> {
        match &self.0 {
            ModuleKind::Elf(m) => Some(m.tls_block),
            ModuleKind::Pe(_) | ModuleKind::Named { .. } => None,
        }
    }

    /// Where this module's program headers are and how many, for an ELF image. A PE image has none, and a name with no
    /// image has nothing to describe, so `dl_iterate_phdr` is not told about either (docs/DECISIONS.md entry 529).
    pub fn phdr(&self) -> Option<(usize, usize)> {
        match &self.0 {
            ModuleKind::Elf(m) => Some((m.phdr, m.phnum)),
            ModuleKind::Pe(_) | ModuleKind::Named { .. } => None,
        }
    }

    /// How a lookup in this module went through it, as the module's own fact rather than the resolver's: the hash table
    /// an ELF image carries, or the export directory a PE image has instead of one.
    pub fn mechanism(&self) -> &'static str {
        match &self.0 {
            ModuleKind::Elf(m) => match m.tables.hash {
                Hash::Sysv { .. } => "through its sysv hash",
                Hash::Gnu { .. } => "through its gnu hash",
            },
            ModuleKind::Pe(_) => "through its export directory",
            ModuleKind::Named { .. } => "with no image behind it",
        }
    }

    /// The PE image behind this entry, when there is one.
    pub fn pe_image(&self) -> Option<&PeModule> {
        match &self.0 {
            ModuleKind::Pe(m) => Some(m),
            _ => None,
        }
    }

    /// The ELF image behind this entry, when there is one.
    pub fn elf_image(&self) -> Option<&ElfModule> {
        match &self.0 {
            ModuleKind::Elf(m) => Some(m),
            _ => None,
        }
    }
}

impl ElfModule {
    /// The address this image has for `name`, when it defines it at `version`.
    pub fn located(&self, name: &str, version: Option<&str>) -> Option<Located> {
        self.find_for(name, version)
            .map(|found| self.located_at(&found))
    }

    /// The address a definition found in this image has: the load base plus its value, or the thread-local block plus its
    /// offset for a TLS symbol.
    pub fn located_at(&self, found: &Found) -> Located {
        Located {
            address: if found.ty == STT_TLS {
                self.tls_block + found.value as usize
            } else {
                self.base + found.value as usize
            },
            size: found.size,
        }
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
