//! The guard fixture row (docs/DECISIONS.md entries 155 and 158): five functions in one object, each with the
//! stack guard, each run in a child of this binary `REPEATS` times so that a fault in one is reported, the other
//! four still run, and a rate comes out of one CI run instead of a single sample.
//!
//! The question is what happens to the `%fs` base when a guest runs. Entry 153 measured that a 100 ms sleep in
//! the row's own code loses it and that writing it again immediately before a call brings it back. This row asks
//! the same question from inside the object: one function yields through a host call, one spins with no host call
//! at all, and three more are the controls that say what a fix must keep doing.
//!
//! Every function is compiled with the guard, so every one of them reads `%fs:0x28` at its entry and compares it
//! at its exit. That is what makes a fault placeable: the fixture records how far it has got in `guard_phase`,
//! 0 before its first statement, 1 at the top of the body, 2 just before the return, so a fault at phase 0 is the
//! prologue's read with the body never run, phase 1 is a fault inside the body, and phase 2 is the epilogue's
//! read with the body finished. The handler prints that, together with the write the call was made under and the
//! faulting instruction's offset into the object, because a call that faults cannot print any of it itself.
//!
//! The row asserts: each function has one expected outcome class, and the step fails when a repeat lands outside
//! it. The classes recorded here are today's, so this row changes no verdict on the day it lands; what it changes
//! is that a change now fails the step instead of sitting in a log.

#[path = "common/fsguest.rs"]
mod fsguest;

use std::process::Command;

use anyandroid_native::{shim, Image, SysV0, SysV1, SysV2};

/// The marker a child is started with, so this binary can tell it is the child before it reads its arguments.
const MARKER: &str = "--guard-child";

/// How many children each function gets. One CI run then gives a rate, which is what a patch has to be judged
/// against, instead of a single sample that could be either side of a coin.
const REPEATS: usize = 5;

/// The five functions, in the order the row runs them, and what each one is for.
const FUNCTIONS: [(&str, &str); 5] = [
    (
        "guard_host_io",
        "host calls that do real work, then a local written after them",
    ),
    (
        "guard_spin",
        "a spin with no host call in it, long enough to cross several quanta",
    ),
    (
        "guard_null",
        "the control: a real null dereference at the address the guard is read from",
    ),
    ("guard_tls", "a real thread-local variable, not the guard"),
    (
        "guard_smash",
        "the control: writes past a local, so the guard must be detected",
    ),
];

/// How many times the host-call function opens, reads and closes the object file.
const HOST_IO_ROUNDS: u64 = 2000;
/// How many times the spin loop runs. Large enough that the call takes far longer than a scheduling quantum.
const SPIN_ITERATIONS: u64 = 1_000_000_000;
/// How far past a 16-byte local the smash function writes.
const SMASH_BYTES: u64 = 64;
/// The value passed to the TLS function. Its return is this value exclusive-ored with whatever the function read
/// before it stored, so the printed line says which memory the access found: the module's initial value where the
/// row writes `%fs`, something else where the register belongs to the host.
const TLS_VALUE: u64 = 0x7777_8888_9999_aaaa;

/// What a child did, as a class rather than a boolean, because the classes are the experiment: a base lost and a
/// base live at a fault are different findings, and a canary reported is a different one again.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    /// The call returned, so the base survived everything the function did.
    Returned,
    /// A fault whose handler read `%fs` as 0, so the base was gone.
    FaultedBaseLost,
    /// A fault whose handler read `%fs` as non-zero, so the base was there and something else faulted.
    FaultedBaseLive,
    /// The guard was detected: `__stack_chk_fail` was reached and the shim reported it.
    CanaryReported,
    /// The child died without printing a fault line, which is what a host with no handler gives.
    FaultedSilently,
    /// Anything the row does not have a name for, which is a finding in itself.
    Other,
}

impl Class {
    fn name(self) -> &'static str {
        match self {
            Class::Returned => "returned a value",
            Class::FaultedBaseLost => "faulted with the base lost",
            Class::FaultedBaseLive => "faulted with the base live",
            Class::CanaryReported => "canary reported",
            Class::FaultedSilently => "faulted with no fault line",
            Class::Other => "something this row has no name for",
        }
    }

    fn all() -> [Class; 6] {
        [
            Class::Returned,
            Class::FaultedBaseLost,
            Class::FaultedBaseLive,
            Class::CanaryReported,
            Class::FaultedSilently,
            Class::Other,
        ]
    }
}

/// What each function is expected to do on this host, as recorded when the row landed. A repeat that lands
/// outside its class fails the step: that is the whole point of the table.
#[cfg(windows)]
fn expected(name: &str) -> Class {
    match name {
        // The canary patch of entry 163 rewrites the guard read to stop touching `%fs`, so the two functions that
        // only ever faulted at that read now return. The controls stay where they were, which is what says the
        // patch did not paper over the null dereference or the TLS layout.
        "guard_host_io" | "guard_spin" => Class::Returned,
        "guard_null" | "guard_tls" => Class::FaultedBaseLive,
        "guard_smash" => Class::CanaryReported,
        _ => Class::Other,
    }
}

/// On a host whose C library owns `%fs` the row never writes the register, so the guard reads land on the host's
/// own canary and the calls return. Recorded so the row still asserts something when it is run here.
#[cfg(not(windows))]
fn expected(name: &str) -> Class {
    match name {
        "guard_host_io" | "guard_spin" | "guard_tls" => Class::Returned,
        "guard_null" => Class::FaultedSilently,
        "guard_smash" => Class::CanaryReported,
        _ => Class::Other,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(at) = args.iter().position(|a| a == MARKER) {
        let name = args
            .get(at + 1)
            .cloned()
            .expect("the child's function name");
        let object = args.get(at + 2).cloned().expect("the child's object");
        let repeat = args
            .get(at + 3)
            .and_then(|r| r.parse::<usize>().ok())
            .unwrap_or(0);
        child(&name, &object, repeat);
        return;
    }
    let object = match args.get(1) {
        Some(p) => p.clone(),
        None => {
            eprintln!("usage: guard <object.so>");
            std::process::exit(2);
        }
    };
    println!("guard fixture row (docs/DECISIONS.md entries 155 and 158)");
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    println!("object: {object}");
    println!("repeats: {REPEATS} per function, and the step fails when a repeat lands outside its expected class");

    let mut short = 0;
    for (name, what) in FUNCTIONS {
        println!("guard {name}: what it is: {what}");
        let want = expected(name);
        let mut class_counts = [0usize; 6];
        let mut phases = [0usize; 3];
        let mut unread_phase = 0usize;
        let mut in_class = 0usize;
        for repeat in 1..=REPEATS {
            let out = observe(name, &object, repeat);
            let (class, phase) = classify(&out);
            if class == want {
                in_class += 1;
            }
            let index = Class::all()
                .iter()
                .position(|c| *c == class)
                .expect("every class is in the list");
            class_counts[index] += 1;
            match phase {
                Some(p) if p < 3 => phases[p as usize] += 1,
                Some(_) => unread_phase += 1,
                None => {}
            }
            if repeat == 1 || class != want {
                // The first repeat always, so the row's shape is visible; and every repeat that landed outside its
                // expected class, because that repeat is the finding and its whole output is the evidence for it
                // (docs/DECISIONS.md entry 558).
                if repeat != 1 {
                    println!(
                        "  | repeat {repeat} landed in {} where {} was expected, so its whole output follows",
                        class.name(),
                        want.name()
                    );
                }
                for line in String::from_utf8_lossy(&out.stdout).lines() {
                    println!("  | {line}");
                }
                for line in String::from_utf8_lossy(&out.stderr).lines() {
                    println!("  ! {line}");
                }
            } else {
                // The fault line and the placement line, which is the evidence each repeat has to leave behind.
                for line in String::from_utf8_lossy(&out.stdout).lines() {
                    if line.contains("jni: fault:")
                        || line.contains("fsguest: the faulting instruction")
                    {
                        println!("  | {line}");
                    }
                }
                for line in String::from_utf8_lossy(&out.stderr).lines() {
                    println!("  ! {line}");
                }
            }
            println!(
                "  | repeat {repeat}: {} (phase {}), {}",
                class.name(),
                match phase {
                    Some(p) => p.to_string(),
                    None => "none".to_string(),
                },
                ending(&out.status)
            );
        }
        let tally: Vec<String> = Class::all()
            .iter()
            .zip(class_counts.iter())
            .filter(|(_, count)| **count > 0)
            .map(|(class, count)| format!("{} {count}", class.name()))
            .collect();
        println!(
            "guard {name}: repeats: {}; phases: prologue {}, body {}, epilogue {}{}",
            tally.join(", "),
            phases[0],
            phases[1],
            phases[2],
            if unread_phase > 0 {
                format!(", unread {unread_phase}")
            } else {
                String::new()
            }
        );
        println!(
            "guard {name}: {in_class} of {REPEATS} repeats landed in the expected class ({})",
            want.name()
        );
        if in_class != REPEATS {
            short += 1;
        }
    }
    if short == 0 {
        println!("guard: every function's repeats landed in its expected class");
    } else {
        println!(
            "guard: {short} of {} functions had a repeat outside its expected class, so this step fails",
            FUNCTIONS.len()
        );
        std::process::exit(1);
    }
}

/// Which class a child's output puts it in, and the fixture's phase where the child reported one.
fn classify(out: &std::process::Output) -> (Class, Option<u64>) {
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stderr.contains("__stack_chk_fail") {
        return (Class::CanaryReported, phase_from(&stdout));
    }
    if let Some(line) = stdout.lines().find(|l| l.contains("jni: fault:")) {
        let class = if line.contains("%fs base read inside the handler 0x0") {
            Class::FaultedBaseLost
        } else {
            Class::FaultedBaseLive
        };
        return (class, phase_from(&stdout));
    }
    if stdout.lines().any(|l| l.contains("returned 0x")) {
        return (Class::Returned, None);
    }
    if !out.status.success() {
        return (Class::FaultedSilently, None);
    }
    (Class::Other, None)
}

/// The fixture's phase as the handler printed it, where the child got far enough to print it.
fn phase_from(stdout: &str) -> Option<u64> {
    stdout
        .lines()
        .find(|l| l.contains("fsguest: the faulting instruction is"))
        .and_then(|l| l.split("phase is ").nth(1))
        .and_then(|rest| rest.split(':').next())
        .and_then(|n| n.trim().parse().ok())
}

/// How a child ended, in the form the entry quotes: the signal where the host has one, the exit code where it
/// has one.
fn ending(status: &std::process::ExitStatus) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        match (ExitStatusExt::signal(status), status.code()) {
            (Some(signal), None) => format!("child exit: signal {signal}, no exit code"),
            (None, Some(code)) => format!("child exit: exit code {code}, no signal"),
            (signal, code) => format!("child exit: signal {signal:?}, exit code {code:?}"),
        }
    }
    #[cfg(not(unix))]
    {
        match status.code() {
            Some(code) => format!("child exit: exit code {code}, no signal"),
            None => "child exit: no exit code, no signal".to_string(),
        }
    }
}

/// Run this binary again as the child for one function, and collect what it printed.
fn observe(name: &str, object: &str, repeat: usize) -> std::process::Output {
    let exe = std::env::current_exe().expect("this binary's own path");
    Command::new(exe)
        .arg(MARKER)
        .arg(name)
        .arg(object)
        .arg(repeat.to_string())
        .output()
        .expect("spawn the child")
}

/// The operating system's own thread id, because a fault on a thread whose register is zero is a question about
/// which thread, and Rust's `ThreadId` is a number this process made up.
#[cfg(windows)]
fn thread_id() -> String {
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
    }
    // SAFETY: no arguments, no memory, and the value is the calling thread's own id.
    unsafe { format!("{}", GetCurrentThreadId()) }
}

#[cfg(not(windows))]
fn thread_id() -> String {
    std::fs::read_to_string("/proc/thread-self/stat")
        .ok()
        .and_then(|s| {
            s.split_whitespace()
                .next()
                .map(|pid| format!("{pid} (tid from /proc/thread-self/stat)"))
        })
        .unwrap_or_else(|| "unreadable on this host".to_string())
}

/// The child: load the object, build the block, and call the one function it was started for.
fn child(name: &str, object: &str, repeat: usize) {
    let data = std::fs::read(object).expect("read the object");
    println!("object: {object}, {} bytes", data.len());
    println!(
        "this child: repeat {repeat} of {REPEATS}, function {name}, thread id {}",
        thread_id()
    );
    println!(
        "fault handler: {}",
        if fsguest::install_handler() {
            "installed in this child, first in the chain, for access violations only"
        } else {
            "not installed on this host, where the instrument is a Windows vectored exception handler"
        }
    );
    let host = shim::table();
    let image = match Image::load_with(object, data, &host) {
        Ok(image) => image,
        Err(e) => {
            println!("load refused: {e}");
            std::process::exit(3);
        }
    };
    println!(
        "load: {} bytes mapped at 0x{:x}, {} symbols resolved, started: {}",
        image.size,
        image.base,
        image.resolutions.len(),
        image.started
    );
    match image.tls {
        Some(t) => println!(
            "pt_tls: vaddr 0x{:x}, filesz {}, memsz {}, align {}; the loader's tls block 0x{:x}, thread pointer 0x{:x}",
            t.vaddr, t.filesz, t.memsz, t.align, image.tls_block, image.tls_tp
        ),
        None => println!("pt_tls: none, so the loader's tls path did not run for this object"),
    }
    if let Some(report) = &image.canary {
        println!("{}", report.line());
    }
    // Where the fixture's phase word lives, so the handler can say how far the function had got when it faulted.
    let phase_at = image.symbol("guard_phase").map(|(at, _)| at).unwrap_or(0);
    fsguest::set_placement(image.base, phase_at);
    println!(
        "the fixture's phase word: 0x{phase_at:x} (0 means the prologue's canary read, 1 the body, 2 the epilogue's)"
    );
    let block = fsguest::build_block().unwrap_or(0);
    if block == 0 {
        println!(
            "the guest's thread control block: none, so this row does not write %fs and the call runs on the register the host runtime set"
        );
    }
    // This line reports `build_block`'s own write, which happens before it, and not the write the call is made
    // under: that one is made inside `with_guest_fs` immediately before the call, and only the handler can report
    // it when the call faults (entry 158).
    #[cfg(windows)]
    println!(
        "%fs base after the thread control block was built and written, before this call's own write: 0x{:x}, this row's own code at 0x{:x}",
        fsguest::fs_base(),
        fsguest::module_base()
    );
    #[cfg(not(windows))]
    println!(
        "%fs base: not read on this host, where the register belongs to the host runtime and this row does not write it"
    );
    let at = match image.symbol(name) {
        Ok(s) => s.0,
        Err(e) => {
            println!("the object does not export {name}: {e}");
            std::process::exit(4);
        }
    };
    // Entry readings, printed by the child itself so a repeat that faults still leaves them behind: the thread the
    // call is about to be made on, and the base the register holds before `with_guest_fs` writes it. The handler
    // prints the base at the fault, so the pair brackets the call (docs/DECISIONS.md entries 158 and 558).
    #[cfg(windows)]
    println!(
        "repeat {repeat}: at entry, thread id {}, %fs base 0x{:x}, the guest's block 0x{block:x}",
        thread_id(),
        fsguest::fs_base()
    );
    #[cfg(not(windows))]
    println!(
        "repeat {repeat}: at entry, thread id {}, %fs base not read on this host, the guest's block 0x{block:x}",
        thread_id()
    );
    match name {
        "guard_host_io" => {
            let path = std::ffi::CString::new(object).expect("a path with no zero byte in it");
            let f: SysV2 = unsafe { std::mem::transmute::<usize, SysV2>(at) };
            let out = fsguest::with_guest_fs(block, "the guard_host_io call", || unsafe {
                f(path.as_ptr() as i64, HOST_IO_ROUNDS as i64)
            });
            println!("guard_host_io returned 0x{out:x}");
        }
        "guard_spin" => {
            let f: SysV1 = unsafe { std::mem::transmute::<usize, SysV1>(at) };
            let mut elapsed_ms = 0.0f64;
            let out = fsguest::with_guest_fs(block, "the guard_spin call", || {
                let started = std::time::Instant::now();
                let value = unsafe { f(SPIN_ITERATIONS as i64) };
                elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
                value
            });
            println!(
                "guard_spin returned 0x{out:x} after {elapsed_ms:.0} ms of spinning, {SPIN_ITERATIONS} iterations, no host call in the loop"
            );
        }
        "guard_null" => {
            let f: SysV0 = unsafe { std::mem::transmute::<usize, SysV0>(at) };
            let out = fsguest::with_guest_fs(block, "the guard_null call", || unsafe { f() });
            println!("guard_null returned 0x{out:x}");
        }
        "guard_tls" => {
            let f: SysV1 = unsafe { std::mem::transmute::<usize, SysV1>(at) };
            let out = fsguest::with_guest_fs(block, "the guard_tls call", || unsafe {
                f(TLS_VALUE as i64)
            });
            println!(
                "guard_tls: passed 0x{:x}, returned 0x{:x}, so the value the function read before its store was 0x{:x}",
                TLS_VALUE,
                out as u64,
                TLS_VALUE ^ out as u64
            );
        }
        "guard_smash" => {
            let f: SysV1 = unsafe { std::mem::transmute::<usize, SysV1>(at) };
            let out = fsguest::with_guest_fs(block, "the guard_smash call", || unsafe {
                f(SMASH_BYTES as i64)
            });
            println!("guard_smash returned 0x{out:x}, so the guard did not fire");
        }
        other => {
            println!("this row has no function called {other}");
            std::process::exit(5);
        }
    }
}
