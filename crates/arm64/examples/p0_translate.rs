//! P0 through the translator: the same workload, the same run, the same host, both engines.
//!
//! usage: p0_translate <image> <entry-hex> <stop-hex> <iterations> [x0 x1 x2 x3 x4] [--sp <hex>]
//!
//! The interpreter is measured first, then the translated path, over the same image and the same arguments, and both sets
//! of per-iteration figures are printed as raw lines so a ratio can be recomputed from them rather than trusted. The
//! translated path is a hybrid by construction: a block is emitted for the forms the builder covers, and a word it does
//! not cover is executed by `Machine::step` and counted as a fallback, so the run prints how many instructions ran
//! translated and how many did not. A hybrid number quoted as a translator number would read well today and be wrong in a
//! month, which is why the fraction is printed beside the ratio.
use anyandroid_arm64::block::{Ctx, Translator, STOP};
use anyandroid_arm64::Machine;
use std::process::ExitCode;
use std::time::Instant;

fn hex(s: &str) -> Option<u64> {
    u64::from_str_radix(s.trim_start_matches("0x"), 16).ok()
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 5 {
        eprintln!(
            "usage: p0_translate <image> <entry-hex> <stop-hex> <iterations> [x0..x4] [--sp <hex>]"
        );
        return ExitCode::from(2);
    }
    let image = match std::fs::read(&args[1]) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("p0_translate: cannot read {}: {e}", args[1]);
            return ExitCode::from(1);
        }
    };
    let (Some(entry), Some(stop)) = (hex(&args[2]), hex(&args[3])) else {
        eprintln!("p0_translate: entry and stop must be hex");
        return ExitCode::from(2);
    };
    let iterations: usize = match args[4].parse() {
        Ok(n) if n > 0 => n,
        _ => {
            eprintln!("p0_translate: iterations must be a positive integer");
            return ExitCode::from(2);
        }
    };
    let mut regs = [0u64; 5];
    let mut sp: u64 = (image.len() as u64) & !0xf;
    let mut i = 5;
    while i < args.len() {
        if args[i] == "--sp" {
            let Some(v) = args.get(i + 1).and_then(|s| hex(s)) else {
                eprintln!("p0_translate: --sp needs a hex value");
                return ExitCode::from(2);
            };
            sp = v;
            i += 2;
            continue;
        }
        match hex(&args[i]) {
            Some(v) if (i - 5) < 5 => regs[i - 5] = v,
            _ => {
                eprintln!("p0_translate: argument {} is not hex", args[i]);
                return ExitCode::from(2);
            }
        }
        i += 1;
    }

    let mut m = Machine::new(image);
    let len = m.mem.borrow().len();
    // The emitted code addresses the guest image through a raw pointer, so the pointer is taken once: nothing in this
    // workload grows the image, and a block that wrote through a stale pointer would be a defect in the harness, not in
    // the translator.
    let mem_ptr = m.mem.borrow_mut().as_mut_ptr();

    // The interpreter, measured alone.
    let mut interp_nanos: Vec<u128> = Vec::new();
    for _ in 0..iterations {
        m.pc = entry;
        m.sp = sp;
        m.x = [0; 31];
        for (k, v) in regs.iter().enumerate() {
            m.x[k] = *v;
        }
        m.x[30] = stop;
        let started = Instant::now();
        let mut steps: u64 = 0;
        while m.pc != stop {
            if steps >= 50_000_000 {
                eprintln!("p0_translate: runaway at pc=0x{:x}", m.pc);
                return ExitCode::from(1);
            }
            if let Err(trap) = m.step() {
                eprintln!("p0_translate: trap at pc=0x{:x}: {trap:?}", m.pc);
                return ExitCode::from(1);
            }
            steps += 1;
        }
        interp_nanos.push(started.elapsed().as_nanos());
    }

    // The translated path, measured alone, over the same image and the same arguments.
    let mut trans_nanos: Vec<u128> = Vec::new();
    let gens = vec![0u64; len / anyandroid_arm64::GRANULE as usize + 1];
    let mut translated: u64 = 0;
    let mut fell_back: u64 = 0;
    let mut blocks: u64 = 0;
    let mut t = Translator::new(24);
    for _ in 0..iterations {
        m.pc = entry;
        m.sp = sp;
        m.x = [0; 31];
        for (k, v) in regs.iter().enumerate() {
            m.x[k] = *v;
        }
        m.x[30] = stop;
        let started = Instant::now();
        let mut steps: u64 = 0;
        while m.pc != stop {
            if steps >= 50_000_000 {
                eprintln!("p0_translate: runaway at pc=0x{:x}", m.pc);
                return ExitCode::from(1);
            }
            let mem = unsafe { std::slice::from_raw_parts(mem_ptr, len) };
            let at = m.pc;
            let built = t.block_at(mem, at, |g| gens[(g / anyandroid_arm64::GRANULE) as usize]);
            match built {
                Ok(block) => {
                    let insns = block.insns as u64;
                    let mut ctx = Ctx {
                        x: [0; 32],
                        nzcv: m.nzcv as u64,
                        mem: mem_ptr,
                        mem_len: mem.len() as u64,
                        ..Ctx::default()
                    };
                    ctx.x[..31].copy_from_slice(&m.x);
                    // x[31] is the stack pointer's slot in the context (CTX_SP = CTX_X + 31 * 8), and the interpreter keeps its
                    // stack pointer in a field of its own: a translated path that copies x0..x30 and leaves the slot zero runs every
                    // SP-relative access at address 0. That was invisible while a block that touched SP was refused, and a prefix block
                    // that ends at the refusal runs it (docs/DECISIONS.md entry 695).
                    ctx.x[31] = m.sp;
                    let next = match block.run(&mut ctx) {
                        anyandroid_arm64::block::Ended::Next(pc) => pc,
                        anyandroid_arm64::block::Ended::Fault => {
                            eprintln!(
                                "p0_translate: the translated block faulted at pc=0x{:x} addr=0x{:x} len={}",
                                ctx.fault_pc, ctx.fault_addr, ctx.fault_len
                            );
                            return ExitCode::from(1);
                        }
                    };
                    m.x.copy_from_slice(&ctx.x[..31]);
                    m.sp = ctx.x[31];
                    m.nzcv = (ctx.nzcv & 0xf) as u8;
                    translated += insns;
                    blocks += 1;
                    m.pc = if next == STOP { m.x[30] } else { next };
                    steps += insns;
                }
                Err(_) => {
                    if let Err(trap) = m.step() {
                        eprintln!("p0_translate: trap at pc=0x{:x}: {trap:?}", m.pc);
                        return ExitCode::from(1);
                    }
                    fell_back += 1;
                    steps += 1;
                }
            }
        }
        trans_nanos.push(started.elapsed().as_nanos());
    }

    // One more iteration with the dispatch timed in two pieces: the lookup and the block's own run. The medians above
    // are measured without this, so the ratio stays the ratio; this pass exists to say where the translated path's time
    // goes, because a per-block cost that dwarfs the interpreter's per-instruction cost is the harness's loop and not the
    // emitted code (docs/DECISIONS.md entry 696).
    m.pc = entry;
    m.sp = sp;
    m.x = [0; 31];
    for (k, v) in regs.iter().enumerate() {
        m.x[k] = *v;
    }
    m.x[30] = stop;
    let mut lookup_nanos: u128 = 0;
    let mut run_nanos: u128 = 0;
    let mut ctx_nanos: u128 = 0;
    let mut dispatch_blocks: u64 = 0;
    while m.pc != stop {
        let mem = unsafe { std::slice::from_raw_parts(mem_ptr, len) };
        let at = m.pc;
        let t0 = Instant::now();
        let built = t.block_at(mem, at, |g| gens[(g / anyandroid_arm64::GRANULE) as usize]);
        lookup_nanos += t0.elapsed().as_nanos();
        match built {
            Ok(block) => {
                let insns = block.insns as u64;
                let t1 = Instant::now();
                let mut ctx = Ctx {
                    x: [0; 32],
                    nzcv: m.nzcv as u64,
                    mem: mem_ptr,
                    mem_len: mem.len() as u64,
                    ..Ctx::default()
                };
                ctx.x[..31].copy_from_slice(&m.x);
                ctx.x[31] = m.sp;
                ctx_nanos += t1.elapsed().as_nanos();
                let t2 = Instant::now();
                let next = match block.run(&mut ctx) {
                    anyandroid_arm64::block::Ended::Next(pc) => pc,
                    anyandroid_arm64::block::Ended::Fault => {
                        eprintln!("p0_translate: the translated block faulted in the timed pass");
                        return ExitCode::from(1);
                    }
                };
                run_nanos += t2.elapsed().as_nanos();
                m.x.copy_from_slice(&ctx.x[..31]);
                m.sp = ctx.x[31];
                m.nzcv = (ctx.nzcv & 0xf) as u8;
                dispatch_blocks += 1;
                m.pc = if next == STOP { m.x[30] } else { next };
                let _ = insns;
            }
            Err(_) => {
                if let Err(trap) = m.step() {
                    eprintln!("p0_translate: trap at pc=0x{:x}: {trap:?}", m.pc);
                    return ExitCode::from(1);
                }
            }
        }
    }
    if dispatch_blocks > 0 {
        println!(
            "p0t dispatch nanos lookup {lookup_nanos} ctx {ctx_nanos} run {run_nanos} blocks {dispatch_blocks} per_block {}",
            (lookup_nanos + ctx_nanos + run_nanos) / dispatch_blocks as u128
        );
    }

    // The native arm: the same function, out of the same object, compiled for this host, called in this same process
    // (docs/DECISIONS.md entry 707). Without it the ratio is against the interpreter, which is itself a number whose
    // scale moves with the host; with it the ratio that decides anything is measured against the same work done
    // natively on the machine that just ran both other arms. The object is the x86_64 build of the function the guest
    // code implements, so the three arms differ in the engine and in nothing else.
    let mut native_totals: Vec<u128> = Vec::new();
    let mut native_per_call: f64 = 0.0;
    if let (Ok(object), Ok(symbol)) = (
        std::env::var("ANYANDROID_P0_OBJECT"),
        std::env::var("ANYANDROID_P0_SYMBOL"),
    ) {
        match native_arm(&object, &symbol, iterations, 200) {
            Ok((totals, per_call)) => {
                native_totals = totals;
                native_per_call = per_call;
            }
            Err(e) => {
                eprintln!("p0_translate: the native arm did not run: {e}");
                return ExitCode::from(1);
            }
        }
    }

    for (i, n) in interp_nanos.iter().enumerate() {
        println!("p0t interpreter raw iteration {i} nanos {n}");
    }
    for (i, n) in trans_nanos.iter().enumerate() {
        println!("p0t translated raw iteration {i} nanos {n}");
    }
    println!("p0t translated_instructions {translated}");
    println!("p0t fell_back_instructions {fell_back}");
    println!("p0t blocks_run {blocks}");
    let total = translated + fell_back;
    if total > 0 {
        println!(
            "p0t translated_fraction {:.4}",
            translated as f64 / total as f64
        );
    }
    let counts = t.counts();
    println!(
        "p0t cache hits {} misses {} stale {} built {} refused {} refusal_recorded {} refusal_stale {} rebuilt {}",
        counts.hits,
        counts.misses,
        counts.stale,
        counts.built,
        counts.refused,
        counts.refusal_recorded,
        counts.refusal_stale,
        counts.rebuilt
    );
    let mut a = interp_nanos.clone();
    a.sort_unstable();
    let mut b = trans_nanos.clone();
    b.sort_unstable();
    let (ia, tb) = (a[a.len() / 2], b[b.len() / 2]);
    println!("p0t interpreter_median_nanos {ia}");
    println!("p0t translated_median_nanos {tb}");
    if tb > 0 {
        println!(
            "p0t interpreter_over_translated {:.3}",
            ia as f64 / tb as f64
        );
    }
    if !native_totals.is_empty() {
        for (i, n) in native_totals.iter().enumerate() {
            println!("p0t native raw iteration {i} nanos {n}");
        }
        let mut c = native_totals.clone();
        c.sort_unstable();
        let nc = c[c.len() / 2];
        println!("p0t native_calls_per_iteration 200");
        println!("p0t native_median_nanos {nc}");
        println!("p0t native_median_nanos_per_call {native_per_call:.3}");
        // The guest arms run one call per iteration and the native arm runs `batch` calls per iteration, so the ratio
        // is against the native per-call figure. Dividing two per-iteration numbers would understate the gap by the
        // batch size, which is the kind of unit slip that reads as a plausible number (docs/DECISIONS.md entry 707).
        if native_per_call > 0.0 {
            println!(
                "p0t interpreter_over_native_per_call {:.3}",
                ia as f64 / native_per_call
            );
            println!(
                "p0t translated_over_native_per_call {:.3}",
                tb as f64 / native_per_call
            );
        }
    } else {
        println!(
            "p0t native_arm absent: ANYANDROID_P0_OBJECT and ANYANDROID_P0_SYMBOL are unset, so the ratios above are against the interpreter only"
        );
    }
    ExitCode::SUCCESS
}

/// Load the host-compiled object with this tree's own loader and time the same function in batches, the way the ceiling
/// row does, so a single call is not measured against the timer's own granularity.
fn native_arm(
    object: &str,
    symbol: &str,
    iterations: usize,
    batch: usize,
) -> Result<(Vec<u128>, f64), String> {
    use anyandroid_native::{
        alias_module, inspect, load_host_image, register_host_library, register_host_module, shim,
        Image,
    };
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
    let data = std::fs::read(object).map_err(|e| format!("{object} could not be read: {e}"))?;
    let facts = inspect(&data)
        .map_err(|e| format!("{object} is not an ELF object this loader reads: {e}"))?;
    for name in &facts.needed {
        register_host_module(name);
    }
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
        let module = load_host_image(&shim_path)
            .map_err(|e| format!("the shim module {shim_path} did not load: {e}"))?;
        for name in BIONIC_SONAMES {
            alias_module(&module, name);
        }
    }
    if let Ok(zlib_path) = std::env::var("ANYANDROID_ZLIB") {
        if !zlib_path.trim().is_empty() {
            register_host_library("libz.so", &zlib_path)
                .map_err(|e| format!("libz.so could not be registered from {zlib_path}: {e}"))?;
        }
    }
    let mut table = shim::table();
    table.with_guest_fallthrough();
    let image = Image::load_with(object, data, &table)
        .map_err(|e| format!("the object did not load: {e}"))?;
    let (address, _kind) = image
        .symbol(symbol)
        .map_err(|e| format!("{symbol} is not a symbol this load can call: {e}"))?;
    let call: unsafe extern "sysv64" fn(*mut u8, *const u8, *mut u8) -> i32 =
        unsafe { std::mem::transmute(address) };
    // The same three zeroed scratch buffers the interpreter is given, zeroed once and reused.
    let mut context = vec![0u8; 4096];
    let input = vec![0u8; 4096];
    let mut output = vec![0u8; 4096];
    let mut totals: Vec<u128> = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        let before = Instant::now();
        for _ in 0..batch {
            let _ = unsafe { call(context.as_mut_ptr(), input.as_ptr(), output.as_mut_ptr()) };
        }
        totals.push(before.elapsed().as_nanos());
    }
    let mut sorted = totals.clone();
    sorted.sort_unstable();
    let per_call = sorted[sorted.len() / 2] as f64 / batch as f64;
    Ok((totals, per_call))
}
