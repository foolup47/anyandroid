//! The runtime half of the gate: map the guest, give a thread a thread pointer of its own, and read the guest's
//! own values back through the guest's own code.
//!
//! Every measurement that enters the guest runs in a child process of this binary. That is not tidiness: the
//! first Windows run of this gate died with an access violation at the guest's `JNI_OnLoad` and took the rest of
//! the run's lines with it, so a fault was indistinguishable from a row that never got that far. A child that
//! dies is now a printed status and the last line it printed, and the other measurements still report.
//!
//! What is measured, per thread and per access model, is the value the loader planted coming back through the
//! guest's read. Not a process that stayed up, and not a canary check that stayed quiet: the control cases print
//! what `%fs:0x28` holds with the base at 0, at our block, and at the TEB, so the runs are separated by printed
//! values.
//!
//! Everything handed to the guest is `sysv64`, because the guest is a Linux object and calls with the Linux ABI.
//! Everything the platform hands us is `system`. Getting that backwards is not a compile error.

/// Print one line and flush it before the next instruction runs.
///
/// The old code used `println!`, and Rust's `Stdout` is a `LineWriter` unconditionally, so every completed line
/// had already reached the pipe before the call returned: `last line` in the parent's per-child report was
/// already the last complete line the child reached, and that is what entry 122's narrowing rests on. What this
/// macro adds is the guarantee rather than the effect: it flushes explicitly instead of inheriting the behaviour
/// from a choice the standard library could make differently, and it flushes the partial line a fault can still
/// swallow, which `println!` cannot do because it returns only once a line is complete (docs/DECISIONS.md
/// entries 122 and 123).
macro_rules! say {
    ($($argument:tt)*) => {{
        use std::io::Write as _;
        let mut out = std::io::stdout();
        let _ = writeln!(out, $($argument)*);
        let _ = out.flush();
    }};
}


use crate::elf::{Object, Relocation, PF_W, PF_X};
use crate::tls::Layout;
use std::cell::Cell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};

const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;
const PAGE_READONLY: u32 = 0x02;
const PAGE_READWRITE: u32 = 0x04;
const PAGE_EXECUTE_READ: u32 = 0x20;
/// `PF_RDWRFSGSBASE_AVAILABLE` from processthreadsapi.h.
const PF_RDWRFSGSBASE_AVAILABLE: u32 = 22;
const JNI_VERSION_1_6: i32 = 0x0001_0006;
/// A distinctive canary, not the platform's: the control cases read the platform's own words at `%fs:0x28`, and
/// the two have to be tellable apart by eye in the log.
const CANARY: u64 = 0x0000_c0de_1ce0_ff00;
const PLANTED_INITIAL_EXEC: i32 = 0x11;
const PLANTED_GLOBAL_DYNAMIC: i32 = 0x22;
const CANARY_AT: usize = 0x28;
const THREADS: usize = 3;
const MEASUREMENTS: [&str; 6] = ["platform-base", "main", "thread1", "thread2", "thread3", "teb"];

#[link(name = "kernel32")]
extern "system" {
    fn VirtualAlloc(address: *mut c_void, size: usize, kind: u32, protect: u32) -> *mut c_void;
    fn VirtualProtect(address: *mut c_void, size: usize, protect: u32, previous: *mut u32) -> i32;
    fn IsProcessorFeaturePresent(feature: u32) -> i32;
    fn GetStdHandle(which: u32) -> *mut c_void;
    fn WriteFile(file: *mut c_void, bytes: *const u8, count: u32, written: *mut u32, overlapped: *mut c_void) -> i32;
    fn AddVectoredExceptionHandler(first: u32, handler: unsafe extern "system" fn(*mut ExceptionPointers) -> i32) -> *mut c_void;
}

/// `STD_OUTPUT_HANDLE`, which is -11 as the unsigned argument `GetStdHandle` takes.
const STD_OUTPUT_HANDLE: u32 = 0xffff_fff5;
const EXCEPTION_CONTINUE_SEARCH: i32 = 0;

/// `EXCEPTION_RECORD` on x64. `repr(C)` supplies the padding after `number_parameters`.
#[repr(C)]
pub struct ExceptionRecord {
    code: u32,
    flags: u32,
    record: *mut ExceptionRecord,
    address: *mut c_void,
    number_parameters: u32,
    information: [usize; 15],
}

/// `EXCEPTION_POINTERS`: the record, and a context this handler does not read.
#[repr(C)]
pub struct ExceptionPointers {
    record: *mut ExceptionRecord,
    context: *mut c_void,
}

/// The vectored handler: on an access violation it prints one line, with the faulting instruction, the kind of
/// access, the address it touched and the `%fs` base as the handler sees it, and then lets the fault go on to
/// end the process exactly as it did before. It writes through `WriteFile` from a stack buffer and not through
/// `say!`, because the thread may have faulted while holding the standard library's stdout lock. It reads the
/// base from inside the handler, which is when the kernel has already delivered the exception: that is the base
/// in force then, not proof of the base at the instant of the fault.
unsafe extern "system" fn on_fault(pointers: *mut ExceptionPointers) -> i32 {
    if pointers.is_null() || (*pointers).record.is_null() {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let record = &*(*pointers).record;
    if record.code != crate::fault::ACCESS_VIOLATION {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let mut buffer = crate::fault::Buffer::new();
    crate::fault::fault_line(
        &mut buffer,
        record.code,
        record.address as usize,
        record.number_parameters,
        &record.information,
        read_fs_base(),
    );
    let bytes = buffer.as_bytes();
    let mut written = 0u32;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), bytes.as_ptr(), bytes.len() as u32, &mut written, std::ptr::null_mut());
    EXCEPTION_CONTINUE_SEARCH
}

/// Install the handler first in the chain, in a child, before it touches `%fs`.
fn install_fault_handler() {
    let handle = unsafe { AddVectoredExceptionHandler(1, on_fault) };
    if handle.is_null() {
        say!("{}handler could not be installed in this child, so a fault here prints no line of its own", crate::fault::PREFIX);
    } else {
        say!("{}handler installed in this child, first in the chain, for access violations only", crate::fault::PREFIX);
    }
}

thread_local! {
    /// The block this thread's `%fs` base points into, or 0 where it points somewhere the loader did not choose.
    static BLOCK: Cell<usize> = const { Cell::new(0) };
}

/// The page `__tls_get_addr` returns when the calling thread has no block: a readable zero page, so a control
/// case reads a value instead of faulting.
static ZERO_PAGE: AtomicUsize = AtomicUsize::new(0);
/// The JNIEnv table, for the one callback that has to fill one in.
static ENV_TABLE: AtomicUsize = AtomicUsize::new(0);

/// The `tls_index` the guest passes to `__tls_get_addr`: the two words the DTPMOD64 and DTPOFF64 relocations
/// wrote into its GOT.
#[repr(C)]
pub struct TlsIndex {
    module: usize,
    offset: usize,
}

/// The loader's `__tls_get_addr`. It answers one module, and it resolves it from the block base this thread
/// keeps, not from a DTV array in memory: see the dtv line the parent prints.
#[no_mangle]
pub unsafe extern "sysv64" fn __tls_get_addr(index: *const TlsIndex) -> *mut u8 {
    let index = &*index;
    if index.module != crate::elf::MODULE {
        say!(
            "fs-gate: __tls_get_addr: module {} was asked for and this loader registered module {}",
            index.module,
            crate::elf::MODULE
        );
        std::process::exit(1);
    }
    let block = BLOCK.with(|block| block.get());
    if block == 0 {
        return ZERO_PAGE.load(Ordering::Relaxed) as *mut u8;
    }
    (block as *mut u8).add(index.offset)
}

/// The loader's `__stack_chk_fail`: reached only when the guest's canary check disagreed with itself, which is
/// a harness failure and not a measurement.
#[no_mangle]
pub unsafe extern "sysv64" fn __stack_chk_fail() -> ! {
    say!("fs-gate: __stack_chk_fail was called: the guest's canary check failed");
    std::process::exit(1)
}

extern "sysv64" fn get_env(_vm: *mut c_void, env: *mut *mut c_void, _version: i32) -> i32 {
    unsafe { *env = ENV_TABLE.load(Ordering::Relaxed) as *mut c_void };
    0
}

extern "sysv64" fn get_version(_env: *mut c_void) -> i32 {
    JNI_VERSION_1_6
}

extern "sysv64" fn destroy(_vm: *mut c_void) -> i32 {
    0
}

extern "sysv64" fn attach(_vm: *mut c_void, _env: *mut *mut c_void, _arguments: *mut c_void) -> i32 {
    -1
}

extern "sysv64" fn detach(_vm: *mut c_void) -> i32 {
    0
}

unsafe fn read_fs_base() -> u64 {
    let base: u64;
    core::arch::asm!("rdfsbase {}", out(reg) base, options(nostack, nomem));
    base
}

unsafe fn write_fs_base(base: u64) {
    core::arch::asm!("wrfsbase {}", in(reg) base, options(nostack, nomem));
}

/// The word at `%fs:0x28`, which is the slot the guest's canary check reads. Past the thread pointer, not inside
/// the block: the block ends at the thread pointer, and the canary is 0x28 bytes beyond it.
unsafe fn read_fs_canary() -> u64 {
    let value: u64;
    core::arch::asm!("mov {}, qword ptr fs:[0x28]", out(reg) value, options(nostack, nomem));
    value
}

/// The TEB's own address, from `%gs:0x30` (`NT_TIB.Self`). On x64 Windows the TEB is reached through `%gs`;
/// `%fs` is zero until something sets it.
unsafe fn read_teb_word() -> u64 {
    let value: u64;
    core::arch::asm!("mov {}, qword ptr gs:[0x28]", out(reg) value, options(nostack, nomem));
    value
}

unsafe fn read_teb() -> u64 {
    let value: u64;
    core::arch::asm!("mov {}, qword ptr gs:[0x30]", out(reg) value, options(nostack, nomem));
    value
}

fn result(name: &str, ok: bool) {
    say!("fs-gate: result: {} {}", name, if ok { "ok" } else { "WRONG" });
}

fn fail(message: &str) -> ! {
    say!("fs-gate: {}", message);
    std::process::exit(1)
}

/// The guest, mapped and relocated: everything a measurement needs.
struct Image {
    object: Object,
    region: usize,
    layout: Layout,
    tls_vaddr: u64,
    tls_filesz: u64,
    initial_exec_offset: u64,
    global_dynamic_offset: u64,
    read_initial_exec: usize,
    read_global_dynamic: usize,
    canary_function: usize,
    jni_on_load: usize,
}

impl Image {
    fn map(object: Object) -> Image {
        let layout = object
            .tls_layout()
            .unwrap_or_else(|| fail("the guest carries no PT_TLS, so there is no block to place"));
        let tls_segment = object.tls_segment().unwrap_or_else(|| fail("no PT_TLS"));
        let entry = |name: &str| -> u64 {
            object
                .symbol(name)
                .unwrap_or_else(|| fail(&format!("{} is not in the guest's dynamic symbol table", name)))
                .value
        };
        let span = object
            .segments
            .iter()
            .filter(|segment| segment.kind == crate::elf::PT_LOAD)
            .map(|segment| segment.vaddr + segment.memsz)
            .max()
            .unwrap_or(0);
        let span = (((span + 0xffff) & !0xffff) as usize).max(0x10000);
        let region = unsafe { VirtualAlloc(std::ptr::null_mut(), span, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as usize;
        if region == 0 {
            fail("VirtualAlloc for the object's image returned 0");
        }
        for segment in object.segments.iter().filter(|segment| segment.kind == crate::elf::PT_LOAD) {
            let from = segment.offset as usize;
            let to = (segment.offset + segment.filesz) as usize;
            unsafe {
                std::ptr::copy_nonoverlapping(
                    object.bytes[from..to].as_ptr(),
                    (region + segment.vaddr as usize) as *mut u8,
                    to - from,
                );
            }
        }
        let zero = unsafe { VirtualAlloc(std::ptr::null_mut(), 0x1000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as usize;
        if zero == 0 {
            fail("VirtualAlloc for the zero page returned 0");
        }
        ZERO_PAGE.store(zero, Ordering::Relaxed);
        for relocation in &object.relocations {
            let at = (region + relocation.at() as usize) as *mut u64;
            let value = match relocation {
                Relocation::Relative { addend, .. } => region as u64 + addend,
                Relocation::Absolute { name, addend, .. } => {
                    (symbol_address(&object, region, name) as i64 + addend) as u64
                }
                Relocation::Symbol { name, .. } => symbol_address(&object, region, name) as u64,
                Relocation::ModuleId { .. } => crate::elf::MODULE as u64,
                Relocation::ModuleOffset { name, addend, .. } => {
                    (symbol_value(&object, name) as i64 + addend) as u64
                }
                Relocation::ThreadPointerOffset { name, addend, .. } => {
                    (layout.tpoff(symbol_value(&object, name)) + addend) as u64
                }
            };
            unsafe { *at = value };
        }
        for segment in object.segments.iter().filter(|segment| segment.kind == crate::elf::PT_LOAD) {
            let protect = if segment.flags & PF_W != 0 {
                PAGE_READWRITE
            } else if segment.flags & PF_X != 0 {
                PAGE_EXECUTE_READ
            } else {
                PAGE_READONLY
            };
            let mut previous = 0u32;
            unsafe {
                VirtualProtect(
                    (region + segment.vaddr as usize) as *mut c_void,
                    segment.memsz as usize,
                    protect,
                    &mut previous,
                )
            };
        }
        Image {
            initial_exec_offset: entry("gate_initial_exec"),
            global_dynamic_offset: entry("gate_global_dynamic"),
            read_initial_exec: region + entry("gate_read_initial_exec") as usize,
            read_global_dynamic: region + entry("gate_read_global_dynamic") as usize,
            canary_function: region + entry("gate_canary") as usize,
            jni_on_load: region + entry("JNI_OnLoad") as usize,
            tls_vaddr: tls_segment.vaddr,
            tls_filesz: tls_segment.filesz,
            layout,
            region,
            object,
        }
    }

    /// A block for the calling thread: the image at the block's end, the thread pointer at the end of that, and
    /// the canary slot past the thread pointer where the guest looks for it.
    unsafe fn block(&self) -> (usize, usize) {
        let size = self.layout.block_size() as usize + crate::gate_tail();
        let block = VirtualAlloc(std::ptr::null_mut(), size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) as usize;
        if block == 0 {
            fail("VirtualAlloc for a TLS block returned 0");
        }
        let from = (self.region + self.tls_vaddr as usize) as *const u8;
        let to = self.layout.address_of(block as u64, 0) as usize as *mut u8;
        std::ptr::copy_nonoverlapping(from, to, self.tls_filesz as usize);
        let thread_pointer = block + self.layout.block_size() as usize;
        std::ptr::write((thread_pointer + CANARY_AT) as *mut u64, CANARY);
        (block, thread_pointer)
    }
}

fn validate(object: &Object) {
    let imports = object.imports();
    let unanswerable: Vec<&str> = imports
        .iter()
        .map(String::as_str)
        .filter(|name| !crate::ANSWERED.contains(name))
        .collect();
    if !unanswerable.is_empty() {
        fail(&format!(
            "the guest imports {}, and this loader answers only {}",
            unanswerable.join(", "),
            crate::ANSWERED.join(" and ")
        ));
    }
}

pub fn run(path: &str, arguments: &[String]) -> ! {
    if let Some(at) = arguments.iter().position(|argument| argument == "--measure") {
        let name = arguments
            .get(at + 1)
            .map(String::as_str)
            .unwrap_or_else(|| fail("--measure needs a name"));
        measure(path, name);
    }
    parent(path, repeat_count(arguments), arguments.iter().any(|argument| argument == "--pass-if-any"))
}

/// How many times to run the whole gate, so a rate can be measured instead of guessed. One unless `--repeat`
/// says otherwise, and the count is printed whenever it is more than one, because a number a row does not print
/// is a number no entry may quote (docs/DECISIONS.md entries 122 and 123).
fn repeat_count(arguments: &[String]) -> u32 {
    match arguments.iter().position(|argument| argument == "--repeat") {
        Some(at) => arguments
            .get(at + 1)
            .and_then(|count| count.parse::<u32>().ok())
            .filter(|count| *count > 0)
            .unwrap_or_else(|| fail("--repeat needs a count of at least one")),
        None => 1,
    }
}

fn parent(path: &str, repeat: u32, any: bool) -> ! {
    let mut green = 0;
    let mut died = [0u32; MEASUREMENTS.len()];
    let mut faults: Vec<u64> = Vec::new();
    for run in 1..=repeat {
        if repeat > 1 {
            say!("fs-gate: run {} of {}", run, repeat);
        }
        if one_pass(path, &mut died, &mut faults) {
            green += 1;
        }
    }
    if repeat > 1 {
        say!("fs-gate: repeat: {} runs, {} green", repeat, green);
    }
    if repeat > 1 || any {
        for line in crate::fault::tally_lines(&MEASUREMENTS, repeat, &died, "platform-base", &faults) {
            say!("{}", line);
        }
        // Which rule decided the exit code, so a step that passed on one run of five cannot be read as five of five.
        say!(
            "fs-gate: repeat: rule {}, {} of {} runs green",
            if any { "at least one green run" } else { "every run green" },
            green,
            repeat
        );
    }
    let passed = if any { green >= 1 } else { green == repeat };
    std::process::exit(if passed { 0 } else { 1 })
}

/// One run of the whole gate: every measurement in its own child, then the readings and the controls.
fn one_pass(path: &str, died: &mut [u32; MEASUREMENTS.len()], faults: &mut Vec<u64>) -> bool {
    let object = crate::read_object(path);
    validate(&object);
    let platform = unsafe { read_fs_base() };
    let teb = unsafe { read_teb() };
    say!(
        "fs-gate: parent: the platform's own %fs base is 0x{:x}, and the TEB is at %gs:0x30 = 0x{:x}",
        platform, teb
    );
    say!(
        "fs-gate: parent: on x64 Windows the TEB is reached through %gs, so %fs is 0x0 until something sets it, and a canary read with %fs left alone is a read of address 0x28 rather than a comparison of a foreign value: the first measurement below is that read, in a child of its own"
    );
    let exe = std::env::current_exe().unwrap_or_else(|error| fail(&format!("current_exe: {}", error)));
    let mut results: Vec<(String, bool)> = Vec::new();
    let mut values: Vec<(String, u64)> = Vec::new();
    for (index, name) in MEASUREMENTS.into_iter().enumerate() {
        let output = std::process::Command::new(&exe).arg(path).arg("--measure").arg(name).output();
        match output {
            Ok(output) => {
                let text = String::from_utf8_lossy(&output.stdout);
                print!("{}", text);
                let _ = std::io::Write::flush(&mut std::io::stdout());
                if !output.stderr.is_empty() {
                    print!("{}", String::from_utf8_lossy(&output.stderr));
                    let _ = std::io::Write::flush(&mut std::io::stdout());
                }
                // A fault line is printed by the handler after the last line the child reached, so it is left out of
                // `last line`, which keeps its meaning.
                let last = text
                    .lines()
                    .filter(|line| !line.trim().is_empty() && !line.starts_with(crate::fault::PREFIX))
                    .last()
                    .unwrap_or("(no lines)");
                if !output.status.success() {
                    died[index] += 1;
                }
                if name != "platform-base" {
                    faults.extend(text.lines().filter_map(crate::fault::parse_fault));
                }
                say!(
                    "fs-gate: child {}: status {}, last line: {}",
                    name, output.status, last
                );
                for line in text.lines() {
                    if let Some(rest) = line.strip_prefix("fs-gate: value: ") {
                        let mut words = rest.split_whitespace();
                        if let (Some(what), Some(word)) = (words.next(), words.next()) {
                            if let Some(number) = word.strip_prefix("0x").and_then(|hex| u64::from_str_radix(hex, 16).ok()) {
                                values.push((what.to_string(), number));
                            }
                        }
                    }
                    if let Some(rest) = line.strip_prefix("fs-gate: result: ") {
                        match rest.rsplit_once(' ') {
                            Some((what, verdict)) => results.push((what.to_string(), verdict == "ok")),
                            None => results.push((rest.to_string(), false)),
                        }
                    }
                }
            }
            Err(error) => say!("fs-gate: child {}: could not be started: {}", name, error),
        }
    }
    let count = |prefix: &str| results.iter().filter(|(what, ok)| what.starts_with(prefix) && *ok).count();
    let initial_exec = count("initial-exec");
    let global_dynamic = count("general-dynamic");
    let canary = count("canary");
    let jni_returned = values
        .iter()
        .find(|(what, _)| what == "jni-returned")
        .map(|(_, value)| *value);
    let jni = jni_returned == Some(JNI_VERSION_1_6 as u64);
    say!(
        "fs-gate: initial-exec: {} of {} threads read back the value the loader planted",
        initial_exec, THREADS
    );
    say!(
        "fs-gate: general-dynamic: {} of {} threads read back the value the loader planted",
        global_dynamic, THREADS
    );
    say!(
        "fs-gate: canary: {} of {} threads read back the value the loader planted at %fs:0x28",
        canary, THREADS
    );
    say!(
        "fs-gate: dtv: there is no DTV array here. __tls_get_addr is this loader's own function and it resolves module {} from the block base the thread keeps, so a general-dynamic read fails here only through the DTPMOD64/DTPOFF64 values or the call, never through a DTV slot shaped differently from a guest's expectation: a bionic guest's DTV is the question entry 112 handed forward, and this harness cannot answer it",
        crate::elf::MODULE
    );
    // The controls are asserted, not merely printed: a control that printed nothing useful would leave the row
    // green and teach us that the difference between a base we set and one we did not is a line nobody compared.
    let value = |name: &str| values.iter().find(|(what, _)| what == name).map(|(_, value)| *value);
    let platform_value = value("platform-fs-0x28");
    let teb_fs_word = value("teb-fs-0x28");
    let teb_gs_word = value("teb-gs-0x28");
    let platform_ok = platform_value.map_or(true, |read| read != CANARY);
    let teb_ok = match (teb_fs_word, teb_gs_word) {
        (Some(fs), Some(gs)) => fs == gs && fs != CANARY,
        _ => false,
    };
    say!(
        "fs-gate: control: the platform's own base {}, the TEB case read 0x{:x} at %fs:0x28 against the TEB's own word 0x{:x} at %gs:0x28, this process's own %gs:0x28 is 0x{:x}, and the planted canary is 0x{:x}: the three cases are separated: {}",
        match platform_value {
            Some(read) => format!("read 0x{:x} at %fs:0x28, which is not the planted canary", read),
            None => "did not reach the %fs:0x28 read, which is what a base of 0 does".to_string(),
        },
        teb_fs_word.unwrap_or(0),
        teb_gs_word.unwrap_or(0),
        unsafe { read_teb_word() },
        CANARY,
        if platform_ok && teb_ok { "ok" } else { "WRONG" }
    );
    if !platform_ok {
        say!(
            "fs-gate: control: WRONG: the platform-base child reported 0x{:x} at %fs:0x28, the planted canary, so a base was set on a thread that should have had none",
            CANARY
        );
    }
    if !teb_ok {
        say!(
            "fs-gate: control: WRONG: the TEB case's %fs:0x28 and the TEB's own word at %gs:0x28 disagree, or one of them is missing or is the planted canary, so the base was not pointed where the child says it was"
        );
    }
    let pass = initial_exec == THREADS
        && global_dynamic == THREADS
        && canary == THREADS
        && platform_ok
        && teb_ok;
    say!(
        "fs-gate: gate: {} threads, {} initial-exec reads and {} general-dynamic reads, each returning the value the loader planted: {}",
        THREADS,
        initial_exec,
        global_dynamic,
        if pass { "ok" } else { "WRONG" }
    );
    // The JNI reading said in full on every path: what the call returned, what it was compared against, and
    // which of the three outcomes this run had (docs/DECISIONS.md entry 135). A row that fails without saying
    // what it read sends the next person to a reproduction instead of to the log.
    match jni_returned {
        Some(returned) if returned == JNI_VERSION_1_6 as u64 => say!(
            "fs-gate: gate: JNI_OnLoad returned 0x{:x}, which is JNI_VERSION_1_6 0x{:x}: the harness reached the guest's own start-up entry point and the guest reported the version it supports",
            returned,
            JNI_VERSION_1_6
        ),
        Some(returned) => say!(
            "fs-gate: gate: JNI_OnLoad returned 0x{:x} ({}), not JNI_VERSION_1_6 0x{:x}: {}. That is the guest's own answer to this harness, so the readings above are not a measurement of the guest",
            returned,
            returned as u32 as i32,
            JNI_VERSION_1_6,
            jni_step(returned as u32 as i32)
        ),
        None => say!(
            "fs-gate: gate: JNI_OnLoad reported no value at all: the child that calls it ended before the call returned, and its status and last line are above. The readings above are not a measurement of the guest"
        ),
    }
    pass && jni
}

/// The guest's own negative codes, read from `spike/fsgate/guest/tls_gate_guest.c`, where each one names the step
/// that failed. A wrong value is then a diagnosis rather than a number.
fn jni_step(code: i32) -> &'static str {
    match code {
        JNI_VERSION_1_6 => "the constant, so every step the guest checks passed",
        -1 => "the guest was handed a null JavaVM",
        -2 => "GetEnv through the JavaVM table failed or left the JNIEnv null",
        -3 => "GetVersion through the JNIEnv table did not report JNI_VERSION_1_6",
        -4 => "the initial-exec round trip did not read back 0x11",
        -5 => "the general-dynamic round trip did not read back 0x22",
        -6 => "the stack-protector canary round trip did not return 3",
        _ => "a value that is neither the constant nor one of the guest's own codes",
    }
}

/// One measurement, in its own process.
fn measure(path: &str, name: &str) -> ! {
    install_fault_handler();
    let image = Image::map(crate::read_object(path));
    match name {
        "platform-base" => {
            let base = unsafe { read_fs_base() };
            say!(
                "fs-gate: control: the platform's own %fs base is 0x{:x}; the next line reads %fs:0x28 with nothing set, which is address 0x{:x}",
                base,
                base + CANARY_AT as u64
            );
            let canary = unsafe { read_fs_canary() };
            say!("fs-gate: control: %fs:0x28 at the platform's own base = 0x{:x}", canary);
            say!("fs-gate: value: platform-fs-0x28 0x{:x}", canary);
            result("platform-base", true);
        }
        "main" => {
            let (block, thread_pointer) = unsafe { image.block() };
            let before = unsafe { read_fs_base() };
            unsafe { write_fs_base(thread_pointer as u64) };
            BLOCK.with(|cell| cell.set(block));
            say!(
                "fs-gate: main thread: fs base 0x{:x} -> 0x{:x}, block 0x{:x} of {} bytes, thread pointer at the block's end",
                before,
                unsafe { read_fs_base() },
                block,
                image.layout.block_size()
            );
            say!(
                "fs-gate: main thread: %fs:0x28 = 0x{:x} (the canary the loader planted at the thread pointer + 0x28)",
                unsafe { read_fs_canary() }
            );
            match image.object.init() {
                Some(at) => {
                    let initialiser: extern "sysv64" fn() = unsafe { std::mem::transmute(image.region + at as usize) };
                    initialiser();
                    say!("fs-gate: DT_INIT at 0x{:x} was run", at);
                }
                None => say!("fs-gate: DT_INIT: none in the guest, so there was nothing to run"),
            }
            match image.object.init_array() {
                Some((at, size)) => {
                    let count = size as usize / 8;
                    for index in 0..count {
                        let slot = unsafe { *((image.region + at as usize + index * 8) as *const u64) };
                        if slot == 0 {
                            continue;
                        }
                        let initialiser: extern "sysv64" fn() = unsafe { std::mem::transmute(image.region + slot as usize) };
                        initialiser();
                    }
                    say!("fs-gate: DT_INIT_ARRAY at 0x{:x}: {} entries run in order", at, count);
                }
                None => say!("fs-gate: DT_INIT_ARRAY: none in the guest, so there was nothing to run"),
            }
            let native: Vec<usize> = vec![0, 0, 0, 0, get_version as *const () as usize];
            let invoke: Vec<usize> = vec![
                0,
                0,
                0,
                destroy as *const () as usize,
                attach as *const () as usize,
                detach as *const () as usize,
                get_env as *const () as usize,
            ];
            ENV_TABLE.store(native.as_ptr() as usize, Ordering::Relaxed);
            // The guest declares `JavaVM` as a pointer to the table and calls `(*vm)->GetEnv`, so what it needs
            // is the address of a word that holds the table's address: one indirection more than the table
            // itself. `JNIEnv` it indexes directly (`env->GetVersion`), so that one is the table's address.
            let table = invoke.as_ptr() as usize;
            let vm: usize = table;
            let vm_slot = &vm as *const usize as *mut c_void;
            say!(
                "fs-gate: JNI_OnLoad: the JavaVM handed over is the address of a word holding the table's address at 0x{:x} (the guest dereferences it once, then indexes slot 6), the JNIEnv is the table's address 0x{:x} (indexed directly, slot 4)",
                vm, table
            );
            // The base in force before the call, printed before it: the guest's start-up entry point reads its
            // thread-locals, and a crash inside it leaves this as the last line, which says whether the base
            // was set rather than leaving that to be argued about (docs/DECISIONS.md entry 135).
            say!(
                "fs-gate: JNI_OnLoad: about to call it with %fs base 0x{:x} set on this thread, so a thread-local read inside it reads the block the loader allocated",
                unsafe { read_fs_base() }
            );
            let on_load: extern "sysv64" fn(*mut c_void, *mut c_void) -> i32 =
                unsafe { std::mem::transmute(image.jni_on_load) };
            let returned = on_load(vm_slot, std::ptr::null_mut());
            say!("fs-gate: value: jni-returned 0x{:x}", returned as u32 as u64);
            say!(
                "fs-gate: JNI_OnLoad: entered and returned {} (0x{:x}) against JNI_VERSION_1_6 = 0x{:x}: {}",
                returned,
                returned as u32 as u64,
                JNI_VERSION_1_6,
                jni_step(returned)
            );
            unsafe { write_fs_base(before) };
            BLOCK.with(|cell| cell.set(0));
            result("jni", returned == JNI_VERSION_1_6);
        }
        "thread1" | "thread2" | "thread3" => {
            let index: usize = name[6..].parse().unwrap_or_else(|_| fail("the thread's name is not a number"));
            let handle = std::thread::spawn(move || thread_measurement(index, &image));
            match handle.join() {
                Ok(()) => {}
                Err(_) => fail("the thread's measurement panicked"),
            }
        }
        "teb" => {
            let teb = unsafe { read_teb() };
            let teb_word = unsafe { read_teb_word() };
            say!(
                "fs-gate: control: the TEB's own word at %gs:0x28 = 0x{:x}, before anything is set",
                teb_word
            );
            say!("fs-gate: value: teb-gs-0x28 0x{:x}", teb_word);
            let before = unsafe { read_fs_base() };
            unsafe { write_fs_base(teb) };
            BLOCK.with(|cell| cell.set(0));
            let teb_fs_word = unsafe { read_fs_canary() };
            say!(
                "fs-gate: control: fs base 0x{:x} set deliberately to the TEB 0x{:x}, %fs:0x28 = 0x{:x} (the TEB's ArbitraryUserPointer)",
                before, teb, teb_fs_word
            );
            say!("fs-gate: value: teb-fs-0x28 0x{:x}", teb_fs_word);
            let read_initial_exec: extern "sysv64" fn() -> i32 =
                unsafe { std::mem::transmute(image.read_initial_exec) };
            let read_global_dynamic: extern "sysv64" fn() -> i32 =
                unsafe { std::mem::transmute(image.read_global_dynamic) };
            say!(
                "fs-gate: control: with the TEB as the thread pointer, the guest's initial-exec read returned 0x{:x}",
                read_initial_exec()
            );
            say!(
                "fs-gate: control: with no block on this thread, __tls_get_addr returned the loader's zero page and the guest's general-dynamic read returned 0x{:x}",
                read_global_dynamic()
            );
            unsafe { write_fs_base(before) };
            result("teb", true);
        }
        other => fail(&format!("{} is not a measurement this gate has", other)),
    }
    std::process::exit(0)
}

fn thread_measurement(index: usize, image: &Image) {
    let available = unsafe { IsProcessorFeaturePresent(PF_RDWRFSGSBASE_AVAILABLE) };
    if available == 0 {
        say!(
            "fs-gate: thread {}: WRFSBASE is not available on this runner (PF_RDWRFSGSBASE_AVAILABLE is 0), so nothing was set",
            index
        );
        result(&format!("initial-exec thread{}", index), false);
        result(&format!("general-dynamic thread{}", index), false);
        result(&format!("canary thread{}", index), false);
        return;
    }
    let (block, thread_pointer) = unsafe { image.block() };
    let before = unsafe { read_fs_base() };
    unsafe { write_fs_base(thread_pointer as u64) };
    let after = unsafe { read_fs_base() };
    BLOCK.with(|cell| cell.set(block));
    unsafe {
        std::ptr::write((block + image.initial_exec_offset as usize) as *mut i32, PLANTED_INITIAL_EXEC);
        std::ptr::write((block + image.global_dynamic_offset as usize) as *mut i32, PLANTED_GLOBAL_DYNAMIC);
    }
    let read_initial_exec: extern "sysv64" fn() -> i32 = unsafe { std::mem::transmute(image.read_initial_exec) };
    let read_global_dynamic: extern "sysv64" fn() -> i32 = unsafe { std::mem::transmute(image.read_global_dynamic) };
    let canary_function: extern "sysv64" fn() -> i32 = unsafe { std::mem::transmute(image.canary_function) };
    let initial_exec = read_initial_exec();
    let global_dynamic = read_global_dynamic();
    let canary = unsafe { read_fs_canary() };
    let canary_returned = canary_function();
    say!(
        "fs-gate: thread {}: WRFSBASE available, fs base 0x{:x} -> 0x{:x}, block 0x{:x} of {} bytes, thread pointer at the block's end",
        index,
        before,
        after,
        block,
        image.layout.block_size()
    );
    say!(
        "fs-gate: thread {}: initial-exec: planted 0x{:x} at block+{}, the guest's own %fs-relative read returned 0x{:x}",
        index, PLANTED_INITIAL_EXEC, image.initial_exec_offset, initial_exec
    );
    say!(
        "fs-gate: thread {}: general-dynamic: planted 0x{:x} at block+{}, the guest's read through __tls_get_addr returned 0x{:x}",
        index, PLANTED_GLOBAL_DYNAMIC, image.global_dynamic_offset, global_dynamic
    );
    say!(
        "fs-gate: thread {}: %fs:0x28 = 0x{:x} (the planted canary), the guest's canary check returned {}",
        index, canary, canary_returned
    );
    unsafe { write_fs_base(before) };
    BLOCK.with(|cell| cell.set(0));
    say!("fs-gate: thread {}: fs base restored to 0x{:x}", index, unsafe { read_fs_base() });
    result(
        &format!("initial-exec thread{}", index),
        initial_exec == PLANTED_INITIAL_EXEC && after == thread_pointer as u64,
    );
    result(
        &format!("general-dynamic thread{}", index),
        global_dynamic == PLANTED_GLOBAL_DYNAMIC,
    );
    result(&format!("canary thread{}", index), canary == CANARY && canary_returned == 3);
}

fn symbol_value(object: &Object, name: &str) -> u64 {
    object
        .symbol(name)
        .unwrap_or_else(|| fail(&format!("{} is not a defined symbol in the guest", name)))
        .value
}

fn symbol_address(object: &Object, region: usize, name: &str) -> usize {
    if let Some(symbol) = object.symbol(name) {
        return region + symbol.value as usize;
    }
    match name {
        "__tls_get_addr" => __tls_get_addr as *const () as usize,
        "__stack_chk_fail" => __stack_chk_fail as *const () as usize,
        other => fail(&format!("the guest imports {}, which this loader does not answer", other)),
    }
}
