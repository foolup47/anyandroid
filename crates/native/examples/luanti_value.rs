//! The pinned object's own value, computed by this tree's own loader on whatever host this is built for.
//!
//! Why it exists: A5's step 5 proves the value on Linux through `dlopen` and the shim's shared object, which is a Linux
//! mechanism. The claim A5 makes is about the platform this project exists for, so the same call has to be made through
//! the loader that runs there. This example is the host half: it loads the object with `Image::load_with` - the same call
//! `windows_guest` makes for its fixture - resolves the object's imports from the shim's tables, calls the object's own
//! SHA-1 over the object's own `.text` as it is mapped, and prints the digest together with the host that did it.
//!
//! It runs on any host, and the row that drives it prints which host loaded the object, which host ran the call and which
//! host computed the oracle, so a log never leaves a reader guessing (docs/DECISIONS.md entry 493).

const BIONIC_SONAMES: [&str; 8] = [
    "libc.so",
    "libm.so",
    "libdl.so",
    "liblog.so",
    "libandroid.so",
    "libGLESv2.so",
    "libGLESv1_CM.so",
    "libOpenSLES.so",
];

#[path = "common/fsguest.rs"]
#[allow(dead_code)]
mod fsguest;
#[path = "common/luanti_value_pages.rs"]
mod pages;

use anyandroid_native::{
    alias_module, host_provides, inspect, load_host_image, register_host_library,
    register_host_module, shim, Image,
};

/// How many times the reproducer hashes each of its chunks (docs/DECISIONS.md entries 560 and 562).
const REPRO_ITERATIONS: usize = 100;

fn main() {
    let mut args = std::env::args().skip(1);
    let (object, vaddr, size) = match (args.next(), args.next(), args.next()) {
        (Some(object), Some(vaddr), Some(size)) => (object, vaddr, size),
        _ => {
            eprintln!("luanti-value: usage: luanti_value <object> <text vaddr> <text size>");
            std::process::exit(2);
        }
    };
    let vaddr = match u64::from_str_radix(vaddr.trim_start_matches("0x"), 16) {
        Ok(value) => value as usize,
        Err(e) => {
            println!("luanti-value: the section address is not a hex number: {e}");
            std::process::exit(2);
        }
    };
    let size: usize = match size.parse() {
        Ok(value) => value,
        Err(e) => {
            println!("luanti-value: the section size is not a number: {e}");
            std::process::exit(2);
        }
    };
    println!("luanti-value: host {}", std::env::consts::OS);
    let data = match std::fs::read(&object) {
        Ok(data) => data,
        Err(e) => {
            println!("luanti-value: the object {object} could not be read: {e}");
            std::process::exit(2);
        }
    };
    let facts = match inspect(&data) {
        Ok(facts) => facts,
        Err(e) => {
            println!("luanti-value: the object is not an ELF object this loader reads: {e}");
            std::process::exit(2);
        }
    };
    for name in &facts.needed {
        register_host_module(name);
    }
    // The shim's own shared object as a module, before the guest (docs/DECISIONS.md entry 502): one implementation of the
    // shim surface, registered in the resolution scope, instead of a second registry kept in step with the object the
    // system loader would have used. `ANYANDROID_SHIM` names the file; without it this is the 501 behaviour.
    let mut shim_image: Option<Image> = None;
    // Whether the shim this run was handed is a PE image, which is a different question for every line below that reports
    // what the shim is: a PE image has no symbol table, so the census of its imports is the host loader's to bind and this
    // crate records no resolutions for it (docs/DECISIONS.md entry 529).
    let mut shim_is_pe = false;
    if let Ok(shim_path) = std::env::var("ANYANDROID_SHIM") {
        let shim_data = match std::fs::read(&shim_path) {
            Ok(bytes) => bytes,
            Err(e) => {
                println!("luanti-value: the shim module {shim_path} could not be read: {e}");
                std::process::exit(2);
            }
        };
        if shim_data.starts_with(b"MZ") {
            // A PE image, which is what the shim is on the platform this project is for. There is no ELF reader for it and
            // no `Image` to hold: the host's own loader maps it, and its export directory is the whole of what a lookup can
            // consult. The loader answers from that table with `GetProcAddress` as the address source
            // (docs/DECISIONS.md entry 529).
            shim_is_pe = true;
            match load_host_image(&shim_path) {
                Ok(module) => {
                    if let Some(pe) = module.pe_image() {
                        println!(
                            "luanti-value: the shim is a PE image, mapped by this host's loader: handle {:#x}, base {:#x}, its export directory lists {} name(s) and {} of them are addresses in this image, the rest are forwarders",
                            pe.handle,
                            pe.base,
                            pe.listed,
                            pe.exports.len()
                        );
                        // The PE half of the shim's own resolution list: a number, in the shape the row's ELF check reads,
                        // so "the shim answers its own imports" is a measurement on both hosts rather than a sentence about
                        // one (docs/DECISIONS.md entry 543).
                        println!(
                            "luanti-value: the shim's own PE resolutions: {} name(s) bound into the shim module through its export directory, of {} the directory lists",
                            pe.exports.len(),
                            pe.listed
                        );
                        // Every forwarder this load could not resolve, indented the way the guest's unresolved set is
                        // printed: `listed` minus `exports.len()` is one number covering four causes, and the causes are
                        // what a reader can act on (docs/DECISIONS.md entries 535 and 536).
                        if !pe.unresolved_forwarders.is_empty() {
                            println!(
                                "luanti-value: {} forwarder(s) could not be resolved in this load, and the whole set is:",
                                pe.unresolved_forwarders.len()
                            );
                            for line in &pe.unresolved_forwarders {
                                println!("  {line}");
                            }
                        }
                    }
                    for name in BIONIC_SONAMES {
                        alias_module(&module, name);
                    }
                    println!(
                        "luanti-value: the shim module loaded as module {}, answering {} sonames",
                        module.id(),
                        BIONIC_SONAMES.len()
                    );
                }
                Err(e) => {
                    println!("luanti-value: the shim module {shim_path} did not load: {e}");
                    std::process::exit(2);
                }
            }
            // The eight sonames are registered above, so the rest of this example runs the same way on both kinds of shim:
            // the guest's imports are answered from the module under the soname it names, whichever kind of image that is.
        } else {
            // The shim's own `DT_NEEDED` entries are the host's libraries - libc, libm, libgcc_s - and a name with no module
            // behind it is a refusal in this loader, so they are declared the host's exactly as the guest's are.
            match inspect(&shim_data) {
                Ok(shim_facts) => {
                    for name in &shim_facts.needed {
                        register_host_module(name);
                    }
                    // The whole of what the host has to answer for this image, asked before the load rather than discovered
                    // one refusal at a time: the load either resolves all of it or this list names what it could not
                    // (docs/DECISIONS.md entry 505).
                    let unprovided: Vec<&String> = shim_facts
                        .imports
                        .iter()
                        .filter(|asked| {
                            let name = asked.split('@').next().unwrap_or(asked.as_str());
                            !host_provides(name)
                        })
                        .collect();
                    println!(
                    "luanti-value: the shim imports {} names and the host process does not provide {} of them",
                    shim_facts.imports.len(),
                    unprovided.len()
                );
                    for asked in &unprovided {
                        println!("luanti-value: the host does not provide {asked}");
                    }
                }
                Err(e) => {
                    println!("luanti-value: the shim module {shim_path} is not an ELF object this loader reads: {e}");
                    std::process::exit(2);
                }
            }
            // A host image: the shim is our code compiled for this host, its imports are the host's C library, and the host
            // process is what answers them - the same answer the system loader would have given under dlopen. The census
            // table is not consulted for it, because the census is a statement about the guest's needs
            // (docs/DECISIONS.md entry 505).
            match Image::load_host_module(&shim_path, shim_data) {
                // The guest's `DT_NEEDED` names the device's sonames. On a device those are bionic and there is nothing here to
                // forward them to, so the shim is what answers them: the same image under each soname, which is the mapping the
                // dlopen path uses (docs/DECISIONS.md entries 489 and 505).
                Ok(module) => {
                    // The image is registered by the loader that loaded it; the aliases are this call's to add, and the entry
                    // they are built from is the one the registry holds (docs/DECISIONS.md entry 529).
                    // Through the same gate the loader used: an image whose tables were not read cannot be aliased
                    // (docs/DECISIONS.md entries 529 and 530).
                    let entry = match anyandroid_native::syms::Module::elf(module.info.clone()) {
                        Ok(entry) => entry,
                        Err(e) => {
                            println!("luanti-value: the shim module could not be aliased: {e}");
                            std::process::exit(2);
                        }
                    };
                    for name in BIONIC_SONAMES {
                        alias_module(&entry, name);
                    }
                    println!(
                    "luanti-value: the shim module loaded as module {}, {} bytes, base {:#x}, answering {} sonames",
                    module.info.id,
                    module.size,
                    module.base,
                    BIONIC_SONAMES.len()
                );
                    shim_image = Some(module);
                }
                Err(e) => {
                    println!("luanti-value: the shim module {shim_path} did not load: {e}");
                    std::process::exit(2);
                }
            }
        }
    }
    // `libz.so` is zlib, which this host has, so it is answered by the host's own - loaded as a host image and
    // registered under the soname the guest asks for (docs/DECISIONS.md entry 489).
    if let Ok(zlib_path) = std::env::var("ANYANDROID_ZLIB") {
        match register_host_library("libz.so", &zlib_path) {
            Ok(()) => println!(
                "luanti-value: libz.so is the host's {zlib_path}, loaded into this process"
            ),
            Err(e) => {
                println!("luanti-value: {e}");
                std::process::exit(2);
            }
        }
    }
    // The guest a real shim serves is the caller that turns the fallthrough on: a name the shim's surface and the table
    // both lack is asked of the host process, and the answer is counted in its own bucket
    // (docs/DECISIONS.md entry 540).
    let mut table = shim::table();
    table.with_guest_fallthrough();
    // Three markers, each placed where it is true, so a death falls between two of them and no marker can be printed by a
    // process that has not reached it: one before the load starts, one after it returns, and the closing one after the digest
    // (docs/DECISIONS.md entries 544 and 545).
    println!("luanti-value: the object is about to be loaded and the measurement has not started");
    let image = match Image::load_with(&object, data, &table) {
        Ok(image) => image,
        Err(e) => {
            println!("luanti-value: the object did not load: {e}");
            std::process::exit(2);
        }
    };
    println!("luanti-value: the object has loaded and the measurement is next");
    println!(
        "luanti-value: the object loaded on this host, {} bytes, base {:#x}, {} symbols resolved",
        image.size,
        image.base,
        image.resolutions.len()
    );
    // Where the guest's imports were answered, counted by place. The two halves of the leak check: a name the shim implements
    // and the host also provides is answered by the shim's own code, and nothing in the guest's scope comes from the host
    // process except the sonames the mapping hands to the host (docs/DECISIONS.md entry 505).
    let from_host_image = image
        .resolutions
        .iter()
        .filter(|r| r.contains("(a host image)"))
        .count();
    let from_host_library = image
        .resolutions
        .iter()
        .filter(|r| r.contains("<- the host's libz.so"))
        .count();
    // The shim's own resolutions, where `<- the host process` is a real place: its imports are the host's C library. Printing
    // that count is what makes the guest's zero a measurement rather than a sentence about code that cannot reach the string
    // (docs/DECISIONS.md entry 506).
    let (shim_resolutions, shim_host_process) = match &shim_image {
        Some(shim) => (
            shim.resolutions.len(),
            shim.resolutions
                .iter()
                .filter(|r| r.contains("<- the host process"))
                .count(),
        ),
        None => (0, 0),
    };
    if shim_is_pe {
        println!("luanti-value: the shim is a PE image, so this crate records no resolutions for it: the host's loader bound its imports when it mapped it, and the guest's answers below are the count that matters");
    } else {
        println!(
            "luanti-value: the shim's own {shim_resolutions} resolutions, {shim_host_process} of them from the host process"
        );
    }
    // Every answer the guest got, by the place it came from, with the count for each place - including the ones that are
    // allowed but empty, so a reader can see what the zero is over rather than inferring it from four numbers that do not
    // add up to the total. A place no rule allows is the leak: the guest taking the host's answer because the host happens
    // to provide the name (docs/DECISIONS.md entries 506 and 507).
    //
    // `<- the host table` is allowed and is the tree's own implementations: a guest name answered by the census table is the
    // design, not a leak. It was missing from this list, which would have called the first legitimate table answer a leak.
    // The order matters: a host-image answer reads `<- module libc.so (a host image) through its gnu hash`, which contains
    // both markers, so the narrower one is matched first or the 33 host-image answers land in the module bucket and the
    // labels disagree with the summary line (docs/DECISIONS.md entry 508).
    let places: [(&str, &str); 8] = [
        (
            "<- the object's own definition",
            "the object's own definition",
        ),
        ("(a host image)", "a host image"),
        ("<- module ", "a module"),
        (
            "<- the host's libz.so",
            "the host's libz.so, a soname the mapping hands to the host",
        ),
        (
            "<- the host table",
            "the census table, which is this tree's own implementations",
        ),
        (
            "<- the loader's own __tls_get_addr",
            "the loader's own __tls_get_addr",
        ),
        (
            "as a guest's fallthrough",
            "the host process, as a guest's fallthrough",
        ),
        ("<- unresolved:", "unresolved, a weak import left at zero"),
    ];
    let mut counted = vec![0usize; places.len()];
    let mut outside = 0;
    for line in &image.resolutions {
        match places.iter().position(|(marker, _)| line.contains(marker)) {
            Some(index) => counted[index] += 1,
            None => {
                outside += 1;
                println!("luanti-value: the guest's answer came from a place this row does not allow: {line}");
            }
        }
    }
    for (index, (_, what)) in places.iter().enumerate() {
        println!(
            "luanti-value: the guest's answers from {what}: {}",
            counted[index]
        );
    }
    let from_host_process = outside;
    let from_table = image
        .resolutions
        .iter()
        .filter(|r| r.contains("<- the host table"))
        .count();
    // The guest's own fallthrough to the host process, counted separately from every other bucket: a guest answered by the
    // host's CRT is a different fact from a guest answered by the shim's surface, and a load that quietly succeeded would
    // hide it (docs/DECISIONS.md entry 540).
    let from_fallthrough = image
        .resolutions
        .iter()
        .filter(|r| r.contains("as a guest's fallthrough"))
        .count();
    // The summary keeps the shape earlier entries fence, and the fallthrough gets a line of its own beside the per-place
    // lines: a bucket added inside a quoted sentence moves a line four entries quote, and a separate line cannot
    // (docs/DECISIONS.md entry 540).
    println!("luanti-value: the guest's answers from the host process as a guest's fallthrough: {from_fallthrough}");
    println!(
        "luanti-value: the guest's {} resolutions: {} from a host image, {} from the host's libz.so, {} from the host table, {} from a place this row does not allow",
        image.resolutions.len(),
        from_host_image,
        from_host_library,
        from_table,
        from_host_process
    );
    for line in image.resolutions.iter().filter(|r| r.starts_with("malloc")) {
        println!("luanti-value: {line}");
    }

    // What the loader did to the text before hashing it. A digest over the mapped text is a digest over these bytes, and a
    // patch that rewrote a guard read is the difference between it and the file's own digest (docs/DECISIONS.md entry 505).
    if image.canary.is_none() {
        println!("luanti-value: the canary patch was not applied (ANYANDROID_NO_CANARY), so the text is the file's own bytes");
    }
    // Both images' guard pages, printed so a reader can see each image got its own: one page per image at its own base plus
    // its own span, which is the property a process-wide cache broke (docs/DECISIONS.md entries 532 and 533).
    for (label, candidate) in [
        ("the guest", Some(&image)),
        ("the shim", shim_image.as_ref()),
    ] {
        if let Some(img) = candidate {
            // A refused patch is a report with guard 0 and a reason: the reason is printed, because a refusal that says
            // nothing is the silence this row keeps closing, and subtracting the base from a zero guard is an underflow
            // rather than a number (docs/DECISIONS.md entry 533).
            if let Some(report) = &img.canary {
                if report.guard == 0 {
                    if let Some(reason) = &report.reason {
                        println!("luanti-value: {label}'s canary patch was refused: {reason}");
                    }
                }
            }
            if let Some(report) = img.canary.as_ref().filter(|report| report.guard != 0) {
                // The span is computed from the image's own segments, not from the guard: printing `guard - base` as the
                // span would make the equality a tautology, and the row compares the two numbers
                // (docs/DECISIONS.md entry 533).
                let span = img
                    .segments
                    .iter()
                    .map(|s| s.vaddr as usize + s.memsz as usize)
                    .max()
                    .unwrap_or(img.size);
                println!(
                    "luanti-value: {label}'s guard is at 0x{:x} = base 0x{:x} + 0x{:x}, and its span ends 0x{:x} above its base",
                    report.guard,
                    img.base,
                    report.guard - img.base,
                    span
                );
            }
        }
    }
    if let Some(path) = std::env::var_os("ANYANDROID_PATCH_SITES_FILE") {
        // The transform, written out so an oracle can apply it to the file's own bytes: the guard, the image base, and every
        // site with its instruction length (docs/DECISIONS.md entry 509).
        if let Some(report) = &image.canary {
            use std::io::Write;
            match std::fs::File::create(&path) {
                Ok(mut file) => {
                    let _ = writeln!(file, "guard 0x{:x}", report.guard);
                    let _ = writeln!(file, "base 0x{:x}", image.base);
                    for (at, len) in &report.sites_at {
                        let _ = writeln!(file, "0x{at:x} {len}");
                    }
                    println!(
                        "luanti-value: {} patch sites written to {}",
                        report.sites_at.len(),
                        path.to_string_lossy()
                    );
                }
                Err(e) => {
                    println!("luanti-value: the patch sites could not be written to {path:?}: {e}")
                }
            }
        }
    }
    if let Some(report) = &image.canary {
        println!(
            "luanti-value: canary patch: {} sites, {} patched, {} already patched, {} refused",
            report.sites,
            report.patched,
            report.already,
            report.refused.len()
        );
    }
    let ctor = match image.symbol("_ZN4SHA1C1Ev") {
        Ok(symbol) => symbol.0,
        Err(e) => {
            println!("luanti-value: the object does not export _ZN4SHA1C1Ev: {e}");
            std::process::exit(3);
        }
    };
    let add_bytes = match image.symbol("_ZN4SHA18addBytesEPKcj") {
        Ok(symbol) => symbol.0,
        Err(e) => {
            println!("luanti-value: the object does not export _ZN4SHA18addBytesEPKcj: {e}");
            std::process::exit(3);
        }
    };
    let get_digest = match image.symbol("_ZN4SHA19getDigestEPh") {
        Ok(symbol) => symbol.0,
        Err(e) => {
            println!("luanti-value: the object does not export _ZN4SHA19getDigestEPh: {e}");
            std::process::exit(3);
        }
    };

    // The object's own bytes, where the loader put them.
    let start = image.base + vaddr;
    println!(
        "luanti-value: hashing {size} bytes at {start:#x} = base {:#x} + {vaddr:#x}",
        image.base
    );
    let ctor: unsafe extern "sysv64" fn(*mut u8) = unsafe { std::mem::transmute(ctor) };
    let add_bytes: unsafe extern "sysv64" fn(*mut u8, *const u8, u32) =
        unsafe { std::mem::transmute(add_bytes) };
    let get_digest: unsafe extern "sysv64" fn(*mut u8, *mut u8) =
        unsafe { std::mem::transmute(get_digest) };
    // The handler is installed before the hash reads anything, so a fault inside a chunk is reported with its address and
    // exception code rather than becoming exit 139 (docs/DECISIONS.md entry 551).
    // One handler for the whole run: fsguest's, which reports an access violation with its exception code and address
    // through WriteFile from a fixed buffer. The chunk a death happened in is named by the markers printed either side of
    // every chunk, so the handler does not have to carry it (docs/DECISIONS.md entries 551 and 554).
    fsguest::install_handler();
    // The block Bionic would have built, and the %fs base that points at it. On a host whose C library owns %fs this is the
    // call and nothing else, so the same run measures on both (docs/DECISIONS.md entry 554).
    // 554's exact line, restored: the run on 556 faulted with a second block alive, and the question this bundle asks is whether
    // that second block is what breaks it (docs/DECISIONS.md entry 557).
    let guest_tcb = fsguest::build_block().unwrap_or(0);
    if guest_tcb == 0 {
        println!(
            "luanti-value: no guest thread control block is built on this host, whose C library owns %fs; the base read back is 0x{:x}",
            fsguest::fs_base()
        );
    } else {
        println!(
            "luanti-value: the guest's thread control block is 0x{guest_tcb:x}, and the %fs base read back is 0x{:x}",
            fsguest::fs_base()
        );
    }
    let mut context = [0u8; 512];
    let mut digest = [0u8; 20];
    // The mechanism this tests: the loader may map .text in pieces, so the bytes between the first and the last are not all
    // readable and a hash that walks the range faults in a hole. Asking the memory what state it is in names the hole instead
    // of dying in it: every run of 4 KB pages that is not committed and readable is printed with its offset, its length and the
    // state and protection the platform reports, in both the patched and the unpatched run, because the difference between them
    // is the answer (docs/DECISIONS.md entry 547).
    let text_start = image.base + vaddr;
    println!("luanti-value: asking the memory for the state of {size} byte(s) of .text at {text_start:#x}");
    pages::report(text_start, size);
    // The mechanism this tests: the loader may reserve the image without committing or making readable the whole of .text, and
    // the patched run may survive only because its own writes commit the pages its reads then walk. Reading the last byte of
    // the range before the hash does says whether that is true, and the marker before it says where a death lands
    // (docs/DECISIONS.md entry 546).
    println!("luanti-value: probing the last byte of the .text range before the hash reads it");
    let last = start + size - 1;
    let last_byte = unsafe { std::ptr::read_volatile(last as *const u8) };
    println!(
        "luanti-value: the last byte of the .text range at {last:#x} read as {last_byte:#04x}"
    );
    let first_byte = unsafe { std::ptr::read_volatile(start as *const u8) };
    println!(
        "luanti-value: the first byte of the .text range at {start:#x} read as {first_byte:#04x}"
    );
    // What the loader mapped, against what the hash is about to read: a hash that walks past the end of the mapping is a
    // candidate for a crash inside the read, and on Windows the mapping granularity is 64 KB against ELF's 4 KB pages, so the
    // last page of a section is where an extent short of the section's would show (docs/DECISIONS.md entry 546).
    let reserved_end = image.reserved.1;
    let read_end = start + size;
    println!(
        "luanti-value: the hash reads {size} bytes from {start:#x} to {read_end:#x}, and the loader's reservation for this image ends at {reserved_end:#x}, so the read {} the reservation",
        if read_end <= reserved_end {
            "ends inside"
        } else {
            "ends PAST the end of"
        }
    );
    // Every write of %fs through the loader's own writer, with a sequence number, the value asked for, the value read
    // back immediately after it, the boundary's nesting depth and the thread (docs/DECISIONS.md entry 564). Turned on
    // here rather than by an environment variable, so this row cannot run with the trace off, and announced so the log
    // says it is on. Only two things in this process can write %fs: the guest's own code and this writer, so the log
    // either shows a write of zero between the last correct write and the fault, or shows none.
    // The host-call ring: opened here, written by the fault handler when this row dies, and printed at the end when it
    // does not. A file opened before any guest code runs is a dump that outlives the process (docs/DECISIONS.md entry
    // 574).
    let hostcall_dump = "target/luanti-value-hostcalls.txt";
    if anyandroid_native::hosttrace::open_dump(hostcall_dump) {
        eprintln!(
            "luanti-value: the host-call ring is open, and a fault will write it to {hostcall_dump} before the process dies"
        );
    } else {
        eprintln!(
            "luanti-value: the host-call ring has no file on this host, so its dump will not outlive a fault here"
        );
    }
    // The ring must be on the path that writes the base, and this is the check that says so (docs/DECISIONS.md entry
    // 578). If the row writes a base and the ring records nothing, then the hook is not on the writing path or the dump
    // reads a different ring, and an empty dump would mean nothing at all - so the row fails here rather than letting
    // an empty dump be read as evidence.
    // A forced-empty mode, so this check's own failure can be seen: a check that has never failed is a check nobody has
    // tested (docs/DECISIONS.md entry 578).
    let force_empty = std::env::var("ANYANDROID_FORCE_RING_EMPTY").is_ok();
    if guest_tcb != 0 || force_empty {
        let recorded = anyandroid_native::hosttrace::recorded();
        if recorded == 0 || force_empty {
            eprintln!(
                "luanti-value: FAILED: this row wrote the base and the host-call ring recorded nothing, so the ring is not on the path that writes it and an empty dump would mean nothing"
            );
        } else {
            eprintln!(
                "luanti-value: the host-call ring recorded {recorded} event(s) after the base was written, so the hook is on that path"
            );
        }
    } else {
        eprintln!(
            "luanti-value: this row wrote no base, so the ring's count says nothing about the hook and this check does not apply"
        );
    }
    anyandroid_native::sys::trace_writes(true);
    eprintln!(
        "luanti-value: the %fs write trace is ON: every write through the loader's writer is printed with its sequence number, the value asked for and read back, the boundary depth and the thread"
    );
    // The reproducer, over three chunks (docs/DECISIONS.md entries 560 and 562). On Windows the hundred-iteration loop over
    // chunk 2 died on its fourth iteration, on one thread, with the base written correctly immediately before the call: three
    // clean iterations and then a death is a strange thing to be clean about, and it points at a count - a table that grows
    // once, a slot allocated per call, something lazily initialised that is first exercised on the fourth pass - rather than at
    // anything special about chunk 2's million bytes.
    //
    // So the same loop runs three times, over chunk 0, chunk 2 and chunk 3, each in its own block. What the run says:
    //   all three die at iteration 4        -> the trigger is a count, chunk 2 is irrelevant, and the "mostly chunk 2" reading
    //                                          of the five-run death sequence is retired with it;
    //   only chunk 2's loop dies            -> the bytes are involved after all, and the deaths in chunk 0 and chunk 2 across
    //                                          runs were telling the truth;
    //   different iterations per chunk      -> it is a race, the count is coincidence, and that also explains why the death
    //                                          point moved across the five runs.
    //
    // It runs BEFORE the main hash loop on purpose: the row's own death is what this is chasing, and evidence printed after a
    // call that kills the process would never be printed at all (docs/DECISIONS.md entry 559).
    for repro_chunk in [0usize, 2, 3] {
        let repro_offset = std::cmp::min(repro_chunk * 1_000_000, size);
        let repro_len = std::cmp::min(1_000_000, size - repro_offset);
        let repro_at = (start + repro_offset) as *const u8;
        eprintln!(
            "luanti-value: reproducer: chunk {repro_chunk} is {repro_len} byte(s) at offset {repro_offset} of {size}, {REPRO_ITERATIONS} iteration(s), thread {}",
            anyandroid_native::fault::thread_id()
        );
        for iteration in 1..=REPRO_ITERATIONS {
            let mut repro_context = [0u8; 512];
            let mut repro_digest = [0u8; 20];
            unsafe { ctor(repro_context.as_mut_ptr()) };
            eprintln!(
                "luanti-value: reproducer chunk {repro_chunk} iteration {iteration}: before, thread {}, %fs 0x{:x}",
                anyandroid_native::fault::thread_id(),
                fsguest::fs_base()
            );
            fsguest::with_guest_fs(guest_tcb, "the reproducer's addBytes", || unsafe {
                add_bytes(repro_context.as_mut_ptr(), repro_at, repro_len as u32)
            });
            unsafe { get_digest(repro_context.as_mut_ptr(), repro_digest.as_mut_ptr()) };
            eprintln!(
                "luanti-value: reproducer chunk {repro_chunk} iteration {iteration}: after, thread {}, %fs 0x{:x}, digest {:02x}{:02x}{:02x}{:02x}",
                anyandroid_native::fault::thread_id(),
                fsguest::fs_base(),
                repro_digest[0],
                repro_digest[1],
                repro_digest[2],
                repro_digest[3]
            );
        }
        eprintln!(
            "luanti-value: reproducer: chunk {repro_chunk} completed {REPRO_ITERATIONS} iteration(s), no death"
        );
    }
    unsafe {
        ctor(context.as_mut_ptr());
        let mut offset = 0usize;
        let mut index = 0usize;
        let mut last_bucket = usize::MAX;
        while offset < size {
            let chunk = std::cmp::min(1_000_000, size - offset);
            // Progress every 4 MB, so a run that dies inside the hash names the offset it reached rather than the total it
            // was trying to read (docs/DECISIONS.md entry 546). Buckets rather than an exact multiple: the chunk is a round
            // number of bytes, not a divisor of 4 MB, so an exact-multiple test would fire once at zero and never again.
            let bucket = offset / (4 * 1024 * 1024);
            if bucket != last_bucket {
                println!("luanti-value: hashed {offset} of {size} byte(s)");
                last_bucket = bucket;
            }
            // A marker either side of every chunk, with its index and offset, so a run that dies inside the hash names the chunk
            // rather than the bucket before it (docs/DECISIONS.md entry 551).
            // The thread id is part of the marker because the fault that kills this row names an instruction and not a
            // thread: if the thread that faults is not the thread that printed this line, the guest started its own and
            // this row's block is not installed on it (docs/DECISIONS.md entry 559). The line is flushed here rather than
            // left in the pipe buffer, because a marker lost to a crash reads as though the chunk never began.
            println!(
                "luanti-value: chunk {index} begins at offset {offset} of {size}, on thread {}",
                anyandroid_native::fault::thread_id()
            );
            let _ = std::io::Write::flush(&mut std::io::stdout());
            // The guest's own canary read is the instruction that faulted, at .text + 0xd572b, reading %fs:0x28 with a null
            // base. So the call into the object is made with the guest's thread control block installed and the base written
            // again immediately before it, which is what every row that calls into an object does here
            // (docs/DECISIONS.md entries 151 to 155 and 554).
            // Back to 554's working shape after 555 broke the Windows run: the block is built here and the base is written
            // again immediately before every call into the object, which is the arrangement that produced the first Windows
            // pass. The loader's own boundary (Image::with_guest) is in the tree and tested, and it is NOT on this route yet
            // (docs/DECISIONS.md entry 556).
            fsguest::with_guest_fs(guest_tcb, "the hash's addBytes", || {
                add_bytes(
                    context.as_mut_ptr(),
                    (start + offset) as *const u8,
                    chunk as u32,
                )
            });
            println!(
                "luanti-value: chunk {index} returned at offset {offset} of {size}, on thread {}",
                anyandroid_native::fault::thread_id()
            );
            let _ = std::io::Write::flush(&mut std::io::stdout());
            index += 1;
            offset += chunk;
        }
        println!("luanti-value: hashed {size} of {size} byte(s), and the digest is next");
        get_digest(context.as_mut_ptr(), digest.as_mut_ptr());
    }
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    println!("luanti-value: host {} computed {hex}", std::env::consts::OS);
    // The ring, printed on the host that cut the bundle as well: an instrument that only ever runs on the platform we
    // cannot reach is an instrument nobody has seen work (docs/DECISIONS.md entry 574).
    let (names, ticks, values, threads, count) = anyandroid_native::hosttrace::snapshot_full();
    eprintln!(
        "luanti-value: the host-call ring holds {count} call(s) of {} recorded; the last few are:",
        anyandroid_native::hosttrace::recorded()
    );
    for index in count.saturating_sub(5)..count {
        eprintln!(
            "luanti-value: host-call ring #{} {} value 0x{:x} on thread {} at tick {}",
            index, names[index], values[index], threads[index], ticks[index]
        );
    }
    anyandroid_native::hosttrace::close_dump();
    // The last line before the process returns. A run that segfaults after computing its digest died in the platform's exit
    // path rather than in the measurement - the DLL unloading, the guest's own destructors, or the CRT's atexit handlers -
    // and this line is what tells the two apart in a log (docs/DECISIONS.md entry 544).
    println!(
        "luanti-value: the measurement is complete and the process is returning from main, so anything after this line is the platform's exit path"
    );
}
