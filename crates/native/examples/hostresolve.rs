//! Which names the Windows platform provides, asked of the platform (docs/DECISIONS.md entries 330 and 331).
//!
//!     hostresolve libraries <guest census file> <library> [<library> ...]
//!     hostresolve index <guest census file> [--system-dir DIR] [--routed FILE] [--write FILE] [--print-file]
//!
//! `libraries` asks the loader about the libraries one image imports: LoadLibraryA each, GetProcAddress each name. That
//! is the right question for "does this binary's call resolve", and it was the first measurement here.
//!
//! It is the wrong question for "does the platform provide this name", which is the question `windows-provided.txt`
//! answers and the one build.rs consults: a guest calls `socket` whether or not this particular test binary links
//! ws2_32. So `index` reads the export directory of every DLL in the system directory once, builds a name to library
//! map, and answers for every name in the census. Reading files rather than loading them keeps the scan free of DllMain
//! side effects for several thousand libraries, and the cost of the scan is printed.
//!
//! Off Windows both subcommands print one line and exit 3, so "not asked" cannot be read as "provided nothing".

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[cfg(windows)]
mod loader {
    use core::ffi::c_void;
    use std::ffi::CString;

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryA(name: *const u8) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
        fn GetModuleFileNameA(module: *mut c_void, buffer: *mut u8, size: u32) -> u32;
        fn FreeLibrary(module: *mut c_void) -> i32;
    }

    pub fn load(library: &str) -> Option<*mut c_void> {
        let name = CString::new(library).ok()?;
        let module = unsafe { LoadLibraryA(name.as_ptr() as *const u8) };
        if module.is_null() {
            None
        } else {
            Some(module)
        }
    }

    pub fn resolves(module: *mut c_void, name: &str) -> bool {
        match CString::new(name) {
            Ok(name) => !unsafe { GetProcAddress(module, name.as_ptr() as *const u8) }.is_null(),
            Err(_) => false,
        }
    }

    /// Where the module actually came from: for an API set this is the host library the schema pointed at.
    pub fn path(module: *mut c_void) -> String {
        let mut buffer = [0u8; 512];
        let written =
            unsafe { GetModuleFileNameA(module, buffer.as_mut_ptr(), buffer.len() as u32) };
        if written == 0 {
            return "(the loader did not name it)".to_string();
        }
        String::from_utf8_lossy(&buffer[..written as usize]).into_owned()
    }

    pub fn free(module: *mut c_void) {
        unsafe {
            FreeLibrary(module);
        }
    }
}

/// The names a PE file exports, read out of its export directory. Enough of the format for that one table: the DOS
/// header's `e_lfanew`, the section table, the optional header's data directories, the export directory's name table.
mod pe {
    fn word(data: &[u8], at: usize) -> Option<u32> {
        let bytes = data.get(at..at.checked_add(4)?)?;
        Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn half(data: &[u8], at: usize) -> Option<u16> {
        let bytes = data.get(at..at.checked_add(2)?)?;
        Some(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn cstring(data: &[u8], at: usize) -> Option<String> {
        let rest = data.get(at..)?;
        let end = rest.iter().position(|b| *b == 0)?;
        Some(String::from_utf8_lossy(&rest[..end]).into_owned())
    }

    /// One section: virtual address, raw offset, raw size.
    type Section = (u32, u32, u32);

    /// Where the data directories start, and every section of the image.
    type Layout = (usize, Vec<Section>);

    fn sections(data: &[u8]) -> Option<Layout> {
        let pe = word(data, 0x3c)? as usize;
        if data.get(pe..pe + 4)? != b"PE\0\0" {
            return None;
        }
        let count = half(data, pe + 6)? as usize;
        let optional_size = half(data, pe + 20)? as usize;
        let optional = pe + 24;
        let magic = half(data, optional)?;
        let directories = match magic {
            0x20b => optional + 112,
            0x10b => optional + 96,
            _ => return None,
        };
        let mut table = Vec::with_capacity(count);
        for index in 0..count {
            let at = optional + optional_size + index * 40;
            table.push((
                word(data, at + 12)?,
                word(data, at + 20)?,
                word(data, at + 16)?,
            ));
        }
        Some((directories, table))
    }

    fn offset_of(table: &[Section], rva: u32) -> Option<usize> {
        for (vaddr, raw, size) in table {
            if *vaddr <= rva && rva < vaddr.saturating_add(*size) {
                return Some((*raw + (rva - *vaddr)) as usize);
            }
        }
        None
    }

    pub fn exports(data: &[u8]) -> Option<Vec<String>> {
        let (directories, table) = sections(data)?;
        let rva = word(data, directories)?;
        if rva == 0 {
            return Some(Vec::new());
        }
        let at = offset_of(&table, rva)?;
        let count = word(data, at + 24)? as usize;
        let names_rva = word(data, at + 32)?;
        if names_rva == 0 {
            return Some(Vec::new());
        }
        let names_at = offset_of(&table, names_rva)?;
        let mut names = Vec::with_capacity(count);
        for index in 0..count {
            let name_rva = word(data, names_at + index * 4)?;
            let name_at = offset_of(&table, name_rva)?;
            if let Some(name) = cstring(data, name_at) {
                names.push(name);
            }
        }
        Some(names)
    }
}

fn read_census(path: &str) -> Vec<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect(),
        Err(error) => {
            println!(
                "host-resolve: the census {} could not be read: {}",
                path, error
            );
            std::process::exit(1);
        }
    }
}

fn libraries(census: &str, libraries: &[String]) {
    let names = read_census(census);
    #[cfg(not(windows))]
    {
        let _ = (names, libraries);
        println!("host-resolve: skipped, asks the Windows loader which names resolve - this needs Windows");
        std::process::exit(3);
    }
    #[cfg(windows)]
    {
        let mut provided: Vec<String> = Vec::new();
        let mut loaded = 0usize;
        for library in libraries {
            match loader::load(library) {
                Some(module) => {
                    loaded += 1;
                    let path = loader::path(module);
                    println!("host-resolve: library {} -> {}", library, path);
                    for name in &names {
                        if loader::resolves(module, name) && !provided.contains(name) {
                            provided.push(name.clone());
                        }
                    }
                    loader::free(module);
                }
                None => println!("host-resolve: library {} did not load", library),
            }
        }
        provided.sort();
        for name in &provided {
            println!("host-resolve: {} provided", name);
        }
        println!(
            "host-resolve: {} census name(s), {} librar(ies) loaded of {}, provided by the platform {}, not provided {}",
            names.len(),
            loaded,
            libraries.len(),
            provided.len(),
            names.len() - provided.len()
        );
        if loaded == 0 {
            println!("host-resolve: not one of the image's libraries loaded, so nothing here is a measurement");
            std::process::exit(1);
        }
    }
}

/// The libraries this port routes a guest call into, read from the tree's own list: one `dll<TAB>reason` per line.
fn read_routed(path: &str) -> Vec<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .filter_map(|line| line.split('\t').next())
            .map(|name| name.trim().to_ascii_lowercase())
            .filter(|name| !name.is_empty())
            .collect(),
        Err(error) => {
            println!(
                "host-resolve: the routed-library list {} could not be read: {}",
                path, error
            );
            std::process::exit(1);
        }
    }
}

fn index(
    census: &str,
    system_dir: &Path,
    routed_path: Option<&str>,
    write: Option<&str>,
    print_file: bool,
) {
    let names = read_census(census);
    let started = std::time::Instant::now();
    // Every provider of a name, not the first one the walk met: msvcr120.dll sorts before ucrtbase.dll, and a name
    // ucrtbase exports was being attributed to msvcr120 and then counted as unrouted (docs/DECISIONS.md entry 333).
    let mut index: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut read = 0usize;
    let mut without_exports = 0usize;
    let mut unreadable = 0usize;
    let mut entries: Vec<PathBuf> = match std::fs::read_dir(system_dir) {
        Ok(dir) => dir
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .collect(),
        Err(error) => {
            println!(
                "host-resolve: the system directory {} could not be read: {}",
                system_dir.display(),
                error
            );
            std::process::exit(1);
        }
    };
    entries.sort();
    for path in entries {
        let is_dll = path
            .extension()
            .map(|ext| ext.eq_ignore_ascii_case("dll"))
            .unwrap_or(false);
        if !is_dll {
            continue;
        }
        let data = match std::fs::read(&path) {
            Ok(data) => data,
            Err(_) => {
                unreadable += 1;
                continue;
            }
        };
        read += 1;
        match pe::exports(&data) {
            Some(names) => {
                if names.is_empty() {
                    without_exports += 1;
                }
                let module = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                for name in names {
                    let providers = index.entry(name).or_default();
                    if !providers.contains(&module) {
                        providers.push(module.clone());
                    }
                }
            }
            None => without_exports += 1,
        }
    }
    let elapsed = started.elapsed().as_millis();
    println!(
        "host-resolve: index read {} DLL(s) from {} in {} ms, {} without a readable export table, {} unreadable, \
         holding {} name(s)",
        read,
        system_dir.display(),
        elapsed,
        without_exports,
        unreadable,
        index.len()
    );

    let routed_set = routed_path.map(read_routed).unwrap_or_default();
    let mut provided: Vec<String> = Vec::new();
    let mut unrouted: Vec<String> = Vec::new();
    let mut absent = 0usize;
    let mut per_library: BTreeMap<String, usize> = BTreeMap::new();
    for name in &names {
        let providers = match index.get(name) {
            Some(providers) => providers,
            None => {
                absent += 1;
                continue;
            }
        };
        for provider in providers {
            *per_library.entry(provider.clone()).or_insert(0) += 1;
        }
        let routed: Vec<&String> = providers
            .iter()
            .filter(|provider| {
                routed_set.is_empty() || routed_set.contains(&provider.to_ascii_lowercase())
            })
            .collect();
        let elsewhere: Vec<&String> = providers
            .iter()
            .filter(|provider| {
                !routed_set.is_empty() && !routed_set.contains(&provider.to_ascii_lowercase())
            })
            .collect();
        match routed.first() {
            Some(provider) => {
                println!("host-resolve: {} provided by {}", name, provider);
                provided.push(name.clone());
                for other in &elsewhere {
                    println!(
                        "host-resolve: {} is also exported by {}, which this port does not route to",
                        name, other
                    );
                }
            }
            None => {
                for other in &elsewhere {
                    println!(
                        "host-resolve: {} provided by {}, which this port does not route to",
                        name, other
                    );
                }
                unrouted.push(name.clone());
            }
        }
    }
    for (module, count) in &per_library {
        println!(
            "host-resolve: provider {} answers {} census name(s)",
            module, count
        );
    }
    provided.sort();
    unrouted.sort();
    println!(
        "host-resolve: {} census name(s): routed {}, provided only by libraries this port does not route to {}, \
         provided by nothing {}",
        names.len(),
        provided.len(),
        unrouted.len(),
        absent
    );
    println!("host-resolve: routed-begin");
    for name in &provided {
        println!("{}", name);
    }
    println!("host-resolve: routed-end");
    if print_file {
        println!("host-resolve: file-begin");
        for name in &provided {
            println!("{}", name);
        }
        println!("host-resolve: file-end");
    }
    if let Some(path) = write {
        let mut text = String::new();
        text.push_str("# Written by crates/native/examples/hostresolve.rs, from the export tables of the DLLs in the\n");
        text.push_str("# system directory. One name per line: a name the platform provides that this shim would\n");
        text.push_str("# otherwise trap. Regenerate with:\n");
        text.push_str("#   cargo run -q -p anyandroid-native --example hostresolve -- index \\\n");
        text.push_str("#     crates/shim/census/luanti.symbols.txt --write crates/shim/windows-provided.txt\n");
        for name in &provided {
            text.push_str(name);
            text.push('\n');
        }
        match std::fs::write(path, text) {
            Ok(()) => println!("host-resolve: wrote {} name(s) to {}", provided.len(), path),
            Err(error) => {
                println!("host-resolve: {} could not be written: {}", path, error);
                std::process::exit(1);
            }
        }
    }
    // Zero means the platform answered nothing at all. Names found in libraries outside the routed set are a routing
    // decision, not a platform answer, and the row refuses an empty routed block on its own (docs/DECISIONS.md entry
    // 332) - so this refusal is about the platform, and stays about the platform.
    if provided.is_empty() && unrouted.is_empty() {
        println!("host-resolve: the platform provides none of the census's names, which is the state entry 321 found");
        std::process::exit(1);
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.is_empty() {
        eprintln!("usage: hostresolve libraries <census> <library>... | index <census> [--system-dir DIR] [--write FILE]");
        std::process::exit(2);
    }
    match arguments[0].as_str() {
        "libraries" => {
            if arguments.len() < 3 {
                eprintln!("usage: hostresolve libraries <census> <library> [<library> ...]");
                std::process::exit(2);
            }
            libraries(&arguments[1], &arguments[2..]);
        }
        "index" => {
            let mut census = None;
            let mut system_dir = std::env::var("SystemRoot")
                .map(|root| PathBuf::from(root).join("System32"))
                .unwrap_or_else(|_| PathBuf::from("C:\\Windows\\System32"));
            let mut write = None;
            let mut routed = None;
            let mut print_file = false;
            let mut position = 1;
            while position < arguments.len() {
                match arguments[position].as_str() {
                    "--system-dir" => {
                        system_dir = PathBuf::from(&arguments[position + 1]);
                        position += 2;
                    }
                    "--write" => {
                        write = Some(arguments[position + 1].as_str());
                        position += 2;
                    }
                    "--routed" => {
                        routed = Some(arguments[position + 1].as_str());
                        position += 2;
                    }
                    "--print-file" => {
                        print_file = true;
                        position += 1;
                    }
                    other => {
                        census = Some(other.to_string());
                        position += 1;
                    }
                }
            }
            let census = census.unwrap_or_else(|| {
                eprintln!("usage: hostresolve index <census> [--system-dir DIR] [--routed FILE] [--write FILE] [--print-file]");
                std::process::exit(2);
            });
            index(&census, &system_dir, routed, write, print_file);
        }
        other => {
            eprintln!("hostresolve: unknown subcommand {}", other);
            std::process::exit(2);
        }
    }
}
