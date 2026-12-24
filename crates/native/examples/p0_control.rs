//! The native half of P0's measurement: the same function, out of the same object, called through this tree's own loader.
//!
//! Why this exists: a guest instruction rate on its own cannot separate a slow interpreter from a slow host. The pair of
//! rates can, and the ratio of the two per-iteration times says what the interpreter costs relative to the same code run
//! natively here (docs/DECISIONS.md entry 617). The object is the x86_64 `libluanti.so` from the pinned APK - the same
//! source, the same NDK build and the same function the interpreter runs, so the two sides differ in the engine and in
//! nothing else.
//!
//! The call goes through `Image::load_with`, the same path `luanti_value` uses on Windows, because the object is an
//! Android ELF with bionic's versioned imports and neither host's `dlopen` will take it.
use anyandroid_native::{
    alias_module, inspect, load_host_image, register_host_library, register_host_module, shim,
    Image,
};

/// The sonames bionic asks for that this shim answers under the names the object uses.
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

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: p0_control <object> <symbol> <iterations> [calls-per-iteration]");
        std::process::exit(2);
    }
    // One native call is a fraction of a microsecond, which is the timer's own granularity: timing single calls made the
    // minimum statistic an artefact of the clock (docs/DECISIONS.md entry 620). An iteration times a batch of calls, and
    // the per-call figure is derived from the batch, so the number is the host's and not the timer's.
    let batch: usize = match args.get(4) {
        Some(value) => match value.parse() {
            Ok(n) if n > 0 => n,
            _ => {
                eprintln!("p0_control: calls-per-iteration must be a positive integer");
                std::process::exit(2);
            }
        },
        None => 200,
    };
    let iterations: usize = match args[3].parse() {
        Ok(n) if n > 0 => n,
        _ => {
            eprintln!("p0_control: iterations must be a positive integer");
            std::process::exit(2);
        }
    };
    let data = match std::fs::read(&args[1]) {
        Ok(data) => data,
        Err(e) => {
            eprintln!("p0_control: the object {} could not be read: {e}", args[1]);
            std::process::exit(2);
        }
    };
    let facts = match inspect(&data) {
        Ok(facts) => facts,
        Err(e) => {
            eprintln!("p0_control: the object is not an ELF object this loader reads: {e}");
            std::process::exit(2);
        }
    };
    for name in &facts.needed {
        register_host_module(name);
    }
    // The shim's own shared object as a module, the way `luanti_value` loads it: one implementation of the shim surface,
    // registered under the sonames the object asks for, instead of a second registry kept in step with it.
    // The shim's own shared object is a glibc one, so its dependencies are the host's modules and have to be registered
    // before it is loaded, exactly as the object's own are above.
    for name in [
        "libc.so.6",
        "libm.so.6",
        "libdl.so.2",
        "libpthread.so.0",
        "librt.so.1",
        "libgcc_s.so.1",
        "ld-linux-x86-64.so.2",
        "libstdc++.so.6",
    ] {
        register_host_module(name);
    }
    if let Ok(shim_path) = std::env::var("ANYANDROID_SHIM") {
        match load_host_image(&shim_path) {
            Ok(module) => {
                for name in BIONIC_SONAMES {
                    alias_module(&module, name);
                }
                println!(
                    "p0 native shim {shim_path} answering {} sonames",
                    BIONIC_SONAMES.len()
                );
            }
            Err(e) => {
                eprintln!("p0_control: the shim module {shim_path} did not load: {e}");
                std::process::exit(2);
            }
        }
    }
    // An empty ANYANDROID_ZLIB is not a path: registering one produced "could not be loaded into this process" with an
    // empty path and no name, which says nothing about which module was missing (docs/DECISIONS.md entry 619). Absent, the
    // variable is reported as absent and the load either finds libz elsewhere or names the DT_NEEDED entry it could not
    // answer.
    match std::env::var("ANYANDROID_ZLIB") {
        Ok(zlib_path) if !zlib_path.trim().is_empty() => {
            if let Err(e) = register_host_library("libz.so", &zlib_path) {
                eprintln!("p0_control: libz.so could not be registered from {zlib_path}: {e}");
                std::process::exit(2);
            }
            println!("p0 native zlib {zlib_path}");
        }
        _ => println!("p0 native zlib none: ANYANDROID_ZLIB is unset or empty, so libz.so must be answered by the shim or the load will name it as unresolved"),
    }
    // Where the control stops, for a host that cannot run the whole thing (docs/DECISIONS.md entry 743). A segfault in a
    // process that loads three modules, loads the object, resolves a symbol and then calls it says nothing about which of
    // those four it was, and the Windows control is that process. `ANYANDROID_CONTROL_STOP` makes the same binary stop after
    // the modules are registered, or after the object is loaded and its symbol resolved, and exit 0 - so one run on that
    // host says which region the fault is in instead of a guess about which one it might be.
    let stop_at = std::env::var("ANYANDROID_CONTROL_STOP").unwrap_or_default();
    if stop_at == "modules" {
        println!("p0 native stopped after the modules, before the object is read: ANYANDROID_CONTROL_STOP=modules");
        return;
    }
    let mut table = shim::table();
    table.with_guest_fallthrough();
    let image = match Image::load_with(&args[1], data, &table) {
        Ok(image) => image,
        Err(e) => {
            eprintln!("p0_control: the object did not load: {e}");
            std::process::exit(1);
        }
    };
    println!("p0 native host {}", std::env::consts::OS);
    println!(
        "p0 native object {} bytes base {:#x} symbols_resolved {}",
        image.size,
        image.base,
        image.resolutions.len()
    );
    let address = match image.symbol(&args[2]) {
        Ok((address, kind)) => {
            println!("p0 native symbol_kind {kind}");
            address
        }
        Err(e) => {
            eprintln!(
                "p0_control: {} is not a symbol this load can call: {e}",
                args[2]
            );
            std::process::exit(1);
        }
    };
    println!("p0 native symbol_address {address:#x}");
    if stop_at == "loaded" {
        println!("p0 native stopped after the load and the symbol, before the call: ANYANDROID_CONTROL_STOP=loaded");
        return;
    }
    let call: unsafe extern "sysv64" fn(*mut u8, *const u8, *mut u8) -> i32 =
        unsafe { std::mem::transmute(address) };
    // The same three zeroed scratch buffers the interpreter is given, zeroed once and reused, so the two sides differ in
    // the engine rather than in what they were handed.
    let mut context = vec![0u8; 4096];
    let input = vec![0u8; 4096];
    let mut output = vec![0u8; 4096];
    let mut totals: Vec<u128> = Vec::with_capacity(iterations);
    for iteration in 0..iterations {
        let before = std::time::Instant::now();
        for _ in 0..batch {
            let _ = unsafe { call(context.as_mut_ptr(), input.as_ptr(), output.as_mut_ptr()) };
        }
        let total = before.elapsed().as_nanos();
        totals.push(total);
        println!("p0 native raw iteration {iteration} calls {batch} nanos {total}");
    }
    let nanos: Vec<u128> = totals.clone();
    let mut sorted = nanos.clone();
    sorted.sort_unstable();
    let median_total = sorted[sorted.len() / 2] as f64;
    let min_total = sorted[0] as f64;
    let median_per_call = median_total / batch as f64;
    let min_per_call = min_total / batch as f64;
    println!("p0 native iterations {iterations}");
    println!("p0 native calls_per_iteration {batch}");
    println!("p0 native median_nanos_per_call {median_per_call:.3}");
    println!("p0 native min_nanos_per_call {min_per_call:.3}");
    if median_per_call > 0.0 {
        println!(
            "p0 native calls_per_second_median {:.0}",
            1e9 / median_per_call
        );
    }
    if min_per_call > 0.0 {
        println!("p0 native calls_per_second_min {:.0}", 1e9 / min_per_call);
    }
}
