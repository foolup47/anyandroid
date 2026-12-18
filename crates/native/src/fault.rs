//! What the JNI row's child says about an access violation (docs/DECISIONS.md entry 150).
//!
//! The text is built here, with no allocation and no host call, because the code that prints it runs inside a
//! vectored exception handler: the thread may have faulted inside the standard library's own stdout lock, and a
//! handler that took that lock again would hang or panic instead of reporting. The module compiles on every host
//! so the format is tested where the bundle is cut, which is not where the handler runs. The shape is the one
//! `spike/fsgate` measured on a real Windows run (entries 148 and 149).

use std::fmt::{self, Write};

/// `STATUS_ACCESS_VIOLATION`, which Windows reports as the child's exit code `0xc0000005`.
pub const ACCESS_VIOLATION: u32 = 0xc000_0005;
/// Every line the handler prints starts with this, so a fault line can be told from the last line a child
/// reached.
pub const PREFIX: &str = "jni: fault: ";

/// A fixed buffer a handler can write into without touching the heap. Text past its end is dropped.
pub struct Buffer {
    bytes: [u8; 512],
    len: usize,
}

impl Buffer {
    pub fn new() -> Buffer {
        Buffer {
            bytes: [0; 512],
            len: 0,
        }
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl Default for Buffer {
    fn default() -> Buffer {
        Buffer::new()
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
        _ => "an access of a kind this row does not name",
    }
}

/// The one line the handler prints. `information` is the record's `ExceptionInformation` and `parameters` its
/// `NumberParameters`: an access violation carries two, the kind and the address. `thread` is the operating
/// system's own thread id, because the question a lost `%fs` asks is *which thread*, and a handler line that does
/// not name its thread cannot answer it (docs/DECISIONS.md entry 559).
pub fn fault_line(
    out: &mut impl Write,
    code: u32,
    at: usize,
    parameters: u32,
    information: &[usize],
    fs_base: u64,
    thread: u32,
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
    let _ = writeln!(
        out,
        "%fs base read inside the handler 0x{fs_base:x}, on thread {thread}"
    );
}

/// One line for **every** exception the handler sees, fatal or not, with the `%fs` base read twice: at the handler's
/// entry and again immediately before it returns. A race with these symptoms has one obvious shape - a continuable
/// exception reaching the handler mid-call and the guest resuming with a base the handler did not leave as it found it -
/// and a handler that reports only fatal exceptions cannot see it (docs/DECISIONS.md entry 563).
pub fn exception_line(
    out: &mut impl Write,
    code: u32,
    at: usize,
    entry: u64,
    before_return: u64,
    thread: u32,
) {
    let _ = writeln!(
        out,
        "fsguest: exception 0x{code:x} at 0x{at:x}, on thread {thread}, %fs at the handler's entry 0x{entry:x}, %fs before it returns 0x{before_return:x}"
    );
}

/// The operating system's own thread id: `GetCurrentThreadId` on Windows, and 0 elsewhere, where the handler this
/// module formats for does not run. No allocation and no lock, so a vectored exception handler may call it.
#[cfg(windows)]
pub fn thread_id() -> u32 {
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
    }
    // SAFETY: no arguments, no memory, and the value is the calling thread's own id.
    unsafe { GetCurrentThreadId() }
}

#[cfg(not(windows))]
pub fn thread_id() -> u32 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(code: u32, parameters: u32, information: &[usize]) -> String {
        let mut buffer = Buffer::new();
        fault_line(
            &mut buffer,
            code,
            0x7ff6_1000_2000,
            parameters,
            information,
            0x28,
            4242,
        );
        String::from_utf8(buffer.as_bytes().to_vec()).unwrap()
    }

    #[test]
    fn an_access_violation_names_the_kind_and_the_address() {
        let text = line(ACCESS_VIOLATION, 2, &[0, 0x28]);
        assert_eq!(
            text,
            "jni: fault: code 0xc0000005, instruction at 0x7ff610002000, read of address 0x28, %fs base read inside the handler 0x28, on thread 4242\n"
        );
    }

    #[test]
    fn the_line_names_the_thread_the_handler_ran_on() {
        // The question a lost %fs asks is which thread, so the thread id is part of the line and not an extra one:
        // a handler that printed it separately could be interleaved with another thread's output (entry 559).
        assert!(line(ACCESS_VIOLATION, 2, &[0, 0x28]).contains(", on thread 4242"));
        assert!(!line(ACCESS_VIOLATION, 2, &[0, 0x28]).contains("thread 0,"));
    }

    #[test]
    fn a_write_and_an_execute_are_named() {
        assert!(line(ACCESS_VIOLATION, 2, &[1, 0x1000]).contains("write of address 0x1000"));
        assert!(line(ACCESS_VIOLATION, 2, &[8, 0x1000]).contains("execute of address 0x1000"));
    }

    #[test]
    fn a_record_without_two_parameters_says_so() {
        let text = line(ACCESS_VIOLATION, 0, &[]);
        assert!(text.contains("no access address reported"));
        let other = line(0x8000_0003, 2, &[0, 0x28]);
        assert!(other.contains("no access address reported"));
    }

    #[test]
    fn the_buffer_drops_what_does_not_fit_instead_of_failing() {
        let mut buffer = Buffer::new();
        for _ in 0..100 {
            let _ = write!(buffer, "0123456789");
        }
        assert_eq!(buffer.as_bytes().len(), 512);
    }
}
