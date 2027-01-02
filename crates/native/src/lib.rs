//! Loading an x86_64 ELF shared object into this process and calling into it (docs/DECISIONS.md
//! entries 82, 83, 85 and 87).
//!
//! What it does, and only this: read the header and the program headers, map the `PT_LOAD` segments,
//! apply the relocations the test objects need, resolve the symbols those relocations name — against
//! the modules the object names in `DT_NEEDED`, and then against a table the host supplies — find an
//! exported symbol, and let the caller call it.
//!
//! What it refuses, and the refusal is part of the contract: a relocation type it does not handle is an
//! error that names its type and offset; a symbol the object does not define and nothing provides fails
//! the load and names the symbol and its version; a `DT_NEEDED` name no module answers fails the load
//! and names the module; there is no Bionic, no JNI, no ARM, no Android object, and no dynamic linker
//! for a second module. It is the first increments of 6a and it is additive: nothing in the product
//! path calls it.

pub mod call_trace;
pub mod canary;
pub mod fault;
pub mod guest_tcb;
pub mod guest_tls;
/// The JNI environment a loaded object's native method is called with: the VM's handles as the
/// objects a `jobject` names, over the reference table in [`shim::jni`].
pub mod javavm;
pub mod jnienv;
pub mod page_state;
pub mod pe;
pub mod shim;
pub mod syms;
pub mod sys;
pub mod tcb;
pub mod threads;
pub mod unwind;

use std::fmt;
use std::sync::atomic::Ordering;
use std::sync::Mutex;

/// The initialiser in progress, so a fault handler can name it: one-based index, and the total the object declared. Zero
/// means no initialiser is running, which is every moment outside the load (docs/DECISIONS.md entry 937).
pub static INIT_IN_PROGRESS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
pub static INIT_TOTAL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
use syms::{ElfModule, ElfTables, Hash, Module, STB_WEAK, STT_FUNC, STT_TLS};

const PT_LOAD: u32 = 1;
const PT_DYNAMIC: u32 = 2;
const PT_TLS: u32 = 7;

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
const DT_SONAME: i64 = 14;
const DT_JMPREL: i64 = 23;
const DT_INIT: i64 = 12;
const DT_FINI: i64 = 13;
const DT_INIT_ARRAY: i64 = 25;
const DT_FINI_ARRAY: i64 = 26;
const DT_INIT_ARRAYSZ: i64 = 27;
const DT_FINI_ARRAYSZ: i64 = 28;
const DT_FLAGS: i64 = 30;
const DT_PREINIT_ARRAY: i64 = 32;
const DT_PREINIT_ARRAYSZ: i64 = 33;
const DT_FLAGS_1: i64 = 0x6fff_fffb;

const PT_GNU_RELRO: u32 = 0x6474_e552;

const R_X86_64_NONE: u32 = 0;
const R_X86_64_64: u32 = 1;
const R_X86_64_GLOB_DAT: u32 = 6;
const R_X86_64_JUMP_SLOT: u32 = 7;
const R_X86_64_RELATIVE: u32 = 8;
const R_X86_64_DTPMOD64: u32 = 16;
const R_X86_64_DTPOFF64: u32 = 17;
const R_X86_64_TPOFF64: u32 = 18;

/// How the object's own code is called, on every host.
///
/// The object is an x86_64 ELF file, so its code follows the System V ABI whatever host loaded it: the
/// first integer argument is read from `%rdi` and the result comes back in `%rax`. A Windows host's
/// own convention (`extern "C"` there) passes the first argument in `%rcx`, so a call typed that way
/// hands the object whatever `%rdi` happened to hold — the defect entry 83 records, which printed a
/// Windows heap address where the value written to the thread-local should have been.
///
/// These types are the boundary, and they are the crate's because the ABI is the object's, not the
/// host's: every call into a loaded object goes through one of them, and the compiler moves the
/// argument into `%rdi`, saves the registers a System V callee may clobber but a Windows caller expects
/// preserved, and restores them. On a Linux host this is the convention `extern "C"` already names.
pub type SysV0 = unsafe extern "sysv64" fn() -> i64;
pub type SysV1 = unsafe extern "sysv64" fn(i64) -> i64;
pub type SysV2 = unsafe extern "sysv64" fn(i64, i64) -> i64;
/// A start-up or shutdown function: `void f(void)` in the fixture, and called with the three
/// arguments a dynamic linker passes to a `dlopen`ed object's initialisers, which are zero.
pub type SysV3 = unsafe extern "sysv64" fn(i64, i64, i64) -> i64;
/// A host function the object calls to get a pointer, and then reads through.
pub type SysVPtr0 = unsafe extern "sysv64" fn() -> *const u8;
/// `__tls_get_addr`: the object asks the loader where a thread-local lives (entry 85).
pub type SysVTlsGetAddr = unsafe extern "sysv64" fn(*const TlsIndex) -> *mut u8;

#[derive(Debug)]
pub enum LoadError {
    NotElf(String),
    Unsupported(String),
    Relocation { kind: u32, offset: u64 },
    Symbol(String),
    Needed(String),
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
            LoadError::Needed(m) => write!(
                f,
                "the object needs {m} and no module by that name is registered"
            ),
            LoadError::System(m) => write!(f, "system: {m}"),
        }
    }
}

impl std::error::Error for LoadError {}

/// One entry in the host's symbol table: a name, optionally a version, and an address.
#[derive(Clone)]
struct HostEntry {
    name: String,
    version: Option<String>,
    addr: usize,
}

/// Which kind of image the loader is holding, because the two resolve their imports in different places.
///
/// A guest image is an Android object: its undefined names are answered by the census table and by the modules it names in
/// `DT_NEEDED`. A host image is our own shim, compiled for the host: its undefined names are the host's C library, and
/// under `dlopen` the system loader would have answered them from the process's own tables. So a host image resolves
/// against the host process and never against the census table - widening the census to cover the shim's imports would make
/// the two lists lie about each other again, which is the duplication entries 496-501 removed (docs/DECISIONS.md entry 505).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Guest,
    Host,
}

/// Whether the host process itself provides `name`, which is the question a host image's imports are answered with
/// (docs/DECISIONS.md entry 505).
pub fn host_provides(name: &str) -> bool {
    sys::host_symbol(name).is_some()
}

/// The symbols the host provides to an object it loads (docs/DECISIONS.md entries 85 and 87).
///
/// This is the whole of the host half of the resolution policy: a name is looked up here or in the
/// modules the object names, and nowhere else. A versioned entry answers only a reference to that
/// version, and an unversioned entry answers only an unversioned reference.
#[derive(Default)]
pub struct Host {
    entries: Vec<HostEntry>,
    /// Whether a guest may fall through to the host process for a name the shim's surface and this table both lack.
    ///
    /// Off unless a caller turns it on, because the fallthrough changes what a load *accepts*: a probe whose whole purpose is
    /// to refuse an object importing a name outside the shim's table accepted it once the fallthrough was unconditional, and
    /// that refusal is a measurement this tree keeps (docs/DECISIONS.md entries 90 and 540). The guest a real shim serves is
    /// the caller that turns it on, and the flag is on the table rather than on the platform so it is a decision in the code
    /// and not a difference between hosts.
    guest_fallthrough: bool,
}

impl Host {
    pub fn new() -> Host {
        Host {
            entries: Vec::new(),
            guest_fallthrough: false,
        }
    }

    /// Let a guest fall through to the host process for a name nothing else answers, and record it in its own bucket.
    pub fn with_guest_fallthrough(&mut self) -> &mut Host {
        self.guest_fallthrough = true;
        self
    }

    /// Add one unversioned symbol. The address must be a function with one of the `SysV*` types: the
    /// object calls it with the System V ABI, which is not the Windows host's own.
    pub fn add(&mut self, name: &str, addr: usize) -> &mut Host {
        self.entries.push(HostEntry {
            name: name.to_string(),
            version: None,
            addr,
        });
        self
    }

    /// Add one symbol at one version, which answers a reference to `name@version` and nothing else.
    pub fn add_version(&mut self, name: &str, version: &str, addr: usize) -> &mut Host {
        self.entries.push(HostEntry {
            name: name.to_string(),
            version: Some(version.to_string()),
            addr,
        });
        self
    }

    /// How many symbols the table answers, at every version. A caller sizing anything per entry reads this rather than the
    /// list it built the table from: a table carries more entries than the export list, because a name is also answered at
    /// a version and the forward and trap rungs add their own (docs/DECISIONS.md entry 861).
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the table answers nothing.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Rewrite every address in the table, so a thunk can stand in front of each export. The name is passed because a
    /// thunk is per name; the version is not, because the thunk reports the name the guest asked for.
    pub fn map_addresses(&mut self, mut f: impl FnMut(&str, usize) -> usize) {
        for entry in &mut self.entries {
            entry.addr = f(&entry.name, entry.addr);
        }
    }

    /// The address this table answers for a name at a version, or `None`. Public so a test can ask the table the same
    /// question the loader asks, which is the only way a version gap can be seen without a guest that needs it
    /// (docs/DECISIONS.md entry 463).
    pub fn lookup(&self, name: &str, version: Option<&str>) -> Option<usize> {
        self.entries
            .iter()
            .find(|e| e.name == name && e.version.as_deref() == version)
            .map(|e| e.addr)
    }

    fn knows(&self, name: &str) -> bool {
        self.entries.iter().any(|e| e.name == name)
    }

    /// The names in the table, in the order they were added, for the report.
    pub fn names(&self) -> Vec<String> {
        self.entries
            .iter()
            .map(|e| match &e.version {
                Some(v) => format!("{}@{v}", e.name),
                None => e.name.clone(),
            })
            .collect()
    }
}

/// The 16-byte descriptor the general-dynamic TLS model hands to `__tls_get_addr`: which module, and
/// the offset inside that module's block.
#[repr(C)]
pub struct TlsIndex {
    pub module: u64,
    pub offset: u64,
}

/// The modules this loader has registered, by the id it wrote into `DTPMOD64` and by the name another
/// object's `DT_NEEDED` has to match. One entry per successful load, and nothing else: the loader has
/// no dynamic TLS, no per-thread blocks for a second module and no unregistration.
///
/// The same registry answers both questions on purpose (docs/DECISIONS.md entry 87): a module id for
/// `__tls_get_addr` and a module name for `DT_NEEDED` are two names for one thing.
static MODULES: Mutex<Vec<Module>> = Mutex::new(Vec::new());

/// The modules loaded as host images - our own shim, compiled for this host - whose exports are in the resolution scope of
/// every image loaded after them.
///
/// This is what makes the shim one implementation of the surface rather than a second registry beside it: a guest's
/// undefined name is looked for in the shim's own exported definitions before the census table is consulted, so a name the
/// shim implements is answered by the shim's own code and a name it does not is still the table's (docs/DECISIONS.md
/// entry 505).
static HOST_IMAGES: Mutex<Vec<Module>> = Mutex::new(Vec::new());

/// The host images loaded so far, oldest first.
fn host_images() -> Vec<Module> {
    HOST_IMAGES.lock().map(|m| m.clone()).unwrap_or_default()
}

/// The dependency images being loaded right now, so a cycle in the graph stops instead of recursing forever. A file in
/// this set is treated as absent for the load that is already reading it, which is what the system loader does with a
/// cycle: the second reference finds the module it is already loading rather than a new copy of it.
static DEPENDENCIES_LOADING: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn dependency_in_progress(path: &str) -> bool {
    DEPENDENCIES_LOADING
        .lock()
        .map(|loading| loading.iter().any(|p| p == path))
        .unwrap_or(false)
}

fn begin_dependency(path: &str) {
    if let Ok(mut loading) = DEPENDENCIES_LOADING.lock() {
        loading.push(path.to_string());
    }
}

fn end_dependency(path: &str) {
    if let Ok(mut loading) = DEPENDENCIES_LOADING.lock() {
        if let Some(at) = loading.iter().position(|p| p == path) {
            loading.remove(at);
        }
    }
}

/// The file a `DT_NEEDED` name refers to, if there is one: the object's own directory first, then the directories in
/// `ANYANDROID_DEPENDENCIES`. Deliberately not the host's library path: a guest's `libc.so` is bionic and the host's is
/// glibc, and loading the host's as a guest image would answer a guest's imports with the wrong library.
fn find_dependency(object: &str, name: &str) -> Option<String> {
    // A switch that says "do not look beside the object", so a caller can measure what a dependency that is *not* found
    // does - the refusal, without having to move files around (docs/DECISIONS.md entry 494).
    if std::env::var_os("ANYANDROID_NO_DEPENDENCY_FILES").is_some() {
        return None;
    }
    let mut directories: Vec<std::path::PathBuf> = Vec::new();
    if let Some(directory) = std::path::Path::new(object).parent() {
        directories.push(directory.to_path_buf());
    }
    if let Some(extra) = std::env::var_os("ANYANDROID_DEPENDENCIES") {
        directories.extend(std::env::split_paths(&extra));
    }
    for directory in directories {
        let candidate = directory.join(name);
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

/// The id this load will have if it succeeds: one more than the modules registered so far. A load that
/// fails registers nothing and leaves no gap in the numbering.
///
/// Two loads at the same moment would compute the same id. The loader is not thread-safe and does not
/// pretend to be: one module per process is the supported case.
fn next_module_id() -> u64 {
    MODULES.lock().map(|m| m.len() as u64 + 1).unwrap_or(1)
}

fn register_module(module: Module) {
    if let Ok(mut modules) = MODULES.lock() {
        modules.push(module);
    }
}

fn module_named(name: &str) -> Option<Module> {
    let modules = MODULES.lock().ok()?;
    // A host declaration is a placeholder with no image behind it (base 0). When a real image of the same name has been
    // loaded, that one answers: it is the file the object named, and a placeholder registered before it would otherwise
    // hide every symbol the file defines (docs/DECISIONS.md entry 494).
    modules
        .iter()
        .filter(|m| m.name() == name)
        .max_by_key(|m| if m.has_image() { 1 } else { 0 })
        .cloned()
}

/// The sonames this process answers from its own libraries rather than from an image, with the path each one is.
///
/// On a device `libz.so` is zlib, and on this host it is the host's zlib: the mapping entry 489 recorded for the dlopen
/// path. Loading the host's libz as a module of ours is not the same thing - a glibc-built library carries IRELATIVE
/// relocations for its ifunc resolvers, which this loader does not run - so the mapping is declared here instead and the
/// guest's imports of that soname are answered by the host process, which is the library the mapping names
/// (docs/DECISIONS.md entry 505).
static HOST_LIBRARIES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// Declare that `soname` is the host's own library at `path`, so a guest's imports of that soname are answered by the host
/// process.
pub fn register_host_library(soname: &str, path: &str) -> Result<(), String> {
    sys::load_host_library(path)?;
    if let Ok(mut libraries) = HOST_LIBRARIES.lock() {
        libraries.push((soname.to_string(), path.to_string()));
    }
    Ok(())
}

/// The path this process answers `soname` with, when it is a host library rather than an image.
pub fn host_library_path(soname: &str) -> Option<String> {
    HOST_LIBRARIES
        .lock()
        .ok()?
        .iter()
        .find(|(name, _)| name == soname)
        .map(|(_, path)| path.clone())
}

/// Register a loaded image under another name, for a guest whose `DT_NEEDED` names a soname this image answers.
///
/// On a device the eight bionic sonames - libc.so, libm.so, libdl.so, liblog.so, libandroid.so, libGLESv2.so,
/// libGLESv1_CM.so, libOpenSLES.so - are bionic, and there is nothing on this host to forward them to; the shim is what
/// answers them. Registering the shim's own module under each soname is that mapping, and the image behind every alias is
/// the one image, so there is still one implementation of the surface rather than one per soname
/// (docs/DECISIONS.md entry 505).
pub fn alias_module(module: &Module, name: &str) {
    register_module(module.renamed(name));
}

/// Register a host image - our own shim, compiled for this host - as a module the resolver answers from.
///
/// A host image answers two different questions and is registered for both: in the registry, where a guest's `DT_NEEDED`
/// names it, and in the host-image list, whose exports are in the resolution scope of every image loaded after them
/// (docs/DECISIONS.md entry 505). A PE image comes through here because there is no `Image` for it: the host loader mapped
/// it, and what this crate has is its handle and its export directory (docs/DECISIONS.md entry 529).
pub fn register_host_image(module: Module) -> Result<(), String> {
    if !module.has_image() {
        return Err(format!(
            "{} is a name with no image behind it, so it is not a host image",
            module.name()
        ));
    }
    register_module(module.clone());
    if let Ok(mut images) = HOST_IMAGES.lock() {
        images.push(module);
    }
    Ok(())
}

/// Load the shim as a host image, whichever kind of image this host's shim is.
///
/// An ELF shared object is mapped by this crate's own loader, which registers it as it loads. A PE image is mapped by the
/// host's own loader - `LoadLibraryW` - and read for the names its export directory lists, and this function registers it,
/// because nothing else in this process knows it exists (docs/DECISIONS.md entry 529).
pub fn load_host_image(path: &str) -> Result<Module, String> {
    let data =
        std::fs::read(path).map_err(|e| format!("the shim image {path} could not be read: {e}"))?;
    if data.starts_with(b"MZ") {
        let mut module = pe::load(path)?;
        module.id = next_module_id();
        let entry = Module::pe(module);
        register_host_image(entry.clone())?;
        return Ok(entry);
    }
    let image = Image::load_host_module(path, data).map_err(|e| e.to_string())?;
    Module::elf(image.info)
}

/// The names of the modules that are registered, for a message that has to say what was there.
pub fn loaded_modules() -> Vec<String> {
    MODULES
        .lock()
        .map(|m| m.iter().map(|x| x.name().to_string()).collect())
        .unwrap_or_default()
}

/// Register a module the process itself stands in for: a name an object may put in `DT_NEEDED` that the
/// process provides from its own code rather than from another mapped object (entry 89).
///
/// The entry carries no symbols. Every reference that matches it falls through to the host's table, and a
/// reference the host's table does not answer is still a refusal: standing in for a module is not a
/// promise about its contents, only that the name resolves to something in this process.
pub fn register_host_module(name: &str) {
    register_module(Module::named(next_module_id(), name));
}

/// The modules registered so far with what a `dl_iterate_phdr` callback reads: the load bias this loader
/// wrote into the module's relocations, its name, where its program headers are and how many there are
/// (docs/DECISIONS.md entry 404).
pub fn phdr_modules() -> Vec<(usize, String, usize, usize)> {
    MODULES
        .lock()
        .map(|m| {
            m.iter()
                .filter_map(|x| {
                    x.phdr()
                        .map(|(phdr, phnum)| (x.base(), x.name().to_string(), phdr, phnum))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The modules registered so far, as (id, name), oldest first.
///
/// One registry answers both questions (entry 87): the id is the number a `DTPMOD64` relocation writes
/// and the one `__tls_get_addr` answers from, and the name is what another object's `DT_NEEDED` has to
/// match. There is no second table.
pub fn registered_modules() -> Vec<(u64, String)> {
    MODULES
        .lock()
        .map(|m| m.iter().map(|x| (x.id(), x.name().to_string())).collect())
        .unwrap_or_default()
}

/// The loader's own `__tls_get_addr`, which is the one host symbol it provides itself: the object's
/// code calls it with the System V ABI and it answers with the block the loader filled (entry 85).
///
/// An unknown module id aborts with a line naming it. Returning a null or a guess would be the defect
/// this function exists to avoid: the object would read through it and fault somewhere else.
///
/// # Safety
/// `ti` must point at a readable 16-byte `tls_index`.
pub unsafe extern "sysv64" fn tls_get_addr(ti: *const TlsIndex) -> *mut u8 {
    let (module, offset) = unsafe { ((*ti).module, (*ti).offset) };
    let block = MODULES.lock().ok().and_then(|m| {
        m.iter()
            .find(|x| x.id() == module)
            .and_then(|x| x.tls_block())
    });
    match block {
        Some(b) => (b as u64 + offset) as *mut u8,
        None => {
            eprintln!(
                "tls_get_addr: module {module} is not registered (this loader registers one module per successful load, and ids start at 1)"
            );
            std::process::abort();
        }
    }
}

fn tls_get_addr_address() -> usize {
    tls_get_addr as SysVTlsGetAddr as usize
}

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
    /// The address range the loader reserved for this image, start and end: the image's span plus the pages the guard page
    /// needs. The guard is placed inside it and refused outside it, so a wrong placement is a failure rather than a page
    /// replaced under whatever else was mapped there (docs/DECISIONS.md entry 533).
    pub reserved: (usize, usize),
    pub segments: Vec<Segment>,
    pub tls: Option<Tls>,
    /// The allocated thread-local block for this module, and the thread pointer it implies.
    pub tls_block: usize,
    pub tls_tp: usize,
    /// What the canary patch did to this image's text, where it was asked for (entry 163).
    pub canary: Option<canary::PatchReport>,
    /// The id this load wrote into every `DTPMOD64` slot, which is what `__tls_get_addr` is asked for.
    pub module: u64,
    /// Whether this is a guest image or a host image, which is what decides where its undefined names are answered.
    pub kind: Kind,
    /// This object as the resolver sees it: its symbol table, hash table and version tables.
    pub info: ElfModule,
    /// The dynamic section's virtual address, and the values read from it, for the report.
    pub dynamic: Vec<(i64, u64)>,
    /// Every relocation that was applied, as (type, offset), so the report can count them by type.
    pub relocations: Vec<(u32, u64)>,
    /// The names this object says it needs, in the order the file gives them.
    pub needed: Vec<String>,
    /// One line per symbol that was resolved, saying where it came from.
    pub resolutions: Vec<String>,
    /// The names a relocation asked for, the object imported weak, and nothing in the process defines.
    /// Each of them got zero, which is what ELF says a weak undefined symbol resolves to, and the load
    /// went on: the object itself said it can do without the name (docs/DECISIONS.md entry 126). Kept
    /// apart from `resolutions` so a row can count and name them without reading prose.
    pub weak_unresolved: Vec<String>,
    /// Every global name this load could not resolve, one entry per name, in the order the relocations asked for them.
    ///
    /// The load used to stop at the first one, which is why the frontier of a real object advanced a name per CI run: a
    /// reader learns one name and has to come back for the next. They are collected here and reported together, so one run
    /// gives the whole reached set (docs/DECISIONS.md entry 533).
    pub unresolved: Vec<String>,
    /// `PT_GNU_RELRO`, as the file declares it: the part of the data segment that has to be read-only
    /// once the relocations are written (entry 88).
    pub relro: Option<(u64, u64)>,
    /// The page range made read-only, in absolute addresses, and how it went. `None` with a note is a
    /// real outcome: a segment with no whole page in it has nothing to protect.
    pub relro_applied: Option<(usize, usize)>,
    pub relro_note: String,
    /// `DT_FLAGS` and `DT_FLAGS_1`, and one line per flag saying whether this loader honours it.
    pub flags: u64,
    pub flags_1: u64,
    pub flag_lines: Vec<String>,
    /// `DT_INIT` and `DT_FINI`, as the virtual addresses the file gives.
    pub init: Option<u64>,
    pub fini: Option<u64>,
    /// `DT_INIT_ARRAY` and `DT_FINI_ARRAY`, as absolute addresses, in the order the file lists them.
    pub init_array: Vec<usize>,
    pub fini_array: Vec<usize>,
    /// How many atexit registrations were waiting when this image was unloaded, if it defined a
    /// `__dso_handle` and the loader ran its handlers (docs/DECISIONS.md entry 95).
    pub atexit_ran: Option<usize>,
    /// Whether the start-up functions have run, and whether the shutdown ones have.
    pub started: bool,
    pub unloaded: bool,
}

/// One line per stage the loader completed, printed only when `ANYANDROID_LOAD_TRACE` is set.
///
/// Why: a process that dies while loading an object says nothing about where, and the Windows control died between "after
/// the modules" and "after the load and the symbol" with no line in between (docs/DECISIONS.md entries 748 and 750). The
/// last stage that printed is the answer to "how far did it get", and it is written to stderr and flushed so a fault after
/// it cannot take the line with it.
/// The canary patch's report for one module, printed on the load path for every module.
///
/// Unconditional by design: an instrument that prints only when a value looks wrong cannot be read on the run where the
/// value is wrong in a way nothing anticipated. Every write here discards its error, there is no unwrap and there is no
/// early return, so an empty report prints a line rather than nothing and a report that cannot be formatted cannot change
/// the load (docs/DECISIONS.md entry 771). It writes to stdout rather than stderr, because rows that end a call in a child
/// read that child's first stderr line as the call's own refusal, and a diagnostic that displaces the line it was meant to
/// explain would be changing what it observes.
fn print_canary_report(image: &Image) {
    use std::io::Write;
    let path = image.path.as_str();
    let base = image.base;
    let Some(report) = image.canary.as_ref() else {
        let _ = writeln!(
            std::io::stdout(),
            "loader canary: {path} base {base:#x}: the patch was not applied (ANYANDROID_NO_CANARY), so 0 site(s) were rewritten"
        );
        let _ = std::io::stdout().flush();
        return;
    };
    let first = report.sites_at.first().map(|(at, _)| *at).unwrap_or(0);
    let distance = if first == 0 || report.guard == 0 {
        "no site and no guard, so there is no distance to report".to_string()
    } else {
        let d = report.guard as i64 - first as i64;
        format!("{d} byte(s)")
    };
    let first_refusal = report
        .refused
        .first()
        .map(|why| why.as_str())
        .unwrap_or("none");
    let _ = writeln!(
        std::io::stdout(),
        "loader canary: {path} base {base:#x}: {} site(s) found, {} patched, {} refused; guard {:#x} at a distance of {distance} from the first site {first:#x}; the first refusal, if any: {first_refusal}",
        report.sites,
        report.patched,
        report.refused.len(),
        report.guard,
    );
    let _ = std::io::stdout().flush();
}

pub(crate) fn trace_stage(module: &str, stage: &str) {
    if std::env::var_os("ANYANDROID_LOAD_TRACE").is_some() {
        use std::io::Write;
        // The module is on the line because a load of one object loads its dependencies through this same function: the
        // Windows run printed ten stages for one object, and without the module the tenth line cannot say whose it is
        // (docs/DECISIONS.md entries 750 and 753).
        let _ = writeln!(std::io::stderr(), "p0 load stage: {stage} {module}");
        let _ = std::io::stderr().flush();
    }
}

impl Image {
    /// Run `f` with the guest's thread control block installed, so guest code that reads `%fs` reads a real block
    /// (docs/DECISIONS.md entry 555). This is the one place control crosses into guest code; a caller that calls into the object
    /// without it is on its own, which is what entry 553 found the hard way.
    pub fn with_guest<T>(&self, f: impl FnOnce() -> T) -> T {
        let _entered = crate::guest_tls::enter();
        f()
    }

    /// Load `data` (the object's bytes) and map it, resolving the symbols it does not define against
    /// an empty host table: an object that calls anything outside itself is refused by name.
    /// `path` is only for messages and the report.
    pub fn load(path: &str, data: Vec<u8>) -> Result<Image, LoadError> {
        Image::load_with(path, data, &Host::new())
    }

    /// Load `data` and map it, resolving undefined symbols against the modules it names and then
    /// against `host` (docs/DECISIONS.md entries 85 and 87).
    pub fn load_with(path: &str, data: Vec<u8>, host: &Host) -> Result<Image, LoadError> {
        Image::load_as(path, data, host, Kind::Guest)
    }

    /// Load a host image: our own shim, compiled for this host, whose imports are the host's C library and are answered by
    /// the host process rather than by the census table (docs/DECISIONS.md entry 505).
    ///
    /// The `DT_NEEDED` names a host image declares are still registered as host placeholders by the caller, so a name in
    /// `DT_NEEDED` that nothing behind it defines falls through to the host process instead of failing as an unknown
    /// module.
    pub fn load_host_module(path: &str, data: Vec<u8>) -> Result<Image, LoadError> {
        Image::load_as(path, data, &Host::new(), Kind::Host)
    }

    fn load_as(path: &str, data: Vec<u8>, host: &Host, kind: Kind) -> Result<Image, LoadError> {
        let bytes = data.len();
        let (phoff, phnum) = check_header(&data)?;
        trace_stage(path, "header");
        let mut loads: Vec<(u32, u64, u64, u64, u64, u64)> = Vec::new(); // flags, off, vaddr, filesz, memsz, align
        let mut dynamic: Option<(u64, u64)> = None;
        let mut tls: Option<Tls> = None;
        let mut relro: Option<(u64, u64)> = None;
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
                PT_GNU_RELRO => relro = Some((p_vaddr, p_memsz)),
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
        // The image's span plus the guard page's, which is how the guard's placement can be a constant rather than a search:
        // the page it lives in is inside this reservation (docs/DECISIONS.md entry 532).
        let reserved = sys::reserve(hi + canary::GUARD_PAGES_ABOVE_IMAGE * canary::GUARD_PAGE)
            .map_err(LoadError::System)?;
        let base = reserved - lo;
        trace_stage(path, "reserved");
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
        // After the loop, not before it: this line says every segment is committed, and a line printed before the loop
        // would report "segments_committed" when nothing had been committed at all - the name has to be true at the moment
        // it prints, or the last name in the trace is not trustworthy (docs/DECISIONS.md entry 750).
        trace_stage(path, "segments_committed");

        let mut image = Image {
            path: path.to_string(),
            bytes,
            base,
            size,
            reserved: (
                base + lo,
                base + lo + size + canary::GUARD_PAGES_ABOVE_IMAGE * canary::GUARD_PAGE,
            ),
            segments,
            tls,
            tls_block: 0,
            tls_tp: 0,
            canary: None,
            module: 0,
            kind,
            // No tables yet: they are read from the dynamic section and set by `describe`, and `Module::elf` refuses an
            // image that has not been through it, so this is a state the registry cannot hold (docs/DECISIONS.md entry 530).
            info: ElfModule::new(
                0,
                String::new(),
                path.to_string(),
                base,
                base + phoff,
                phnum,
            ),
            dynamic: Vec::new(),
            relocations: Vec::new(),
            needed: Vec::new(),
            resolutions: Vec::new(),
            weak_unresolved: Vec::new(),
            unresolved: Vec::new(),
            relro: None,
            relro_applied: None,
            relro_note: String::new(),
            flags: 0,
            flags_1: 0,
            flag_lines: Vec::new(),
            init: None,
            fini: None,
            init_array: Vec::new(),
            fini_array: Vec::new(),
            atexit_ran: None,
            started: false,
            unloaded: false,
        };

        // The dynamic section: what the file says about itself, before anything is resolved.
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
        }
        image.describe()?;
        trace_stage(path, "described");
        image.relro = relro;
        image.read_startup()?;

        // The thread-local block first: the relocations below write the offset a `__tls_get_addr` call
        // will be answered from, and registering the module needs the block's address.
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
            image.info.tls_block = data_start;
        }

        // Everything the object names has to be here before a single symbol is resolved: a real loader
        // loads the dependencies first, and a name it cannot find is a refusal and not a null.
        //
        // A dependency with a file beside the object is loaded as a module of its own, so the object's imports are looked
        // for in the image it names before they are refused (docs/DECISIONS.md entry 494). That is what the system loader
        // gave every Linux row for free and what nothing gave this loader: the guest's own `libc++_shared.so` sits beside
        // it in the APK, and until now a caller had to declare that name the host's or the load stopped at the first name
        // the file defines. A name with no file is left to the host table exactly as before, and a name neither has is
        // still a refusal.
        for name in image.needed.clone() {
            // A module with an image behind it is already loaded, and loading it again would give the same file a second
            // id in the registry. A host declaration (base 0) is not that: it says the host answers the name, and a file
            // of that name beside the object is still the better answer.
            if module_named(&name).is_some_and(|module| module.has_image()) {
                continue;
            }
            if let Some(found) = find_dependency(path, &name) {
                if !dependency_in_progress(&found) {
                    let data =
                        std::fs::read(&found).map_err(|e| LoadError::System(e.to_string()))?;
                    begin_dependency(&found);
                    let loaded = Image::load_with(&found, data, host);
                    end_dependency(&found);
                    loaded?;
                    continue;
                }
            }
            if module_named(&name).is_none() {
                return Err(LoadError::Needed(name));
            }
        }

        image.module = next_module_id();
        image.info.id = image.module;
        image.relocate(host, image.module)?;

        // The three slots the record names, printed once per load for the module that carries them: the loader knows the
        // base it chose and the file it mapped, which is the pair those offsets are measured from, and the shim cannot
        // know either on a host that reports no digest for a hand-mapped image. Printing here fires on every run of every
        // program that loads the library, including the ones that pass, which is what makes a correct run and a broken
        // one comparable in a single log (docs/DECISIONS.md entry 853).
        print_named_slots(&image);

        // Now that the relocations are written, give each segment the protection it asked for.
        for s in &image.segments {
            let start = (s.vaddr as usize) & !(page - 1);
            let end = sys::align_up((s.vaddr + s.memsz) as usize, page);
            sys::protect(image.base + start, end - start, s.prot).map_err(LoadError::System)?;
        }

        // The canary patch, before anything of the object's runs: every guard read in the text becomes a
        // `%rip`-relative read of one process-wide value, because a host that does not keep `%fs` for a guest
        // faults at that read (entries 153, 159, 161 and 163).
        // A host that does not keep `%fs` for a guest faults at the first guard read, so the read is rewritten to a
        // process-wide value. A host that does keep it does not need the patch, and a caller measuring the object's own
        // bytes must not have them rewritten under it: `ANYANDROID_NO_CANARY` says so, and the report says it was not
        // applied rather than leaving a reader to assume a patch happened (docs/DECISIONS.md entry 505).
        image.canary = if std::env::var_os("ANYANDROID_NO_CANARY").is_some() {
            None
        } else {
            Some(canary::patch(&image))
        };
        // The report is printed here, for every module, unconditionally: a line that prints only when something looks
        // wrong is a check that cannot fail for the reason it names, and the run that needed this could not say whether
        // the dependency's text had been rewritten at all (docs/DECISIONS.md entry 771). It prints the addresses as well as
        // the counts, so the guard's distance from the sites is arithmetic on the line rather than a number inferred from a
        // refusal count, and every step of it is infallible: no unwrap, no fallible formatting and no early return, because
        // a diagnostic that can kill the load it diagnoses is not a diagnostic.
        print_canary_report(&image);
        // The fault handler and its table: the handler is what names the instruction a run died on, and the table is what lets
        // it say which module and offset that address belongs to without a debugger. The table is filled on every host and
        // printed on every load, so the part of this that can be measured off Windows is measured there (docs/DECISIONS.md
        // entry 772).
        let installed = fault::load::install();
        fault::load::note_module(image.base, image.reserved.1, image.path.as_str());
        println!(
            "loader fault: the handler is {installed}; fault lines go to {}; {}; {}",
            fault::load::destination(),
            fault::load::describe(),
            fault::load::describe_snapshot()
        );

        // The read-only part of the data segment, and then the object's own start-up code. A real
        // loader does these in this order: every slot is written, the page the GOT lives in is made
        // read-only, and only then does anything of the object's run (entry 88).
        image.apply_relro()?;
        // The arrays, now that every slot holds what its relocation wrote, and only then the object's own code.
        image.read_startup_arrays()?;
        // The guest's thread block, before the object's start-up code runs: the loader is what decides to call that code, so
        // it is what has to be able to support it (docs/DECISIONS.md entry 722). Idempotent, so an example that already
        // built one gets it back unchanged, and a host whose C library owns `%fs` gets a report and no write.
        trace_stage(path, "relocations_done");
        let tcb = guest_tcb::ensure();
        if std::env::var_os("ANYANDROID_TRACE_TCB").is_some() {
            println!("guest tcb: {}", tcb.describe());
        }
        trace_stage(path, "tls_done");
        image.run_init();

        // Registered last, so a load that fails leaves nothing behind to resolve against. The entry is built by
        // `Module::elf`, which refuses an ELF module whose symbol and hash tables are not there: the registry can hold a
        // name with no image, and it says so, rather than holding an image that cannot answer anything
        // (docs/DECISIONS.md entry 529).
        let entry = Module::elf(image.info.clone()).map_err(LoadError::Unsupported)?;
        register_module(entry.clone());
        if kind == Kind::Host {
            if let Ok(mut images) = HOST_IMAGES.lock() {
                images.push(entry);
            }
        }
        Ok(image)
    }

    fn dynamic_value(&self, tag: i64) -> Option<u64> {
        self.dynamic
            .iter()
            .find(|(t, _)| *t == tag)
            .map(|(_, v)| *v)
    }

    /// Fill in what the resolver needs from the dynamic section: the symbol table, the hash table, the
    /// version tables, the module's own name and the names it needs.
    fn describe(&mut self) -> Result<(), LoadError> {
        let strtab = self
            .dynamic_value(DT_STRTAB)
            .ok_or_else(|| LoadError::NotElf("no DT_STRTAB".into()))?;
        let symtab = self
            .dynamic_value(DT_SYMTAB)
            .ok_or_else(|| LoadError::NotElf("no DT_SYMTAB".into()))?;
        let syment = self.dynamic_value(DT_SYMENT).unwrap_or(24) as usize;
        if syment < 24 {
            return Err(LoadError::Unsupported(format!(
                "DT_SYMENT {syment} is smaller than the 24-byte Elf64_Sym"
            )));
        }
        // A real object is built --hash-style=gnu and may carry no DT_HASH at all, so the GNU table is
        // read when it is there and the SysV one when it is not (docs/DECISIONS.md entry 87).
        let hash = if let Some(at) = self.dynamic_value(syms::DT_GNU_HASH) {
            let nbuckets =
                unsafe { std::ptr::read_unaligned((self.base + at as usize) as *const u32) }
                    as usize;
            let symoffset =
                unsafe { std::ptr::read_unaligned((self.base + at as usize + 4) as *const u32) }
                    as usize;
            let bloom =
                unsafe { std::ptr::read_unaligned((self.base + at as usize + 8) as *const u32) }
                    as usize;
            let shift =
                unsafe { std::ptr::read_unaligned((self.base + at as usize + 12) as *const u32) };
            if nbuckets == 0 || bloom == 0 {
                return Err(LoadError::Unsupported(format!(
                    "DT_GNU_HASH at {at:#x} has {nbuckets} buckets and {bloom} bloom words"
                )));
            }
            Hash::Gnu {
                at,
                nbuckets,
                symoffset,
                bloom,
                shift,
            }
        } else if let Some(at) = self.dynamic_value(DT_HASH) {
            let nchain =
                unsafe { std::ptr::read_unaligned((self.base + at as usize + 4) as *const u32) }
                    as usize;
            Hash::Sysv { nchain }
        } else {
            return Err(LoadError::Unsupported(
                "neither DT_GNU_HASH nor DT_HASH: this object has no symbol table to look up in"
                    .into(),
            ));
        };
        // One value, set once: the seven tables are one fact and the module either has them or is not registered
        // (docs/DECISIONS.md entry 530).
        self.info.set_tables(ElfTables::new(
            symtab,
            strtab,
            syment,
            hash,
            self.dynamic_value(syms::DT_VERSYM),
            self.dynamic_value(syms::DT_VERDEF),
            self.dynamic_value(syms::DT_VERNEED),
        ));

        let soname = self.dynamic_value(DT_SONAME);
        let name = match soname {
            Some(off) => self.info.string(off),
            None => self.path.clone(),
        };
        self.info.name = name;
        let info = &self.info;
        let needed: Vec<String> = self
            .dynamic
            .iter()
            .filter(|(t, _)| *t == DT_NEEDED)
            .map(|(_, off)| info.string(*off))
            .collect();
        self.needed = needed;
        Ok(())
    }

    /// What `sys::protect` is on this platform, printed by the relro instrument so that a fault at the call is told apart from a
    /// wrong range without a second run: on Windows the call is `VirtualProtect` through the `extern "system"` block declared in
    /// `sys.rs`, which this crate's own linker binds to the host's kernel32, and on Linux it is `mprotect` through a raw syscall
    /// (docs/DECISIONS.md entry 764).
    fn protect_how() -> &'static str {
        if cfg!(target_os = "windows") {
            "VirtualProtect through this crate's own extern \"system\" import, bound by its own linker to the host's kernel32"
        } else {
            "mprotect through syscall 10"
        }
    }

    /// The relocation type, spelled. The instrument prints this rather than the number, because the number is what a reader
    /// would have to look up while the type is what names the defect (docs/DECISIONS.md entry 761).
    fn reloc_kind_name(kind: u32) -> &'static str {
        match kind {
            R_X86_64_NONE => "R_X86_64_NONE",
            R_X86_64_64 => "R_X86_64_64",
            R_X86_64_GLOB_DAT => "R_X86_64_GLOB_DAT",
            R_X86_64_JUMP_SLOT => "R_X86_64_JUMP_SLOT",
            R_X86_64_RELATIVE => "R_X86_64_RELATIVE",
            R_X86_64_DTPMOD64 => "R_X86_64_DTPMOD64",
            R_X86_64_DTPOFF64 => "R_X86_64_DTPOFF64",
            R_X86_64_TPOFF64 => "R_X86_64_TPOFF64",
            other => {
                // A type this build has no name for is still printed: the instrument is for the run that dies, and a run that
                // died on an unnamed type would print nothing at all.
                let _ = other;
                "an unnamed relocation type"
            }
        }
    }

    /// Apply the relocations the object carries, and refuse every type this loader does not handle.
    ///
    /// Two tables: `DT_RELA` (the object's own relocations) and `DT_JMPREL` (the slots behind its PLT,
    /// which is where a call to a symbol it does not define lands).
    fn relocate(&mut self, host: &Host, module: u64) -> Result<(), LoadError> {
        let mut tables: Vec<(u64, u64)> = Vec::new();
        if let (Some(at), sz) = (
            self.dynamic_value(DT_RELA),
            self.dynamic_value(DT_RELASZ).unwrap_or(0),
        ) {
            tables.push((at, sz));
        }
        if let (Some(at), sz) = (
            self.dynamic_value(DT_JMPREL),
            self.dynamic_value(DT_PLTRELSZ).unwrap_or(0),
        ) {
            tables.push((at, sz));
        }
        let trace = std::env::var_os("ANYANDROID_TRACE_RELOC").is_some();
        if trace {
            // The answer to the second question, printed where it is true rather than inferred later: `apply_relro` runs
            // after this loop, so every slot this loop writes is still writable, including the ones inside the relro range
            // (docs/DECISIONS.md entry 761).
            eprintln!(
                "loader reloc: the relro segment is not protected yet - it is made read-only after this loop, so a slot this loop writes inside it is still writable"
            );
        }
        let mut index: u64 = 0;
        for (at, size) in tables {
            self.apply_relocations(at, size, host, module, &mut index)?;
        }
        if trace {
            // The answer to the first question, and the one that decides where the fault is: this loader refuses a global
            // name that nothing answers and resolves a weak one to zero, so a zero slot is a weak reference the object said
            // it could do without rather than an unresolved global quietly bound to nothing (docs/DECISIONS.md entry 126).
            let weak: Vec<String> = self.weak_unresolved.clone();
            eprintln!(
                "loader reloc: {index} relocation(s) applied; {} weak name(s) resolved to zero and are listed next, and a global name that resolves to nothing refuses this load rather than binding zero",
                weak.len()
            );
            for name in &weak {
                eprintln!("loader reloc: weak unresolved, slot written as zero: {name}");
            }
            // Per module, and with the strength of each name, because a weak name whose slot is zero is a call through a zero
            // address the moment a constructor reaches it, and a name in that list with no module beside it cannot be
            // attributed to the object that died (docs/DECISIONS.md entry 767).
            let global = self.unresolved.clone();
            eprintln!(
                "loader reloc: {} left {} name(s) unresolved: {} weak, whose slots are zero, and {} global",
                self.path,
                weak.len() + global.len(),
                weak.len(),
                global.len()
            );
            for name in &weak {
                eprintln!(
                    "loader reloc: {} unresolved and weak, so its slot holds zero: {name}",
                    self.path
                );
            }
            for name in &global {
                eprintln!(
                    "loader reloc: {} unresolved and global, which refuses the load: {name}",
                    self.path
                );
            }
        }
        // Every unresolved name, together, after the whole table has been read: one load reports the reached set instead of
        // the first name in it (docs/DECISIONS.md entry 533).
        match self.unresolved_error() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    fn apply_relocations(
        &mut self,
        table: u64,
        size: u64,
        host: &Host,
        module: u64,
        index: &mut u64,
    ) -> Result<(), LoadError> {
        // The instrument, behind its own variable: a Windows run died between `described` and `relocations_done` with
        // sixty-six names unresolved, so the loop that applies the relocations is printed as it runs - index, type, the
        // symbol it names, the offset it writes and the value it writes - and then it is allowed to die. Every relocation
        // that names a symbol prints in full and the rest print their index and type, so the log is readable without a
        // line of it being elided (docs/DECISIONS.md entry 761).
        let trace = std::env::var_os("ANYANDROID_TRACE_RELOC").is_some();
        let relaent = self.dynamic_value(DT_RELAENT).unwrap_or(24) as usize;
        let tls_size = match self.tls {
            Some(t) => sys::align_up(t.memsz as usize, (t.align as usize).max(1)),
            None => 0,
        };
        if relaent < 24 {
            return Err(LoadError::Unsupported(format!(
                "DT_RELAENT {relaent} is smaller than the 24-byte Elf64_Rela"
            )));
        }
        let count = (size as usize) / relaent;
        for i in 0..count {
            *index += 1;
            let at = self.base + table as usize + i * relaent;
            let r_offset = unsafe { std::ptr::read_unaligned(at as *const u64) };
            let r_info = unsafe { std::ptr::read_unaligned((at as *const u64).add(1)) };
            let r_addend = unsafe { std::ptr::read_unaligned((at as *const i64).add(2)) };
            let kind = (r_info & 0xffff_ffff) as u32;
            let sym = (r_info >> 32) as usize;
            let where_ = (self.base + r_offset as usize) as *mut u64;
            self.relocations.push((kind, r_offset));
            // The value each arm writes, computed here and written once below: the write used to live in every arm, which
            // meant the only way to print what a relocation wrote was to write it twice (docs/DECISIONS.md entry 761).
            let value: Option<u64> = match kind {
                R_X86_64_NONE => None,
                R_X86_64_RELATIVE => Some((self.base as u64).wrapping_add(r_addend as u64)),
                R_X86_64_TPOFF64 => {
                    let s = self.info.sym(sym);
                    self.require_tls(r_offset, &s.name, s.ty)?;
                    // A TLS symbol's st_value is its offset inside the module's thread-local block,
                    // not a virtual address (ELF gABI, "Symbol Values"). Variant II puts the block
                    // below the thread pointer, so the offset the code uses is negative.
                    let tpoff = s.value as i64 - tls_size as i64;
                    Some(tpoff.wrapping_add(r_addend) as u64)
                }
                R_X86_64_64 => {
                    // S + A: an absolute address of a symbol plus the addend, which is what a real
                    // object's data segment is full of (entry 89 counts 3728 of them in one library).
                    let s = self.info.sym(sym);
                    let version = self.info.needed_version(sym);
                    let addr = self.resolve(host, &s.name, version.as_deref(), s.bind, r_offset)?;
                    Some((addr as u64).wrapping_add(r_addend as u64))
                }
                R_X86_64_GLOB_DAT | R_X86_64_JUMP_SLOT => {
                    let s = self.info.sym(sym);
                    let version = self.info.needed_version(sym);
                    let addr = self.resolve(host, &s.name, version.as_deref(), s.bind, r_offset)?;
                    Some(addr as u64)
                }
                R_X86_64_DTPMOD64 => {
                    // No TLS symbol is required here, and demanding one was wrong: a DTPMOD64 relocation names the
                    // module through the symbol index rather than through a symbol, so index 0 with `st_info` type 0 is
                    // exactly what the ABI says it is, and `require_tls` refused a relocation that was what it said it
                    // was (docs/DECISIONS.md entry 401). The object this was found on carries exactly one TLS
                    // relocation, at the offset the message named.
                    //
                    // What it still asks for is the segment: an object with no PT_TLS has no thread-local block for the
                    // module id to name, and dropping that check as well would have applied the relocation silently
                    // (docs/DECISIONS.md entry 402).
                    self.require_tls_segment(r_offset, &self.info.sym(sym).name)?;
                    // The id this load registered, which is what the loader's own `__tls_get_addr`
                    // answers from. There is no other module to name.
                    Some(module)
                }
                R_X86_64_DTPOFF64 => {
                    let s = self.info.sym(sym);
                    self.require_tls(r_offset, &s.name, s.ty)?;
                    Some(s.value.wrapping_add(r_addend as u64))
                }
                other => {
                    return Err(LoadError::Relocation {
                        kind: other,
                        offset: r_offset,
                    })
                }
            };
            if let Some(v) = value {
                unsafe { std::ptr::write_unaligned(where_, v) };
            }
            if trace {
                // The last line this prints before the fault is the relocation that faulted, and the type on that line
                // names the defect: a GLOB_DAT against a name that resolved to nothing, an addend into a page that is not
                // mapped, a RELRO slot written after it was protected. The type is spelled rather than numbered, because
                // a reader with the ABI in front of them and a 6 in the log is a reader doing arithmetic
                // (docs/DECISIONS.md entry 761).
                let name = if sym == 0 {
                    None
                } else {
                    Some(self.info.sym(sym).name)
                };
                // Every relocation prints the address it writes, whether or not it names a symbol, and the value for
                // every arm that computes one: a RELATIVE carries symbol index 0, and RELATIVE is the commonest type in
                // this object and the arm that adds the load base to an addend, so a death on one that printed only its
                // type and index would be half the reading it exists for (docs/DECISIONS.md entry 762).
                match (name, value) {
                    (Some(n), Some(v)) => eprintln!(
                        "loader reloc: #{index} {} sym {n} writes {v:#018x} at {:#x} = base + {r_offset:#x}",
                        Self::reloc_kind_name(kind),
                        where_ as usize
                    ),
                    (Some(n), None) => eprintln!(
                        "loader reloc: #{index} {} sym {n} writes nothing at {:#x} = base + {r_offset:#x}",
                        Self::reloc_kind_name(kind),
                        where_ as usize
                    ),
                    (None, Some(v)) => eprintln!(
                        "loader reloc: #{index} {} writes {v:#018x} at {:#x} = base + {r_offset:#x}",
                        Self::reloc_kind_name(kind),
                        where_ as usize
                    ),
                    (None, None) => eprintln!(
                        "loader reloc: #{index} {} writes nothing at {:#x} = base + {r_offset:#x}",
                        Self::reloc_kind_name(kind),
                        where_ as usize
                    ),
                }
            }
        }
        Ok(())
    }

    /// The segment half of the TLS check: an object with no `PT_TLS` segment has no thread-local block for any
    /// relocation to name, whatever symbol it carries. `DTPMOD64` asks this and not for a symbol type, because a
    /// `DTPMOD64` relocation names its module through the symbol index and never carries an `STT_TLS` symbol
    /// (docs/DECISIONS.md entry 402).
    fn require_tls_segment(&self, offset: u64, name: &str) -> Result<(), LoadError> {
        if self.tls.is_none() {
            return Err(LoadError::Unsupported(format!(
                "a thread-local relocation at {offset:#x} against {name} but the object has no PT_TLS"
            )));
        }
        Ok(())
    }

    fn require_tls(&self, offset: u64, name: &str, ty: u8) -> Result<(), LoadError> {
        if self.tls.is_none() {
            return Err(LoadError::Unsupported(format!(
                "a thread-local relocation at {offset:#x} against {name} but the object has no PT_TLS"
            )));
        }
        if ty != STT_TLS {
            return Err(LoadError::Unsupported(format!(
                "a thread-local relocation at {offset:#x} against {name}, which is st_info type {ty} and not a TLS symbol"
            )));
        }
        Ok(())
    }

    /// The address a relocation against `name` gets, or a failure that names the symbol and its
    /// version.
    ///
    /// Three places, in this order: the modules this object names in `DT_NEEDED`, the host's table, and
    /// nothing else. The loader's own `__tls_get_addr` is the one name it answers itself.
    ///
    /// A name in neither place gets one of two answers, and the reference's binding picks which
    /// (docs/DECISIONS.md entry 126). A global reference is not guessed, not left as a null and not
    /// skipped: the load fails and the message carries the name and, when there is one, the version
    /// (entries 85 and 87). A weak reference resolves to zero, because the object itself said it can
    /// do without the name: the slot gets zero, the name is recorded in `weak_unresolved`, and a call
    /// through that slot faults at the call site instead of returning a number nothing computed.
    fn resolve(
        &mut self,
        host: &Host,
        name: &str,
        version: Option<&str>,
        bind: u8,
        offset: u64,
    ) -> Result<usize, LoadError> {
        let asked = match version {
            Some(v) => format!("{name}@{v}"),
            None => name.to_string(),
        };
        if name.is_empty() {
            return Err(LoadError::Symbol(format!(
                "a symbol relocation at {offset:#x} names symbol 0, which has no name to resolve"
            )));
        }
        if name == "__tls_get_addr" {
            // The loader's own TLS entry answers this name under any version (docs/DECISIONS.md entry 406). A versioned
            // import is the same call with a version attached: the version says which C library defined the name, and
            // this loader is what answers it, so the version is recorded as not honoured rather than made a refusal.
            // The refusal is kept for a name nothing answers, which is the path below.
            match version {
                None => self
                    .resolutions
                    .push(format!("{asked} <- the loader's own __tls_get_addr")),
                Some(_) => self.resolutions.push(format!(
                    "{asked} <- the loader's own __tls_get_addr, version not honoured"
                )),
            }
            return Ok(tls_get_addr_address());
        }
        // The object's own definition comes first. A shared object that is not preempted resolves its
        // own references to its own symbols, and every fixture that has a global variable and reads it
        // through the GOT has a relocation that lands here.
        if let Some(found) = self.info.find_for(name, version) {
            let addr = if found.ty == STT_TLS {
                self.tls_block + found.value as usize
            } else {
                self.base + found.value as usize
            };
            self.resolutions
                .push(format!("{asked} <- the object's own definition"));
            return Ok(addr);
        }
        // An unversioned reference to a name this image defines at some version binds to its own definition. The shim
        // defines `wcslcpy` at bionic's `LIBC` version - a version of its own, not the host's - and calls it without one;
        // under dlopen the system loader binds that call to the definition in the same image, and this loader has to do
        // the same rather than treating the versioned definition as absent (docs/DECISIONS.md entry 505).
        if version.is_none() {
            if let Some(found) = self.info.find_any(name) {
                let addr = if found.ty == STT_TLS {
                    self.tls_block + found.value as usize
                } else {
                    self.base + found.value as usize
                };
                self.resolutions.push(format!(
                    "{asked} <- the object's own definition at its own version"
                ));
                return Ok(addr);
            }
        }
        for needed in self.needed.clone() {
            // A soname this host answers with its own library: the import is the host's, because the mapping says that
            // library is what the guest asked for (docs/DECISIONS.md entries 489 and 505).
            if let Some(library) = host_library_path(&needed) {
                // Only the library's own names: an address the host resolves for a name this library does not define is
                // some other library's, and answering a guest's import with it would be the leak this mapping must not
                // become (docs/DECISIONS.md entry 505).
                if let Some(addr) =
                    sys::host_symbol(name).filter(|addr| sys::address_belongs_to(*addr, &library))
                {
                    self.resolutions.push(match version {
                        Some(_) => format!("{asked} <- the host's {needed}, version not honoured"),
                        None => format!("{asked} <- the host's {needed}"),
                    });
                    return Ok(addr);
                }
            }
            let Some(module) = module_named(&needed) else {
                continue;
            };
            if let Some(found) = module.located(name, version) {
                self.resolutions.push(format!(
                    "{asked} <- module {} {}",
                    module.name(),
                    module.mechanism()
                ));
                return Ok(found.address);
            }
        }
        // A host image's own exports are in this image's resolution scope: the shim is one implementation of the surface,
        // and a name it defines is answered by its code before the census table is asked (docs/DECISIONS.md entry 505).
        if self.kind == Kind::Guest {
            for module in host_images() {
                // A versioned reference whose name the shim defines without a version is the same symbol: the version the
                // reference carries is bionic's, and the shim's own export is the definition. Recorded as not honoured
                // rather than made a refusal, the same way the host table's unversioned names answer a versioned
                // reference (docs/DECISIONS.md entry 505).
                let found = module.located(name, version).or_else(|| {
                    if version.is_some() {
                        module.located(name, None)
                    } else {
                        None
                    }
                });
                if let Some(found) = found {
                    self.resolutions.push(match version {
                        Some(_) => format!(
                            "{asked} <- module {} (a host image), version not honoured",
                            module.name()
                        ),
                        None => format!(
                            "{asked} <- module {} (a host image) {}",
                            module.name(),
                            module.mechanism()
                        ),
                    });
                    return Ok(found.address);
                }
            }
        }
        if self.kind == Kind::Host {
            // A host image's imports are the host's C library. The version is the one the host's own headers stamped on the
            // reference (`chmod@GLIBC_2.2.5`), and the host process is what defines it, so the name is asked for and the
            // version recorded as not honoured rather than made a refusal.
            if let Some(addr) = sys::host_symbol(name) {
                self.resolutions.push(match version {
                    Some(_) => format!("{asked} <- the host process, version not honoured"),
                    None => format!("{asked} <- the host process"),
                });
                return Ok(addr);
            }
        }
        if let Some(addr) = host.lookup(name, version) {
            self.resolutions.push(format!("{asked} <- the host table"));
            return Ok(addr);
        }
        // A versioned import against a table that carries no versions: the name is the same symbol, and the table is
        // ours rather than a library's, so the version is recorded as not honoured instead of the load failing on it.
        // `stderr@GLIBC_2.2.5` is the case this was found on (docs/DECISIONS.md entry 401).
        if version.is_some() {
            if let Some(addr) = host.lookup(name, None) {
                self.resolutions
                    .push(format!("{asked} <- the host table, version not honoured"));
                return Ok(addr);
            }
        }
        // A guest's last chance before the refusal: the host process itself. It fires only where the shim's surface and the
        // table have nothing - which on Linux is the same three bionic-specific names - and the answer is recorded in its own
        // bucket so the census counts it instead of the load quietly succeeding (docs/DECISIONS.md entry 540).
        if self.kind != Kind::Host && host.guest_fallthrough {
            if let Some(addr) = sys::host_symbol(name) {
                self.resolutions.push(match version {
                    Some(_) => format!("{asked} <- the host process as a guest's fallthrough, version not honoured"),
                    None => format!("{asked} <- the host process as a guest's fallthrough"),
                });
                return Ok(addr);
            }
        }
        if bind == STB_WEAK {
            self.resolutions.push(format!(
                "{asked} <- unresolved: the object imports it weak and nothing provides it"
            ));
            self.weak_unresolved.push(asked);
            return Ok(0);
        }
        let mut hint = String::new();
        let known_in_module = self
            .needed
            .iter()
            .filter_map(|n| module_named(n))
            .any(|m| m.knows(name));
        if known_in_module || host.knows(name) {
            hint = match version {
                Some(v) => format!(" (the name is known, but not at version {v})"),
                None => " (the name is known only at a version this reference does not ask for)"
                    .to_string(),
            };
        }
        // Recorded, not returned: the load goes on to find every other name it cannot resolve, and the list is reported
        // once at the end of the relocations (docs/DECISIONS.md entry 533). The slot is left at zero, and nothing runs
        // through it because the load fails before any of the object's own code does.
        let record = if self.kind == Kind::Host {
            format!(
                "{asked} is undefined in the object and the host process does not provide it{hint}"
            )
        } else if self.needed.is_empty() {
            format!("{asked} is undefined in the object and the host does not provide it{hint}")
        } else {
            format!(
                "{asked} is undefined in the object and neither {} nor the host's table provides it{hint}",
                self.needed.join(", ")
            )
        };
        // One entry per name, in first-seen order: a name imported at eight sites is one name and eight relocations, and a
        // count that says eight overstates the work by the number of sites - the same defect as a set whose printed size
        // disagrees with its stated size (docs/DECISIONS.md entry 541).
        if !self
            .unresolved
            .iter()
            .any(|existing| existing.starts_with(&format!("{asked} ")))
        {
            self.unresolved.push(record);
        }
        Ok(0)
    }

    /// The list of names this load could not resolve, as one error: the first name keeps the shape a reader and a row
    /// already grep for, and every other name follows it (docs/DECISIONS.md entry 533).
    fn unresolved_error(&self) -> Option<LoadError> {
        if self.unresolved.is_empty() {
            return None;
        }
        let first = &self.unresolved[0];
        // Every name in the list, the first one included: a set whose printed size disagrees with its stated size is the same
        // arithmetic problem as `listed` minus `exports.len()`, and a reader who counts 24 for a set of 25 has been told
        // something false by the shape of the message (docs/DECISIONS.md entry 536).
        let all: Vec<String> = self
            .unresolved
            .iter()
            .map(|name| format!("  {name}"))
            .collect();
        Some(LoadError::Symbol(if all.len() == 1 {
            format!("{first} (in {})", self.path)
        } else {
            format!(
                "{first} (in {}); {} name(s) could not be resolved in this load, and the whole set is:\n{}",
                self.path,
                self.unresolved.len(),
                all.join("\n")
            )
        }))
    }

    /// Find an exported symbol by name, through the module's own hash table.
    ///
    /// The address is the one to call: the load base plus `st_value` for a function or object, and the
    /// thread-local block plus the symbol's offset inside it for a `TLS` symbol. When the name is
    /// exported at more than one version, this returns the unversioned one or the default version.
    pub fn symbol(&self, name: &str) -> Result<(usize, u8), LoadError> {
        let found = self
            .info
            .find(name)
            .ok_or_else(|| LoadError::Symbol(format!("{name} is not exported by this object")))?;
        let addr = if found.ty == STT_TLS {
            self.tls_block + found.value as usize
        } else {
            self.base + found.value as usize
        };
        Ok((addr, found.ty))
    }

    /// The size the object's own symbol table gives a symbol, which is the extent of the function it names. A probe that
    /// reports which frame a return address belongs to needs this rather than a window it chose itself
    /// (docs/DECISIONS.md entry 433).
    pub fn symbol_size(&self, name: &str) -> Option<usize> {
        self.info.find(name).map(|found| found.size as usize)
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

    /// The address of an exported function that takes two integer arguments (`SysV2`).
    pub fn entry2(&self, name: &str) -> Result<SysV2, LoadError> {
        Ok(unsafe { std::mem::transmute::<usize, SysV2>(self.function(name)?) })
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

    /// The object's own start-up and shutdown entries, and the flags it sets (docs/DECISIONS.md entry
    /// 88). Nothing here is applied: this is the reading, and the refusals happen here too, before a
    /// single page is protected or a single constructor runs.
    fn read_startup(&mut self) -> Result<(), LoadError> {
        self.flags = self.dynamic_value(DT_FLAGS).unwrap_or(0);
        self.flags_1 = self.dynamic_value(DT_FLAGS_1).unwrap_or(0);
        self.init = self.dynamic_value(DT_INIT);
        self.fini = self.dynamic_value(DT_FINI);
        if std::env::var_os("ANYANDROID_ARRAYS_EARLY").is_some() {
            self.init_array = self.function_array(DT_INIT_ARRAY, DT_INIT_ARRAYSZ);
            self.fini_array = self.function_array(DT_FINI_ARRAY, DT_FINI_ARRAYSZ);
        }
        // `DT_INIT_ARRAY` and `DT_FINI_ARRAY` are read later, by `read_startup_arrays`, because they are slot arrays and a
        // slot is only the address it names after the relocations that write it: this object's entries are zero in the file
        // and filled by `R_*_RELATIVE` and symbol relocations, so reading them here found nothing and the object's own
        // constructors never ran (docs/DECISIONS.md entry 719). `DT_INIT` and `DT_FINI` stay here: they are `d_ptr`
        // addresses, not slots, and no relocation writes them.
        if self.dynamic_value(DT_PREINIT_ARRAY).is_some()
            || self.dynamic_value(DT_PREINIT_ARRAYSZ).is_some()
        {
            return Err(LoadError::Unsupported(
                "DT_PREINIT_ARRAY is an executable's array: a shared object has no pre-initialiser"
                    .into(),
            ));
        }
        self.check_flags(DT_FLAGS, self.flags, DT_FLAGS_BITS)?;
        self.check_flags(DT_FLAGS_1, self.flags_1, DT_FLAGS_1_BITS)?;
        Ok(())
    }

    /// Every flag the object sets, and this loader's verdict on it. A flag it does not honour is a
    /// refusal that names it, never a silent pass: a flag is a statement about what the object needs,
    /// and a loader that ignores one is answering a different question than the one it was asked.
    fn check_flags(
        &mut self,
        tag: i64,
        value: u64,
        table: &[(u64, &'static str, Option<&'static str>)],
    ) -> Result<(), LoadError> {
        let known = table.iter().fold(0u64, |acc, (bit, _, _)| acc | bit);
        let unknown = value & !known;
        if unknown != 0 {
            return Err(LoadError::Unsupported(format!(
                "the object's {} has {unknown:#x} set, which is not a flag this loader knows",
                if tag == DT_FLAGS {
                    "DT_FLAGS"
                } else {
                    "DT_FLAGS_1"
                }
            )));
        }
        for (bit, name, verdict) in table {
            if value & bit == 0 {
                continue;
            }
            match verdict {
                Some(why) => self
                    .flag_lines
                    .push(format!("{name} ({bit:#x}): honoured, {why}")),
                None => {
                    return Err(LoadError::Unsupported(format!(
                        "the object's {} sets {name} ({bit:#x}), which this loader does not honour",
                        if tag == DT_FLAGS {
                            "DT_FLAGS"
                        } else {
                            "DT_FLAGS_1"
                        }
                    )))
                }
            }
        }
        Ok(())
    }

    /// One of the two function arrays, as absolute addresses. A null entry is skipped, which is what a
    /// loader does with one: it is how an array's size is padded, not a function to call.
    fn function_array(&self, tag: i64, size_tag: i64) -> Vec<usize> {
        let (Some(at), Some(size)) = (self.dynamic_value(tag), self.dynamic_value(size_tag)) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for i in 0..(size as usize) / 8 {
            let v = unsafe {
                std::ptr::read_unaligned((self.base + at as usize + i * 8) as *const u64)
            };
            if v != 0 {
                out.push(self.base + v as usize);
            }
        }
        out
    }

    /// Make the `PT_GNU_RELRO` part of the data segment read-only, the way a dynamic linker does once
    /// every relocation is written (docs/DECISIONS.md entry 88).
    ///
    /// The range is page-aligned inward, which is what glibc does: a segment whose last page is shared
    /// with writable data cannot be protected without protecting that data too. When the aligned range
    /// is empty there is nothing to protect, and the note says so instead of claiming a protection that
    /// was never applied.
    fn apply_relro(&mut self) -> Result<(), LoadError> {
        // The instrument, behind the same variable as the relocation trace: the load that produced this one applied every
        // one of its 4357 relocations and then died before the stage print that follows this call, so this call is what is
        // left, and nothing about it is printed by anything else (docs/DECISIONS.md entry 764).
        let trace = std::env::var_os("ANYANDROID_TRACE_RELOC").is_some();
        let Some((vaddr, memsz)) = self.relro else {
            self.relro_note = "no PT_GNU_RELRO".to_string();
            if trace {
                eprintln!(
                    "loader relro: the object has no PT_GNU_RELRO, so this call does nothing"
                );
            }
            return Ok(());
        };
        let page = 4096usize;
        let raw_start = self.base + vaddr as usize;
        let raw_end = raw_start + memsz as usize;
        let start = raw_start & !(page - 1);
        let end = raw_end & !(page - 1);
        if trace {
            // Every number in the order it is computed, and the two the range is checked against: the header's own words,
            // the base, the unaligned range, the aligned one, and the reservation it has to lie inside. The header is read as
            // an ELF64 program header at a 56-byte stride with `p_vaddr` at +16 and `p_memsz` at +40, and the object's class
            // is refused before this point if it is not 64-bit, so the width is the class the file declares rather than an
            // assumption here (docs/DECISIONS.md entry 764).
            eprintln!(
                "loader relro: PT_GNU_RELRO p_vaddr {vaddr:#x} p_memsz {memsz:#x}, read as an ELF64 program header at a 56-byte stride"
            );
            eprintln!(
                "loader relro: base {:#x}, range before alignment {raw_start:#x}..{raw_end:#x}, reservation {:#x}..{:#x}",
                self.base, self.reserved.0, self.reserved.1
            );
            eprintln!(
                "loader relro: start {start:#x} and end {end:#x} are both rounded DOWN to the page, so the protected range never extends past the segment's end and may leave its last partial page writable, and its start can extend below p_vaddr by up to one page"
            );
        }
        if end <= start {
            self.relro_note = format!(
                "PT_GNU_RELRO [{}..{}] holds no whole page, so there is nothing to protect",
                start, end
            );
            if trace {
                eprintln!(
                    "loader relro: {end:#x} is not above {start:#x}, so the range holds no whole page and nothing is protected"
                );
            }
            return Ok(());
        }
        // A range that is not inside the reservation is refused rather than handed to the platform: a protect call outside
        // it would change the protection of a page this image never reserved, and the refusal names the side it fell
        // outside on rather than leaving a reader to compare two ranges (docs/DECISIONS.md entry 764).
        let (reserved_start, reserved_end) = self.reserved;
        if start < reserved_start || end > reserved_end {
            let side = if start < reserved_start {
                "below the reservation's start"
            } else {
                "above the reservation's end"
            };
            let why = format!(
                "PT_GNU_RELRO [{start:#x}..{end:#x}) falls {side}, so protecting it would change a page this image never reserved: the reservation is {reserved_start:#x}..{reserved_end:#x}"
            );
            if trace {
                eprintln!("loader relro: refusing before the call: {why}");
            }
            return Err(LoadError::Unsupported(why));
        }
        if trace {
            eprintln!(
                "loader relro: about to protect {start:#x}..{end:#x}, {} byte(s), read-only, through {}",
                end - start,
                Self::protect_how()
            );
        }
        match sys::protect(start, end - start, sys::PROT_READ) {
            Ok(()) => {
                if trace {
                    eprintln!(
                        "loader relro: the protect call returned 0, so {start:#x}..{end:#x} is read-only"
                    );
                }
            }
            Err(e) => {
                if trace {
                    eprintln!("loader relro: the protect call failed: {e}");
                }
                return Err(LoadError::System(e));
            }
        }
        self.relro_applied = Some((start, end));
        self.relro_note = format!("[{start:#x}..{end:#x}) made read-only");
        Ok(())
    }

    /// Read the object's start-up and shutdown arrays, after the relocations that fill their slots.
    ///
    /// Why this is not in `read_startup`: `read_startup` runs before anything is relocated, and a slot array holds zeros in
    /// the file - the addends live in the relocations - so an array read there is empty for every real object and the
    /// object's constructors silently do not run. The pinned arm64 object carries 58 such slots and the x86_64 one 56, all
    /// zero in the file; the run that found this called `main` on the x86_64 object and died on the first static it touched
    /// (docs/DECISIONS.md entry 719).
    fn read_startup_arrays(&mut self) -> Result<(), LoadError> {
        // The row that proves the ordering drives the old order through this hook: with `ANYANDROID_ARRAYS_EARLY` set,
        // `read_startup` reads the arrays before relocation and this does not read them again, which is exactly the
        // ordering the defect had. A row that only counted the entries afterwards could not tell the two apart
        // (docs/DECISIONS.md entry 719).
        if std::env::var_os("ANYANDROID_ARRAYS_EARLY").is_some() {
            return Ok(());
        }
        // Read as absolute addresses, not as offsets: `function_array` adds the base because the slots it was written for
        // hold offsets, and after relocation a slot holds the address itself - adding the base again lands in unmapped
        // memory, which is what the first version of this fix did and what the row's first run caught.
        self.init_array = self.array_after_relocation(DT_INIT_ARRAY, DT_INIT_ARRAYSZ)?;
        self.fini_array = self.array_after_relocation(DT_FINI_ARRAY, DT_FINI_ARRAYSZ)?;
        Ok(())
    }

    /// The slots of an array as the relocations left them: absolute addresses, zero entries skipped.
    ///
    /// The instrument behind the same variable as the relocation trace, and it is the one the load that produced entry 765
    /// needed: the object applied every relocation, returned from the relro protect, and died before the stage print that
    /// follows this call, so this is the only call left between the two (docs/DECISIONS.md entry 765). It prints the pair
    /// the dynamic section holds, the base, the absolute range, the reservation it has to lie inside, the units the size is
    /// in - bytes, bytes per element and entries, with the remainder that would prove the units wrong - and every element as
    /// it is read. A range outside the reservation is refused rather than read, naming the side it fell outside on, because
    /// a read past the mapping is a fault with no address in the trace that says where it came from.
    fn array_after_relocation(&self, tag: i64, size_tag: i64) -> Result<Vec<usize>, LoadError> {
        let trace = std::env::var_os("ANYANDROID_TRACE_RELOC").is_some();
        let name = match tag {
            DT_INIT_ARRAY => "DT_INIT_ARRAY",
            DT_FINI_ARRAY => "DT_FINI_ARRAY",
            _ => "an array",
        };
        let (Some(at), Some(size)) = (self.dynamic_value(tag), self.dynamic_value(size_tag)) else {
            if trace {
                eprintln!(
                    "loader arrays: {name} or its size is not in this object's dynamic section, so there is no array to read"
                );
            }
            return Ok(Vec::new());
        };
        // The element width this loop uses, printed rather than assumed: the loop below divides the size by it, so a size
        // that is not a whole number of elements is the case where the two disagree and the walk runs past the array
        // (docs/DECISIONS.md entry 765).
        let per = 8usize;
        let bytes = size as usize;
        let entries = bytes / per;
        let remainder = bytes % per;
        // Checked, not wrapped: the pair comes out of the object's own dynamic section, so a d_ptr near the top of the
        // address space is a malformed object rather than an impossible one, and a build with overflow checks turns the
        // addition into a panic that names the loader instead of the object. Both profiles have to reach the refusal, so
        // the arithmetic is the checked kind and the failure is a refusal (docs/DECISIONS.md entry 766).
        let range = self
            .base
            .checked_add(at as usize)
            .and_then(|s| s.checked_add(bytes).map(|e| (s, e)));
        let Some((start, end)) = range else {
            let why = format!(
                "{name} d_ptr {at:#x} plus the base {base:#x} plus {bytes} byte(s) is not an address this usize can hold, so it is refused rather than wrapped",
                base = self.base
            );
            if trace {
                eprintln!("loader arrays: refusing before the read: {why}");
            }
            return Err(LoadError::Unsupported(why));
        };
        let (reserved_start, reserved_end) = self.reserved;
        let inside = start >= reserved_start && end <= reserved_end;
        if trace {
            eprintln!(
                "loader arrays: {name} d_ptr {at:#x} and d_val {size:#x} as the dynamic section holds them, base {:#x}",
                self.base
            );
            eprintln!(
                "loader arrays: {name} absolute range {start:#x}..{end:#x}, reservation {reserved_start:#x}..{reserved_end:#x}, inside the reservation: {inside}"
            );
            eprintln!(
                "loader arrays: {name} units: {bytes} byte(s) at {per} byte(s) per element, so {entries} element(s) and {remainder} byte(s) left over"
            );
        }
        if !inside {
            let side = if start < reserved_start {
                "below the reservation's start"
            } else {
                "above the reservation's end"
            };
            let why = format!(
                "{name} [{start:#x}..{end:#x}) falls {side}, so reading it would read memory this image never reserved: the reservation is {reserved_start:#x}..{reserved_end:#x}"
            );
            if trace {
                eprintln!("loader arrays: refusing before the read: {why}");
            }
            return Err(LoadError::Unsupported(why));
        }
        let mut out = Vec::new();
        for i in 0..entries {
            let slot = start + i * per;
            let v = unsafe { std::ptr::read_unaligned(slot as *const u64) };
            if trace {
                eprintln!(
                    "loader arrays: {name} entry {i} of {entries} at {slot:#x} holds {v:#x}{}",
                    if v == 0 { ", skipped as empty" } else { "" }
                );
            }
            if v != 0 {
                out.push(v as usize);
            }
        }
        if trace {
            // An empty array has no last index, and printing one wrapped to `usize::MAX` is a sentence that cannot be true on
            // a path this row reaches (docs/DECISIONS.md entry 766).
            if entries == 0 {
                eprintln!(
                    "loader arrays: {name} holds no elements: {bytes} byte(s) at {per} byte(s) per element, so there is nothing to read and no last index"
                );
            } else {
                eprintln!(
                    "loader arrays: {name} read all {entries} element(s), the last index being {}, so the array is done here",
                    entries - 1
                );
            }
        }
        Ok(out)
    }

    /// Run the object's own start-up code: `DT_INIT` first, then `DT_INIT_ARRAY` in ascending order,
    /// which is the order a dynamic linker uses (docs/DECISIONS.md entry 88).
    fn run_init(&mut self) {
        // The instrument the object's own initialisers needed: three earlier instruments printed the dependency's numbers and
        // were read as the object's, so this one names its module on every line and prints the count before the first call, so
        // a short or empty list is visible rather than inferred. Each address is printed before the call it is about to make
        // and again after it returns, so the last line in a dead run is the initialiser that died rather than the one before
        // it (docs/DECISIONS.md entry 767).
        let trace = std::env::var_os("ANYANDROID_TRACE_RELOC").is_some();
        let module = self.path.clone();
        let count = self.init_array.len() + usize::from(self.init.is_some());
        if trace {
            eprintln!(
                "loader init: {module} has {count} initialiser(s) to run, {} in DT_INIT_ARRAY and DT_INIT {}",
                self.init_array.len(),
                if self.init.is_some() { "present" } else { "absent" }
            );
        }
        let base = self.base;
        let init = self.init;
        let array = self.init_array.clone();
        // The initialisers run on a stack the loader creates and sizes, not on the caller's (docs/DECISIONS.md entry 937).
        // A Windows run died with 0xc00000fd at a stack pointer that was the host thread's, which says the guest's
        // constructors had been running on whatever stack did the load: one megabyte on a Windows main thread, two on a Rust
        // one, and nothing in this tree chose it. The size is 8 MiB, which is twice the largest default a host here gives a
        // thread, so a constructor that recurses has the room a guest on a 64-bit host would expect, and it is committed
        // lazily, so the cost is address space rather than memory. What it buys beyond the room is attribution: the index is
        // recorded before each call, so a death inside one names which initialiser it was instead of leaving a stack pointer
        // at the guard page.
        const INIT_STACK: usize = 8 * 1024 * 1024;
        let spawned = std::thread::Builder::new()
            .name("guest-init".into())
            .stack_size(INIT_STACK)
            .spawn(move || {
                let mut index = 0usize;
                if let Some(v) = init {
                    let at = base + v as usize;
                    index += 1;
                    INIT_IN_PROGRESS.store(index, Ordering::Relaxed);
                    INIT_TOTAL.store(count, Ordering::Relaxed);
                    if trace {
                        eprintln!(
                            "loader init: {module} about to call DT_INIT at {at:#x}, the first of {count}"
                        );
                    }
                    unsafe { call_startup(at) };
                    if trace {
                        eprintln!("loader init: {module} DT_INIT at {at:#x} returned");
                    }
                }
                let total = array.len();
                for (at_index, at) in array.into_iter().enumerate() {
                    // `init_array` comes from `array_after_relocation`, so its entries are already absolute: adding the base
                    // again sent the first call to 0xffa0744af070, an address outside the module, and the process died with
                    // 139. The trace line names the address, which is how the double add was found.

                    index += 1;
                    INIT_IN_PROGRESS.store(index, Ordering::Relaxed);
                    if trace {
                        eprintln!(
                            "loader init: {module} about to call DT_INIT_ARRAY entry {at_index} of {total} at {at:#x}, initialiser {index} of {count}"
                        );
                    }
                    unsafe { call_startup(at) };
                    if trace {
                        eprintln!("loader init: {module} DT_INIT_ARRAY entry {at_index} of {total} at {at:#x} returned");
                    }
                }
                INIT_IN_PROGRESS.store(0, Ordering::Relaxed);
            });
        match spawned {
            Ok(handle) => match handle.join() {
                Ok(()) => self.started = true,
                // A thread that panicked did not finish the list, so the object is not started: the count it printed and the
                // index it recorded say where it stopped, and marking it started would hide both (docs/DECISIONS.md entry 937).
                Err(_) => {
                    let name = self.path.clone();
                    eprintln!(
                        "loader init: {name} died inside one of its {count} initialiser(s), so it is not marked started"
                    );
                }
            },
            // An object whose initialisers did not run is not started, and saying so is the difference between a module
            // that works and one that looks loaded and has no constructors behind it (docs/DECISIONS.md entry 719).
            Err(error) => {
                let name = self.path.clone();
                eprintln!("loader init: {name} could not start its initialiser thread ({error}), so its {count} initialiser(s) did not run and the module is not started");
            }
        }
    }

    /// Run the object's shutdown code: `DT_FINI_ARRAY` in descending order, then `DT_FINI`, which is the
    /// order a dynamic linker uses (docs/DECISIONS.md entry 88).
    ///
    /// The mapping is kept, so a caller can still read what the destructors wrote, and the module stays
    /// in the registry. A real `dlclose` unmaps and unregisters; this is not that, and entry 88 says so.
    pub fn unload(&mut self) -> Result<(), LoadError> {
        if self.unloaded {
            return Ok(());
        }
        // The C++ ABI's atexit handlers for this dso run first, then the file's own shutdown code, which is
        // the order a dynamic linker uses (docs/DECISIONS.md entry 95). The handle is the object's own
        // `__dso_handle`, read out of the object rather than assumed: an object that does not define one has
        // no registrations this loader can attribute to it.
        if let Ok((at, _)) = self.symbol("__dso_handle") {
            let handle = self.read_u64(at) as *mut std::ffi::c_void;
            if !handle.is_null() {
                self.atexit_ran = Some(crate::shim::atexit::pending());
                // The handlers are the object's own code, and the handle came out of the object's own
                // `__dso_handle`, which is why this is sound at the call site and not inside the shim.
                unsafe { crate::shim::atexit::finalize(handle) };
            }
        }
        let mut fini_array = self.fini_array.clone();
        fini_array.reverse();
        for at in fini_array {
            unsafe { call_startup(at) };
        }
        if let Some(v) = self.fini {
            unsafe { call_startup(self.base + v as usize) };
        }
        self.unloaded = true;
        Ok(())
    }
}

/// Call one start-up or shutdown function.
///
/// A dynamic linker passes an initialiser three arguments: for a `dlopen`ed object glibc passes
/// `(0, NULL, NULL)`. The fixture's functions take none, and a function that takes none ignores the
/// registers, but the call is typed with three so the object gets zeros rather than whatever the caller
/// happened to leave in `%rdi`, `%rsi` and `%rdx`.
unsafe fn call_startup(at: usize) {
    let f: SysV3 = unsafe { std::mem::transmute::<usize, SysV3>(at) };
    unsafe { f(0, 0, 0) };
}

/// `DT_FLAGS`, with this loader's verdict on each bit: `Some(reason)` when it is honoured, `None` when
/// the load is refused.
const DT_FLAGS_BITS: &[(u64, &str, Option<&str>)] = &[
    (0x1, "DF_ORIGIN", None),
    (0x2, "DF_SYMBOLIC", None),
    (
        0x4,
        "DF_TEXTREL",
        Some("the segments are committed writable before the relocations are written, so a relocation into text is applied"),
    ),
    (
        0x8,
        "DF_BIND_NOW",
        Some("every slot is bound before the object is callable, so there is no lazy binding to turn off"),
    ),
    (
        0x10,
        "DF_STATIC_TLS",
        Some("the thread-local block is allocated at load and reached through the thread pointer"),
    ),
];

/// `DT_FLAGS_1`, the same way. `DF_1_NOW` is the one bit that changes nothing here: the loader has no
/// lazy binding, so it binds eagerly whether the object asks or not.
const DT_FLAGS_1_BITS: &[(u64, &str, Option<&str>)] = &[
    (
        0x1,
        "DF_1_NOW",
        Some("every slot is bound before the object is callable, which is what this asks for"),
    ),
    (0x2, "DF_1_GLOBAL", None),
    (0x4, "DF_1_GROUP", None),
    (0x8, "DF_1_NODELETE", None),
    (0x10, "DF_1_LOADFLTR", None),
    (0x20, "DF_1_INITFIRST", None),
    (0x40, "DF_1_NOOPEN", None),
    (0x80, "DF_1_ORIGIN", None),
    (0x100, "DF_1_DIRECT", None),
    (0x200, "DF_1_TRANS", None),
    (0x400, "DF_1_INTERPOSE", None),
    (0x800, "DF_1_NODEFLIB", None),
    (0x1000, "DF_1_NODUMP", None),
    (0x2000, "DF_1_CONFALT", None),
    (0x4000, "DF_1_ENDFILTEE", None),
    (0x8000, "DF_1_DISPRELDNE", None),
    (0x10000, "DF_1_DISPRELPND", None),
    (0x20000, "DF_1_NODIRECT", None),
    (0x40000, "DF_1_IGNMULDEF", None),
    (0x80000, "DF_1_NOKSYMS", None),
    (0x100000, "DF_1_NOHDR", None),
    (0x200000, "DF_1_EDITED", None),
    (0x400000, "DF_1_NORELOC", None),
    (0x800000, "DF_1_SYMINTPOSE", None),
    (0x1000000, "DF_1_GLOBAUDIT", None),
    (0x2000000, "DF_1_SINGLETON", None),
    (0x4000000, "DF_1_STUB", None),
    (0x8000000, "DF_1_PIE", None),
];

/// What an object says about itself, read out of the file's own bytes (docs/DECISIONS.md entry 89).
pub struct Facts {
    /// `DT_SONAME`, or the empty string when the file has none.
    pub soname: String,
    /// `DT_NEEDED`, in the order the file lists them.
    pub needed: Vec<String>,
    /// Which symbol table the file carries, in the loader's own words.
    pub hash: String,
    /// Every name the file imports, in `dynsym` order, as `name` or `name@VERSION`.
    pub imports: Vec<String>,
    /// The subset of `imports` the file binds weak, in the same form: the names it says it can live without.
    /// Which of them nothing provides is decided by the load and not here, and this is what lets a row say a
    /// name was left at zero rather than treating it as a hole in the table (docs/DECISIONS.md entry 132).
    pub weak_imports: Vec<String>,
    /// How many relocations the file carries of each type, as (type, count), lowest type first. The mix
    /// is a fact about the file, and it is what says whether the loader's handled set is the one this
    /// object needs — a reader can compare it with the types the loader handles instead of taking a
    /// sentence's word for it.
    pub relocations: Vec<(u32, usize)>,
}

/// Read the dynamic section and the symbol table out of the file, without mapping it.
///
/// This is the reading a load is built on, done over file offsets rather than addresses, so that it is
/// available when the load itself is refused — which is what happens to every object whose imports this
/// loader cannot yet satisfy. An object that will not load is still an object that can be counted.
pub fn inspect(data: &[u8]) -> Result<Facts, LoadError> {
    let (phoff, phnum) = check_header(data)?;
    let mut loads: Vec<(u64, u64, u64)> = Vec::new();
    let mut dynamic: Option<(u64, u64)> = None;
    for i in 0..phnum {
        let at = phoff + i * 56;
        let p_type = u32_at(data, at)?;
        let p_offset = u64_at(data, at + 8)?;
        let p_vaddr = u64_at(data, at + 16)?;
        let p_filesz = u64_at(data, at + 32)?;
        let p_memsz = u64_at(data, at + 40)?;
        if p_type == PT_LOAD {
            loads.push((p_vaddr, p_offset, p_filesz));
        }
        if p_type == PT_DYNAMIC {
            dynamic = Some((p_vaddr, p_memsz));
        }
    }
    let to_offset = |vaddr: u64| -> Option<usize> {
        loads
            .iter()
            .find(|(v, _, sz)| vaddr >= *v && vaddr < v + sz)
            .map(|(v, o, _)| (*o + (vaddr - v)) as usize)
    };
    let (dvaddr, dsize) = dynamic.ok_or_else(|| LoadError::NotElf("no PT_DYNAMIC".into()))?;
    let doff = to_offset(dvaddr)
        .ok_or_else(|| LoadError::NotElf("the dynamic section is not inside a PT_LOAD".into()))?;
    let mut entries: Vec<(i64, u64)> = Vec::new();
    for i in 0..(dsize as usize) / 16 {
        let tag = i64_at(data, doff + i * 16)?;
        let val = u64_at(data, doff + i * 16 + 8)?;
        if tag == DT_NULL {
            break;
        }
        entries.push((tag, val));
    }
    let get = |tag: i64| entries.iter().find(|(t, _)| *t == tag).map(|(_, v)| *v);
    let strtab = to_offset(get(DT_STRTAB).ok_or_else(|| LoadError::NotElf("no DT_STRTAB".into()))?)
        .ok_or_else(|| LoadError::NotElf("DT_STRTAB is not in a PT_LOAD".into()))?;
    let symtab = to_offset(get(DT_SYMTAB).ok_or_else(|| LoadError::NotElf("no DT_SYMTAB".into()))?)
        .ok_or_else(|| LoadError::NotElf("DT_SYMTAB is not in a PT_LOAD".into()))?;
    let syment = get(DT_SYMENT).unwrap_or(24) as usize;

    // How many symbols the table holds: the SysV table says so outright, and a file that carries only the
    // GNU table has to be walked to the end of the last chain.
    let count = if let Some(at) = get(DT_HASH) {
        let off =
            to_offset(at).ok_or_else(|| LoadError::NotElf("DT_HASH is not in a PT_LOAD".into()))?;
        u32_at(data, off + 4)? as usize
    } else if let Some(at) = get(syms::DT_GNU_HASH) {
        let off = to_offset(at)
            .ok_or_else(|| LoadError::NotElf("DT_GNU_HASH is not in a PT_LOAD".into()))?;
        let nbuckets = u32_at(data, off)? as usize;
        let symoffset = u32_at(data, off + 4)? as usize;
        let bloom = u32_at(data, off + 8)? as usize;
        let buckets = off + 16 + bloom * 8;
        let chains = buckets + nbuckets * 4;
        let mut end = symoffset;
        for b in 0..nbuckets {
            let mut index = u32_at(data, buckets + b * 4)? as usize;
            if index < symoffset {
                continue;
            }
            while u32_at(data, chains + (index - symoffset) * 4)? & 1 == 0 {
                index += 1;
            }
            end = end.max(index + 1);
        }
        end
    } else {
        return Err(LoadError::Unsupported(
            "neither DT_HASH nor DT_GNU_HASH: there is no symbol table to read".into(),
        ));
    };

    let hash = {
        let mut text = String::new();
        if let Some(at) = get(syms::DT_GNU_HASH) {
            let off = to_offset(at)
                .ok_or_else(|| LoadError::NotElf("DT_GNU_HASH is not in a PT_LOAD".into()))?;
            let gnu = Hash::Gnu {
                at,
                nbuckets: u32_at(data, off)? as usize,
                symoffset: u32_at(data, off + 4)? as usize,
                bloom: u32_at(data, off + 8)? as usize,
                shift: u32_at(data, off + 12)?,
            };
            text.push_str(&gnu.to_string());
            if get(DT_HASH).is_some() {
                text.push_str(&format!(
                    "; the file also carries DT_HASH (sysv), {count} symbols"
                ));
            }
        } else if let Some(at) = get(DT_HASH) {
            let _ = at;
            text.push_str(&Hash::Sysv { nchain: count }.to_string());
        }
        text
    };

    // The relocation mix, over file offsets: DT_RELA and DT_JMPREL, the two tables a shared object of
    // this shape carries. A REL (no addend) table is counted too, since the reading does not depend on
    // the loader being able to apply it.
    let mut relocation_counts: std::collections::BTreeMap<u32, usize> = Default::default();
    let rela_tables = [
        (get(DT_RELA), get(DT_RELASZ).unwrap_or(0)),
        (get(DT_JMPREL), get(DT_PLTRELSZ).unwrap_or(0)),
    ];
    for (at, size) in rela_tables {
        let Some(at) = at else { continue };
        let Some(off) = to_offset(at) else {
            return Err(LoadError::NotElf(
                "a relocation table is not in a PT_LOAD".into(),
            ));
        };
        for i in 0..(size as usize) / 24 {
            let r_info = u64_at(data, off + i * 24 + 8)?;
            *relocation_counts
                .entry((r_info & 0xffff_ffff) as u32)
                .or_insert(0) += 1;
        }
    }
    let mut relocations: Vec<(u32, usize)> = relocation_counts.into_iter().collect();
    relocations.sort_by_key(|(kind, _)| *kind);

    let versym = get(syms::DT_VERSYM).and_then(to_offset);
    let verneed = get(syms::DT_VERNEED).and_then(to_offset);
    let version_of = |index: usize| -> Option<String> {
        let raw = u16_at(data, versym? + index * 2).ok()?;
        let want = raw & 0x7fff;
        if want < 2 {
            return None;
        }
        let mut entry = verneed?;
        loop {
            let vn_cnt = u16_at(data, entry + 2).ok()?;
            let vn_aux = u32_at(data, entry + 8).ok()? as usize;
            let vn_next = u32_at(data, entry + 12).ok()? as usize;
            let mut aux = entry + vn_aux;
            for _ in 0..vn_cnt {
                let vna_other = u16_at(data, aux + 6).ok()? & 0x7fff;
                let vna_name = u32_at(data, aux + 8).ok()? as usize;
                let vna_next = u32_at(data, aux + 12).ok()? as usize;
                if vna_other == want {
                    return Some(cstring(data, strtab + vna_name));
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
    };

    let mut imports = Vec::new();
    let mut weak_imports = Vec::new();
    for i in 0..count {
        let at = symtab + i * syment;
        let st_name = u32_at(data, at)? as usize;
        let st_info = u8_at(data, at + 4)?;
        let shndx = u16_at(data, at + 6)?;
        if shndx != 0 || st_name == 0 {
            continue;
        }
        let name = cstring(data, strtab + st_name);
        let printed = match version_of(i) {
            Some(v) => format!("{name}@{v}"),
            None => name,
        };
        if syms::binding_of(st_info) == STB_WEAK {
            weak_imports.push(printed.clone());
        }
        imports.push(printed);
    }

    Ok(Facts {
        soname: get(DT_SONAME)
            .map(|off| cstring(data, strtab + off as usize))
            .unwrap_or_default(),
        needed: entries
            .iter()
            .filter(|(t, _)| *t == DT_NEEDED)
            .map(|(_, off)| cstring(data, strtab + *off as usize))
            .collect(),
        hash,
        imports,
        weak_imports,
        relocations,
    })
}

fn cstring(data: &[u8], at: usize) -> String {
    let mut end = at;
    while end < data.len() && data[end] != 0 {
        end += 1;
    }
    String::from_utf8_lossy(&data[at..end]).into_owned()
}

fn i64_at(d: &[u8], at: usize) -> Result<i64, LoadError> {
    d.get(at..at + 8)
        .map(|b| i64::from_le_bytes(b.try_into().unwrap()))
        .ok_or_else(|| LoadError::NotElf(format!("read past the end at {at}")))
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

fn u8_at(d: &[u8], at: usize) -> Result<u8, LoadError> {
    d.get(at)
        .copied()
        .ok_or_else(|| LoadError::NotElf(format!("read past the end at {at}")))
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

/// The slots the record names, as (offset from the module base, the address the record expects there, what the slot is),
/// for the x86_64 `libc++_shared.so` the four reds fault in.
const NAMED_SLOTS: [(usize, usize, &str); 3] = [
    (
        0x156598,
        0xface0,
        "the GOT slot for _ZNSt6__ndk18ios_base4InitC1Ev",
    ),
    (
        0x156440,
        0xe96e0,
        "the GOT slot for _ZNSt6__ndk18ios_base4initEPv",
    ),
    (
        0x1522b8,
        0xfbdd0,
        "the .data.rel.ro vtable slot for __stdoutbuf<wchar_t>::overflow",
    ),
];

/// One line per named slot, with the word found and the address the record expects, for the module the run actually
/// mapped.
///
/// The offsets belong to one build, so they are printed only for a module whose file name is that build's, and each read is
/// bounds-checked against the module's own size: a different library with the same name prints that the offset is outside
/// what it mapped rather than reading whatever is there (docs/DECISIONS.md entry 853).
fn print_named_slots(image: &Image) {
    if !image.path.ends_with("libc++_shared.so") {
        return;
    }
    for line in named_slot_lines(image.base, image.size, |at| unsafe {
        *(at as *const usize)
    }) {
        println!("{line}");
    }
}

/// The lines `print_named_slots` prints, as a function of the module's base and size and a reader for a word.
///
/// The reader is a parameter so the lines can be tested on a host that does not have the library: the test supplies a
/// closure over a table and gets the same lines a run would print (docs/DECISIONS.md entry 854).
fn named_slot_lines(base: usize, size: usize, read: impl Fn(usize) -> usize) -> Vec<String> {
    let mut lines = Vec::new();
    for (offset, expected, what) in NAMED_SLOTS {
        if offset + core::mem::size_of::<usize>() > size {
            lines.push(format!(
                "loader slots: {what} at base+{offset:#x} is outside the {size} byte(s) this module mapped, so it is not read"
            ));
            continue;
        }
        let found = read(base + offset);
        let expected_address = base + expected;
        let verdict = if found == expected_address {
            "as the record expects"
        } else {
            "NOT what the record expects"
        };
        lines.push(format!(
            "loader slots: {offset:#x} expects base+{expected:#x} ({expected_address:#x}) for {what}, found {found:#x}: {verdict}"
        ));
    }
    lines
}

#[cfg(test)]
mod slot_tests {
    use super::{named_slot_lines, NAMED_SLOTS};

    /// The lines carry both numbers and the verdict is the comparison, not a constant: a host that printed "as the record
    /// expects" without reading the word passes the first case and fails the second, which holds the defect's own value
    /// base+0xfbe00 (docs/DECISIONS.md entry 854).
    #[test]
    fn the_slot_lines_name_the_expected_address_and_what_the_word_holds() {
        let base = 0x1000_0000usize;
        let size = 0x160000;
        let correct: Vec<(usize, usize)> = NAMED_SLOTS
            .iter()
            .map(|(offset, expected, _)| (base + offset, base + expected))
            .collect();
        let lines = named_slot_lines(base, size, |at| {
            correct
                .iter()
                .find(|(slot, _)| *slot == at)
                .map_or(0xdead_beef, |(_, value)| *value)
        });
        assert_eq!(lines.len(), 3);
        for line in &lines {
            assert!(
                line.contains("as the record expects"),
                "a slot holding the expected address was not reported as expected: {line}"
            );
        }
        let broken = named_slot_lines(base, size, |at| {
            if at == base + NAMED_SLOTS[0].0 {
                base + 0xfbe00
            } else {
                correct
                    .iter()
                    .find(|(slot, _)| *slot == at)
                    .map_or(0, |(_, value)| *value)
            }
        });
        assert!(
            broken[0].contains("NOT what the record expects")
                && broken[0].contains("fbe00")
                && broken[0].contains("face0"),
            "a slot holding base+0xfbe00 was not reported as wrong with both numbers: {}",
            broken[0]
        );
        // A module too small to hold the slots is said so rather than read: the offsets belong to one build, and a
        // different library with the same name must not be read past its own end.
        let short = named_slot_lines(base, 0x1000, |_| 0);
        assert!(
            short.iter().all(|line| line.contains("outside the")),
            "a module smaller than the slots was read anyway: {short:?}"
        );
    }
}
