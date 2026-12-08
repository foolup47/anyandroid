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
// cannot read its own return address, which is why the stubs are assembly. The table is long enough for every
// name this object lacks, and the child stops with a line of its own if a future object lacks more.
std::arch::global_asm!(
    ".text",
    ".p2align 4",
    "jni_trap_0:",
    "mov rsi, [rsp]",
    "mov edx, 0",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_1:",
    "mov rsi, [rsp]",
    "mov edx, 1",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_2:",
    "mov rsi, [rsp]",
    "mov edx, 2",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_3:",
    "mov rsi, [rsp]",
    "mov edx, 3",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_4:",
    "mov rsi, [rsp]",
    "mov edx, 4",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_5:",
    "mov rsi, [rsp]",
    "mov edx, 5",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_6:",
    "mov rsi, [rsp]",
    "mov edx, 6",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_7:",
    "mov rsi, [rsp]",
    "mov edx, 7",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_8:",
    "mov rsi, [rsp]",
    "mov edx, 8",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_9:",
    "mov rsi, [rsp]",
    "mov edx, 9",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_10:",
    "mov rsi, [rsp]",
    "mov edx, 10",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_11:",
    "mov rsi, [rsp]",
    "mov edx, 11",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_12:",
    "mov rsi, [rsp]",
    "mov edx, 12",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_13:",
    "mov rsi, [rsp]",
    "mov edx, 13",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_14:",
    "mov rsi, [rsp]",
    "mov edx, 14",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_15:",
    "mov rsi, [rsp]",
    "mov edx, 15",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_16:",
    "mov rsi, [rsp]",
    "mov edx, 16",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_17:",
    "mov rsi, [rsp]",
    "mov edx, 17",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_18:",
    "mov rsi, [rsp]",
    "mov edx, 18",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_19:",
    "mov rsi, [rsp]",
    "mov edx, 19",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_20:",
    "mov rsi, [rsp]",
    "mov edx, 20",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_21:",
    "mov rsi, [rsp]",
    "mov edx, 21",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_22:",
    "mov rsi, [rsp]",
    "mov edx, 22",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_23:",
    "mov rsi, [rsp]",
    "mov edx, 23",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_24:",
    "mov rsi, [rsp]",
    "mov edx, 24",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_25:",
    "mov rsi, [rsp]",
    "mov edx, 25",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_26:",
    "mov rsi, [rsp]",
    "mov edx, 26",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_27:",
    "mov rsi, [rsp]",
    "mov edx, 27",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_28:",
    "mov rsi, [rsp]",
    "mov edx, 28",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_29:",
    "mov rsi, [rsp]",
    "mov edx, 29",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_30:",
    "mov rsi, [rsp]",
    "mov edx, 30",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_31:",
    "mov rsi, [rsp]",
    "mov edx, 31",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_32:",
    "mov rsi, [rsp]",
    "mov edx, 32",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_33:",
    "mov rsi, [rsp]",
    "mov edx, 33",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_34:",
    "mov rsi, [rsp]",
    "mov edx, 34",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_35:",
    "mov rsi, [rsp]",
    "mov edx, 35",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_36:",
    "mov rsi, [rsp]",
    "mov edx, 36",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_37:",
    "mov rsi, [rsp]",
    "mov edx, 37",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_38:",
    "mov rsi, [rsp]",
    "mov edx, 38",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_39:",
    "mov rsi, [rsp]",
    "mov edx, 39",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_40:",
    "mov rsi, [rsp]",
    "mov edx, 40",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_41:",
    "mov rsi, [rsp]",
    "mov edx, 41",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_42:",
    "mov rsi, [rsp]",
    "mov edx, 42",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_43:",
    "mov rsi, [rsp]",
    "mov edx, 43",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_44:",
    "mov rsi, [rsp]",
    "mov edx, 44",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_45:",
    "mov rsi, [rsp]",
    "mov edx, 45",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_46:",
    "mov rsi, [rsp]",
    "mov edx, 46",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_47:",
    "mov rsi, [rsp]",
    "mov edx, 47",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_48:",
    "mov rsi, [rsp]",
    "mov edx, 48",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_49:",
    "mov rsi, [rsp]",
    "mov edx, 49",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_50:",
    "mov rsi, [rsp]",
    "mov edx, 50",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_51:",
    "mov rsi, [rsp]",
    "mov edx, 51",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_52:",
    "mov rsi, [rsp]",
    "mov edx, 52",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_53:",
    "mov rsi, [rsp]",
    "mov edx, 53",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_54:",
    "mov rsi, [rsp]",
    "mov edx, 54",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_55:",
    "mov rsi, [rsp]",
    "mov edx, 55",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_56:",
    "mov rsi, [rsp]",
    "mov edx, 56",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_57:",
    "mov rsi, [rsp]",
    "mov edx, 57",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_58:",
    "mov rsi, [rsp]",
    "mov edx, 58",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_59:",
    "mov rsi, [rsp]",
    "mov edx, 59",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_60:",
    "mov rsi, [rsp]",
    "mov edx, 60",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_61:",
    "mov rsi, [rsp]",
    "mov edx, 61",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_62:",
    "mov rsi, [rsp]",
    "mov edx, 62",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_63:",
    "mov rsi, [rsp]",
    "mov edx, 63",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_64:",
    "mov rsi, [rsp]",
    "mov edx, 64",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_65:",
    "mov rsi, [rsp]",
    "mov edx, 65",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_66:",
    "mov rsi, [rsp]",
    "mov edx, 66",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_67:",
    "mov rsi, [rsp]",
    "mov edx, 67",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_68:",
    "mov rsi, [rsp]",
    "mov edx, 68",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_69:",
    "mov rsi, [rsp]",
    "mov edx, 69",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_70:",
    "mov rsi, [rsp]",
    "mov edx, 70",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_71:",
    "mov rsi, [rsp]",
    "mov edx, 71",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_72:",
    "mov rsi, [rsp]",
    "mov edx, 72",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_73:",
    "mov rsi, [rsp]",
    "mov edx, 73",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_74:",
    "mov rsi, [rsp]",
    "mov edx, 74",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_75:",
    "mov rsi, [rsp]",
    "mov edx, 75",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_76:",
    "mov rsi, [rsp]",
    "mov edx, 76",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_77:",
    "mov rsi, [rsp]",
    "mov edx, 77",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_78:",
    "mov rsi, [rsp]",
    "mov edx, 78",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_79:",
    "mov rsi, [rsp]",
    "mov edx, 79",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_80:",
    "mov rsi, [rsp]",
    "mov edx, 80",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_81:",
    "mov rsi, [rsp]",
    "mov edx, 81",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_82:",
    "mov rsi, [rsp]",
    "mov edx, 82",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_83:",
    "mov rsi, [rsp]",
    "mov edx, 83",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_84:",
    "mov rsi, [rsp]",
    "mov edx, 84",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_85:",
    "mov rsi, [rsp]",
    "mov edx, 85",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_86:",
    "mov rsi, [rsp]",
    "mov edx, 86",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_87:",
    "mov rsi, [rsp]",
    "mov edx, 87",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_88:",
    "mov rsi, [rsp]",
    "mov edx, 88",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_89:",
    "mov rsi, [rsp]",
    "mov edx, 89",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_90:",
    "mov rsi, [rsp]",
    "mov edx, 90",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_91:",
    "mov rsi, [rsp]",
    "mov edx, 91",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_92:",
    "mov rsi, [rsp]",
    "mov edx, 92",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_93:",
    "mov rsi, [rsp]",
    "mov edx, 93",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_94:",
    "mov rsi, [rsp]",
    "mov edx, 94",
    "jmp {common}",
    ".p2align 4",
    "jni_trap_95:",
    "mov rsi, [rsp]",
    "mov edx, 95",
    "jmp {common}",
    common = sym trap_common,
);

extern "sysv64" {
    fn jni_trap_0();
    fn jni_trap_1();
    fn jni_trap_2();
    fn jni_trap_3();
    fn jni_trap_4();
    fn jni_trap_5();
    fn jni_trap_6();
    fn jni_trap_7();
    fn jni_trap_8();
    fn jni_trap_9();
    fn jni_trap_10();
    fn jni_trap_11();
    fn jni_trap_12();
    fn jni_trap_13();
    fn jni_trap_14();
    fn jni_trap_15();
    fn jni_trap_16();
    fn jni_trap_17();
    fn jni_trap_18();
    fn jni_trap_19();
    fn jni_trap_20();
    fn jni_trap_21();
    fn jni_trap_22();
    fn jni_trap_23();
    fn jni_trap_24();
    fn jni_trap_25();
    fn jni_trap_26();
    fn jni_trap_27();
    fn jni_trap_28();
    fn jni_trap_29();
    fn jni_trap_30();
    fn jni_trap_31();
    fn jni_trap_32();
    fn jni_trap_33();
    fn jni_trap_34();
    fn jni_trap_35();
    fn jni_trap_36();
    fn jni_trap_37();
    fn jni_trap_38();
    fn jni_trap_39();
    fn jni_trap_40();
    fn jni_trap_41();
    fn jni_trap_42();
    fn jni_trap_43();
    fn jni_trap_44();
    fn jni_trap_45();
    fn jni_trap_46();
    fn jni_trap_47();
    fn jni_trap_48();
    fn jni_trap_49();
    fn jni_trap_50();
    fn jni_trap_51();
    fn jni_trap_52();
    fn jni_trap_53();
    fn jni_trap_54();
    fn jni_trap_55();
    fn jni_trap_56();
    fn jni_trap_57();
    fn jni_trap_58();
    fn jni_trap_59();
    fn jni_trap_60();
    fn jni_trap_61();
    fn jni_trap_62();
    fn jni_trap_63();
    fn jni_trap_64();
    fn jni_trap_65();
    fn jni_trap_66();
    fn jni_trap_67();
    fn jni_trap_68();
    fn jni_trap_69();
    fn jni_trap_70();
    fn jni_trap_71();
    fn jni_trap_72();
    fn jni_trap_73();
    fn jni_trap_74();
    fn jni_trap_75();
    fn jni_trap_76();
    fn jni_trap_77();
    fn jni_trap_78();
    fn jni_trap_79();
    fn jni_trap_80();
    fn jni_trap_81();
    fn jni_trap_82();
    fn jni_trap_83();
    fn jni_trap_84();
    fn jni_trap_85();
    fn jni_trap_86();
    fn jni_trap_87();
    fn jni_trap_88();
    fn jni_trap_89();
    fn jni_trap_90();
    fn jni_trap_91();
    fn jni_trap_92();
    fn jni_trap_93();
    fn jni_trap_94();
    fn jni_trap_95();
}

fn trap_table() -> Vec<usize> {
    vec![
        jni_trap_0 as *const () as usize,
        jni_trap_1 as *const () as usize,
        jni_trap_2 as *const () as usize,
        jni_trap_3 as *const () as usize,
        jni_trap_4 as *const () as usize,
        jni_trap_5 as *const () as usize,
        jni_trap_6 as *const () as usize,
        jni_trap_7 as *const () as usize,
        jni_trap_8 as *const () as usize,
        jni_trap_9 as *const () as usize,
        jni_trap_10 as *const () as usize,
        jni_trap_11 as *const () as usize,
        jni_trap_12 as *const () as usize,
        jni_trap_13 as *const () as usize,
        jni_trap_14 as *const () as usize,
        jni_trap_15 as *const () as usize,
        jni_trap_16 as *const () as usize,
        jni_trap_17 as *const () as usize,
        jni_trap_18 as *const () as usize,
        jni_trap_19 as *const () as usize,
        jni_trap_20 as *const () as usize,
        jni_trap_21 as *const () as usize,
        jni_trap_22 as *const () as usize,
        jni_trap_23 as *const () as usize,
        jni_trap_24 as *const () as usize,
        jni_trap_25 as *const () as usize,
        jni_trap_26 as *const () as usize,
        jni_trap_27 as *const () as usize,
        jni_trap_28 as *const () as usize,
        jni_trap_29 as *const () as usize,
        jni_trap_30 as *const () as usize,
        jni_trap_31 as *const () as usize,
        jni_trap_32 as *const () as usize,
        jni_trap_33 as *const () as usize,
        jni_trap_34 as *const () as usize,
        jni_trap_35 as *const () as usize,
        jni_trap_36 as *const () as usize,
        jni_trap_37 as *const () as usize,
        jni_trap_38 as *const () as usize,
        jni_trap_39 as *const () as usize,
        jni_trap_40 as *const () as usize,
        jni_trap_41 as *const () as usize,
        jni_trap_42 as *const () as usize,
        jni_trap_43 as *const () as usize,
        jni_trap_44 as *const () as usize,
        jni_trap_45 as *const () as usize,
        jni_trap_46 as *const () as usize,
        jni_trap_47 as *const () as usize,
        jni_trap_48 as *const () as usize,
        jni_trap_49 as *const () as usize,
        jni_trap_50 as *const () as usize,
        jni_trap_51 as *const () as usize,
        jni_trap_52 as *const () as usize,
        jni_trap_53 as *const () as usize,
        jni_trap_54 as *const () as usize,
        jni_trap_55 as *const () as usize,
        jni_trap_56 as *const () as usize,
        jni_trap_57 as *const () as usize,
        jni_trap_58 as *const () as usize,
        jni_trap_59 as *const () as usize,
        jni_trap_60 as *const () as usize,
        jni_trap_61 as *const () as usize,
        jni_trap_62 as *const () as usize,
        jni_trap_63 as *const () as usize,
        jni_trap_64 as *const () as usize,
        jni_trap_65 as *const () as usize,
        jni_trap_66 as *const () as usize,
        jni_trap_67 as *const () as usize,
        jni_trap_68 as *const () as usize,
        jni_trap_69 as *const () as usize,
        jni_trap_70 as *const () as usize,
        jni_trap_71 as *const () as usize,
        jni_trap_72 as *const () as usize,
        jni_trap_73 as *const () as usize,
        jni_trap_74 as *const () as usize,
        jni_trap_75 as *const () as usize,
        jni_trap_76 as *const () as usize,
        jni_trap_77 as *const () as usize,
        jni_trap_78 as *const () as usize,
        jni_trap_79 as *const () as usize,
        jni_trap_80 as *const () as usize,
        jni_trap_81 as *const () as usize,
        jni_trap_82 as *const () as usize,
        jni_trap_83 as *const () as usize,
        jni_trap_84 as *const () as usize,
        jni_trap_85 as *const () as usize,
        jni_trap_86 as *const () as usize,
        jni_trap_87 as *const () as usize,
        jni_trap_88 as *const () as usize,
        jni_trap_89 as *const () as usize,
        jni_trap_90 as *const () as usize,
        jni_trap_91 as *const () as usize,
        jni_trap_92 as *const () as usize,
        jni_trap_93 as *const () as usize,
        jni_trap_94 as *const () as usize,
        jni_trap_95 as *const () as usize,
    ]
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

    let image = match Image::load_with(&object, data, &host) {
        Ok(image) => image,
        Err(e) => {
            println!("load refused: {e}");
            println!("check: the object loads under this row's table: FAILED");
            let _ = std::io::stdout().flush();
            std::process::exit(1);
        }
    };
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
    let env: *const *const usize = &table_ptr;

    // The property value, GetVersionString: it must occur in the object and in neither dex. Called directly first,
    // and through JNI_OnLoad only if the direct call gives nothing.
    let mut value = call_string(&image, env, GET_VERSION_STRING);
    let mut via = "the exported entry point, called directly";
    if value.as_deref().map(str::is_empty).unwrap_or(true) && image.symbol("JNI_OnLoad").is_ok() {
        let on_load: SysV3 = unsafe {
            std::mem::transmute::<usize, SysV3>(image.symbol("JNI_OnLoad").expect("JNI_OnLoad").0)
        };
        let got = unsafe { on_load(env as i64, 0, 0) };
        println!("JNI_OnLoad returned {got}");
        value = call_string(&image, env, GET_VERSION_STRING);
        via = "the exported entry point, after JNI_OnLoad";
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
    let git = call_string(&image, env, GET_GIT_REVISION);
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
    read_string(returned as usize)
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
