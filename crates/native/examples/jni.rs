//! One value out of a released app's own x86_64 object.
//!
//! A5 asks for one real released APK whose native code produces a value Java cannot fake. Running the app's
//! Activity was the first instrument and it is not this: that path needs 734 platform classes the tree does not
//! have (entry 144), so it stops in the Activity's constructor and never reaches the object's own code. This row
//! asks the object directly. It loads `libmain.so` from the pinned APK, hands it a JNI environment this tree
//! owns, and calls `GetVersionString`, whose result the Java side cannot produce on its own. `GetGitRevision` is called too,
//! and its value and counts are printed as evidence, not asserted: the hash it returns is also in `classes.dex`.
//!
//! The value is not compared against a string in this source. A constant here would let the row pass because our
//! source agrees with our source. Instead the row checks the returned string against the files in the same run:
//! it must be non-empty, it must occur inside the object, and it must occur zero times in `classes.dex` and zero
//! times in `classes2.dex`. That is what makes a green row evidence that the object's own code ran.
//!
//! The object does not load under the shipping table: some of its imports are names nothing provides, and the
//! loader refuses the load at the first of them. So the row binds those names to traps, exactly as the chain
//! probe does (entry 133), and runs the calls in a child of this process. A trap prints the name it was bound to,
//! its first argument and the module offset of its caller, and ends the process: a trap never returns a value, because a row that returned one could make an
//! app look like it works.
//!
//! Every JNI function the object calls that this environment does not implement stops the child with a line
//! naming what the environment does implement. A red then reads as a JNI gap and not as a null call inside the
//! object.

use std::ffi::{CStr, CString};
use std::io::Write;
use std::os::raw::{c_char, c_void};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyandroid_native::{inspect, register_host_module, shim, Host, Image, SysV2, SysV3};

/// A call that has not returned in this long is a hang, and the child is killed.
const TIMEOUT: Duration = Duration::from_secs(60);

/// The entry points this row calls, by the name the object exports.
const GET_GIT_REVISION: &str = "Java_org_dolphinemu_dolphinemu_NativeLibrary_GetGitRevision";
const GET_VERSION_STRING: &str = "Java_org_dolphinemu_dolphinemu_NativeLibrary_GetVersionString";

/// The heap behind `jnienv::Objects` for the probe: strings the guest makes, kept so their handles stay distinct.
/// One static call the object made, recorded so the probe can print what was delivered and read the string argument
/// back through the environment's own entries (docs/DECISIONS.md entry 389).
#[derive(Clone, Debug)]
struct RecordedCall {
    name: String,
    signature: String,
    arguments: Vec<anyandroid_native::jnienv::Argument>,
}

struct ExampleHeap {
    strings: Vec<Vec<u16>>,
    classes: Vec<String>,
    /// The instances a constructor made, as the class, the constructor and its arguments.
    instances: Vec<(u32, u32, Vec<anyandroid_native::jnienv::Argument>)>,
    /// The instance fields this heap resolved, as the class handle, the name and the type.
    fields: Vec<(u32, String, String)>,
    /// The static methods this heap resolved, as the class handle, the name and the signature.
    methods: Vec<(u32, String, String)>,
    /// Every static call the object made, shared with the probe so it can print them after the call returns.
    calls: std::sync::Arc<std::sync::Mutex<Vec<RecordedCall>>>,
    /// The dex files this APK carries. A class name resolves only when it appears in one of them: a heap that answered
    /// every name would be a stand-in for a VM that cannot exist, and every completion through it a false positive
    /// (docs/DECISIONS.md entry 380).
    dexes: Vec<Vec<u8>>,
}

impl ExampleHeap {
    fn with_log(
        dexes: Vec<Vec<u8>>,
        calls: std::sync::Arc<std::sync::Mutex<Vec<RecordedCall>>>,
    ) -> ExampleHeap {
        ExampleHeap {
            strings: Vec::new(),
            classes: Vec::new(),
            fields: Vec::new(),
            instances: Vec::new(),
            methods: Vec::new(),
            calls,
            dexes,
        }
    }
}

impl anyandroid_native::jnienv::Objects for ExampleHeap {
    fn new_string(&mut self, utf16: &[u16]) -> Option<u32> {
        self.strings.push(utf16.to_vec());
        Some(self.strings.len() as u32)
    }

    fn release(&mut self, _object: u32) {}

    /// A name resolves only when it appears in one of this APK's dex files, as a byte search. That is not a class
    /// table - it says the string is there, not that a class is defined by it - but it is the limit of what this
    /// example can honestly claim, and a name it does not find is refused rather than answered
    /// (docs/DECISIONS.md entry 380).
    fn find_class(&mut self, name: &str) -> Option<u32> {
        self.classes.push(name.to_string());
        let needle = name.as_bytes();
        let present = self
            .dexes
            .iter()
            .any(|dex| dex.windows(needle.len()).any(|window| window == needle));
        if !present {
            return None;
        }
        Some(self.strings.len() as u32 + self.classes.len() as u32 + 1)
    }

    /// A method resolves when its name appears in one of this APK's dex files: the same byte search `find_class` does,
    /// with the same limit - it says the string is there, not that the method is defined by it.
    ///
    /// The signature is not checked, and that is deliberate rather than skipped: a dex stores a method's prototype as
    /// indices into its type table, not as a signature string, so a byte search for `(Ljava/lang/String;Z)V` finds
    /// nothing in either dex file and a heap that searched for it would answer `NoSuchSignature` for a method that
    /// exists. The alternative was to answer `Found` for a signature this heap cannot check, and to say so here rather
    /// than report a failure it did not have (docs/DECISIONS.md entry 389).
    fn static_method(
        &mut self,
        class: u32,
        name: &str,
        signature: &str,
    ) -> anyandroid_native::jnienv::StaticMethod {
        use anyandroid_native::jnienv::StaticMethod;
        let present = |needle: &[u8], dexes: &Vec<Vec<u8>>| {
            dexes
                .iter()
                .any(|dex| dex.windows(needle.len()).any(|window| window == needle))
        };
        if !present(name.as_bytes(), &self.dexes) {
            return StaticMethod::NoSuchName;
        }
        self.methods
            .push((class, name.to_string(), signature.to_string()));
        StaticMethod::Found {
            id: self.methods.len() as u32,
        }
    }

    /// The call is recorded and nothing runs: this heap is not a VM, and saying a method ran when no code did would be
    /// the one thing this probe exists to avoid (docs/DECISIONS.md entry 389).
    fn call_static_void(
        &mut self,
        class: u32,
        method: u32,
        arguments: &[anyandroid_native::jnienv::Argument],
    ) -> Result<(), String> {
        let Some((_, name, signature)) = self
            .methods
            .get(method.saturating_sub(1) as usize)
            .filter(|(known, _, _)| *known == class)
        else {
            return Err(format!("the heap has no method {method} on class {class}"));
        };
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(RecordedCall {
                name: name.clone(),
                signature: signature.clone(),
                arguments: arguments.to_vec(),
            });
        }
        Ok(())
    }

    /// An instance method resolves by the same byte search a static one does, with the same limit: the name is in a dex,
    /// and whether it defines a method is not something a byte search can say (docs/DECISIONS.md entry 391).
    fn instance_method(
        &mut self,
        class: u32,
        name: &str,
        signature: &str,
    ) -> anyandroid_native::jnienv::StaticMethod {
        self.static_method(class, name, signature)
    }

    /// The object a constructor built. This heap builds an object by recording it: it is not a VM, so nothing is
    /// constructed by running the constructor, and an object here is an identity the environment can hold a reference
    /// to. The argument count was checked by the environment before this was called (docs/DECISIONS.md entry 391).
    fn instantiate(
        &mut self,
        class: u32,
        method: u32,
        arguments: &[anyandroid_native::jnienv::Argument],
    ) -> Option<u32> {
        if !self.methods.iter().any(|(known, _, _)| *known == class) {
            return None;
        }
        self.instances.push((class, method, arguments.to_vec()));
        Some(self.strings.len() as u32 + self.instances.len() as u32 + 0x1000)
    }

    /// An instance call is recorded and nothing runs, for the reason a static one is not run.
    fn call_void(
        &mut self,
        object: u32,
        method: u32,
        arguments: &[anyandroid_native::jnienv::Argument],
    ) -> Result<(), String> {
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(RecordedCall {
                name: format!("instance {method} on object {object}"),
                signature: String::new(),
                arguments: arguments.to_vec(),
            });
        }
        Ok(())
    }

    /// A field resolves when its name occurs in one of the APK's dex files, by the same byte search and with the same
    /// limit as `static_method`: the string is there, and whether it defines a field is not something a byte search can
    /// say. The type is not checked for the reason the method signature is not checked (docs/DECISIONS.md entry 390).
    fn field(
        &mut self,
        class: u32,
        name: &str,
        signature: &str,
    ) -> anyandroid_native::jnienv::Field {
        use anyandroid_native::jnienv::Field;
        let needle = name.as_bytes();
        let present = self
            .dexes
            .iter()
            .any(|dex| dex.windows(needle.len()).any(|window| window == needle));
        if !present {
            return Field::NoSuchName;
        }
        self.fields
            .push((class, name.to_string(), signature.to_string()));
        Field::Found {
            id: self.fields.len() as u32,
        }
    }

    /// The UTF-8 bytes of a string this heap made. A string is `strings[len-1]`, which is the handle `new_string`
    /// answered.
    fn string_utf8(&mut self, object: u32) -> Option<Vec<u8>> {
        let units = self.strings.get(object.checked_sub(1)? as usize)?;
        Some(String::from_utf16_lossy(units).into_bytes())
    }

    fn string_length(&self, object: u32) -> Option<usize> {
        Some(self.strings.get(object.checked_sub(1)? as usize)?.len())
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--child") {
        child(&args[2..]);
    }
    let (object, dex1, dex2) = match (args.get(1), args.get(2), args.get(3)) {
        (Some(o), Some(a), Some(b)) => (o.clone(), a.clone(), b.clone()),
        _ => {
            eprintln!("usage: jni <object.so> <classes.dex> <classes2.dex>");
            std::process::exit(2);
        }
    };
    println!("JNI value row");
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    println!("object: {object}");

    let outcome = run_child(&object, &dex1, &dex2);

    println!("child finished in {:.2} seconds", outcome.seconds);
    if outcome.timed_out {
        println!(
            "the child was still running after {} seconds and was killed: that is a hang, not a value",
            TIMEOUT.as_secs()
        );
    }
    match &outcome.status {
        Some(s) => println!("child exit: {}", ending(s)),
        None => println!("child exit: none, killed on the timeout"),
    }
    for line in outcome.stdout.lines() {
        println!("  | {line}");
    }
    for line in outcome.stderr.lines() {
        println!("  ! {line}");
    }

    let mut checks: Vec<(String, bool)> = vec![
        (
            "the child ran to an ending of its own, not to the timeout".to_string(),
            !outcome.timed_out,
        ),
        (
            "every check the child printed passed".to_string(),
            outcome.stdout.contains("check:") && !outcome.stdout.contains("FAILED"),
        ),
    ];
    checks.push((
        "the child exited 0, so the value was obtained and the property held".to_string(),
        outcome
            .status
            .as_ref()
            .map(|s| s.success())
            .unwrap_or(false),
    ));
    let failed = checks.iter().filter(|(_, ok)| !*ok).count();
    for (what, ok) in &checks {
        println!("check: {what}: {}", if *ok { "ok" } else { "FAILED" });
    }
    println!(
        "checks: {} of {} passed",
        checks.len() - failed,
        checks.len()
    );
    if failed > 0 {
        std::process::exit(1);
    }
}

/// What the child did.
struct Outcome {
    status: Option<std::process::ExitStatus>,
    stdout: String,
    stderr: String,
    timed_out: bool,
    seconds: f64,
}

fn run_child(object: &str, dex1: &str, dex2: &str) -> Outcome {
    let dir = std::path::Path::new("target/jni");
    std::fs::create_dir_all(dir).expect("create target/jni");
    let out_path = dir.join("child.out");
    let err_path = dir.join("child.err");
    let out = std::fs::File::create(&out_path).expect("create the child's stdout");
    let err = std::fs::File::create(&err_path).expect("create the child's stderr");
    let exe = std::env::current_exe().expect("this binary's own path");
    // The child writes to files rather than to pipes: a pipe fills, and a child blocked on its own output
    // would read as a hang that is the row's fault rather than the object's.
    let mut child = Command::new(exe)
        .arg("--child")
        .arg(object)
        .arg(dex1)
        .arg(dex2)
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err))
        .spawn()
        .expect("spawn the child");

    let start = Instant::now();
    let mut timed_out = false;
    let mut status: Option<std::process::ExitStatus> = None;
    loop {
        match child.try_wait().expect("ask the child how it went") {
            Some(s) => {
                status = Some(s);
                break;
            }
            None => {
                if start.elapsed() >= TIMEOUT {
                    timed_out = true;
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
    Outcome {
        status,
        stdout: std::fs::read_to_string(&out_path).unwrap_or_default(),
        stderr: std::fs::read_to_string(&err_path).unwrap_or_default(),
        timed_out,
        seconds: start.elapsed().as_secs_f64(),
    }
}

fn ending(status: &std::process::ExitStatus) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        match (status.code(), status.signal()) {
            (Some(c), _) => format!("exit code {c}"),
            (None, Some(s)) => format!("signal {s}, no exit code"),
            _ => "no exit code and no signal".to_string(),
        }
    }
    #[cfg(not(unix))]
    {
        format!("exit code {:?}", status.code())
    }
}

// One trap per name nothing provides, so the trap that fires names one name and not a set. Each trap is a
// three-instruction stub: it keeps the object's first argument (`rdi`, which for `syscall` is the number), puts
// the caller's return address in `rsi` and its own index in `rdx`, and jumps to `trap_common`. A Rust function
// cannot read its own return address, which is why the stubs are assembly.
//
// How many stubs the table needs is a host's answer and not the tree's: the number is the object's strong
// imports minus the names the host table offers, an intersection that exists only at run time, so nothing here
// can size the table at compile time. The table must therefore be at least as large as the largest gap any host
// produces, and the largest gap measured so far is 187 names, on a Windows host, where `posix::entries()` and
// `time::entries()` are not in the table; the same object leaves 71 names unprovided on Linux. The constant
// below has room above both, and the guard in `child()` is what stops a future object from walking past its end.
//
// The stubs are generated from one index list rather than written out, and their addresses are emitted by the
// same assembly as offsets from the table's own start, so no per-stub name has to appear in Rust.
macro_rules! trap_stubs {
    ($($n:literal),* $(,)?) => {
        /// How many stubs the table holds, counted from the index list below.
        const TRAP_STUBS: usize = [$($n),*].len();
        std::arch::global_asm!(
            ".text",
            $(
                ".p2align 4",
                concat!("jni_trap_", stringify!($n), ":"),
                "mov rsi, [rsp]",
                concat!("mov edx, ", stringify!($n)),
                "jmp {common}",
            )*
            ".p2align 3",
            "jni_trap_table:",
            $(concat!(".long jni_trap_", stringify!($n), " - jni_trap_table"),)*
            common = sym trap_common,
        );
    };
}

// 256, which is 69 above the largest gap measured (187 on Windows) and 185 above Linux's 71.
trap_stubs!(
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
    26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49,
    50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73,
    74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97,
    98, 99, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115, 116,
    117, 118, 119, 120, 121, 122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133, 134, 135,
    136, 137, 138, 139, 140, 141, 142, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152, 153, 154,
    155, 156, 157, 158, 159, 160, 161, 162, 163, 164, 165, 166, 167, 168, 169, 170, 171, 172, 173,
    174, 175, 176, 177, 178, 179, 180, 181, 182, 183, 184, 185, 186, 187, 188, 189, 190, 191, 192,
    193, 194, 195, 196, 197, 198, 199, 200, 201, 202, 203, 204, 205, 206, 207, 208, 209, 210, 211,
    212, 213, 214, 215, 216, 217, 218, 219, 220, 221, 222, 223, 224, 225, 226, 227, 228, 229, 230,
    231, 232, 233, 234, 235, 236, 237, 238, 239, 240, 241, 242, 243, 244, 245, 246, 247, 248, 249,
    250, 251, 252, 253, 254, 255,
);

extern "sysv64" {
    /// One entry per stub: the stub's distance from the start of this table. The stubs are emitted before the
    /// table, so every entry is negative, and the row adds it to the table's own address.
    static jni_trap_table: [i32; TRAP_STUBS];
}

/// The address of each stub: the table's own address plus the signed distance the assembly emitted for it.
fn trap_table() -> Vec<usize> {
    let base = unsafe { &jni_trap_table as *const [i32; TRAP_STUBS] as usize };
    unsafe {
        jni_trap_table
            .iter()
            .map(|offset| (base as isize + *offset as isize) as usize)
            .collect()
    }
}

/// The module base, so a trap can print where in the object it was called from.
static BASE: Mutex<usize> = Mutex::new(0);

unsafe extern "sysv64" fn trap_common(arg0: u64, caller: usize, index: usize) -> ! {
    let names = GROUPS
        .lock()
        .ok()
        .and_then(|g| g.get(index).cloned())
        .unwrap_or_default();
    let base = BASE.lock().map(|b| *b).unwrap_or(0);
    let offset = caller.wrapping_sub(base);
    eprintln!("jni: the object called {names:?}, a name nothing provides (trap {index})");
    eprintln!("jni: first argument {arg0} ({arg0:#x})");
    eprintln!("jni: called from module offset {offset:#x} (return address {caller:#x}, module base {base:#x})");
    eprintln!("jni: the probe's trap ends the process here and returns no value");
    let _ = std::io::stderr().flush();
    std::process::abort()
}

/// The name bound to each trap.
static GROUPS: Mutex<Vec<Vec<String>>> = Mutex::new(Vec::new());

/// The instrument for a child that dies without a line of its own: a vectored exception handler that prints
/// where the fault went. The shape is the one `spike/fsgate` measured on a real Windows run, in entries 148 and
/// 149. It is installed first in the chain, before the object is loaded and so before any of its code runs, and
/// it writes through `WriteFile` from a fixed buffer rather than through `println!`, because the thread may have
/// faulted while holding the standard library's stdout lock. It returns "continue search", so the process ends
/// exactly as it would have without it.
#[cfg(windows)]
mod fault_handler {
    use anyandroid_native::fault::{self, Buffer, ACCESS_VIOLATION};
    use core::ffi::c_void;
    use core::fmt::Write as _;
    use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(which: u32) -> *mut c_void;
        fn WriteFile(
            file: *mut c_void,
            bytes: *const u8,
            count: u32,
            written: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
        fn AddVectoredExceptionHandler(
            first: u32,
            handler: unsafe extern "system" fn(*mut ExceptionPointers) -> i32,
        ) -> *mut c_void;
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    }

    /// `STD_OUTPUT_HANDLE`, which is -11 as the unsigned argument `GetStdHandle` takes.
    const STD_OUTPUT_HANDLE: u32 = 0xffff_fff5;
    const EXCEPTION_CONTINUE_SEARCH: i32 = 0;

    /// A value no write has recorded, so the handler can tell "no write yet" from a write that read back zero.
    const NOT_RECORDED: u64 = u64::MAX;

    /// The last write this child made, kept so the handler can print it: a call that faults cannot print its own
    /// re-written line, because that line is printed after the call returns (entry 153). Each child is its own
    /// process, so these never carry one child's write into another's, and the handler runs on the faulting
    /// thread, which is the thread that made these stores, so relaxed ordering is enough (entry 157).
    static LAST_BLOCK: AtomicU64 = AtomicU64::new(0);
    static LAST_READ_BACK: AtomicU64 = AtomicU64::new(NOT_RECORDED);
    static LAST_WHAT: AtomicUsize = AtomicUsize::new(0);
    static LAST_WHAT_LEN: AtomicUsize = AtomicUsize::new(0);

    /// Record the write a call is about to be made under, before the call, so the line the handler prints names
    /// the call it belongs to. The read-back is stored last, and its being set is what tells the handler there is
    /// a write to report.
    pub fn record_write(block: u64, read_back: u64, what: &'static str) {
        LAST_WHAT_LEN.store(what.len(), Ordering::Relaxed);
        LAST_WHAT.store(what.as_ptr() as usize, Ordering::Relaxed);
        LAST_BLOCK.store(block, Ordering::Relaxed);
        LAST_READ_BACK.store(read_back, Ordering::Relaxed);
    }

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

    /// On an access violation, one line naming the faulting instruction, the kind of access, the address it
    /// touched and the `%fs` base as the handler sees it. Any other exception is passed on without a line.
    unsafe extern "system" fn on_fault(pointers: *mut ExceptionPointers) -> i32 {
        if pointers.is_null() || (*pointers).record.is_null() {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        let record = &*(*pointers).record;
        if record.code != ACCESS_VIOLATION {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        let mut buffer = Buffer::new();
        fault::fault_line(
            &mut buffer,
            record.code,
            record.address as usize,
            record.number_parameters,
            &record.information,
            fs_base(),
            fault::thread_id(),
        );
        // What the write the last call was made under produced. This is evidence and not a check: it is printed
        // on the run that faults, and none of the row's checks reads it (entry 157).
        let read_back = LAST_READ_BACK.load(Ordering::Relaxed);
        if read_back != NOT_RECORDED {
            let name = LAST_WHAT.load(Ordering::Relaxed);
            let len = LAST_WHAT_LEN.load(Ordering::Relaxed);
            let what = if name == 0 {
                "a call this row did not name"
            } else {
                core::str::from_utf8(unsafe { core::slice::from_raw_parts(name as *const u8, len) })
                    .unwrap_or("a call this row did not name")
            };
            let _ = writeln!(buffer,
                "jni: the write the last call was made under, for {what}: asked for 0x{:x}, read back 0x{:x}",
                LAST_BLOCK.load(Ordering::Relaxed),
                read_back
            );
        }
        let bytes = buffer.as_bytes();
        let mut written = 0u32;
        WriteFile(
            GetStdHandle(STD_OUTPUT_HANDLE),
            bytes.as_ptr(),
            bytes.len() as u32,
            &mut written,
            std::ptr::null_mut(),
        );
        EXCEPTION_CONTINUE_SEARCH
    }

    /// Install the handler first in the chain, before the object is loaded. Says whether it took.
    pub fn install() -> bool {
        !unsafe { AddVectoredExceptionHandler(1, on_fault) }.is_null()
    }

    /// The `%fs` base, read with `rdfsbase` so the read does not depend on the base being valid.
    pub fn fs_base() -> u64 {
        let base: u64;
        unsafe {
            core::arch::asm!("rdfsbase {}", out(reg) base, options(nostack, nomem));
        }
        base
    }

    /// This module's base, so a faulting instruction can be placed inside the example rather than inside the
    /// object.
    pub fn module_base() -> usize {
        unsafe { GetModuleHandleW(std::ptr::null()) as usize }
    }
}

/// The guest's thread control block: a zeroed page shaped the way Bionic's `__init_tcb` shapes it, and `%fs`
/// pointed at it with `wrfsbase` (docs/DECISIONS.md entry 151). The layout and the slot arithmetic live in
/// `anyandroid_native::tcb`, which is tested on every host; the page and the register write are here because
/// they are what only this host needs.
#[cfg(windows)]
mod guest_tcb {
    use anyandroid_native::{sys, tcb};

    /// One page for the block and one for the empty DTV the block's slot 8 points at, then `%fs`. Returns the
    /// block's base, the DTV's base, and the base read back after the write.
    pub fn build() -> Result<(usize, usize, u64), String> {
        let block = sys::alloc(4096)?;
        let dtv = sys::alloc(4096)?;
        tcb::init(block, dtv);
        rewrite(block);
        Ok((block, dtv, super::fault_handler::fs_base()))
    }

    /// Write `%fs` again with `wrfsbase`, for the readings taken around a call into the object.
    ///
    /// SAFETY: `wrfsbase` needs the FSGSBASE feature; a host without it faults on this instruction rather than
    /// writing the base, and every caller reads the base back so the two are told apart.
    pub fn rewrite(block: usize) {
        unsafe {
            core::arch::asm!("wrfsbase {}", in(reg) block, options(nostack, nomem));
        }
    }
}

/// A call into the object with `%fs` written as late as the instruction sequence allows: the write, the read-back
/// into a variable, the call, and only then the line naming it. No I/O between the write and the call, because a
/// call that yields the thread is what takes the base away (docs/DECISIONS.md entry 153). The read-back is also
/// kept in a static before the call, so a call that faults still reports what its write produced, which is the
/// one thing this order otherwise loses (entry 157).
#[cfg(windows)]
fn with_guest_fs<T>(block: usize, what: &'static str, call: impl FnOnce() -> T) -> T {
    if block != 0 {
        guest_tcb::rewrite(block);
    }
    let read_back = fault_handler::fs_base();
    fault_handler::record_write(block as u64, read_back, what);
    let out = call();
    println!(
        "%fs re-written with wrfsbase immediately before {what}: asked for 0x{block:x}, read back 0x{read_back:x}"
    );
    out
}

/// The same call on a host whose `%fs` the C library owns and the loader does not write.
#[cfg(not(windows))]
fn with_guest_fs<T>(_block: usize, _what: &'static str, call: impl FnOnce() -> T) -> T {
    call()
}

/// The child: bind the names nothing provides to traps, load the object, call the two entry points, and print
/// one `check:` line per property. It exits 0 only when every check passed.
fn child(args: &[String]) -> ! {
    let object = args.first().expect("the child needs an object").clone();
    let dex_paths: Vec<String> = args[1..].to_vec();
    let data = std::fs::read(&object).expect("read the object");
    let facts = inspect(&data).expect("read the object's headers");
    for name in &facts.needed {
        register_host_module(name);
    }

    let mut host = shim::table();
    let offered = host.names();
    let mut missing: Vec<String> = Vec::new();
    for import in &facts.imports {
        if offered.iter().any(|o| o == import) {
            continue;
        }
        if facts.weak_imports.contains(import) {
            continue;
        }
        missing.push(import.clone());
    }
    let table = trap_table();
    {
        let mut groups = GROUPS.lock().expect("the group table");
        groups.clear();
        for _ in 0..table.len() {
            groups.push(Vec::new());
        }
        if missing.len() > table.len() {
            println!(
                "the object lacks {} names and the row has {} traps",
                missing.len(),
                table.len()
            );
            println!("check: every name nothing provides has a trap of its own: FAILED");
            std::process::exit(1);
        }
        for (i, name) in missing.iter().enumerate() {
            groups[i].push(name.clone());
        }
    }
    for (i, name) in missing.iter().enumerate() {
        bind(&mut host, name, table[i]);
    }
    let weak_count = facts
        .imports
        .iter()
        .filter(|i| !offered.iter().any(|o| o == *i) && facts.weak_imports.contains(i))
        .count();
    println!(
        "imports: {}, the shim provides {}, this row binds {} to a trap each, {} weak left at zero",
        facts.imports.len(),
        facts.imports.len() - missing.len() - weak_count,
        missing.len(),
        weak_count
    );

    let weak_unprovided: Vec<&str> = facts
        .weak_imports
        .iter()
        .filter(|i| !offered.iter().any(|o| o == *i))
        .map(String::as_str)
        .collect();
    // The guest's block, so a reading taken just before a call into the object can write the base again when the
    // readings say it has gone (docs/DECISIONS.md entry 152).
    #[cfg(windows)]
    let mut guest_block: usize = 0;
    #[cfg(not(windows))]
    let guest_block: usize = 0;
    // The instrument and the addresses a fault line has to be read against, printed before the object is loaded
    // and so before any of its code runs (docs/DECISIONS.md entry 150).
    #[cfg(windows)]
    {
        println!(
            "fault handler: {}",
            if fault_handler::install() {
                "installed in this child, first in the chain, for access violations only"
            } else {
                "could not be installed in this child, so a fault here prints no line of its own"
            }
        );
        println!(
            "this process's own code: the example's child at 0x{:x}, Image::load_with at 0x{:x}, this module's base 0x{:x}",
            child as *const () as usize,
            Image::load_with as *const () as usize,
            fault_handler::module_base()
        );
        match guest_tcb::build() {
            Ok((block, dtv, read_back)) => {
                println!(
                    "the guest's thread control block: 0x{:x}, {} slots of {} bytes, the stack guard 0x{:x} at slot {} (0x{:x}), the empty dtv 0x{:x}",
                    block,
                    anyandroid_native::tcb::SLOTS,
                    anyandroid_native::tcb::SLOT_SIZE,
                    anyandroid_native::tcb::GUARD,
                    anyandroid_native::tcb::TLS_SLOT_STACK_GUARD,
                    anyandroid_native::tcb::STACK_GUARD_OFFSET,
                    dtv
                );
                println!(
                    "%fs written with wrfsbase: asked for 0x{block:x}, read back immediately after the write 0x{read_back:x}"
                );
                guest_block = block;
                // The cheapest question first: does the base survive a context switch and nothing else, with no
                // object loaded and nothing in the window but a sleep.
                std::thread::sleep(std::time::Duration::from_millis(100));
                println!(
                    "%fs base after a 100 ms sleep, the reading before the sleep being 0x{read_back:x}: 0x{:x}",
                    fault_handler::fs_base()
                );
            }
            Err(e) => println!("the guest's thread control block could not be built: {e}"),
        }
        println!(
            "%fs base before the object is loaded: 0x{:x}",
            fault_handler::fs_base()
        );
    }
    #[cfg(not(windows))]
    println!(
        "fault handler: not installed on this host, where the instrument is a Windows vectored exception handler"
    );
    println!("weak imports nothing provides, which the loader leaves at zero: {weak_unprovided:?}");

    let image = match Image::load_with(&object, data, &host) {
        Ok(image) => image,
        Err(e) => {
            println!("load refused: {e}");
            println!("check: the object loads under this row's table: FAILED");
            let _ = std::io::stdout().flush();
            std::process::exit(1);
        }
    };
    // What the canary patch did to this object's text, printed here because this row is the only place where the
    // exhaustiveness of the scan can be checked against a real object rather than assumed from a pattern
    // (docs/DECISIONS.md entry 163).
    if let Some(report) = &image.canary {
        println!("{}", report.line());
        // A row that exits 0 with nothing patched certifies work that did not happen, so this is a hard failure
        // and not a line in the log (docs/DECISIONS.md entry 163).
        if report.sites > 0 && report.patched == 0 {
            println!("check: the canary patch reached the sites it found: FAILED");
            let _ = std::io::stdout().flush();
            std::process::exit(1);
        }
    }
    // The reading that splits the window in two: zero here means the loss is inside the load, the block's base
    // here means it is between the load returning and the first call into the object.
    #[cfg(windows)]
    println!(
        "%fs base immediately after the load returned: 0x{:x}",
        fault_handler::fs_base()
    );
    if let Ok(mut b) = BASE.lock() {
        *b = image.base;
    }
    println!(
        "the load was accepted: {} bytes mapped, {} symbols resolved, started: {}",
        image.size,
        image.resolutions.len(),
        image.started
    );
    let bytes = std::fs::read(&object).expect("read the object again");
    println!(
        "object: {} bytes, sha256 {}",
        bytes.len(),
        sha256_hex(&bytes)
    );
    println!(
        "the object's addresses: base 0x{:x}, {} bytes, so 0x{:x} to 0x{:x}",
        image.base,
        image.size,
        image.base,
        image.base + image.size
    );
    println!(
        "weak left at zero, as the loader recorded them: {:?}",
        image.weak_unresolved
    );
    let _ = std::io::stdout().flush();

    // The environment. One table of 233 slots, the ones these two calls need implemented, and a stub at every
    // other slot that names what this environment does implement before it stops the child.
    let mut slots = [0usize; ENV_SLOTS];
    for slot in slots.iter_mut() {
        *slot = slot_unimplemented as *const () as usize;
    }
    slots[SLOT_GET_VERSION] = get_version as *const () as usize;
    slots[SLOT_FIND_CLASS] = find_class as *const () as usize;
    slots[SLOT_EXCEPTION_OCCURRED] = exception_occurred as *const () as usize;
    slots[SLOT_EXCEPTION_DESCRIBE] = exception_describe as *const () as usize;
    slots[SLOT_EXCEPTION_CLEAR] = exception_clear as *const () as usize;
    slots[SLOT_NEW_GLOBAL_REF] = new_global_ref as *const () as usize;
    slots[SLOT_DELETE_GLOBAL_REF] = delete_ref as *const () as usize;
    slots[SLOT_DELETE_LOCAL_REF] = delete_ref as *const () as usize;
    slots[SLOT_GET_OBJECT_CLASS] = get_object_class as *const () as usize;
    slots[SLOT_NEW_STRING] = new_string as *const () as usize;
    slots[SLOT_GET_STRING_LENGTH] = get_string_length as *const () as usize;
    slots[SLOT_GET_STRING_CHARS] = get_string_chars as *const () as usize;
    slots[SLOT_RELEASE_STRING_CHARS] = release_string_chars as *const () as usize;
    slots[SLOT_NEW_STRING_UTF] = new_string_utf as *const () as usize;
    slots[SLOT_GET_STRING_UTF_LENGTH] = get_string_utflength as *const () as usize;
    slots[SLOT_GET_STRING_UTF_CHARS] = get_string_utfchars as *const () as usize;
    slots[SLOT_RELEASE_STRING_UTF_CHARS] = release_string as *const () as usize;
    slots[SLOT_EXCEPTION_CHECK] = exception_check as *const () as usize;
    let table_ptr: *const usize = slots.as_ptr();
    let mut env: *const *const usize = &table_ptr;
    // A probe, not part of the row's assertions: with `AA_JNI_ENV_TABLE` set, the object is handed the environment
    // this tree's JNI implementation owns (`anyandroid_native::jnienv`) instead of this example's own stubs, so what
    // the guest sees is the real environment's answers and refusals (docs/DECISIONS.md entry 375). Nothing here
    // changes the row's checks; a run with the variable set is expected to stop where the environment has a gap.
    // The static calls the object makes, recorded by the heap and printed after the call returns
    // (docs/DECISIONS.md entry 389).
    let call_log: std::sync::Arc<std::sync::Mutex<Vec<RecordedCall>>> =
        std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    // No second environment: the probe reads through the one the loading thread attached with
    // (docs/DECISIONS.md entry 393).
    let owned_env: Option<anyandroid_native::jnienv::Env> = None;
    let mut owned_vm = None;
    let mut vm_arg: *const *const usize = env;
    if std::env::var_os("AA_JNI_ENV_TABLE").is_some() {
        // The heap behind the environment's seam, where a VM would put one: a table of the strings the guest makes,
        // and class names resolved only when this APK's dex files contain them.
        let dexes: Vec<Vec<u8>> = dex_paths
            .iter()
            .map(|p| std::fs::read(p).unwrap_or_default())
            .collect();
        // One environment per run. The object is handed the environment the loading thread attached with, and every
        // read the probe makes goes through that same environment: a reference name means something only inside the
        // environment that issued it, and a probe reading through a second one asked about references it had never
        // issued (docs/DECISIONS.md entry 393).
        let attached = anyandroid_native::threads::attach_with(Box::new(ExampleHeap::with_log(
            dexes.clone(),
            std::sync::Arc::clone(&call_log),
        )));
        env = attached as *const *const usize;
        eprintln!("probe: the loading thread is attached, environment {attached:p}");
        // `JNI_OnLoad`'s first argument is a `JavaVM *`, not a `JNIEnv *`. Handing it the environment made its first
        // call - `(*vm)->GetEnv(vm, &env, 0x10006)`, entry 6 of the JavaVM table - land on entry 6 of the environment
        // table, which is FindClass, and that is where the "class name" came from (docs/DECISIONS.md entry 384).
        let mut vm = anyandroid_native::javavm::JavaVm::new();
        vm_arg = vm.as_java_vm() as *const *const usize;
        owned_vm = Some(vm);
    }
    let _keep_vm_alive = &mut owned_vm;
    let _keep_env_alive = &owned_env;

    // The property value, GetVersionString: it must occur in the object and in neither dex. Called directly first,
    // and through JNI_OnLoad only if the direct call gives nothing.
    // The reading, a fresh write and its own read-back, all immediately before the first call into the object
    // (docs/DECISIONS.md entry 152).
    #[cfg(windows)]
    println!(
        "%fs base immediately before the first entry-point call: 0x{:x}",
        fault_handler::fs_base()
    );
    let mut value = with_guest_fs(guest_block, "the first entry-point call", || {
        call_string(&image, env, GET_VERSION_STRING)
    });
    let mut via = "the exported entry point, called directly";
    // A VM enters `JNI_OnLoad` before it calls anything else in the library, so a run against this tree's environment
    // does too, whether or not the direct call already answered: skipping it when the shortcut worked meant the run
    // recorded no `JNI_OnLoad` value at all, and the frontier line is the measurement. The probe's own stub table cannot
    // carry it - it refuses the class `JNI_OnLoad` asks for - so a run without `AA_JNI_ENV_TABLE` enters it only when
    // the direct call gave nothing, which is what that row measured before (docs/DECISIONS.md entry 393).
    if image.symbol("JNI_OnLoad").is_ok()
        && (std::env::var_os("AA_JNI_ENV_TABLE").is_some()
            || value.as_deref().map(str::is_empty).unwrap_or(true))
    {
        let on_load: SysV3 = unsafe {
            std::mem::transmute::<usize, SysV3>(image.symbol("JNI_OnLoad").expect("JNI_OnLoad").0)
        };
        #[cfg(windows)]
        println!(
            "%fs base immediately before the JNI_OnLoad call: 0x{:x}",
            fault_handler::fs_base()
        );
        let got = with_guest_fs(guest_block, "the JNI_OnLoad call", || unsafe {
            on_load(vm_arg as i64, 0, 0)
        });
        println!("JNI_OnLoad returned {got}");
        if std::env::var_os("AA_JNI_ENV_TABLE").is_some() && got < 0 {
            // A VM treats a negative return from JNI_OnLoad as a failed load and unloads the library, so a completion
            // where the object refused to initialise is not a completion (docs/DECISIONS.md entry 385).
            println!("probe: JNI_OnLoad answered {got}, which a VM reads as a failed load");
            let _ = std::io::stdout().flush();
            std::process::exit(2);
        }
        #[cfg(windows)]
        println!(
            "%fs base immediately before the entry-point call that follows JNI_OnLoad: 0x{:x}",
            fault_handler::fs_base()
        );
        value = with_guest_fs(
            guest_block,
            "the entry-point call that follows JNI_OnLoad",
            || call_string(&image, env, GET_VERSION_STRING),
        );
        via = "the exported entry point, after JNI_OnLoad";
    }
    // What the object asked the VM to do. The arguments are the ones the environment decoded from the signature, and
    // the string is read back through the environment's own GetStringLength and GetStringUTFChars, so the text is
    // evidence that the call carried what the object meant rather than a handle of the right shape
    // (docs/DECISIONS.md entry 389).
    let recorded = call_log
        .lock()
        .map(|calls| calls.clone())
        .unwrap_or_default();
    println!("static calls the object made: {}", recorded.len());
    for call in &recorded {
        println!(
            "static call: {}{} with {} argument(s) {:?}",
            call.name,
            call.signature,
            call.arguments.len(),
            call.arguments
        );
        for argument in &call.arguments {
            let anyandroid_native::jnienv::Argument::Object(object) = argument else {
                continue;
            };
            let Some(env_owned) = anyandroid_native::threads::with_env(|env| {
                env as *mut anyandroid_native::jnienv::Env
            }) else {
                continue;
            };
            let env_owned = unsafe { &mut *env_owned };
            let Some(reference) = env_owned.reference(*object) else {
                continue;
            };
            let table = env_owned.functions();
            let utf_chars: unsafe extern "C" fn(
                *mut std::ffi::c_void,
                *mut std::ffi::c_void,
                *mut u8,
            ) -> *const std::ffi::c_char = unsafe { std::mem::transmute(table[169]) };
            let length: unsafe extern "C" fn(*mut std::ffi::c_void, *mut std::ffi::c_void) -> i32 =
                unsafe { std::mem::transmute(table[164]) };
            let env_pointer = env_owned.as_jni_env();
            let mut is_copy = 1u8;
            let pointer = unsafe {
                utf_chars(
                    env_pointer,
                    reference as *mut std::ffi::c_void,
                    &mut is_copy,
                )
            };
            let text = if pointer.is_null() {
                None
            } else {
                Some(
                    unsafe { std::ffi::CStr::from_ptr(pointer) }
                        .to_string_lossy()
                        .to_string(),
                )
            };
            let units = unsafe { length(env_pointer, reference as *mut std::ffi::c_void) };
            println!(
                "static call argument read back: GetStringLength {units}, GetStringUTFChars {text:?}, isCopy {is_copy}"
            );
        }
    }

    let dexes: Vec<(String, Vec<u8>)> = dex_paths
        .iter()
        .map(|p| (p.clone(), std::fs::read(p).unwrap_or_default()))
        .collect();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let text = value.clone().unwrap_or_default();
    match &value {
        None => println!(
            "property value: not obtained: GetVersionString returned no string; JNI calls the object made: {:?}",
            JNI_CALLS.lock().map(|c| c.clone()).unwrap_or_default()
        ),
        Some(t) if t.is_empty() => println!(
            "property value: not obtained: GetVersionString returned an empty string; JNI calls the object made: {:?}",
            JNI_CALLS.lock().map(|c| c.clone()).unwrap_or_default()
        ),
        Some(_) => println!("property value: obtained"),
    }
    println!(
        "GetVersionString: {text:?} ({} bytes) via {via}",
        text.len()
    );
    checks.push((
        "GetVersionString returned a string".to_string(),
        value.is_some(),
    ));
    checks.push((
        "the returned string is not empty".to_string(),
        !text.is_empty(),
    ));
    let in_object = occurrences(&bytes, text.as_bytes());
    println!("occurrences of that value in the object: {in_object}");
    if !text.is_empty() && in_object == 0 {
        println!(
            "property value: {text:?} does not occur as bytes anywhere in the object, so this row cannot say the object's own data produced it: it was assembled at run time or the environment made it"
        );
    }
    checks.push((
        "the returned string occurs inside the object it came from".to_string(),
        !text.is_empty() && in_object > 0,
    ));
    for (path, dex) in &dexes {
        let n = occurrences(dex, text.as_bytes());
        println!(
            "occurrences of that value in {path}: {n} ({} bytes read)",
            dex.len()
        );
        if dex.is_empty() {
            println!("{path} could not be read or is empty, so the row cannot say Java does not hold the value");
        } else if n > 0 && !text.is_empty() {
            println!(
                "property value: {text:?} occurs {n} times in {path}, so Java holds this string too and it is not a value only the object can produce"
            );
        }
        checks.push((
            format!(
                "the returned string does not occur in {path}, so Java cannot have produced it"
            ),
            !dex.is_empty() && !text.is_empty() && n == 0,
        ));
    }

    // Second evidence, and not the property: GetGitRevision returns a hash that the Java side also holds, so
    // its counts are printed and nothing is asserted on them.
    #[cfg(windows)]
    println!(
        "%fs base immediately before the GetGitRevision call: 0x{:x}",
        fault_handler::fs_base()
    );
    let git = with_guest_fs(guest_block, "the GetGitRevision call", || {
        call_string(&image, env, GET_GIT_REVISION)
    });
    match &git {
        Some(g) => {
            println!("second value: GetGitRevision: {g:?} ({} bytes)", g.len());
            println!(
                "second value: occurrences in the object {}",
                occurrences(&bytes, g.as_bytes())
            );
            for (path, dex) in &dexes {
                println!(
                    "second value: occurrences in {path} {}",
                    occurrences(dex, g.as_bytes())
                );
            }
            println!("second value: obtained, printed as evidence and not asserted on");
        }
        None => println!("second value: not obtained: GetGitRevision returned no string"),
    }

    let failed = checks.iter().filter(|(_, ok)| !*ok).count();
    for (what, ok) in &checks {
        println!("check: {what}: {}", if *ok { "ok" } else { "FAILED" });
    }
    println!(
        "checks: {} of {} passed",
        checks.len() - failed,
        checks.len()
    );
    let _ = std::io::stdout().flush();
    std::process::exit(if failed == 0 { 0 } else { 1 });
}

fn call_string(image: &Image, env: *const *const usize, name: &str) -> Option<String> {
    let at = image.symbol(name).ok()?.0;
    let f: SysV2 = unsafe { std::mem::transmute::<usize, SysV2>(at) };
    let returned = unsafe { f(env as i64, 0) };
    // The reference the object returned, so the read below is joined to the NewString that made it by name
    // (docs/DECISIONS.md entry 394).
    println!("{name} returned reference {}", returned as usize);
    read_string(returned as usize)
}

/// The text of a jstring, read through the environment's own GetStringLength and GetStringUTFChars, or the reason the
/// environment refused it. This is the read a native makes, and it is the only read that knows the references the object
/// is holding (docs/DECISIONS.md entry 392).
fn read_through(env: &mut anyandroid_native::jnienv::Env, handle: usize) -> Option<String> {
    let units = match env.string_length(handle as u64) {
        Ok(units) => units,
        Err(why) => {
            eprintln!("jni: the returned jstring was refused by GetStringLength: {why}");
            return None;
        }
    };
    match env.get_string_utf_chars(handle as u64) {
        Ok(pointer) => {
            let text = unsafe { std::ffi::CStr::from_ptr(pointer) }
                .to_string_lossy()
                .into_owned();
            println!(
                "returned jstring read through GetStringLength and GetStringUTFChars: {units} UTF-16 unit(s), {text:?}"
            );
            Some(text)
        }
        Err(why) => {
            eprintln!("jni: the returned jstring was refused by GetStringUTFChars: {why}");
            None
        }
    }
}

/// The JNI functions the object called, in order, so a value that comes back empty says what the object asked
/// the environment for on the way.
static JNI_CALLS: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

fn note(call: &'static str) {
    if let Ok(mut c) = JNI_CALLS.lock() {
        c.push(call);
    }
}

/// The strings this environment handed to the object. A jstring that is not one of these did not come from this
/// environment, and the row says so instead of reading through the pointer.
static HANDED_OUT: Mutex<Vec<usize>> = Mutex::new(Vec::new());

fn read_string(handle: usize) -> Option<String> {
    if handle == 0 {
        return None;
    }
    // Read the returned jstring the way a native reads one, through the environment this thread attached with: that is
    // the environment `JNI_OnLoad` ran on, and the only one that issued the references the object is holding. Reading
    // through a second environment answered "reference 1 was never issued by this environment, which has issued 0"
    // (docs/DECISIONS.md entry 392).
    let through_attached = anyandroid_native::threads::with_env(|env| read_through(env, handle));
    if let Some(Some(text)) = through_attached {
        return Some(text);
    }

    let known = HANDED_OUT
        .lock()
        .map(|h| h.contains(&handle))
        .unwrap_or(false);
    if !known {
        eprintln!("jni: the object returned a jstring this environment did not create");
        return None;
    }
    let s = unsafe { &*(handle as *const JString) };
    Some(s.bytes.to_string_lossy().into_owned())
}

/// The environment's own jstring: the bytes the object handed us, and nothing else. The object treats the
/// handle as opaque, so the representation is ours to choose.
struct JString {
    bytes: CString,
}

fn occurrences(haystack: &[u8], needle: &[u8]) -> usize {
    if needle.is_empty() || needle.len() > haystack.len() {
        return 0;
    }
    haystack
        .windows(needle.len())
        .filter(|w| *w == needle)
        .count()
}

fn bind(host: &mut Host, printed: &str, addr: usize) {
    match printed.split_once('@') {
        Some((name, version)) => {
            host.add_version(name, version, addr);
        }
        None => {
            host.add(printed, addr);
        }
    }
}

// The slots this environment implements, by the position jni.h gives them. A slot number that is wrong calls the
// stub, and the stub says so, which is why a mistake here reads as a JNI gap rather than as a crash.
const SLOT_GET_VERSION: usize = 4;
const SLOT_FIND_CLASS: usize = 6;
const SLOT_EXCEPTION_OCCURRED: usize = 15;
const SLOT_EXCEPTION_DESCRIBE: usize = 16;
const SLOT_EXCEPTION_CLEAR: usize = 17;
const SLOT_NEW_GLOBAL_REF: usize = 21;
const SLOT_DELETE_GLOBAL_REF: usize = 22;
const SLOT_DELETE_LOCAL_REF: usize = 23;
const SLOT_GET_OBJECT_CLASS: usize = 31;
const SLOT_NEW_STRING: usize = 163;
const SLOT_GET_STRING_LENGTH: usize = 164;
const SLOT_GET_STRING_CHARS: usize = 165;
const SLOT_RELEASE_STRING_CHARS: usize = 166;
const SLOT_NEW_STRING_UTF: usize = 167;
const SLOT_GET_STRING_UTF_LENGTH: usize = 168;
const SLOT_GET_STRING_UTF_CHARS: usize = 169;
const SLOT_RELEASE_STRING_UTF_CHARS: usize = 170;
const SLOT_EXCEPTION_CHECK: usize = 228;

/// `JNINativeInterface` is 233 function pointers; the table has to be that long whatever it holds.
const ENV_SLOTS: usize = 233;

const IMPLEMENTED: &str = "GetVersion(4), FindClass(6), ExceptionOccurred(15), ExceptionDescribe(16), \
ExceptionClear(17), NewGlobalRef(21), DeleteGlobalRef(22), DeleteLocalRef(23), GetObjectClass(31), \
NewString(163), GetStringLength(164), GetStringChars(165), ReleaseStringChars(166), NewStringUTF(167), \
GetStringUTFLength(168), GetStringUTFChars(169), ReleaseStringUTFChars(170), ExceptionCheck(228)";

unsafe extern "sysv64" fn slot_unimplemented(
    _env: *mut c_void,
    _a: i64,
    _b: i64,
    _c: i64,
    _d: i64,
    _e: i64,
    _f: i64,
    _g: i64,
    _h: i64,
) -> i64 {
    eprintln!("jni: the object called a JNI function this environment does not implement");
    eprintln!("jni: it implements {IMPLEMENTED}");
    eprintln!("jni: the row stops here rather than returning a value nothing checked");
    let _ = std::io::stderr().flush();
    std::process::abort()
}

unsafe extern "sysv64" fn get_version(_env: *mut c_void) -> i64 {
    // JNI 1.6, which is what an Android 4.1-and-later object expects to be told.
    0x0001_0006
}

unsafe extern "sysv64" fn find_class(_env: *mut c_void, name: *const c_char) -> *mut c_void {
    note("FindClass");
    let asked = if name.is_null() {
        "<null>".to_string()
    } else {
        CStr::from_ptr(name).to_string_lossy().into_owned()
    };
    eprintln!(
        "jni: the object asked for the class {asked}, which this environment does not provide"
    );
    std::ptr::null_mut()
}

unsafe extern "sysv64" fn exception_occurred(_env: *mut c_void) -> *mut c_void {
    std::ptr::null_mut()
}

unsafe extern "sysv64" fn exception_describe(_env: *mut c_void) {}

unsafe extern "sysv64" fn exception_clear(_env: *mut c_void) {}

unsafe extern "sysv64" fn exception_check(_env: *mut c_void) -> i64 {
    0
}

unsafe extern "sysv64" fn new_global_ref(_env: *mut c_void, obj: *mut c_void) -> *mut c_void {
    obj
}

unsafe extern "sysv64" fn delete_ref(_env: *mut c_void, _obj: *mut c_void) {}

unsafe extern "sysv64" fn get_object_class(_env: *mut c_void, _obj: *mut c_void) -> *mut c_void {
    note("GetObjectClass");
    std::ptr::null_mut()
}

unsafe extern "sysv64" fn new_string_utf(_env: *mut c_void, utf: *const c_char) -> *mut c_void {
    note("NewStringUTF");
    if utf.is_null() {
        return std::ptr::null_mut();
    }
    let bytes = CStr::from_ptr(utf).to_owned();
    let handle = Box::into_raw(Box::new(JString { bytes })) as usize;
    if let Ok(mut h) = HANDED_OUT.lock() {
        h.push(handle);
    }
    handle as *mut c_void
}

unsafe extern "sysv64" fn get_string_utflength(_env: *mut c_void, string: *mut c_void) -> i64 {
    let s = &*(string as *const JString);
    s.bytes.as_bytes().len() as i64
}

unsafe extern "sysv64" fn get_string_utfchars(
    _env: *mut c_void,
    string: *mut c_void,
    _is_copy: *mut u8,
) -> *const c_char {
    let s = &*(string as *const JString);
    s.bytes.as_ptr()
}

// NewString, GetStringLength, GetStringChars and ReleaseStringChars work in UTF-16 code units, which is how the
// object hands a string over when it was built from a std::u16string. A jstring is held as UTF-8 bytes here, so
// each of these converts at the boundary and says so by being separate from the UTF-8 functions above.
unsafe extern "sysv64" fn new_string(env: *mut c_void, chars: *const u16, len: i64) -> *mut c_void {
    note("NewString");
    if chars.is_null() || len < 0 {
        return std::ptr::null_mut();
    }
    let units = std::slice::from_raw_parts(chars, len as usize);
    let text: String = String::from_utf16_lossy(units);
    match CString::new(text) {
        Ok(c) => new_string_utf(env, c.as_ptr()),
        Err(_) => std::ptr::null_mut(),
    }
}

unsafe extern "sysv64" fn get_string_length(_env: *mut c_void, string: *mut c_void) -> i64 {
    let s = &*(string as *const JString);
    s.bytes.to_string_lossy().encode_utf16().count() as i64
}

unsafe extern "sysv64" fn get_string_chars(
    _env: *mut c_void,
    string: *mut c_void,
    _is_copy: *mut u8,
) -> *const u16 {
    let s = &*(string as *const JString);
    let units: Vec<u16> = s.bytes.to_string_lossy().encode_utf16().collect();
    let boxed = units.into_boxed_slice();
    Box::into_raw(boxed) as *const u16
}

unsafe extern "sysv64" fn release_string_chars(
    _env: *mut c_void,
    _string: *mut c_void,
    _chars: *const u16,
) {
}

unsafe extern "sysv64" fn release_string(
    _env: *mut c_void,
    _string: *mut c_void,
    _chars: *const c_char,
) {
}

/// SHA-256, so the row prints the digest of the object it measured without a dependency this crate does not have.
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    h.iter().map(|v| format!("{v:08x}")).collect()
}
