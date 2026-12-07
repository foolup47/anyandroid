//! What a refused call does to the process, measured rather than read (docs/DECISIONS.md entry 105).
//!
//! Entry 102 left `0xc0000409` open. The shim's refusal ends with `std::process::abort()`, the Rust standard
//! library implements that on this target with a fast-fail that reports exactly that status, and a genuine
//! stack overrun would report the same status, so the printed line before the exit fitted both readings and
//! neither was a measurement. The row that added the child helper removed the refusal from the path the probe
//! job reached, so the status could no longer be observed the way it was at BB. It can be observed on purpose.
//!
//! So: two children of this same binary, one ending each, side by side.
//!   (a) a child that loads the object and calls the name the shim refuses on this host;
//!   (b) a child that does nothing but call `std::process::abort()`.
//! If the two endings are the same, the status entry 102 recorded is the abort's, and the open question is
//! settled by measurement instead of by reading. If they differ, the row prints what each one is and the entry
//! says so; neither number is interpreted past what it is.
//!
//! Two kinds of line, kept apart on purpose (docs/DECISIONS.md entry 108). The lines an entry quotes carry the
//! signal and the exit code, which do not move between hosts. The platform's raw value does move: on unix it is
//! the wait status, which carries `0x80` when the kernel also wrote a core, and whether that bit is set depends
//! on the host's core policy rather than on the code, so it gets lines of its own that no entry quotes. The row
//! also prints the two facts that make that environment visible instead of assumed: this process's soft core
//! limit and the kernel's core pattern.
//!
//! The row prints no conclusion at all unless the refusal child actually reached the call: a child that died
//! on its way there would report some other ending, and comparing that with the abort's would be arithmetic
//! about two unrelated things.

#[path = "common/child.rs"]
// The module is written for every row that ends a call in a child (entry 102). This row reads the status and
// the first stderr line; `describe` and the full stderr are there for the rows that print them.
#[allow(dead_code)]
mod child;

use std::process::{ExitCode, ExitStatus};

use anyandroid_native::{shim, Image};

/// The line the stand-in has to print before it aborts. Written out here, not taken from the shim, so a change
/// to the shim's wording fails this row instead of agreeing with itself (the platform row states its own copy
/// of the same line for the same reason, entry 93).
const EXPECTED: &str = "shim: platform call: eglGetDisplay is from the platform's graphics stack (EGL), which is not implemented: the name is bound at load as a stand-in, so the first platform call the object reaches is a measurement rather than a wall";

/// How a child ended, in the form the entry quotes: the signal where the host has one, the exit code where it
/// has one, and never the raw wait status, which carries the kernel's core-dumped bit (entry 108).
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

/// The platform's own value for the same ending, in hex and decimal. Not quoted by any entry: on unix this is
/// the wait status, and its `0x80` bit follows the kernel's core dump, not the code (entry 108).
fn raw(status: &ExitStatus) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        let value = ExitStatusExt::into_raw(*status);
        format!("0x{:08X} = {}", value as u32, value)
    }
    #[cfg(not(unix))]
    {
        let value = status.code().map(|code| code as u32).unwrap_or(0);
        format!("0x{value:08X} = {value}")
    }
}

/// What the raw value means here, so a reader who sees it move knows what moved.
#[cfg(unix)]
const RAW_MEANING: &str = "a raw wait status carries 0x80 when the kernel also wrote a core, so this value depends on this host's core policy and not on the code";
#[cfg(not(unix))]
const RAW_MEANING: &str =
    "on this host the raw value is the exit code itself, and no core policy enters it";

/// This process's soft core limit, which is what `ulimit -c` prints in a shell, read from the kernel rather than
/// assumed. The row states it because it is one of the two things that decide whether the raw value above
/// carries the core bit (entry 108).
fn core_limit() -> String {
    match std::fs::read_to_string("/proc/self/limits") {
        Ok(text) => match text
            .lines()
            .find(|line| line.trim_start().starts_with("Max core file size"))
        {
            Some(line) => match line.split_whitespace().nth(4) {
                Some(soft) => soft.to_string(),
                None => format!("unreadable line: {line}"),
            },
            None => "no Max core file size line in /proc/self/limits".to_string(),
        },
        Err(_) => {
            "this host has no /proc/self/limits, so there is no core limit to read".to_string()
        }
    }
}

/// The kernel's core pattern, the other half of the same question.
fn core_pattern() -> String {
    match std::fs::read_to_string("/proc/sys/kernel/core_pattern") {
        Ok(text) => text.trim().to_string(),
        Err(_) => "this host has no /proc/sys/kernel/core_pattern".to_string(),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if let Some(tag) = child::tag() {
        match tag.as_str() {
            // The refusal: the same shape the platform row's child has used since entry 93. The stand-in is the
            // call because its refusal happens on every host, and every refusal in the shim ends through one
            // helper (own::fail, crates/native/src/shim/own.rs:38), so this ending is the variadic forward's too.
            "refused" => {
                let path = args
                    .get(3)
                    .expect("the child needs an object to call through");
                let data = std::fs::read(path).expect("read the object");
                let image = Image::load_with(path, data, &shim::table()).expect("load the object");
                let call = image.entry0("call_egl").expect("call_egl");
                unsafe { call() };
                unreachable!("a stand-in returned");
            }
            // The control: this same binary, this same host, nothing but the abort the shim's refusal ends in.
            "abort" => std::process::abort(),
            other => {
                eprintln!("refusal status probe: unknown child tag {other:?}");
                return ExitCode::from(2);
            }
        }
    }

    let path = match args.get(1) {
        Some(path) => path.clone(),
        None => {
            eprintln!("usage: refusal_status <an object that calls a platform stand-in>");
            return ExitCode::from(2);
        }
    };

    println!("refusal status probe (docs/DECISIONS.md entry 105)");
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    println!("object: {path}");
    println!(
        "ulimit -c (the soft core limit this process runs under, from /proc/self/limits): {}",
        core_limit()
    );
    println!("/proc/sys/kernel/core_pattern: {}", core_pattern());

    let refused = child::observe("refused", &[path.as_str()]);
    let refused_ending = ending(&refused.status);
    println!(
        "(a) the shim's refusal, through the object's eglGetDisplay call, in a child: {refused_ending}, child stderr, first line: {:?}",
        refused.first_stderr_line
    );

    let aborted = child::observe("abort", &[]);
    let aborted_ending = ending(&aborted.status);
    println!(
        "(b) std::process::abort(), in a child of this same binary: {aborted_ending}, child stderr, first line: {:?}",
        aborted.first_stderr_line
    );

    let reached = refused.first_stderr_line == EXPECTED;
    println!("the refusal child reached the call (its first stderr line is the stand-in's refusal): {reached}");
    if reached {
        if refused_ending == aborted_ending {
            println!("the two endings are the same: {refused_ending}");
        } else {
            println!("the two endings differ: (a) {refused_ending} against (b) {aborted_ending}");
        }
    } else {
        println!(
            "the two endings are not compared here: the refusal child did not reach the call, so (a) is some other ending"
        );
    }

    let refused_raw = raw(&refused.status);
    let aborted_raw = raw(&aborted.status);
    println!("(a) the platform's raw value for that child: {refused_raw}");
    println!("(b) the platform's raw value for that child: {aborted_raw}");
    if refused_raw == aborted_raw {
        println!("the two raw values are equal on this host as well: {refused_raw}; {RAW_MEANING}");
    } else {
        println!(
            "the two raw values differ on this host: (a) {refused_raw} against (b) {aborted_raw}; {RAW_MEANING}"
        );
    }

    ExitCode::SUCCESS
}
