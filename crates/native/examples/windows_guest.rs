//! Load an ELF guest and call into it, on whatever host this is built for.
//!
//! Why it exists: A4 is the System V to Windows thunks, and item 9 is a row that runs a guest on a Windows host. This
//! example is the host half: it loads `fixtures/thunk/windows-guest.c` - an ELF object with no imports - and calls its
//! two exported functions through this tree's loader. On Windows the call is the boundary the stage is about: a System V
//! guest entered from a Windows host. The probe prints which host it is, so a log says which host built the guest, which
//! host loaded it and which host ran each check (docs/DECISIONS.md entry 422).

use anyandroid_native::{register_host_module, shim, Image};

fn main() {
    let object = match std::env::args().nth(1) {
        Some(path) => path,
        None => {
            eprintln!("windows-guest: usage: windows_guest <object>");
            std::process::exit(2);
        }
    };
    // The subject's path is made absolute before the guest sees it. A guest's `fopen` resolves against the process's
    // working directory, and the row that writes the file and the run that opens it are not always started from the same
    // one - a relative path then returns NULL for a reason that has nothing to do with the boundary this probe measures
    // (docs/DECISIONS.md entry 863).
    let subject = std::env::args().nth(2).map(|path| {
        std::fs::canonicalize(&path)
            .unwrap_or_else(|e| panic!("the subject {path} cannot be made absolute, so the guest would open it relative to whatever directory this run started in: {e}"))
            .to_string_lossy()
            .into_owned()
    });
    println!("windows-guest: host {}", std::env::consts::OS);
    let data = match std::fs::read(&object) {
        Ok(data) => data,
        Err(e) => {
            println!("windows-guest: the guest {object} could not be read: {e}");
            std::process::exit(2);
        }
    };
    let facts = match anyandroid_native::inspect(&data) {
        Ok(facts) => facts,
        Err(e) => {
            println!("windows-guest: the guest is not an ELF object this loader reads: {e}");
            std::process::exit(2);
        }
    };
    for name in &facts.needed {
        register_host_module(name);
    }
    let image = match Image::load_with(&object, data, &shim::table()) {
        Ok(image) => image,
        Err(e) => {
            println!("windows-guest: the guest did not load: {e}");
            std::process::exit(2);
        }
    };
    println!(
        "windows-guest: the guest loaded on this host, {} bytes, {} symbols resolved",
        image.size,
        image.resolutions.len()
    );
    let sum: unsafe extern "sysv64" fn(i32, i32) -> i32 = unsafe {
        std::mem::transmute::<usize, unsafe extern "sysv64" fn(i32, i32) -> i32>(
            image.symbol("guest_sum").expect("guest_sum").0,
        )
    };
    let returned = unsafe { sum(2, 40) };
    println!("windows-guest: guest_sum(2, 40) returned {returned}");
    let value = 7i32;
    let deref: unsafe extern "sysv64" fn(*const i32) -> i32 = unsafe {
        std::mem::transmute::<usize, unsafe extern "sysv64" fn(*const i32) -> i32>(
            image.symbol("guest_deref").expect("guest_deref").0,
        )
    };
    let read = unsafe { deref(&value as *const i32) };
    println!("windows-guest: guest_deref(&7) returned {read}");
    let c_calls: unsafe extern "sysv64" fn(*const i8) -> i32 = unsafe {
        std::mem::transmute::<usize, unsafe extern "sysv64" fn(*const i8) -> i32>(
            image.symbol("guest_c_calls").expect("guest_c_calls").0,
        )
    };
    let path = match subject {
        Some(ref path) => std::ffi::CString::new(path.clone()).expect("a path without a NUL"),
        None => std::ffi::CString::new("/nonexistent").expect("a path without a NUL"),
    };
    let bytes = unsafe { c_calls(path.as_ptr()) };
    println!("windows-guest: guest_c_calls({:?}) returned {bytes}", path);
    // The answer has a length it must equal: the file's own. Without that the call could return anything and this probe
    // would still print a line, which is the shape a body reading the wrong registers survives.
    if let Some(ref path) = subject {
        let want = std::fs::metadata(path)
            .map(|m| m.len() as i32)
            .unwrap_or(-1);
        if bytes != want {
            println!(
                "windows-guest: the guest's fopen/fread/fclose answered {bytes} byte(s) for a {want}-byte file, so the \
                 body behind the export did not read the arguments the guest passed"
            );
            std::process::exit(1);
        }
    }
    // The instrument, driven through the guest: sixteen calls to one export from one site, and a recursion eight frames
    // deep. What these print is what a run that finds a real overflow will read, so the row asserts the lines rather than
    // the state behind them (docs/DECISIONS.md entry 865).
    if subject.is_some() {
        let repeat: unsafe extern "sysv64" fn(*const i8) -> i32 = unsafe {
            std::mem::transmute::<usize, unsafe extern "sysv64" fn(*const i8) -> i32>(
                image.symbol("guest_repeat").expect("guest_repeat").0,
            )
        };
        let times = unsafe { repeat(path.as_ptr()) };
        println!("windows-guest: guest_repeat({:?}) returned {times}", path);
        let descent: unsafe extern "sysv64" fn(*const i8) -> i32 = unsafe {
            std::mem::transmute::<usize, unsafe extern "sysv64" fn(*const i8) -> i32>(
                image.symbol("guest_descent").expect("guest_descent").0,
            )
        };
        let depth = unsafe { descent(path.as_ptr()) };
        println!("windows-guest: guest_descent({:?}) returned {depth}", path);
    }
    if returned == 42 && read == 7 {
        println!(
            "windows-guest: every call crossed the boundary and returned what the guest computed, and the guest's \
             `fopen`/`fread`/`fclose` on the row's file answered {bytes} byte(s)"
        );
    } else {
        println!(
            "windows-guest: a call crossed the boundary and did not return what the guest computes"
        );
        std::process::exit(1);
    }
}
