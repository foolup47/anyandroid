//! P0: guest instructions per second, running a function out of a loaded AArch64 image.
//!
//! usage: p0 <image> <entry-hex> <stop-hex> <iterations> [x0 x1 x2 x3 x4] [--sp <hex>]
//!        p0 --native <library> <symbol> <iterations>
//!
//! The second form is the control the first one needs: the same function, compiled natively for this host, called in the
//! same run with the same three zeroed scratch buffers and the same iteration count. Without it a slow interpreter and a
//! slow host are the same reading (docs/DECISIONS.md entry 617).
//!
//! `image` is a flat memory image indexed by address, so it is as long as the highest address the workload
//! touches. Each iteration resets the registers and runs from `entry` until the program counter reaches `stop`,
//! which is where the caller's link register points; the run is counted in guest instructions and timed, and the
//! two are printed together so a number cannot be read without the workload that produced it.
/// Load a shared library and resolve one symbol, on the host that is running the control.
mod native {
    #[cfg(unix)]
    mod imp {
        use std::ffi::{c_char, c_void, CString};

        #[link(name = "dl")]
        extern "C" {
            fn dlopen(filename: *const c_char, flag: i32) -> *mut c_void;
            fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        }

        pub fn open(path: &str, symbol: &str) -> Result<*mut c_void, String> {
            let path = CString::new(path).map_err(|e| e.to_string())?;
            let symbol = CString::new(symbol).map_err(|e| e.to_string())?;
            // RTLD_NOW: a library whose own imports cannot be bound fails here rather than on the first call, so a broken
            // load is a refusal and not a number.
            let handle = unsafe { dlopen(path.as_ptr(), 2) };
            if handle.is_null() {
                return Err("the library could not be opened".to_string());
            }
            let address = unsafe { dlsym(handle, symbol.as_ptr()) };
            if address.is_null() {
                return Err("the symbol is not exported by that library".to_string());
            }
            Ok(address)
        }
    }

    #[cfg(windows)]
    mod imp {
        use std::ffi::{c_char, c_void};

        #[link(name = "kernel32")]
        extern "system" {
            fn LoadLibraryA(name: *const c_char) -> *mut c_void;
            fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
        }

        pub fn open(path: &str, symbol: &str) -> Result<*mut c_void, String> {
            let mut path_bytes = path.as_bytes().to_vec();
            path_bytes.push(0);
            let mut symbol_bytes = symbol.as_bytes().to_vec();
            symbol_bytes.push(0);
            let module = unsafe { LoadLibraryA(path_bytes.as_ptr() as *const c_char) };
            if module.is_null() {
                return Err("the library could not be loaded".to_string());
            }
            let address = unsafe { GetProcAddress(module, symbol_bytes.as_ptr() as *const c_char) };
            if address.is_null() {
                return Err("the symbol is not exported by that library".to_string());
            }
            Ok(address)
        }
    }

    pub use imp::open;
}

use anyandroid_arm64::Machine;
use std::process::ExitCode;
use std::time::Instant;

fn hex(s: &str) -> Option<u64> {
    u64::from_str_radix(s.trim_start_matches("0x"), 16).ok()
}

/// The control: the same function compiled natively for this host, timed the same way as the interpreted run.
///
/// The three scratch buffers are zeroed once and reused across iterations, as the image's are, so the two sides differ in
/// the engine and in nothing else this function can see.
fn native_control(args: &[String]) -> ExitCode {
    if args.len() < 5 {
        eprintln!("usage: p0 --native <library> <symbol> <iterations>");
        return ExitCode::from(2);
    }
    let iterations: usize = match args[4].parse() {
        Ok(n) if n > 0 => n,
        _ => {
            eprintln!("p0: iterations must be a positive integer");
            return ExitCode::from(2);
        }
    };
    let address = match native::open(&args[2], &args[3]) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("p0: native control: {e} ({} in {})", args[3], args[2]);
            return ExitCode::from(1);
        }
    };
    #[allow(clippy::type_complexity)]
    let call: extern "C" fn(*mut u8, *const u8, *mut u8) -> i32 =
        unsafe { std::mem::transmute(address) };
    let mut context = vec![0u8; 4096];
    let input = vec![0u8; 4096];
    let mut output = vec![0u8; 4096];
    let mut nanos: Vec<u128> = Vec::with_capacity(iterations);
    let started = Instant::now();
    for iteration in 0..iterations {
        let before = Instant::now();
        let _ = call(context.as_mut_ptr(), input.as_ptr(), output.as_mut_ptr());
        let elapsed = before.elapsed().as_nanos();
        nanos.push(elapsed);
        println!("p0 native raw iteration {iteration} nanos {elapsed}");
    }
    let secs = started.elapsed().as_secs_f64();
    let mut sorted = nanos.clone();
    sorted.sort_unstable();
    let median = sorted[sorted.len() / 2];
    let min = sorted[0];
    println!("p0 native library {}", args[2]);
    println!("p0 native symbol {}", args[3]);
    println!("p0 native iterations {iterations}");
    println!("p0 native elapsed {:.6} s", secs);
    println!("p0 native median_nanos {median}");
    println!("p0 native min_nanos {min}");
    if median > 0 {
        println!(
            "p0 native calls_per_second_median {:.0}",
            1e9 / median as f64
        );
    }
    if min > 0 {
        println!("p0 native calls_per_second_min {:.0}", 1e9 / min as f64);
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--native") {
        return native_control(&args);
    }
    if args.len() < 5 {
        eprintln!("usage: p0 <image> <entry-hex> <stop-hex> <iterations> [x0..x4] [--sp <hex>]");
        return ExitCode::from(2);
    }
    let image = match std::fs::read(&args[1]) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("p0: cannot read {}: {e}", args[1]);
            return ExitCode::from(1);
        }
    };
    let (Some(entry), Some(stop)) = (hex(&args[2]), hex(&args[3])) else {
        eprintln!("p0: entry and stop must be hex");
        return ExitCode::from(2);
    };
    let iterations: usize = match args[4].parse() {
        Ok(n) if n > 0 => n,
        _ => {
            eprintln!("p0: iterations must be a positive integer");
            return ExitCode::from(2);
        }
    };
    let raw = args.iter().any(|a| a == "--raw");
    let coverage = args.iter().any(|a| a == "--coverage");
    let mut regs = [0u64; 5];
    let mut sp: u64 = (image.len() as u64) & !0xf;
    let mut i = 5;
    while i < args.len() {
        if args[i] == "--raw" || args[i] == "--coverage" {
            i += 1;
            continue;
        }
        if args[i] == "--sp" {
            let Some(v) = args.get(i + 1).and_then(|s| hex(s)) else {
                eprintln!("p0: --sp needs a hex value");
                return ExitCode::from(2);
            };
            sp = v;
            i += 2;
            continue;
        }
        match hex(&args[i]) {
            Some(v) if (i - 5) < 5 => regs[i - 5] = v,
            _ => {
                eprintln!("p0: argument {} is not hex", args[i]);
                return ExitCode::from(2);
            }
        }
        i += 1;
    }

    let mut m = Machine::new(image);
    let mut total: u64 = 0;
    let mut per_iteration: Vec<(u64, u128)> = Vec::new();
    // Coverage is a set of guest addresses actually executed, so a step rate can be reported beside what it ran over
    // rather than beside the size of the file it came from.
    let mut executed: std::collections::BTreeSet<u64> = std::collections::BTreeSet::new();
    let started = Instant::now();
    for iteration in 0..iterations {
        m.pc = entry;
        m.sp = sp;
        m.x = [0; 31];
        for (k, v) in regs.iter().enumerate() {
            m.x[k] = *v;
        }
        // The link register is where the function returns to; `ret` lands the program counter there and the loop ends.
        m.x[30] = stop;
        let mut steps: u64 = 0;
        let iteration_started = Instant::now();
        while m.pc != stop {
            if coverage {
                executed.insert(m.pc);
            }
            if steps >= 50_000_000 {
                eprintln!("p0: runaway at pc=0x{:x} after {steps} steps", m.pc);
                return ExitCode::from(1);
            }
            if let Err(trap) = m.step() {
                eprintln!("p0: trap at pc=0x{:x} after {steps} steps: {trap:?}", m.pc);
                return ExitCode::from(1);
            }
            steps += 1;
        }
        total += steps;
        let nanos = iteration_started.elapsed().as_nanos();
        per_iteration.push((steps, nanos));
        if raw {
            println!("p0 raw iteration {iteration} steps {steps} nanos {nanos}");
        }
    }
    if coverage {
        println!("p0 coverage_distinct_addresses {}", executed.len());
        println!("p0 coverage_distinct_bytes {}", executed.len() * 4);
    }
    let elapsed = started.elapsed();
    let secs = elapsed.as_secs_f64();
    println!("p0 instructions {total}");
    println!("p0 iterations {iterations}");
    println!("p0 elapsed {:.6} s", secs);
    println!(
        "p0 steps_per_iteration {:.1}",
        total as f64 / iterations as f64
    );
    println!(
        "p0 guest_instructions_per_second {:.0}",
        total as f64 / secs
    );
    // The per-iteration figures, sorted, so the summary a reader is handed can be recomputed from the raw lines rather
    // than trusted: the median and the minimum are printed here and are also derivable from the `p0 raw` lines above.
    let mut times: Vec<u128> = per_iteration.iter().map(|(_, n)| *n).collect();
    times.sort_unstable();
    if !times.is_empty() {
        let median = times[times.len() / 2];
        let min = times[0];
        let steps_first = per_iteration[0].0;
        println!("p0 median_nanos {median}");
        println!("p0 min_nanos {min}");
        if median > 0 {
            println!(
                "p0 guest_instructions_per_second_median {:.0}",
                steps_first as f64 * 1e9 / median as f64
            );
        }
    }
    ExitCode::SUCCESS
}
