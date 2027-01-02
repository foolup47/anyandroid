//! A PE image as a module the resolver can answer from (docs/DECISIONS.md entry 529).
//!
//! Why this exists: on the platform this project is for, the shim is a DLL, not a shared object, and a guest's imports
//! have to be answered from it. A PE image has no `DT_SYMTAB`, no `DT_STRTAB` and no hash table, so there is nothing for
//! the ELF reader in `syms.rs` to read: what it has instead is an export directory, which lists the names the image
//! exports and the RVA of each. This module reads that directory, and asks the host loader for the address of each name it
//! lists, so the lookup answers from the image's own table with `GetProcAddress` as the address source - not from a list
//! this crate keeps beside the image.
//!
//! What is measured where: [`read_export_table`] reads a mapped image and is measured on a host that has no Windows
//! toolchain, by mapping a synthetic PE the way a loader would ([`map_sections`]) and reading it back; [`load`] calls
//! `LoadLibraryW` and `GetProcAddress`, so it runs only where there is a Windows loader. The row that drives the loader
//! prints which half ran.

use crate::syms::PeModule;

/// One name in a PE image's export directory, with the RVA the directory gives it.
#[derive(Debug, Clone)]
pub struct ExportEntry {
    pub name: String,
    /// The index into the address table that this name's entry in the ordinal table gives. It is what turns a name into an
    /// address, and a fixture that writes no ordinal table reads back the same wrong ordinal for every name - which is how
    /// the synthetic image's own defect was found (docs/DECISIONS.md entries 529 and 530).
    pub ordinal: usize,
    /// The RVA of the definition. A forwarder has an RVA inside the export directory itself, which names another module and
    /// a name in it rather than an address in this image.
    pub rva: u32,
    pub forwarder: bool,
    /// What the forwarder names, as the image states it: `OTHERDLL.SomeName`. A forwarder is not a definition of this
    /// image, so the address it stands for is the target module's, and a reader that marks and skips it leaves the name
    /// unanswered for a guest that asks (docs/DECISIONS.md entry 535).
    pub forwarder_to: Option<String>,
}

/// An export directory, as the image states it.
#[derive(Debug, Clone)]
pub struct ExportTable {
    /// The name the directory gives itself, which is the DLL name and not the file name.
    pub directory_names_itself: String,
    /// How many names the directory lists, forwarders included.
    pub listed: usize,
    pub entries: Vec<ExportEntry>,
}

/// One section of a PE image, as the file states it.
#[derive(Debug, Clone)]
pub struct Section {
    pub rva: u32,
    pub virtual_size: u32,
    pub raw_pointer: u32,
    pub raw_size: u32,
}

/// The header facts this reader needs, read from a file's own bytes.
#[derive(Debug, Clone)]
pub struct Headers {
    pub size_of_image: usize,
    pub size_of_headers: usize,
    pub sections: Vec<Section>,
    pub export_rva: usize,
    pub export_size: usize,
}

fn u16_at(data: &[u8], at: usize) -> Result<u16, String> {
    data.get(at..at + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .ok_or_else(|| format!("the image ends before the 2 bytes at {at:#x}"))
}

fn u32_at(data: &[u8], at: usize) -> Result<u32, String> {
    data.get(at..at + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| format!("the image ends before the 4 bytes at {at:#x}"))
}

/// The headers of a PE image, or the reason its bytes are not one.
pub fn headers(data: &[u8]) -> Result<Headers, String> {
    if data.len() < 0x40 {
        return Err(format!(
            "the image is {} bytes, which is shorter than a DOS header",
            data.len()
        ));
    }
    if u16_at(data, 0)? != 0x5a4d {
        return Err("the image does not start with MZ".to_string());
    }
    let e_lfanew = u32_at(data, 0x3c)? as usize;
    if u32_at(data, e_lfanew)? != 0x0000_4550 {
        return Err(format!(
            "the image has no PE signature at 0x{e_lfanew:x}, which is where its DOS header points"
        ));
    }
    let coff = e_lfanew + 4;
    let count = u16_at(data, coff + 2)? as usize;
    let opt_size = u16_at(data, coff + 16)? as usize;
    let opt = coff + 20;
    let magic = u16_at(data, opt)?;
    let dirs = match magic {
        0x10b => opt + 96,
        0x20b => opt + 112,
        other => {
            return Err(format!(
                "the optional header's magic is 0x{other:x}, which is neither PE32 (0x10b) nor PE32+ (0x20b)"
            ))
        }
    };
    let size_of_image = u32_at(data, opt + 56)? as usize;
    let size_of_headers = u32_at(data, opt + 60)? as usize;
    if size_of_image == 0 || size_of_headers == 0 {
        return Err(format!(
            "the image states SizeOfImage {size_of_image} and SizeOfHeaders {size_of_headers}, so it does not describe a mapped image"
        ));
    }
    let export_rva = u32_at(data, dirs)? as usize;
    let export_size = u32_at(data, dirs + 4)? as usize;
    let sect = opt + opt_size;
    let mut sections = Vec::with_capacity(count);
    for i in 0..count {
        let at = sect + i * 40;
        sections.push(Section {
            virtual_size: u32_at(data, at + 8)?,
            rva: u32_at(data, at + 12)?,
            raw_size: u32_at(data, at + 16)?,
            raw_pointer: u32_at(data, at + 20)?,
        });
    }
    Ok(Headers {
        size_of_image,
        size_of_headers,
        sections,
        export_rva,
        export_size,
    })
}

/// A buffer laid out the way a loader maps this image: `SizeOfImage` bytes, the headers at 0 and every section at its RVA.
///
/// This is what lets the reader be measured on a host that cannot load a PE: the synthetic image's own section is placed
/// where the image says it goes, so the RVAs in its export directory address the same bytes a Windows loader would have
/// mapped (docs/DECISIONS.md entry 529).
pub fn map_sections(data: &[u8]) -> Result<Vec<u8>, String> {
    let facts = headers(data)?;
    let mut out = vec![0u8; facts.size_of_image];
    let header_bytes = facts.size_of_headers.min(data.len()).min(out.len());
    out[..header_bytes].copy_from_slice(&data[..header_bytes]);
    for section in &facts.sections {
        let at = section.rva as usize;
        let size = section.raw_size as usize;
        if size == 0 {
            continue;
        }
        let from = section.raw_pointer as usize;
        let to = from + size;
        if to > data.len() || at + size > out.len() {
            return Err(format!(
                "section at rva {at:#x} holds {size} bytes from 0x{from:x}, which does not fit the image: {} file bytes, {} mapped bytes",
                data.len(),
                out.len()
            ));
        }
        out[at..at + size].copy_from_slice(&data[from..to]);
    }
    Ok(out)
}

fn mem_u16(base: usize, at: usize, size: usize) -> Result<u16, String> {
    if at + 2 > size {
        return Err(format!(
            "the export table reads the 2 bytes at {at:#x}, past the image's {size} mapped bytes"
        ));
    }
    Ok(unsafe { std::ptr::read_unaligned((base + at) as *const u16) })
}

fn mem_u32(base: usize, at: usize, size: usize) -> Result<u32, String> {
    if at + 4 > size {
        return Err(format!(
            "the export table reads the 4 bytes at {at:#x}, past the image's {size} mapped bytes"
        ));
    }
    Ok(unsafe { std::ptr::read_unaligned((base + at) as *const u32) })
}

/// The name at `rva` in the mapped image, which is a NUL-terminated string of ASCII bytes.
fn mem_name(base: usize, rva: usize, size: usize) -> Result<String, String> {
    if rva >= size {
        return Err(format!(
            "a name is at rva {rva:#x}, past the image's {size} mapped bytes"
        ));
    }
    let at = (base + rva) as *const u8;
    let mut len = 0usize;
    unsafe {
        while rva + len < size && *at.add(len) != 0 {
            len += 1;
        }
        if rva + len >= size {
            return Err(format!(
                "the name at rva {rva:#x} is not terminated before the end of the image"
            ));
        }
        Ok(String::from_utf8_lossy(std::slice::from_raw_parts(at, len)).into_owned())
    }
}

/// The export directory of the image mapped at `base`, whose mapped extent is `size` bytes.
///
/// The names come from the directory's own name and ordinal tables, and each one's address is the RVA the directory gives
/// it, so a name listed here is a name this image exports. A forwarder is listed and marked: its RVA is inside the export
/// directory and names another module, so it is not a definition of this image and the loader does not answer for it.
pub fn read_export_table(base: usize, size: usize) -> Result<ExportTable, String> {
    if mem_u16(base, 0, size)? != 0x5a4d {
        return Err(format!(
            "the image at {base:#x} does not start with MZ, so it is not a PE image this reader reads"
        ));
    }
    let e_lfanew = mem_u32(base, 0x3c, size)? as usize;
    if mem_u32(base, e_lfanew, size)? != 0x0000_4550 {
        return Err(format!(
            "the image at {base:#x} has no PE signature at 0x{e_lfanew:x}, which is where its DOS header points"
        ));
    }
    let coff = e_lfanew + 4;
    let opt = coff + 20;
    let magic = mem_u16(base, opt, size)?;
    let dirs = match magic {
        0x10b => opt + 96,
        0x20b => opt + 112,
        other => {
            return Err(format!(
                "the optional header's magic is 0x{other:x}, which is neither PE32 (0x10b) nor PE32+ (0x20b)"
            ))
        }
    };
    let export_rva = mem_u32(base, dirs, size)? as usize;
    let export_size = mem_u32(base, dirs + 4, size)? as usize;
    if export_rva == 0 {
        return Err(format!(
            "the image at {base:#x} has no export directory: data directory 0 is zero, so it defines no names and a lookup in it could not answer anything"
        ));
    }
    let self_name_rva = mem_u32(base, export_rva + 12, size)? as usize;
    let n_functions = mem_u32(base, export_rva + 20, size)? as usize;
    let n_names = mem_u32(base, export_rva + 24, size)? as usize;
    let functions = mem_u32(base, export_rva + 28, size)? as usize;
    let names = mem_u32(base, export_rva + 32, size)? as usize;
    let ordinals = mem_u32(base, export_rva + 36, size)? as usize;
    // A directory is a table of a few hundred names at most; a count past this is a corrupt image, and walking it would be
    // a loop over memory this reader has no reason to trust.
    if n_names > 1 << 20 || n_functions > 1 << 20 {
        return Err(format!(
            "the export directory states {n_names} names and {n_functions} functions, which is not a table any image has"
        ));
    }
    let directory_names_itself = mem_name(base, self_name_rva, size)?;
    let mut entries = Vec::with_capacity(n_names);
    for i in 0..n_names {
        let name_rva = mem_u32(base, names + 4 * i, size)? as usize;
        let name = mem_name(base, name_rva, size)?;
        let ordinal = mem_u16(base, ordinals + 2 * i, size)? as usize;
        if ordinal >= n_functions {
            return Err(format!(
                "the name {name} has ordinal {ordinal}, and the directory states only {n_functions} function(s)"
            ));
        }
        let rva = mem_u32(base, functions + 4 * ordinal, size)?;
        let forwarder = rva as usize >= export_rva && (rva as usize) < export_rva + export_size;
        // An empty string is no target, not a target that is empty: a forwarder whose slot holds `\0` names nothing, and the
        // loader records that as the first of its four causes rather than as a string with no dot
        // (docs/DECISIONS.md entries 535 and 536).
        let forwarder_to = if forwarder {
            let target = mem_name(base, rva as usize, size)?;
            if target.is_empty() {
                None
            } else {
                Some(target)
            }
        } else {
            None
        };
        entries.push(ExportEntry {
            name,
            ordinal,
            rva,
            forwarder,
            forwarder_to,
        });
    }
    Ok(ExportTable {
        directory_names_itself,
        listed: n_names,
        entries,
    })
}

/// Load a PE image with the host loader and read the names it exports, with `GetProcAddress` as the address source.
///
/// The handle `LoadLibraryW` returns is the address the image is mapped at, and the export directory is read from those
/// bytes - the image's own table, not a copy of the list this crate carries. A forwarder is listed and not answered: its
/// address is in another module, and answering a guest's import with another module's address is the leak the export
/// directory's own rules forbid.
#[cfg(target_os = "windows")]
pub fn load(path: &str) -> Result<PeModule, String> {
    use std::ffi::c_void;
    extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
        fn GetLastError() -> u32;
    }
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let handle = unsafe { LoadLibraryW(wide.as_ptr()) };
    if handle.is_null() {
        return Err(format!(
            "LoadLibraryW({path}) failed: the host loader's error {}",
            unsafe { GetLastError() }
        ));
    }
    let base = handle as usize;
    // The mapped extent comes from the image's own header, and a header this reader cannot read is a refusal rather than a
    // window this code guesses at.
    let mapped = mapped_size(base)?;
    let table = read_export_table(base, mapped)?;
    let mut exports = Vec::with_capacity(table.entries.len());
    let mut unresolved: Vec<String> = Vec::new();
    for entry in &table.entries {
        // A forwarder names another module and a name in it. It is not a definition of this image, so it is listed and not
        // answered: `listed` in the module keeps the count the directory gave, and the difference is what was skipped.
        if entry.forwarder {
            // Follow it: a forwarder names another module and a name in it, so the address a guest gets is that module's.
            // A target this host does not have is left unanswered rather than answered with something else - and each way
            // it can fail is recorded by name, because the difference between `listed` and `exports.len()` is one number
            // covering four causes (docs/DECISIONS.md entries 535 and 536).
            let Some(target) = &entry.forwarder_to else {
                unresolved.push(format!(
                    "{} forwards to nothing: the directory marks the entry a forwarder and its address-table slot states no string",
                    entry.name
                ));
                continue;
            };
            let (module_name, target_name) = match target.split_once('.') {
                Some(parts) => parts,
                None => {
                    unresolved.push(format!(
                        "{} forwards to {target}, which names no module and no name: a forwarder string is MODULE.Name",
                        entry.name
                    ));
                    continue;
                }
            };
            let mut module_wide: Vec<u16> = format!("{module_name}.dll")
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let module = unsafe { LoadLibraryW(module_wide.as_mut_ptr()) };
            if module.is_null() {
                unresolved.push(format!(
                    "{} forwards to {target}: the module {module_name}.dll is not on this host (LoadLibraryW failed, error {})",
                    entry.name,
                    unsafe { GetLastError() }
                ));
                continue;
            }
            let mut wanted = target_name.as_bytes().to_vec();
            wanted.push(0);
            // `GetProcAddress` does not clear the last error on success, so the number below means something only on this
            // failing path - which is the only place it is read (docs/DECISIONS.md entry 536).
            let address = unsafe { GetProcAddress(module, wanted.as_ptr()) };
            if address.is_null() {
                unresolved.push(format!(
                    "{} forwards to {target}: {module_name}.dll is loaded and exports no {target_name} (GetProcAddress answered null, error {})",
                    entry.name,
                    unsafe { GetLastError() }
                ));
                continue;
            }
            exports.push(crate::syms::PeExport {
                name: entry.name.clone(),
                address: address as usize,
            });
            continue;
        }
        let mut name = entry.name.clone().into_bytes();
        name.push(0);
        let address = unsafe { GetProcAddress(handle, name.as_ptr()) };
        if address.is_null() {
            return Err(format!(
                "the export directory lists {}, and GetProcAddress answered nothing for it: the directory and the host loader disagree about the same image",
                entry.name
            ));
        }
        exports.push(crate::syms::PeExport {
            name: entry.name.clone(),
            address: address as usize,
        });
    }
    // The export-call trace, when `ANYANDROID_TRACE_CALLS` is set. The trace's thunks are installed on `shim::table()`, and
    // a guest call on this host never passes through that table: this function answers each name from the image's export
    // directory with `GetProcAddress`, so the address the guest jumps to is the export itself. A Windows run with the switch
    // on therefore printed nothing at all while the guest was calling `pthread_mutex_lock` through the shim - the instrument
    // was on and blind at once. Wrapping here is what puts something of ours between the guest and the export on the path the
    // guest actually takes, and it is gated on the same switch, so a run with the switch off resolves exactly what it did
    // before this existed.
    //
    // A name that cannot be wrapped is named on stderr and left unthunked rather than dropped: a silent fallback is how a
    // trace that printed nothing came to look like a runtime that was fine.
    if crate::call_trace::enabled() {
        match crate::call_trace::Thunks::new(exports.len()) {
            Ok(mut thunks) => {
                let mut refused: Vec<String> = Vec::new();
                for export in exports.iter_mut() {
                    match thunks.add(&export.name, export.address) {
                        Ok(at) => export.address = at,
                        Err(e) => refused.push(format!("{}: {e}", export.name)),
                    }
                }
                if !refused.is_empty() {
                    eprintln!(
                        "call trace: {} of {} export(s) in {path} are answered unthunked and their calls will not be traced: {}",
                        refused.len(),
                        exports.len(),
                        refused.join("; ")
                    );
                }
            }
            Err(e) => eprintln!(
                "call trace: no page for the thunks, so no call into {path} is traced: {e}"
            ),
        }
    }
    let file_name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_string();
    Ok(PeModule {
        id: 0,
        name: file_name,
        path: path.to_string(),
        handle: handle as usize,
        base,
        exports,
        listed: table.listed,
        unresolved_forwarders: unresolved,
    })
}

/// Load a PE image. On a host that has no Windows loader there is nothing to call, and that is said rather than guessed at.
#[cfg(not(target_os = "windows"))]
pub fn load(path: &str) -> Result<PeModule, String> {
    Err(format!(
        "the shim {path} is a PE image, and this host ({}) has no Windows loader to map it with: LoadLibraryW and GetProcAddress are the platform's, and this is not that platform",
        std::env::consts::OS
    ))
}

/// The extent the image at `base` occupies, read from its own optional header.
#[cfg(target_os = "windows")]
fn mapped_size(base: usize) -> Result<usize, String> {
    let e_lfanew = unsafe { std::ptr::read_unaligned((base + 0x3c) as *const u32) } as usize;
    if e_lfanew == 0 || e_lfanew > 0x1000 {
        return Err(format!(
            "the image at {base:#x} has e_lfanew 0x{e_lfanew:x}, which is not a header offset"
        ));
    }
    let opt = base + e_lfanew + 24;
    let size_of_image = unsafe { std::ptr::read_unaligned((opt + 56) as *const u32) } as usize;
    if size_of_image == 0 {
        return Err(format!(
            "the image at {base:#x} states SizeOfImage 0, so its own header does not describe a mapped image"
        ));
    }
    Ok(size_of_image)
}
