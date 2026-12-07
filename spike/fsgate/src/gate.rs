//! The runtime half of the gate: map the guest, give a thread a thread pointer of its own, and read the guest's
//! own values back through the guest's own code.
//!
//! What is measured, per thread and per access model, is the value the loader planted coming back through the
//! guest's read. Not a process that stayed up, and not a canary check that stayed quiet: the control run at the
//! end leaves the `%fs` base at the TEB, where the canary check also stays quiet, and prints what it read, so
//! the two runs are separated by a printed value and not by the absence of a crash.
//!
//! Everything handed to the guest is `sysv64`, because the guest is a Linux object and calls with the Linux
//! ABI. Everything the platform hands us is `system`. Getting that backwards is not a compile error, so it is
//! stated here and in the entry.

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
/// A distinctive canary, not the platform's: the control run reads the TEB's own word at `%fs:0x28`, and the
/// two have to be tellable apart by eye in the log.
const CANARY: u64 = 0x0000_c0de_1ce0_ff00;
const PLANTED_INITIAL_EXEC: i32 = 0x11;
const PLANTED_GLOBAL_DYNAMIC: i32 = 0x22;
const CANARY_AT: usize = 0x28;
const THREADS: usize = 3;

#[link(name = "kernel32")]
extern "system" {
    fn VirtualAlloc(address: *mut c_void, size: usize, kind: u32, protect: u32) -> *mut c_void;
    fn VirtualProtect(address: *mut c_void, size: usize, protect: u32, previous: *mut u32) -> i32;
    fn IsProcessorFeaturePresent(feature: u32) -> i32;
}

thread_local! {
    /// The block this thread's `%fs` base points into, or 0 where it points at the TEB.
    static BLOCK: Cell<usize> = const { Cell::new(0) };
}

/// The page `__tls_get_addr` returns when the calling thread has no block: a readable zero page, so the control
/// run reads a value instead of faulting.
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
/// keeps, not from a DTV array in memory: see the dtv line the gate prints.
#[no_mangle]
pub unsafe extern "sysv64" fn __tls_get_addr(index: *const TlsIndex) -> *mut u8 {
    let index = &*index;
    if index.module != crate::elf::MODULE {
        println!(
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
    println!("fs-gate: __stack_chk_fail was called: the guest's canary check failed");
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

/// The word at `%fs:0x28`, which is the slot the guest's canary check reads. Past the thread pointer, not
/// inside the block: the block ends at the thread pointer, and the canary is 0x28 bytes beyond it.
unsafe fn read_fs_canary() -> u64 {
    let value: u64;
    core::arch::asm!("mov {}, qword ptr fs:[0x28]", out(reg) value, options(nostack, nomem));
    value
}

fn fail(message: &str) -> ! {
    println!("fs-gate: {}", message);
    std::process::exit(1)
}

/// Everything a thread needs, copied so the threads can be moved into.
#[derive(Clone, Copy)]
struct Plan {
    layout: Layout,
    region: usize,
    tls_vaddr: u64,
    tls_filesz: u64,
    initial_exec_offset: u64,
    global_dynamic_offset: u64,
    read_initial_exec: usize,
    read_global_dynamic: usize,
    canary_function: usize,
}

struct Measured {
    log: String,
    initial_exec_ok: bool,
    global_dynamic_ok: bool,
    canary_ok: bool,
}

impl Measured {
    fn broken(log: String) -> Measured {
        Measured { log, initial_exec_ok: false, global_dynamic_ok: false, canary_ok: false }
    }
}

/// One thread's turn: a block of its own, the `%fs` base set to the block's end, the two variables planted in
/// it, and the guest's own reads printed per model.
fn one_thread(index: usize, plan: Plan) -> Measured {
    let mut log = String::new();
    let available = unsafe { IsProcessorFeaturePresent(PF_RDWRFSGSBASE_AVAILABLE) };
    if available == 0 {
        log.push_str(&format!(
            "fs-gate: thread {}: WRFSBASE is not available on this runner (PF_RDWRFSGSBASE_AVAILABLE is 0), so nothing was set\n",
            index
        ));
        return Measured::broken(log);
    }
    let (block, thread_pointer) = unsafe { block_for(plan) };
    let before = unsafe { read_fs_base() };
    unsafe { write_fs_base(thread_pointer as u64) };
    let after = unsafe { read_fs_base() };
    BLOCK.with(|cell| cell.set(block));
    unsafe {
        std::ptr::write((block + plan.initial_exec_offset as usize) as *mut i32, PLANTED_INITIAL_EXEC);
        std::ptr::write((block + plan.global_dynamic_offset as usize) as *mut i32, PLANTED_GLOBAL_DYNAMIC);
    }
    let read_initial_exec: extern "sysv64" fn() -> i32 = unsafe { std::mem::transmute(plan.read_initial_exec) };
    let read_global_dynamic: extern "sysv64" fn() -> i32 = unsafe { std::mem::transmute(plan.read_global_dynamic) };
    let canary_function: extern "sysv64" fn() -> i32 = unsafe { std::mem::transmute(plan.canary_function) };
    let initial_exec = read_initial_exec();
    let global_dynamic = read_global_dynamic();
    let canary = unsafe { read_fs_canary() };
    let canary_returned = canary_function();
    log.push_str(&format!(
        "fs-gate: thread {}: WRFSBASE available, fs base 0x{:x} -> 0x{:x}, block 0x{:x} of {} bytes, thread pointer at the block's end\n",
        index,
        before,
        after,
        block,
        plan.layout.block_size()
    ));
    log.push_str(&format!(
        "fs-gate: thread {}: initial-exec: planted 0x{:x} at block+{}, the guest's own %fs-relative read returned 0x{:x}\n",
        index, PLANTED_INITIAL_EXEC, plan.initial_exec_offset, initial_exec
    ));
    log.push_str(&format!(
        "fs-gate: thread {}: general-dynamic: planted 0x{:x} at block+{}, the guest's read through __tls_get_addr returned 0x{:x}\n",
        index, PLANTED_GLOBAL_DYNAMIC, plan.global_dynamic_offset, global_dynamic
    ));
    log.push_str(&format!(
        "fs-gate: thread {}: %fs:0x28 = 0x{:x} (the planted canary), the guest's canary check returned {}\n",
        index, canary, canary_returned
    ));
    unsafe { write_fs_base(before) };
    BLOCK.with(|cell| cell.set(0));
    log.push_str(&format!(
        "fs-gate: thread {}: fs base restored to 0x{:x}\n",
        index,
        unsafe { read_fs_base() }
    ));
    Measured {
        log,
        initial_exec_ok: initial_exec == PLANTED_INITIAL_EXEC && after == thread_pointer as u64,
        global_dynamic_ok: global_dynamic == PLANTED_GLOBAL_DYNAMIC,
        canary_ok: canary == CANARY && canary_returned == 3,
    }
}

/// A thread's block: the image at the block's end, the thread pointer at the end of that, and the canary slot
/// past the thread pointer where the guest looks for it.
unsafe fn block_for(plan: Plan) -> (usize, usize) {
    let size = plan.layout.block_size() as usize + crate::gate_tail();
    let block = VirtualAlloc(std::ptr::null_mut(), size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) as usize;
    if block == 0 {
        fail("VirtualAlloc for a TLS block returned 0");
    }
    let from = (plan.region + plan.tls_vaddr as usize) as *const u8;
    let to = plan.layout.address_of(block as u64, 0) as usize as *mut u8;
    std::ptr::copy_nonoverlapping(from, to, plan.tls_filesz as usize);
    let thread_pointer = block + plan.layout.block_size() as usize;
    std::ptr::write((thread_pointer + CANARY_AT) as *mut u64, CANARY);
    (block, thread_pointer)
}

pub fn run(path: &str) -> ! {
    let object = crate::read_object(path);
    let layout = object
        .tls_layout()
        .unwrap_or_else(|| fail("the guest carries no PT_TLS, so there is no block to place"));
    let tls_segment = object.tls_segment().unwrap_or_else(|| fail("no PT_TLS"));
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
    let entry = |name: &str| -> u64 {
        object
            .symbol(name)
            .unwrap_or_else(|| fail(&format!("{} is not in the guest's dynamic symbol table", name)))
            .value
    };
    let jni_on_load = entry("JNI_OnLoad");
    let initial_exec_offset = entry("gate_initial_exec");
    let global_dynamic_offset = entry("gate_global_dynamic");

    // The image, mapped at its own virtual addresses: this loader chooses the base, so every address it writes
    // is base plus the file's own number.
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

    println!(
        "fs-gate: guest: {} mapped at 0x{:x}, {} bytes of image, PT_TLS memsz {} align {}, block {} bytes",
        path,
        region,
        span,
        layout.memsz,
        layout.align,
        layout.block_size()
    );
    println!(
        "fs-gate: guest: {} relocations applied, {} imports answered ({}), and no other kind of either",
        object.relocations.len(),
        imports.len(),
        imports.join(", ")
    );

    // The two JNI tables, at the slots the guest declares: JNIInvokeInterface has three reserved slots then
    // DestroyJavaVM, AttachCurrentThread, DetachCurrentThread and GetEnv at index 6; JNINativeInterface has
    // four reserved slots then GetVersion at index 4.
    let native: Vec<usize> = vec![0, 0, 0, 0, get_version as *const () as usize];
    let invoke: Vec<usize> = vec![0, 0, 0, destroy as *const () as usize, attach as *const () as usize, detach as *const () as usize, get_env as *const () as usize];
    ENV_TABLE.store(native.as_ptr() as usize, Ordering::Relaxed);
    let vm = invoke.as_ptr() as *mut c_void;

    let plan = Plan {
        layout,
        region,
        tls_vaddr: tls_segment.vaddr,
        tls_filesz: tls_segment.filesz,
        initial_exec_offset,
        global_dynamic_offset,
        read_initial_exec: region + entry("gate_read_initial_exec") as usize,
        read_global_dynamic: region + entry("gate_read_global_dynamic") as usize,
        canary_function: region + entry("gate_canary") as usize,
    };

    // The calling thread gets a block too: JNI_OnLoad touches both models and the canary before it returns.
    let (block, thread_pointer) = unsafe { block_for(plan) };
    let teb = unsafe { read_fs_base() };
    unsafe { write_fs_base(thread_pointer as u64) };
    BLOCK.with(|cell| cell.set(block));
    println!(
        "fs-gate: main thread: fs base 0x{:x} (the TEB) -> 0x{:x}, block 0x{:x}, thread pointer at the block's end",
        teb,
        unsafe { read_fs_base() },
        block
    );
    println!(
        "fs-gate: main thread: %fs:0x28 = 0x{:x} (the canary the loader planted at the block's thread pointer + 0x28)",
        unsafe { read_fs_canary() }
    );

    match object.init() {
        Some(at) => {
            let initialiser: extern "sysv64" fn() = unsafe { std::mem::transmute(region + at as usize) };
            initialiser();
            println!("fs-gate: DT_INIT at 0x{:x} was run", at);
        }
        None => println!("fs-gate: DT_INIT: none in the guest, so there was nothing to run"),
    }
    match object.init_array() {
        Some((at, size)) => {
            let count = size as usize / 8;
            for index in 0..count {
                let slot = unsafe { *((region + at as usize + index * 8) as *const u64) };
                if slot == 0 {
                    continue;
                }
                let initialiser: extern "sysv64" fn() = unsafe { std::mem::transmute(region + slot as usize) };
                initialiser();
            }
            println!("fs-gate: DT_INIT_ARRAY at 0x{:x}: {} entries run in order", at, count);
        }
        None => println!("fs-gate: DT_INIT_ARRAY: none in the guest, so there was nothing to run"),
    }

    let on_load: extern "sysv64" fn(*mut c_void, *mut c_void) -> i32 =
        unsafe { std::mem::transmute(region + jni_on_load as usize) };
    let returned = on_load(vm, std::ptr::null_mut());
    println!(
        "fs-gate: JNI_OnLoad: entered with a JavaVM and a JNIEnv the loader built at the ABI's slots, returned 0x{:x} ({})",
        returned,
        if returned == JNI_VERSION_1_6 {
            "JNI_VERSION_1_6"
        } else {
            "NOT JNI_VERSION_1_6, and the guest's negative codes name the step that failed"
        }
    );
    unsafe { write_fs_base(teb) };
    BLOCK.with(|cell| cell.set(0));

    let mut initial_exec_ok = 0;
    let mut global_dynamic_ok = 0;
    let mut canary_ok = 0;
    for index in 1..=THREADS {
        let measured = one_thread(index, plan);
        print!("{}", measured.log);
        if measured.initial_exec_ok {
            initial_exec_ok += 1;
        }
        if measured.global_dynamic_ok {
            global_dynamic_ok += 1;
        }
        if measured.canary_ok {
            canary_ok += 1;
        }
    }
    println!(
        "fs-gate: initial-exec: {} of {} threads read back the value the loader planted",
        initial_exec_ok, THREADS
    );
    println!(
        "fs-gate: general-dynamic: {} of {} threads read back the value the loader planted",
        global_dynamic_ok, THREADS
    );

    // The control: the same calls with the %fs base left where the platform put it, so a pass cannot be a
    // process that merely stayed up.
    let control_teb = unsafe { read_fs_base() };
    let control_canary = unsafe { read_fs_canary() };
    let read_initial_exec: extern "sysv64" fn() -> i32 = unsafe { std::mem::transmute(plan.read_initial_exec) };
    let read_global_dynamic: extern "sysv64" fn() -> i32 = unsafe { std::mem::transmute(plan.read_global_dynamic) };
    let control_initial_exec = read_initial_exec();
    let control_global_dynamic = read_global_dynamic();
    println!(
        "fs-gate: control: fs base 0x{:x} (the TEB, not a block), %fs:0x28 = 0x{:x}",
        control_teb, control_canary
    );
    println!(
        "fs-gate: control: initial-exec with the TEB as the thread pointer: the guest's read returned 0x{:x}",
        control_initial_exec
    );
    println!(
        "fs-gate: control: general-dynamic with no block on this thread: __tls_get_addr returned the loader's zero page and the guest's read returned 0x{:x}",
        control_global_dynamic
    );

    println!(
        "fs-gate: dtv: there is no DTV array here. __tls_get_addr is this loader's own function and it resolves module {} from the block base the thread keeps, so a general-dynamic read fails here only through the DTPMOD64/DTPOFF64 values or the call, never through a DTV slot shaped differently from a guest's expectation: a bionic guest's DTV is the question entry 112 handed forward, and this harness cannot answer it",
        crate::elf::MODULE
    );

    let harness = returned == JNI_VERSION_1_6;
    let pass = initial_exec_ok == THREADS && global_dynamic_ok == THREADS && canary_ok == THREADS;
    println!(
        "fs-gate: gate: {} threads, {} initial-exec reads and {} general-dynamic reads, each returning the value the loader planted: {}",
        THREADS,
        initial_exec_ok,
        global_dynamic_ok,
        if pass { "ok" } else { "WRONG" }
    );
    if !harness {
        println!("fs-gate: gate: JNI_OnLoad did not return JNI_VERSION_1_6, so the harness is broken and nothing above is a measurement");
    }
    std::process::exit(if pass && harness { 0 } else { 1 })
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
