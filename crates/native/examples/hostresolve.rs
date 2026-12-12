//! Which names the Windows loader resolves, asked of the loader itself (docs/DECISIONS.md entry 330).
//!
//!     hostresolve <guest census file> <library> [<library> ...]
//!
//! The shim's Linux census reads the host's shared objects with nm. On Windows the same question - does the platform
//! provide this name - has an answer the platform already owns: LoadLibrary the library, GetProcAddress the name. This
//! asks that question and prints what came back, including the module an API set resolved to, because an import like
//! `api-ms-win-crt-stdio-l1-1-0.dll` is not a file and the filesystem cannot answer for it. Reimplementing the API set
//! schema here would be a second rule over the same population, and the schema is a binary that changes between
//! Windows versions.
//!
//! Nothing here decides whether a name is trapped: it reports what resolved and what did not, and the row compares that
//! against the baseline. Off Windows it prints one line and exits 3, so a caller cannot mistake "not asked" for
//! "provided nothing".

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

fn main() {
    let mut arguments = std::env::args().skip(1);
    let census = arguments.next().unwrap_or_else(|| {
        eprintln!("usage: hostresolve <guest census file> <library> [<library> ...]");
        std::process::exit(2)
    });
    let libraries: Vec<String> = arguments.collect();
    if libraries.is_empty() {
        eprintln!("usage: hostresolve <guest census file> <library> [<library> ...]");
        std::process::exit(2)
    }

    #[cfg(not(windows))]
    {
        let _ = &census;
        println!("host-resolve: skipped, asks the Windows loader which names resolve - this needs Windows");
        std::process::exit(3);
    }

    #[cfg(windows)]
    {
        let names: Vec<String> = match std::fs::read_to_string(&census) {
            Ok(text) => text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect(),
            Err(error) => {
                println!(
                    "host-resolve: the census {} could not be read: {}",
                    census, error
                );
                std::process::exit(1);
            }
        };
        let mut provided: Vec<String> = Vec::new();
        let mut loaded = 0usize;
        for library in &libraries {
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
