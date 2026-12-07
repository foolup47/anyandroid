//! What a refused call does to the process, measured rather than read (docs/DECISIONS.md entry 105).
//!
//! Entry 102 left `0xc0000409` open. The shim's refusal ends with `std::process::abort()`, the Rust standard
//! library implements that on this target with a fast-fail that reports exactly that status, and a genuine
//! stack overrun would report the same status, so the printed line before the exit fitted both readings and
//! neither was a measurement. The row that added the child helper removed the refusal from the path the probe
//! job reached, so the status could no longer be observed the way it was at BB. It can be observed on purpose.
//!
//! So: two children of this same binary, one status each, side by side.
//!   (a) a child that loads the object and calls the name the shim refuses on this host;
//!   (b) a child that does nothing but call `std::process::abort()`.
//! If the two statuses are the same value, the status is the abort's, and the open question is settled by
//! measurement instead of by reading. If they differ, the row prints what each one is and the entry says so;
//! neither number is interpreted past what it is.
//!
//! The row prints no conclusion at all unless the refusal child actually reached the call: a child that died
//! on its way there would report some other status, and comparing that with the abort's would be arithmetic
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

/// The status in the forms a reader can check against each other: what `Debug` prints, the exit code, the
/// signal where the host has one, and the raw value the platform gave, in hex and decimal. On a unix host the
/// raw value is the wait status, which is what `ExitStatus(unix_wait_status(..))` prints; on Windows it is the
/// exit code itself, which is what `ExitStatus(..)` prints. Neither host is assumed here: whatever comes back
/// is what is printed.
fn numbers(status: &ExitStatus) -> String {
    let code = match status.code() {
        Some(code) => code.to_string(),
        None => "none".to_string(),
    };
    #[cfg(unix)]
    let rest = {
        use std::os::unix::process::ExitStatusExt;
        let raw = ExitStatusExt::into_raw(*status);
        let signal = match ExitStatusExt::signal(status) {
            Some(signal) => signal.to_string(),
            None => "none".to_string(),
        };
        format!(
            "exit code {code}, signal {signal}, raw 0x{:08X} = {raw}",
            raw as u32
        )
    };
    #[cfg(not(unix))]
    let rest = {
        // Windows' `ExitStatusExt` has no `into_raw` on this toolchain, only `from_raw`, so the status comes
        // back through `code()`, which is that same number and is printed unsigned here.
        let raw = status.code().map(|code| code as u32).unwrap_or(0);
        format!("exit code {code}, raw 0x{raw:08X} = {raw}")
    };
    format!("status {:?}, {rest}", status)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if let Some(tag) = child::tag() {
        match tag.as_str() {
            // The refusal: the same shape the platform row's child has used since entry 93. The stand-in is the
            // call because its refusal happens on every host, and every refusal in the shim ends through one
            // helper (own::fail, crates/native/src/shim/own.rs:38), so this status is the variadic forward's too.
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

    let refused = child::observe("refused", &[path.as_str()]);
    println!(
        "(a) the shim's refusal, through the object's eglGetDisplay call, in a child: {}, child stderr, first line: {:?}",
        numbers(&refused.status),
        refused.first_stderr_line
    );

    let aborted = child::observe("abort", &[]);
    println!(
        "(b) std::process::abort(), in a child of this same binary: {}, child stderr, first line: {:?}",
        numbers(&aborted.status),
        aborted.first_stderr_line
    );

    let reached = refused.first_stderr_line == EXPECTED;
    println!("the refusal child reached the call (its first stderr line is the stand-in's refusal): {reached}");
    if reached {
        if refused.status == aborted.status {
            println!(
                "the two statuses are the same value: {}",
                numbers(&refused.status)
            );
        } else {
            println!(
                "the two statuses differ: (a) {} against (b) {}",
                numbers(&refused.status),
                numbers(&aborted.status)
            );
        }
    } else {
        println!(
            "the two statuses are not compared here: the refusal child did not reach the call, so (a) is some other ending"
        );
    }

    ExitCode::SUCCESS
}
