//! What the gate says about an access violation, and how the parent counts them (docs/DECISIONS.md entry 148).
//!
//! The text is built here, with no allocation and no host call, because the code that prints it runs inside a
//! vectored exception handler: the thread may have faulted inside the standard library's own stdout lock, and
//! a handler that took that lock again would hang or panic instead of reporting. The module compiles on every
//! host so the format, the parse and the tally are tested where the bundle is cut, which is not where the
//! handler runs.

#![cfg_attr(not(windows), allow(dead_code))]

use std::fmt::{self, Write};

/// `STATUS_ACCESS_VIOLATION`, which Windows reports as the child's exit code `0xc0000005`.
pub const ACCESS_VIOLATION: u32 = 0xc000_0005;
/// Every line the handler prints starts with this, so the parent can tell a fault line from the last line a
/// child reached.
pub const PREFIX: &str = "fs-gate: fault: ";
/// The addresses below this are where a thread whose `%fs` base is 0 reads `%fs:0x28`.
pub const LOW: u64 = 0x1000;

/// A fixed buffer a handler can write into without touching the heap. Text past its end is dropped.
pub struct Buffer {
    bytes: [u8; 512],
    len: usize,
}

impl Buffer {
    pub fn new() -> Buffer {
        Buffer { bytes: [0; 512], len: 0 }
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl Write for Buffer {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for byte in text.bytes() {
            if self.len < self.bytes.len() {
                self.bytes[self.len] = byte;
                self.len += 1;
            }
        }
        Ok(())
    }
}

/// `ExceptionInformation[0]` of an access violation: what the instruction was doing.
pub fn access_kind(word: usize) -> &'static str {
    match word {
        0 => "read",
        1 => "write",
        8 => "execute",
        _ => "an access of a kind this gate does not name",
    }
}

/// The one line the handler prints. `information` is the record's `ExceptionInformation` and `parameters` its
/// `NumberParameters`: an access violation carries two, the kind and the address.
pub fn fault_line(
    out: &mut impl Write,
    code: u32,
    at: usize,
    parameters: u32,
    information: &[usize],
    fs_base: u64,
) {
    let _ = write!(out, "{PREFIX}code 0x{code:x}, instruction at 0x{at:x}, ");
    if code == ACCESS_VIOLATION && parameters >= 2 && information.len() >= 2 {
        let _ = write!(
            out,
            "{} of address 0x{:x}, ",
            access_kind(information[0]),
            information[1]
        );
    } else {
        let _ = write!(out, "no access address reported, ");
    }
    let _ = writeln!(out, "%fs base read inside the handler 0x{fs_base:x}");
}

/// The access address a fault line reported, or `None` for any other line.
pub fn parse_fault(line: &str) -> Option<u64> {
    let rest = line.strip_prefix(PREFIX)?;
    let (_, tail) = rest.split_once(" of address 0x")?;
    let digits: String = tail.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
    u64::from_str_radix(&digits, 16).ok()
}

/// The closing lines of a repeated run: how many runs each child died in, and where the faults the handler
/// reported landed. `designed` is the child whose death is the control, and its faults are left out of the
/// second line because a base of 0 reading `%fs:0x28` is what it is built to do.
pub fn tally_lines(
    names: &[&str],
    runs: u32,
    died: &[u32],
    designed: &str,
    faults: &[u64],
) -> Vec<String> {
    let mut lines = Vec::new();
    for (name, count) in names.iter().zip(died) {
        let note = if *name == designed { " (a death by design)" } else { "" };
        lines.push(format!("fs-gate: tally: child {name} died in {count} of {runs} runs{note}"));
    }
    let low = faults.iter().filter(|a| **a < LOW).count();
    lines.push(format!(
        "fs-gate: tally: access violations the handler reported in the other children: {}, of which at an address below 0x{:x}: {}",
        faults.len(),
        LOW,
        low
    ));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(code: u32, parameters: u32, information: &[usize]) -> String {
        let mut buffer = Buffer::new();
        fault_line(&mut buffer, code, 0x7ff6_1000_2000, parameters, information, 0x28);
        String::from_utf8(buffer.as_bytes().to_vec()).unwrap()
    }

    #[test]
    fn an_access_violation_names_the_kind_and_the_address() {
        let text = line(ACCESS_VIOLATION, 2, &[0, 0x28]);
        assert_eq!(
            text,
            "fs-gate: fault: code 0xc0000005, instruction at 0x7ff610002000, read of address 0x28, %fs base read inside the handler 0x28\n"
        );
        assert_eq!(parse_fault(text.trim_end()), Some(0x28));
    }

    #[test]
    fn a_write_and_an_execute_are_named() {
        assert!(line(ACCESS_VIOLATION, 2, &[1, 0x1000]).contains("write of address 0x1000"));
        assert!(line(ACCESS_VIOLATION, 2, &[8, 0x1000]).contains("execute of address 0x1000"));
    }

    #[test]
    fn a_record_without_two_parameters_says_so_and_parses_to_nothing() {
        let text = line(ACCESS_VIOLATION, 0, &[]);
        assert!(text.contains("no access address reported"));
        assert_eq!(parse_fault(text.trim_end()), None);
        assert_eq!(parse_fault("fs-gate: result: jni ok"), None);
    }

    #[test]
    fn the_buffer_drops_what_does_not_fit_instead_of_failing() {
        let mut buffer = Buffer::new();
        for _ in 0..100 {
            let _ = write!(buffer, "0123456789");
        }
        assert_eq!(buffer.as_bytes().len(), 512);
    }

    #[test]
    fn the_tally_counts_deaths_per_child_and_low_addresses() {
        let names = ["platform-base", "main", "teb"];
        let lines = tally_lines(&names, 5, &[5, 1, 2], "platform-base", &[0x28, 0x7ff0_0000_0000, 0x28]);
        assert_eq!(lines[0], "fs-gate: tally: child platform-base died in 5 of 5 runs (a death by design)");
        assert_eq!(lines[1], "fs-gate: tally: child main died in 1 of 5 runs");
        assert_eq!(lines[2], "fs-gate: tally: child teb died in 2 of 5 runs");
        assert_eq!(
            lines[3],
            "fs-gate: tally: access violations the handler reported in the other children: 3, of which at an address below 0x1000: 2"
        );
    }
}
