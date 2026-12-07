//! Run a call that may end the process in a child of the probe, so the row reports it instead of dying
//! (docs/DECISIONS.md entry 102).
//!
//! A shim refusal is a deliberate end of the process: `own::fail` prints one line naming the call and the
//! reason, then aborts. That is the behaviour under test, and a row that is killed by it cannot report it, so
//! the call goes to a child of the same binary, and the row reads the child's exit status and the first line
//! it printed. The platform stand-in row has done this since entry 93; this module is the same shape, in one
//! place, so the next row that can meet a refusal does not have to invent it again.

use std::process::{Command, ExitStatus};

/// What the child did: how it ended and the first line it printed on stderr.
pub struct Outcome {
    pub status: ExitStatus,
    pub first_stderr_line: String,
    pub stderr: String,
}

/// The marker a child is started with, so a probe can tell it is the child before it parses its own
/// arguments: `<this binary> --refusal-child <tag> [args...]`.
pub const MARKER: &str = "--refusal-child";

/// The tag this process was started with, when it is a refusal child.
pub fn tag() -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    let at = args.iter().position(|a| a == MARKER)?;
    args.get(at + 1).cloned()
}

/// Run this binary again with the marker and `args`, and collect what it did.
pub fn observe(tag: &str, args: &[&str]) -> Outcome {
    let exe = std::env::current_exe().expect("this binary's own path");
    let mut command = Command::new(exe);
    command.arg(MARKER).arg(tag);
    for a in args {
        command.arg(a);
    }
    let child = command.output().expect("spawn the child");
    let stderr = String::from_utf8_lossy(&child.stderr).into_owned();
    let first_stderr_line = stderr.lines().next().unwrap_or("").to_string();
    Outcome {
        status: child.status,
        first_stderr_line,
        stderr,
    }
}

/// A line that says what the child did, in the shape the platform row prints: the status, then the first
/// line it printed.
pub fn describe(outcome: &Outcome) -> String {
    let lines = outcome.stderr.lines().count();
    let more = if lines > 1 {
        format!(" (the child printed {lines} lines)")
    } else {
        String::new()
    };
    format!(
        "child exit status: {:?}, child stderr, first line: {:?}{more}",
        outcome.status, outcome.first_stderr_line
    )
}
