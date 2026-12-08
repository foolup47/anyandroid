//! The two answers a name nothing provides can get, side by side (docs/DECISIONS.md entry 126).
//!
//! A2's second half is the property the plan states as "a symbol resolved to a stub that returns zero" and
//! refuses: no name is ever answered with a number nothing computed. That property belongs to the resolver
//! and not to the 271 implementations, so this row exercises the resolver alone, with two objects built
//! from one source that differ in nothing but the binding of the names they import.
//!
//! What it prints, in order:
//!   (a) five loads of the object whose imports are global, each with a different one of the five left out
//!       of the host table, so the refusal has to name the name that was left out rather than a fixed one;
//!   (b) one load of the same object with all five provided, and the sum it computes through all five call
//!       sites, so the refusals above are known to be about the missing name and not about a broken object;
//!   (c) one load of the object whose imports are weak, with nothing provided: the load succeeds, the three
//!       names are recorded as unresolved, and the object's own questions about them answer 0;
//!   (d) a child that calls through the zero slot, which has to end the process rather than return a
//!       number, because a zero-returning stub is exactly what this row exists to rule out;
//!   (e) one load of the weak object with one of the three names provided, so the weak rule is shown to
//!       apply only when nothing defines the name.
//!
//! Every line that matters is a check with a verdict, and the row exits non-zero when one fails: the entry
//! quotes the checks, so a row that only printed them would let the entry and the log drift apart.

#[path = "common/child.rs"]
#[allow(dead_code)]
mod child;

use std::process::ExitStatus;

use anyandroid_native::{loaded_modules, Host, Image, SysV1};

/// The host function behind one of the five global names, and the value it answers for one argument.
static ANSWERS: [(&str, SysV1); 5] = [
    ("absent_alpha", alpha),
    ("absent_beta", beta),
    ("absent_gamma", gamma),
    ("absent_delta", delta),
    ("absent_epsilon", epsilon),
];

/// The three names the weak object imports and nothing defines.
const WEAK: [&str; 3] = ["weak_probe_one", "weak_probe_two", "weak_probe_data"];

/// The argument every call in this row is made with.
const ARG: i64 = 7;

/// What the five host functions answer for `ARG`: 10 * ARG + 1 through 10 * ARG + 5.
const STRONG_SUM: i64 = 5 * 10 * ARG + 1 + 2 + 3 + 4 + 5;

/// What the one host function the weak object is given answers for `ARG`.
const WEAK_ONE: i64 = ARG * 3 + 1;

unsafe extern "sysv64" fn alpha(v: i64) -> i64 {
    v * 10 + 1
}

unsafe extern "sysv64" fn beta(v: i64) -> i64 {
    v * 10 + 2
}

unsafe extern "sysv64" fn gamma(v: i64) -> i64 {
    v * 10 + 3
}

unsafe extern "sysv64" fn delta(v: i64) -> i64 {
    v * 10 + 4
}

unsafe extern "sysv64" fn epsilon(v: i64) -> i64 {
    v * 10 + 5
}

/// The host function the weak object is given in (e).
unsafe extern "sysv64" fn weak_one(v: i64) -> i64 {
    v * 3 + 1
}

/// How a process ended, in the form the entry quotes (the shape `refusal_status` prints, entry 105).
fn ending(status: &ExitStatus) -> String {
    let code = status.code();
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        match (ExitStatusExt::signal(status), code) {
            (Some(signal), None) => format!("signal {signal}, no exit code"),
            (None, Some(code)) => format!("exit code {code}, no signal"),
            (signal, code) => format!("signal {signal:?}, exit code {code:?}"),
        }
    }
    #[cfg(not(unix))]
    {
        match code {
            Some(code) => format!("exit code {code}, no signal"),
            None => "no exit code, no signal".to_string(),
        }
    }
}

/// The compiler that built the object, from `compiler.txt` beside it (docs/DECISIONS.md entry 84).
fn compiler_beside(path: &str) -> Option<String> {
    let dir = std::path::Path::new(path).parent()?;
    let text = std::fs::read_to_string(dir.join("compiler.txt")).ok()?;
    Some(text.lines().next().unwrap_or("").to_string())
}

/// The checks this row makes, and the ones that failed.
struct Checks {
    made: usize,
    failed: Vec<String>,
}

impl Checks {
    fn new() -> Checks {
        Checks {
            made: 0,
            failed: Vec::new(),
        }
    }

    fn check(&mut self, what: &str, ok: bool, detail: &str) {
        self.made += 1;
        if ok {
            println!("check: {what}: ok");
        } else {
            println!("check: {what}: FAILED: {detail}");
            self.failed.push(what.to_string());
        }
    }
}

fn main() {
    // A child of this binary: the unguarded call through the weak slot, which the row must survive.
    if child::tag().as_deref() == Some("weak-call") {
        weak_call_child();
        return;
    }

    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: weak <object with global imports> <object with weak imports>");
        std::process::exit(2);
    }
    let strong_path = args[1].clone();
    let weak_path = args[2].clone();
    println!("weak-import probe (docs/DECISIONS.md entry 126)");
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    let strong_data = std::fs::read(&strong_path).expect("read the global-import object");
    let weak_data = std::fs::read(&weak_path).expect("read the weak-import object");
    println!("object: {strong_path}, {} bytes", strong_data.len());
    println!("object: {weak_path}, {} bytes", weak_data.len());
    for path in [&strong_path, &weak_path] {
        match compiler_beside(path) {
            Some(line) => {
                println!("object built by: {line}, read from compiler.txt beside the object")
            }
            None => println!("object built by: unknown, no compiler.txt beside the object"),
        }
    }
    let mut checks = Checks::new();

    // (a) Five loads, five omissions. Each refusal has to name the name that was left out.
    println!("the five global imports, one left out of the host table per load");
    for (i, (omitted, _)) in ANSWERS.iter().enumerate() {
        let mut host = Host::new();
        for (j, (name, at)) in ANSWERS.iter().enumerate() {
            if i != j {
                host.add(name, *at as usize);
            }
        }
        let before = loaded_modules().len();
        match Image::load_with(&strong_path, strong_data.clone(), &host) {
            Ok(_) => checks.check(
                &format!("a load without {omitted} is refused"),
                false,
                "the load was accepted",
            ),
            Err(e) => {
                let text = e.to_string();
                println!("load without {omitted}: refused: {text}");
                checks.check(&format!("a load without {omitted} is refused"), true, "");
                checks.check(
                    &format!("the refusal names {omitted}"),
                    text.contains(omitted),
                    &format!("the message does not contain {omitted}"),
                );
                let mut others_named = Vec::new();
                for (name, _) in ANSWERS.iter() {
                    if name != omitted && text.contains(name) {
                        others_named.push(*name);
                    }
                }
                checks.check(
                    &format!("the refusal names no other absent name for {omitted}"),
                    others_named.is_empty(),
                    &format!("the message also contains {others_named:?}"),
                );
                checks.check(
                    &format!("a failed load leaves no module behind ({omitted})"),
                    loaded_modules().len() == before,
                    &format!(
                        "the registry went from {before} to {}",
                        loaded_modules().len()
                    ),
                );
            }
        }
    }

    // (b) The same object with all five provided: the five call sites work, so (a) measured the absence.
    let mut full = Host::new();
    for (name, at) in ANSWERS.iter() {
        full.add(name, *at as usize);
    }
    match Image::load_with(&strong_path, strong_data.clone(), &full) {
        Ok(image) => {
            let sum = unsafe { image.entry1("strong_sum").expect("strong_sum is exported")(ARG) };
            println!("all five provided: load accepted, strong_sum({ARG}) = {sum}");
            checks.check(
                "the same object loads when all five names are provided",
                true,
                "",
            );
            checks.check(
                &format!("strong_sum({ARG}) is {STRONG_SUM}"),
                sum == STRONG_SUM,
                &format!("it answered {sum}"),
            );
            checks.check(
                "every one of the five was answered by the host table",
                ANSWERS
                    .iter()
                    .all(|(name, _)| image.resolutions.iter().any(|r| r.starts_with(name))),
                "a name has no resolution line",
            );
        }
        Err(e) => checks.check(
            "the same object loads when all five names are provided",
            false,
            &format!("the load was refused: {e}"),
        ),
    }

    // (c) The weak object with nothing provided: it loads, and its own questions answer 0.
    println!("the three weak imports, nothing provided");
    match Image::load_with(&weak_path, weak_data.clone(), &Host::new()) {
        Ok(image) => {
            checks.check("the weak object loads with nothing provided", true, "");
            let mut recorded = image.weak_unresolved.clone();
            recorded.sort();
            println!("unresolved weak names, recorded by the loader: {recorded:?}");
            for line in &image.resolutions {
                if line.contains("unresolved") {
                    println!("resolution: {line}");
                }
            }
            let mut expected: Vec<String> = WEAK.iter().map(|n| n.to_string()).collect();
            expected.sort();
            checks.check(
                "the loader records all three names as unresolved",
                recorded == expected,
                &format!("it recorded {recorded:?}"),
            );
            for entry in ["weak_one_present", "weak_two_present", "weak_data_present"] {
                let present = unsafe {
                    image
                        .entry0(entry)
                        .unwrap_or_else(|e| panic!("{entry} is exported: {e}"))(
                    )
                };
                println!("{entry}() = {present}");
                checks.check(
                    &format!("{entry}() answers 0 when nothing provides the name"),
                    present == 0,
                    &format!("it answered {present}"),
                );
            }
            let guarded = unsafe { image.entry1("weak_call_one_guarded").expect("exported")(ARG) };
            println!("weak_call_one_guarded({ARG}) = {guarded}");
            checks.check(
                "the guarded call takes its own absent branch",
                guarded == -1,
                &format!("it answered {guarded}"),
            );
        }
        Err(e) => checks.check(
            "the weak object loads with nothing provided",
            false,
            &format!("the load was refused: {e}"),
        ),
    }

    // (d) The unguarded call, in a child: it must end the process, not return a number.
    println!("the unguarded call through the zero slot, in a child");
    let outcome = child::observe("weak-call", &[weak_path.as_str()]);
    let ended = ending(&outcome.status);
    println!("child: {ended}");
    if !outcome.stderr.is_empty() {
        println!("child stderr: {:?}", outcome.stderr);
    }
    checks.check(
        "the child did not return a number from the call",
        !outcome.stderr.contains("child: the call returned"),
        "the call returned a value, so the slot held something that answers",
    );
    checks.check(
        "the child ended abnormally",
        !outcome.status.success(),
        "the child exited 0, so the call through the zero slot returned",
    );

    // (e) One of the three provided: the weak rule applies to a name nothing defines, not to every weak name.
    let mut one = Host::new();
    one.add("weak_probe_one", weak_one as SysV1 as usize);
    match Image::load_with(&weak_path, weak_data.clone(), &one) {
        Ok(image) => {
            let mut recorded = image.weak_unresolved.clone();
            recorded.sort();
            println!("one weak name provided: unresolved {recorded:?}");
            checks.check(
                "a provided weak name is resolved, not left at zero",
                !recorded.iter().any(|n| n == "weak_probe_one"),
                "weak_probe_one was still recorded as unresolved",
            );
            checks.check(
                "the two names still absent are the two that stay unresolved",
                recorded.len() == 2,
                &format!("{} names were recorded", recorded.len()),
            );
            let present = unsafe { image.entry0("weak_one_present").expect("exported")() };
            checks.check(
                "the object sees the provided weak name",
                present == 1,
                &format!("it answered {present}"),
            );
            let called = unsafe { image.entry1("weak_call_one_guarded").expect("exported")(ARG) };
            println!("weak_call_one_guarded({ARG}) with the name provided = {called}");
            checks.check(
                &format!("the provided weak name answers {WEAK_ONE}"),
                called == WEAK_ONE,
                &format!("it answered {called}"),
            );
        }
        Err(e) => checks.check(
            "the weak object loads with one of its weak names provided",
            false,
            &format!("the load was refused: {e}"),
        ),
    }

    println!(
        "weak: {} checks, {} failed",
        checks.made,
        checks.failed.len()
    );
    if !checks.failed.is_empty() {
        println!("failed: {:?}", checks.failed);
        std::process::exit(1);
    }
}

/// The child: load the weak object with nothing provided and call through the slot that got zero.
///
/// The line it prints before the call is the one the parent looks for: if the call returns, this process
/// prints the value it returned, which is the defect the row is about. If the slot is zero, the call
/// faults here and nothing after it runs.
fn weak_call_child() {
    let args: Vec<String> = std::env::args().collect();
    let path = args.last().expect("the object path is the last argument");
    let data = std::fs::read(path).expect("read the weak-import object");
    let image = Image::load_with(path, data, &Host::new()).expect("the weak object loads");
    let call: SysV1 = image.entry1("weak_call_one_unchecked").expect("exported");
    let value = unsafe { call(ARG) };
    println!("child: the call returned {value}");
}
