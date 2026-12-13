//! Map a shared object with our own loader and run its entry point through the ARM64 interpreter.
//!
//! usage: elfrun <file> <base-hex> <stop-hex> [--entry <hex>] [--allow-deferred]
//!
//! The image is mapped at `base`, so a run at a base that is not zero is what tells an address from an offset.
//! A relocation that names a symbol the object does not define is deferred; this runner refuses to execute an
//! image that has one unless `--allow-deferred` says otherwise, because an unresolved import is a jump to
//! whatever the slot holds, and that is a wrong answer rather than a missing feature.
//!
//! This is the first place the loader and the interpreter meet: the image the loader builds is handed to the
//! interpreter as its memory, the program counter starts at the file's own `e_entry`, the link register is set to
//! a stop address inside the image, and the run stops when the program counter reaches it. What it reports is
//! the return value and the step count, so a wrong entry or a wrong relocation shows up as a wrong answer.

use anyandroid_arm64::{Machine, Trap};
use std::collections::VecDeque;

/// Where a traced import is bound: one four-byte slot per name, far outside any image this example maps.
const SHIM_BASE: u64 = 0xffff_0000;

/// The heap the allocator shims hand out. It is inside the machine's flat memory and outside every image this
/// example maps, so a fixture's pointers are real addresses in the guest's own space.
/// Where a `dl_iterate_phdr` callback returns to, so the runner can read its answer and carry on.
const CALLBACK_RETURN: u64 = 0xfffe_fff0;
/// Where the second, deliberate miss query returns to: the same callback, an address outside the image.
const CALLBACK_MISS_RETURN: u64 = 0xfffe_fff8;
/// An address no part of this image occupies, used for the miss query.
const OUTSIDE_IMAGE: u64 = 0x1000_0000;
/// Where the `dl_phdr_info` this runner describes is written: inside the machine's memory, outside the image and
/// outside the heap.
const INFO_AT: u64 = 0x1fff_f000;
/// Where an object import that this runner can serve gets its storage: a zeroed word the guest reads as the value
/// of the symbol. A function import gets a slot; an object import needs a pointer to an object, which is a different
/// thing and is kept apart here (docs/DECISIONS.md entry 214).
const OBJECT_AT: u64 = 0x1fff_e000;

const HEAP_BASE: u64 = 0x2000_0000;
/// The top of the stack this runner gives the guest. It is a megabyte of zeroed memory between the image and the
/// heap, well clear of both: a guest that unwinds needs room for libunwind's own frames, and a stack that starts
/// just above the image runs off the bottom of the address space as soon as a deep call arrives
/// (docs/DECISIONS.md entry 216).
const STACK_TOP: u64 = 0x1010_0000;
/// A JavaVM this runner can hand a library, and the two tables behind it. The JavaVM is one pointer to a table of
/// function pointers; the table's entry 6 is GetEnv, which is the first thing a library's JNI_OnLoad calls. The
/// environment it hands back is a second table, and every entry in it is a slot this runner stops on by name
/// (docs/DECISIONS.md entry 222).
const JAVA_VM_AT: u64 = 0x1fff_d000;
const JNI_INVOKE_TABLE_AT: u64 = 0x1fff_d100;
const JNI_ENV_TABLE_AT: u64 = 0x1fff_d200;
/// The environment a JavaVM hands out is a pointer to a table, not the table itself, so the runner keeps a slot
/// holding the table's address and hands the slot out.
const JNI_ENV_SLOT_AT: u64 = 0x1fff_c000;
/// The slots the tables' entries point at: one address per JNI function index, so a call names itself. The two
/// tables get separate ranges so an environment call cannot be mistaken for an invoke call.
const JNI_ENV_STUB_BASE: u64 = 0xfffe_0000;
const JNI_INVOKE_STUB_BASE: u64 = 0xfffd_0000;
/// The one JNI call this runner answers: GetEnv, which returns JNI_OK and writes the environment pointer.
const JNI_GETENV_SLOT: u64 = JNI_INVOKE_STUB_BASE + 0x800;
/// The environment table's length, from the one file that holds it (docs/DECISIONS.md entry 364): this runner and
/// `crates/native`'s environment both include `crates/native/src/jni_entries.rs` by path, so the two cannot
/// disagree about how long the table is without the number changing in one place.
#[path = "../../native/src/jni_entries.rs"]
mod jni_entries;
const JNI_ENV_ENTRIES: u64 = jni_entries::ENTRIES as u64;
/// The one class this runner provides, when --jni-class names it: a record in guest memory holding a pointer to the
/// name the guest asked for, so the handle a library gets back stands for a class this runner can account for.
const JNI_CLASS_AT: u64 = 0x1fff_c800;
/// The references this runner has issued: one sixteen-byte record per handle, so a handle is an address the guest
/// can pass back and the runner can find again. A deleted reference stays in the list with its live flag cleared,
/// which is what makes a use after delete a finding rather than a crash (docs/DECISIONS.md entry 233).
const JNI_REF_BASE: u64 = 0x1fff_b000;
const JNI_REF_LIMIT: usize = 256;
const JNI_REF_LOCAL: u8 = 1;
const JNI_REF_GLOBAL: u8 = 2;

/// The reference table behind the environment's reference calls.
#[derive(Default)]
struct Refs {
    /// handle, kind, live
    issued: Vec<(u64, u8, bool)>,
}

impl Refs {
    /// Hand out a handle for a target and write its record into guest memory.
    fn issue(&mut self, mem: &mut [u8], target: u64, kind: u8) -> Option<u64> {
        if self.issued.len() >= JNI_REF_LIMIT {
            return None;
        }
        let at = JNI_REF_BASE + (self.issued.len() as u64) * 16;
        let start = usize::try_from(at).ok()?;
        mem.get_mut(start..start + 8)?
            .copy_from_slice(&target.to_le_bytes());
        let mut record = [0u8; 8];
        record[0] = kind;
        mem.get_mut(start + 8..start + 16)?.copy_from_slice(&record);
        self.issued.push((at, kind, true));
        Some(at)
    }

    /// Whether a handle names a reference this runner issued and has not deleted.
    fn is_live(&self, handle: u64) -> bool {
        self.issued.iter().any(|(h, _, live)| *h == handle && *live)
    }

    /// The kind of a handle this runner issued, and whether it is still live.
    fn kind_of(&self, handle: u64) -> Option<(u8, bool)> {
        self.issued
            .iter()
            .find(|(h, _, _)| *h == handle)
            .map(|(_, kind, live)| (*kind, *live))
    }

    /// Mark a handle deleted. The answer is false when the handle was never issued or was already deleted.
    fn delete(&mut self, handle: u64) -> bool {
        match self
            .issued
            .iter_mut()
            .find(|(h, _, live)| *h == handle && *live)
        {
            Some(entry) => {
                entry.2 = false;
                true
            }
            None => false,
        }
    }
}
const HEAP_END: u64 = 0x2001_0000;

/// The imports this runner serves itself, over the guest's own memory. Each is a real implementation: a name in
/// this list gets the behaviour the C library promises, and a name outside it is a trap by name rather than a zero.
/// Nothing here invents a value the fixture could not have computed.
fn read_cstr(mem: &[u8], at: u64) -> Option<String> {
    let start = usize::try_from(at).ok()?;
    let mut end = start;
    while *mem.get(end)? != 0 {
        end += 1;
        if end - start > 4096 {
            return None;
        }
    }
    Some(String::from_utf8_lossy(&mem[start..end]).into_owned())
}

/// What a shim hands back to the runner's loop: where a returning callback resumes, which callback it was, the
/// data pointer it was given, and the two values the miss query needs to put the guest's own target back.
#[derive(Default)]
struct Handoff {
    resume: u64,
    callback_at: u64,
    callback_data: u64,
    real_target: u64,
    cursor_target: usize,
}

fn serve(
    machine: &mut Machine,
    name: &str,
    heap: &mut u64,
    base: u64,
    handoff: &mut Handoff,
    properties: &[(String, String)],
    files: &[String],
) -> Option<u64> {
    let mut mem = machine.mem.borrow_mut();
    let arg = |index: usize| machine.x[index];
    let bytes = |at: u64, len: usize| -> Option<Vec<u8>> {
        let start = usize::try_from(at).ok()?;
        mem.get(start..start.checked_add(len)?).map(|s| s.to_vec())
    };
    match name {
        "malloc" | "aligned_alloc" => {
            // a bump allocator: real memory the fixture owns, handed out in order, and never reused
            let (size, align) = if name == "malloc" {
                (arg(0), 16)
            } else {
                (arg(1), arg(0).max(16))
            };
            let start = (*heap + align - 1) & !(align - 1);
            let end = start.checked_add(size)?;
            if end > HEAP_END {
                return Some(0);
            }
            *heap = end;
            Some(start)
        }
        "realloc" => {
            let (from, size) = (arg(0), arg(1));
            let start = (*heap + 15) & !15;
            let end = start.checked_add(size)?;
            if end > HEAP_END {
                return Some(0);
            }
            *heap = end;
            if from != 0 {
                let count = size as usize;
                let source = bytes(from, count)?;
                let at = usize::try_from(start).ok()?;
                mem.get_mut(at..at.checked_add(count)?)?
                    .copy_from_slice(&source);
            }
            Some(start)
        }
        "free" => Some(0),
        "fflush" => {
            // The stream this runner hands the guest is a zeroed word, so there is nothing to flush and zero is
            // the answer a caller that checks the result needs. The line is printed so the answer is visible.
            println!("shim: fflush returns 0: the stream this runner serves holds nothing");
            Some(0)
        }
        // The unwinder asks for a symbol that names a program counter. This runner carries no symbol table for the
        // guest, and zero is what the C library answers for "not found", so the unwinder falls back to the address
        // rather than to a name it would have to invent. The line is printed so the answer is visible in the log.
        "dl_iterate_phdr" => {
            // The callback takes (info, size, data): the info goes in x0, its size in x1, and the data the caller
            // passed to dl_iterate_phdr in x2. The descriptor names this image's own program headers, which is
            // what lets the unwinder find the FDEs it is looking for.
            let callback = machine.x[0];
            let data = machine.x[1];
            let phoff = u64::from_le_bytes(mem[0x20..0x28].try_into().ok()?);
            let phentsize = u16::from_le_bytes(mem[0x36..0x38].try_into().ok()?) as u64;
            let phnum = u16::from_le_bytes(mem[0x38..0x3a].try_into().ok()?) as u64;
            let _ = phentsize;
            let info = INFO_AT as usize;
            let fields: [u64; 4] = [base, 0, base.wrapping_add(phoff), phnum];
            for (index, value) in fields.iter().enumerate() {
                mem.get_mut(info + index * 8..info + index * 8 + 8)?
                    .copy_from_slice(&value.to_le_bytes());
            }
            handoff.resume = machine.x[30];
            handoff.callback_at = callback;
            handoff.callback_data = data;
            // The miss is asked first, for an address outside the image, and the address the guest asked about
            // is put back before the second call: the hit is then the last thing the callback writes into the
            // cursor, so nothing this runner does is left in the state the unwinder reads
            // (docs/DECISIONS.md entry 214).
            let target = usize::try_from(data).ok()?.checked_add(16)?;
            let asked = mem.get(target..target + 8)?.to_vec();
            handoff.real_target = u64::from_le_bytes(asked.clone().try_into().ok()?);
            mem.get_mut(target..target + 8)?
                .copy_from_slice(&OUTSIDE_IMAGE.to_le_bytes());
            handoff.cursor_target = target;
            machine.x[0] = INFO_AT;
            machine.x[1] = 64;
            machine.x[2] = data;
            machine.x[30] = CALLBACK_MISS_RETURN;
            machine.pc = callback;
            Some(u64::MAX)
        }
        "fprintf" | "vfprintf" => {
            // The unwinder's diagnostic path formats a message and writes it to stderr. This runner cannot format
            // a guest's arguments the way a C library would, but the format string is the diagnostic, so it is read
            // out of guest memory and printed as the guest wrote it. The count returned is the format's length,
            // which is what a caller that only checks for a negative answer needs.
            let format = arg(1);
            let text = read_cstr(&mem, format)?;
            // The two arguments the unwinder's own log format takes are strings: print them when they point at
            // memory, so the message is the guest's and not this runner's paraphrase of it.
            let first = read_cstr(&mem, arg(2)).unwrap_or_default();
            let second = read_cstr(&mem, arg(3)).unwrap_or_default();
            println!("guest diagnostic: {text} | {first} | {second}");
            Some(text.len() as u64)
        }
        "dlsym" | "dladdr" => {
            println!("shim: {name} returns 0: this runner has no symbol table for the guest");
            Some(0)
        }
        "memset" => {
            let (at, value, count) = (arg(0), arg(1) as u8, arg(2) as usize);
            let start = usize::try_from(at).ok()?;
            mem.get_mut(start..start.checked_add(count)?)?.fill(value);
            Some(at)
        }
        "memcpy" | "memmove" => {
            let (at, from, count) = (arg(0), arg(1), arg(2) as usize);
            let source = bytes(from, count)?;
            let start = usize::try_from(at).ok()?;
            mem.get_mut(start..start.checked_add(count)?)?
                .copy_from_slice(&source);
            Some(at)
        }
        "__system_property_get" => {
            // bionic's contract: the value is copied into the caller's buffer and its length returned, and a name
            // that is not found writes an empty string and returns 0. The names and values are the caller's own
            // list, so no host property and no built-in answer takes part (docs/DECISIONS.md entry 232).
            let (name_at, buf) = (arg(0), arg(1));
            let key = read_cstr(&mem, name_at)?;
            let start = usize::try_from(buf).ok()?;
            match properties.iter().find(|(k, _)| *k == key) {
                Some((_, value)) => {
                    let out = value.as_bytes();
                    let end = start.checked_add(out.len())?;
                    mem.get_mut(start..end)?.copy_from_slice(out);
                    mem.get_mut(end..end + 1)?[0] = 0;
                    println!(
                        "property: __system_property_get(\"{key}\") answered \"{value}\", {} bytes",
                        out.len()
                    );
                    Some(out.len() as u64)
                }
                None => {
                    mem.get_mut(start..start.checked_add(1)?)?[0] = 0;
                    println!(
                        "property: __system_property_get(\"{key}\") is not in this runner's guest list, \
                         answered \"\", 0 bytes"
                    );
                    Some(0)
                }
            }
        }
        "atoi" => {
            // The C library's conversion: leading white space, an optional sign, then digits until the first
            // character that is not one, and zero when there is no digit at all.
            let text = read_cstr(&mem, arg(0))?;
            let bytes = text.as_bytes();
            let mut i = 0;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let mut sign = 1i64;
            if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
                if bytes[i] == b'-' {
                    sign = -1;
                }
                i += 1;
            }
            let mut value: i64 = 0;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                value = value
                    .saturating_mul(10)
                    .saturating_add(i64::from(bytes[i] - b'0'));
                i += 1;
            }
            let answer = sign * value;
            println!("shim: atoi(\"{text}\") returns {answer}");
            Some((answer as u32) as u64)
        }
        "access" => {
            // Only the zero/non-zero answer is modelled, against the paths the caller configured: zero when the
            // path is in the guest's list and -1 when it is not, which is what a caller tests
            // (docs/DECISIONS.md entry 232).
            let path = read_cstr(&mem, arg(0))?;
            let present = files.contains(&path);
            // A C int, so the failure answer is 0xffff_ffff and not a sign-extended 0xffff_ffff_ffff_ffff: the
            // latter is the value this runner uses to mean a shim that moved the machine itself, and a shim that
            // returned it would leave the loop standing on its own slot. The first version did exactly that and
            // the run hung (docs/DECISIONS.md entry 232).
            let answer: i64 = if present { 0 } else { -1 };
            println!(
                "shim: access(\"{path}\", {}) returns {answer}: the path is {} in this runner's guest list",
                arg(1),
                if present { "present" } else { "absent" }
            );
            Some((answer as u32) as u64)
        }
        "memchr" => {
            let (at, value, count) = (arg(0), arg(1) as u8, arg(2) as usize);
            let hay = bytes(at, count)?;
            Some(match hay.iter().position(|b| *b == value) {
                Some(index) => at + index as u64,
                None => 0,
            })
        }
        "strlen" => {
            let mut at = arg(0);
            let mut len = 0u64;
            loop {
                let byte = *mem.get(usize::try_from(at).ok()?)?;
                if byte == 0 {
                    break;
                }
                len += 1;
                at += 1;
            }
            Some(len)
        }
        "strcmp" => {
            let (mut a, mut b) = (arg(0), arg(1));
            loop {
                let left = *mem.get(usize::try_from(a).ok()?)?;
                let right = *mem.get(usize::try_from(b).ok()?)?;
                if left != right || left == 0 {
                    return Some((left as i64 - right as i64) as u64);
                }
                a += 1;
                b += 1;
            }
        }
        "bcmp" => {
            let (a, b, count) = (arg(0), arg(1), arg(2) as usize);
            let left = bytes(a, count)?;
            let right = bytes(b, count)?;
            Some(if left == right { 0 } else { 1 })
        }
        _ => None,
    }
}
use anyandroid_loader::elf::Object;
use anyandroid_loader::image::{Image, TlsContext};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: elfrun <file> <base-hex> <stop-hex> [--entry <hex>] [--allow-deferred]");
        return ExitCode::from(2);
    }
    let bytes = match std::fs::read(&args[1]) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("elfrun: cannot read {}: {e}", args[1]);
            return ExitCode::from(1);
        }
    };
    let base = match u64::from_str_radix(args[2].trim_start_matches("0x"), 16) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("elfrun: base {} is not hex: {e}", args[2]);
            return ExitCode::from(1);
        }
    };
    let entry_override = match args.iter().position(|a| a == "--entry") {
        Some(at) => match args
            .get(at + 1)
            .and_then(|v| u64::from_str_radix(v.trim_start_matches("0x"), 16).ok())
        {
            Some(v) => Some(v),
            None => {
                eprintln!("elfrun: --entry needs a hex offset");
                return ExitCode::from(1);
            }
        },
        None => None,
    };
    let allow_deferred = args.iter().any(|a| a == "--allow-deferred");
    // --import name=0xaddress, repeatable: the caller says what an import is, and anything it does not name stays
    // deferred and is reported by name rather than guessed at.
    let mut bindings: Vec<(String, u64)> = Vec::new();
    for (at, arg) in args.iter().enumerate() {
        if arg != "--import" {
            continue;
        }
        let value = args.get(at + 1).cloned().unwrap_or_default();
        match value.split_once('=') {
            Some((name, address)) => {
                match u64::from_str_radix(address.trim_start_matches("0x"), 16) {
                    Ok(address) => bindings.push((name.to_string(), address)),
                    Err(e) => {
                        eprintln!("elfrun: --import {value} has no hex address: {e}");
                        return ExitCode::from(2);
                    }
                }
            }
            None => {
                eprintln!("elfrun: --import needs name=0xaddress, not {value}");
                return ExitCode::from(2);
            }
        }
    }
    // --property name=value and --file path, both repeatable: the guest's own property list and the paths its
    // access() calls see. Nothing here reads the host's properties, and a name or path the caller did not list is
    // answered as missing rather than as a success (docs/DECISIONS.md entry 232).
    let mut properties: Vec<(String, String)> = Vec::new();
    let mut files: Vec<String> = Vec::new();
    for (at, arg) in args.iter().enumerate() {
        let next = args.get(at + 1).cloned().unwrap_or_default();
        match arg.as_str() {
            "--property" => match next.split_once('=') {
                Some((name, value)) => properties.push((name.to_string(), value.to_string())),
                None => {
                    eprintln!("elfrun: --property needs name=value, not {next}");
                    return ExitCode::from(2);
                }
            },
            "--file" => files.push(next),
            _ => {}
        }
    }
    let tls_offset = args
        .iter()
        .position(|a| a == "--tls")
        .and_then(|at| args.get(at + 1))
        .and_then(|v| u64::from_str_radix(v.trim_start_matches("0x"), 16).ok());
    let stop = match u64::from_str_radix(args[3].trim_start_matches("0x"), 16) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("elfrun: stop {} is not hex: {e}", args[3]);
            return ExitCode::from(1);
        }
    };
    let object = match Object::parse_any(bytes) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("elfrun: {} was refused: {e:?}", args[1]);
            return ExitCode::from(1);
        }
    };
    let mut image = Image::map_at(&object, base);
    let outcome = image.apply(&object);
    println!(
        "mapped {} bytes at base {:#x}, relative {} absolute {} deferred {}",
        image.bytes.len(),
        image.base,
        outcome.relative,
        outcome.absolute,
        outcome.deferred
    );
    if outcome.descriptors > 0 {
        let context = tls_offset.map(|offset| TlsContext {
            block_offset: offset,
        });
        match image.apply_descriptors(&object, context.as_ref()) {
            Ok(applied) => println!(
                "thread-local descriptors applied {applied}, thread pointer {:#x}",
                0x1000
            ),
            Err(e) => {
                eprintln!("elfrun: {} was refused: {e:?}", args[1]);
                return ExitCode::from(1);
            }
        }
    }
    // --trace-imports binds every import the object does not define to its own slot, so a run reaches the first one
    // it actually calls and stops there by name. The default stays strict: an unbound import refuses the run.
    let trace = args.iter().any(|a| a == "--trace-imports");
    // --ring N keeps the last N steps of the run and prints them where a diagnostic or a trap ends it, so a failure
    // deep inside a third-party object can be read back without a trace of the whole run (docs/DECISIONS.md
    // entry 215). --dump AT:LEN prints a region of the machine's memory, which is how the loaded metadata is
    // compared with the file it came from.
    let ring_len = args
        .iter()
        .position(|a| a == "--ring")
        .and_then(|index| args.get(index + 1))
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    // --watch PC prints the registers and the memory a given instruction is looking at, once, when the run reaches
    // it. It is how a failure inside a third-party object is pinned to a byte and an address without a trace of the
    // whole run (docs/DECISIONS.md entry 215).
    let watch: Vec<u64> = args
        .iter()
        .filter_map(|a| a.strip_prefix("--watch="))
        .filter_map(|value| u64::from_str_radix(value.trim_start_matches("0x"), 16).ok())
        .collect();
    // --sp-guard prints the first step at which the stack pointer leaves the range this runner gives it, with the
    // ring that leads up to it. A guest stack that walks off is a single instruction to find, not a hunt
    // (docs/DECISIONS.md entry 216).
    let sp_guard = args.iter().any(|a| a == "--sp-guard");
    let jni = args.iter().any(|a| a == "--jni");
    // The one class FindClass answers for. Without it every lookup misses, which is the control.
    let mut refs = Refs::default();
    let jni_class = args
        .iter()
        .position(|a| a == "--jni-class")
        .and_then(|index| args.get(index + 1))
        .cloned();
    let dumps: Vec<(u64, usize)> = args
        .iter()
        .filter_map(|a| a.strip_prefix("--dump="))
        .filter_map(|spec| {
            let (at, len) = spec.split_once(':')?;
            Some((
                u64::from_str_radix(at.trim_start_matches("0x"), 16).ok()?,
                len.parse::<usize>().ok()?,
            ))
        })
        .collect();
    let arg0 = args
        .iter()
        .position(|a| a == "--arg0")
        .and_then(|at| args.get(at + 1))
        .and_then(|v| u64::from_str_radix(v.trim_start_matches("0x"), 16).ok())
        .unwrap_or(0);
    let mut unbound: Vec<String> = Vec::new();
    let mut shims: Vec<String> = Vec::new();
    if trace {
        let (_, deferred) = match image.bind_imports(&object, &bindings) {
            Ok(pair) => pair,
            Err(e) => {
                eprintln!("elfrun: {} was refused: {e:?}", args[1]);
                return ExitCode::from(1);
            }
        };
        shims = deferred;
        // An object import is a symbol whose type is STT_OBJECT: the guest loads the symbol's value and reads it as
        // data, so a trampoline address would be dereferenced. Only `stderr` is served here, because it is what the
        // unwinder's own diagnostic path reads; every other object import stays a slot and traps by name.
        let object_names: Vec<String> = shims
            .iter()
            .filter(|name| {
                object
                    .symbols
                    .iter()
                    .any(|symbol| &symbol.name == *name && symbol.kind == 1)
            })
            .cloned()
            .collect();
        let mut bindings: Vec<(String, u64)> = Vec::new();
        let mut served_objects = 0u64;
        for (index, name) in shims.iter().enumerate() {
            if object_names.contains(name) {
                if name == "stderr" {
                    let at = OBJECT_AT + served_objects * 8;
                    served_objects += 1;
                    bindings.push((name.clone(), at));
                    println!("object import {name} served at {at:#x}, a zeroed word the guest reads as its FILE");
                    continue;
                }
                println!("object import {name} is not served: it stays a slot and traps by name");
            }
            bindings.push((name.clone(), SHIM_BASE + index as u64 * 4));
        }
        let _ = served_objects;
        if let Err(e) = image.bind_imports(&object, &bindings) {
            eprintln!("elfrun: {} was refused: {e:?}", args[1]);
            return ExitCode::from(1);
        }
        println!("tracing {} imports at {SHIM_BASE:#x}", shims.len());
    }
    if !trace {
        match image.bind_imports(&object, &bindings) {
            Ok((bound, deferred)) => {
                unbound = deferred;
                if bound > 0 || !unbound.is_empty() {
                    println!(
                        "imports bound {bound}, still deferred {}: {}",
                        unbound.len(),
                        unbound.join(" ")
                    );
                }
            }
            Err(e) => {
                eprintln!("elfrun: {} was refused: {e:?}", args[1]);
                return ExitCode::from(1);
            }
        }
    }
    if !unbound.is_empty() && !allow_deferred {
        println!(
            "refused: {} relocation(s) name a symbol this object does not define, so executing it would jump to whatever the slot holds",
            unbound.len()
        );
        return ExitCode::from(3);
    }
    let entry = image.base.wrapping_add(
        entry_override
            .unwrap_or(object.entry)
            .wrapping_sub(image.lowest),
    );
    let stop = image.base.wrapping_add(stop.wrapping_sub(image.lowest));
    println!("entry {entry:#x} stop {stop:#x}");
    if (stop.wrapping_sub(image.base)) as usize >= image.bytes.len() {
        eprintln!("elfrun: the stop address is outside the image");
        return ExitCode::from(1);
    }
    // The interpreter's memory starts at address zero, so an image mapped at a base is placed at that base in a
    // buffer that reaches it: that is what makes a run at a nonzero base meaningful rather than a fault.
    let mut memory = vec![0u8; image.base as usize + image.bytes.len()];
    memory[image.base as usize..].copy_from_slice(&image.bytes);
    let mut machine = Machine::new(memory);
    {
        // The memory reaches the heap's end whatever the mode: the stack and the heap both live above the image,
        // and a guest that allocates or unwinds has to find them there.
        let mut bytes = machine.mem.borrow_mut();
        if bytes.len() < HEAP_END as usize {
            bytes.resize(HEAP_END as usize, 0);
        }
    }
    if jni {
        // The JavaVM is one indirection above its table, which is what a library's JNI_OnLoad reads first. GetEnv
        // is answered; every other invoke entry and every environment entry stops the run by name.
        let mut bytes = machine.mem.borrow_mut();
        let put = |bytes: &mut Vec<u8>, at: u64, value: u64| {
            let start = at as usize;
            if let Some(slot) = bytes.get_mut(start..start + 8) {
                slot.copy_from_slice(&value.to_le_bytes());
            }
        };
        put(&mut bytes, JAVA_VM_AT, JNI_INVOKE_TABLE_AT);
        put(&mut bytes, JNI_ENV_SLOT_AT, JNI_ENV_TABLE_AT);
        for index in 0..8u64 {
            let entry = if index == 6 {
                JNI_GETENV_SLOT
            } else {
                JNI_INVOKE_STUB_BASE + index * 4
            };
            put(&mut bytes, JNI_INVOKE_TABLE_AT + index * 8, entry);
        }
        for index in 0..JNI_ENV_ENTRIES {
            put(
                &mut bytes,
                JNI_ENV_TABLE_AT + index * 8,
                JNI_ENV_STUB_BASE + index * 4,
            );
        }
        println!(
            "jni: a JavaVM at {JAVA_VM_AT:#x} whose table is at {JNI_INVOKE_TABLE_AT:#x}, GetEnv served, {JNI_ENV_ENTRIES} environment entries that stop the run"
        );
    }
    let mut heap_at = HEAP_BASE;
    let mut handoff = Handoff::default();
    machine.pc = entry;
    machine.x[0] = if jni { JAVA_VM_AT } else { arg0 };
    machine.sp = STACK_TOP;
    if tls_offset.is_some() {
        // A thread pointer is the one thing a descriptor cannot invent: the run reads it back with `mrs`.
        machine.tpidr_el0 = 0x1000;
    }
    machine.x[30] = stop;
    let mut steps = 0usize;
    let mut ring: VecDeque<[u64; 7]> = VecDeque::new();
    let mut sp_fired = false;
    let print_ring = |ring: &VecDeque<[u64; 7]>| {
        println!(
            "ring: the last {} steps before this point, oldest first",
            ring.len()
        );
        for step in ring {
            println!(
                "ring: pc {:#x} x0 {:#x} x1 {:#x} x2 {:#x} x3 {:#x} lr {:#x} sp {:#x}",
                step[0], step[1], step[2], step[3], step[4], step[5], step[6]
            );
        }
    };
    if !dumps.is_empty() {
        let bytes = machine.mem.borrow();
        for (at, len) in &dumps {
            let start = *at as usize;
            let Some(slice) = bytes.get(start..start.saturating_add(*len)) else {
                println!("dump: {at:#x}+{len} is outside the machine's memory");
                continue;
            };
            println!("dump: {at:#x}+{len} is {} bytes:", slice.len());
            for (row, chunk) in slice.chunks(16).enumerate() {
                let hex: Vec<String> = chunk.iter().map(|b| format!("{b:02x}")).collect();
                println!("dump: {:08x} {}", at + row as u64 * 16, hex.join(" "));
            }
        }
    }
    while machine.pc != stop {
        if watch.contains(&machine.pc) {
            println!(
                "watch: pc {:#x} x0 {:#x} x1 {:#x} x2 {:#x} x3 {:#x} x4 {:#x} x5 {:#x} x19 {:#x} x20 {:#x} lr {:#x} v0 {:#x}",
                machine.pc,
                machine.x[0],
                machine.x[1],
                machine.x[2],
                machine.x[3],
                machine.x[4],
                machine.x[5],
                machine.x[19],
                machine.x[20],
                machine.x[30],
                machine.v[0]
            );
            let bytes = machine.mem.borrow();
            let pointed = {
                let start = machine.x[19] as usize;
                bytes
                    .get(start..start + 8)
                    .map(|b| u64::from_le_bytes(b.try_into().unwrap_or_default()))
                    .unwrap_or(0)
            };
            for (label, at) in [
                ("x19", machine.x[19]),
                ("x1", machine.x[1]),
                ("[x19]", pointed),
            ] {
                let start = at as usize;
                if let Some(slice) = bytes.get(start..start.saturating_add(48)) {
                    let hex: Vec<String> = slice.iter().map(|b| format!("{b:02x}")).collect();
                    println!("watch: [{label}] {at:#x} {}", hex.join(" "));
                }
            }
        }
        // The guard watches for a stack pointer that has wrapped into the top half of the address space, which is
        // what a stack that walked off looks like; a stack that simply grows down past 0x1000 is ordinary.
        if sp_guard && !sp_fired && machine.sp >= 0x8000_0000_0000_0000 {
            sp_fired = true;
            println!(
                "sp guard: sp is {:#x} at pc {:#x} after {steps} steps, and this runner's stack starts at 0x1800",
                machine.sp, machine.pc
            );
            if ring_len > 0 {
                print_ring(&ring);
            }
        }
        if ring_len > 0 {
            ring.push_back([
                machine.pc,
                machine.x[0],
                machine.x[1],
                machine.x[2],
                machine.x[3],
                machine.x[30],
                machine.sp,
            ]);
            while ring.len() > ring_len {
                ring.pop_front();
            }
        }
        if trace && (SHIM_BASE..SHIM_BASE + shims.len() as u64 * 4).contains(&machine.pc) {
            let index = ((machine.pc - SHIM_BASE) / 4) as usize;
            let name = shims[index].clone();
            let at = machine.pc;
            match serve(
                &mut machine,
                &name,
                &mut heap_at,
                image.base,
                &mut handoff,
                &properties,
                &files,
            ) {
                Some(u64::MAX) => {
                    println!("shim: {name} at {at:#x} handed the guest's callback its arguments after {steps} steps");
                    continue;
                }
                Some(value) => {
                    println!("shim: {name} at {at:#x} returned {value:#x} after {steps} steps");
                    if name.starts_with("fprintf") && ring_len > 0 {
                        print_ring(&ring);
                    }
                    machine.x[0] = value;
                    machine.pc = machine.x[30];
                    continue;
                }
                None => {
                    println!("trap: {name} at {at:#x} after {steps} steps, which this runner cannot serve");
                    if ring_len > 0 {
                        print_ring(&ring);
                    }
                    return ExitCode::from(4);
                }
            }
        }
        if jni && machine.pc == JNI_GETENV_SLOT {
            // GetEnv(JavaVM*, void** env, jint version): answer JNI_OK and hand back the environment table.
            let out = machine.x[1];
            if let Some(slot) = machine
                .mem
                .borrow_mut()
                .get_mut(out as usize..out as usize + 8)
            {
                slot.copy_from_slice(&JNI_ENV_SLOT_AT.to_le_bytes());
            }
            println!(
                "jni: GetEnv returns JNI_OK with an environment at {JNI_ENV_SLOT_AT:#x}, holding a table at {JNI_ENV_TABLE_AT:#x}, after {steps} steps"
            );
            machine.x[0] = 0;
            machine.pc = machine.x[30];
            continue;
        }
        if jni && (JNI_INVOKE_STUB_BASE..JNI_INVOKE_STUB_BASE + 32).contains(&machine.pc) {
            let index = (machine.pc - JNI_INVOKE_STUB_BASE) / 4;
            let name = match index {
                4 => "AttachCurrentThread",
                5 => "DetachCurrentThread",
                6 => "GetEnv",
                7 => "AttachCurrentThreadAsDaemon",
                _ => "an invoke entry this runner does not serve",
            };
            println!("jni: {name} (invoke index {index}) is not served, and the run stops here after {steps} steps");
            return ExitCode::from(4);
        }
        if jni && (JNI_ENV_STUB_BASE..JNI_ENV_STUB_BASE + JNI_ENV_ENTRIES * 4).contains(&machine.pc)
        {
            // The indices are the ABI's: GetVersion 4, FindClass 6, the exception pair 15 and 16, the
            // references 21 to 23, GetObjectClass 31, the string forms 163 to 170, ExceptionCheck 228. The names
            // come from the table this tree already implements (crates/native/examples/jni.rs) rather than from
            // memory, and the environment is 233 pointers because that is what the interface is
            // (docs/DECISIONS.md entry 223).
            let index = (machine.pc - JNI_ENV_STUB_BASE) / 4;
            let name = match index {
                4 => "GetVersion",
                6 => "FindClass",
                15 => "ExceptionOccurred",
                16 => "ExceptionDescribe",
                17 => "ExceptionClear",
                21 => "NewGlobalRef",
                22 => "DeleteGlobalRef",
                23 => "DeleteLocalRef",
                31 => "GetObjectClass",
                163 => "NewString",
                164 => "GetStringLength",
                167 => "NewStringUTF",
                169 => "GetStringUTFChars",
                228 => "ExceptionCheck",
                _ => "an environment entry",
            };
            if index == 4 {
                println!("jni: GetVersion returns JNI 1.6 after {steps} steps");
                machine.x[0] = 0x0001_0006;
                machine.pc = machine.x[30];
                continue;
            }
            if index == 6 {
                let at = machine.x[1] as usize;
                let asked = machine
                    .mem
                    .borrow()
                    .get(at..at.saturating_add(256))
                    .map(|bytes| {
                        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
                        String::from_utf8_lossy(&bytes[..end]).into_owned()
                    })
                    .unwrap_or_default();
                let provided = jni_class.as_deref() == Some(asked.as_str());
                println!(
                    "jni: FindClass(\"{asked}\") after {steps} steps: {}",
                    if provided {
                        "the class this runner provides"
                    } else {
                        "no class by that name, so the answer is null"
                    }
                );
                if provided {
                    let name_at = machine.x[1];
                    if let Some(slot) = machine
                        .mem
                        .borrow_mut()
                        .get_mut(JNI_CLASS_AT as usize..JNI_CLASS_AT as usize + 8)
                    {
                        slot.copy_from_slice(&name_at.to_le_bytes());
                    }
                    // The class handle is a local reference, so the reference calls can be asked about it: the
                    // handle answered is the reference record, which names the class record.
                    let handle = {
                        let mut mem = machine.mem.borrow_mut();
                        refs.issue(&mut mem, JNI_CLASS_AT, JNI_REF_LOCAL)
                    };
                    machine.x[0] = handle.unwrap_or(JNI_CLASS_AT);
                } else {
                    machine.x[0] = 0;
                }
                machine.pc = machine.x[30];
                continue;
            }
            if index == 21 {
                // NewGlobalRef(env, obj): a global handle for an object that is already a live reference.
                let obj = machine.x[1];
                // A null object is a legal argument and the answer is null: the interface says so, and the pinned
                // object reaches this call with the null that FindClass answered for a class nobody provided
                // (docs/DECISIONS.md entry 233).
                if obj == 0 {
                    println!("jni: NewGlobalRef of null answers null after {steps} steps");
                    machine.x[0] = 0;
                    machine.pc = machine.x[30];
                    continue;
                }
                if !refs.is_live(obj) {
                    println!(
                        "jni: NewGlobalRef of 0x{obj:x}, which is not a live reference this runner issued, \
                         after {steps} steps"
                    );
                    return ExitCode::from(5);
                }
                let handle = {
                    let mut mem = machine.mem.borrow_mut();
                    refs.issue(&mut mem, obj, JNI_REF_GLOBAL)
                };
                match handle {
                    Some(handle) => {
                        println!(
                            "jni: NewGlobalRef of 0x{obj:x} answers 0x{handle:x}, a global reference, after \
                             {steps} steps"
                        );
                        machine.x[0] = handle;
                        machine.pc = machine.x[30];
                        continue;
                    }
                    None => {
                        println!("jni: NewGlobalRef has no room left in this runner's table after {steps} steps");
                        machine.x[0] = 0;
                        machine.pc = machine.x[30];
                        continue;
                    }
                }
            }
            if index == 22 || index == 23 {
                // DeleteGlobalRef and DeleteLocalRef: the handle stops being live, and a handle that was never
                // issued or is already deleted is reported rather than ignored.
                let handle = machine.x[1];
                let want = if index == 22 {
                    JNI_REF_GLOBAL
                } else {
                    JNI_REF_LOCAL
                };
                let (want_name, other_name) = if want == JNI_REF_GLOBAL {
                    ("global", "local")
                } else {
                    ("local", "global")
                };
                if handle == 0 {
                    println!("jni: {name} of null after {steps} steps does nothing");
                    machine.pc = machine.x[30];
                    continue;
                }
                match refs.kind_of(handle) {
                    Some((kind, true)) if kind == want => {
                        refs.delete(handle);
                        println!(
                            "jni: {name}(0x{handle:x}) after {steps} steps: the {want_name} reference is deleted"
                        );
                    }
                    Some((_, true)) => {
                        println!(
                            "jni: {name}(0x{handle:x}) after {steps} steps: the handle is a {other_name} reference and this call takes a {want_name} one, which the interface does not define, so this runner stops"
                        );
                        return ExitCode::from(6);
                    }
                    Some((_, false)) => {
                        println!(
                            "jni: {name}(0x{handle:x}) after {steps} steps: the reference was already deleted, so this runner stops"
                        );
                        return ExitCode::from(5);
                    }
                    None => {
                        println!(
                            "jni: {name}(0x{handle:x}) after {steps} steps: no reference by that handle was issued by this runner, so this runner stops"
                        );
                        return ExitCode::from(5);
                    }
                }
                machine.pc = machine.x[30];
                continue;
            }
            if index == 31 {
                // GetObjectClass(env, obj): the class of a live reference. A handle whose reference was deleted is
                // the case this table exists for, so it is reported and the run stops instead of answering.
                let obj = machine.x[1];
                if obj == 0 {
                    // The interface requires a non-null object here, so answering null would be this runner
                    // inventing a JNI answer for a call JNI does not define. It stops instead
                    // (docs/DECISIONS.md entry 234).
                    println!(
                        "jni: GetObjectClass of null after {steps} steps: the interface requires a non-null object here, so this runner stops rather than answering"
                    );
                    return ExitCode::from(5);
                }
                if !refs.is_live(obj) {
                    println!(
                        "jni: GetObjectClass(0x{obj:x}) after {steps} steps: the reference is not live, so this \
                         runner stops rather than answering for a deleted handle"
                    );
                    return ExitCode::from(5);
                }
                println!(
                    "jni: GetObjectClass(0x{obj:x}) answers the class handle after {steps} steps"
                );
                machine.x[0] = JNI_CLASS_AT;
                machine.pc = machine.x[30];
                continue;
            }
            println!("jni: {name} (environment index {index}) is not served, and the run stops here after {steps} steps");
            return ExitCode::from(4);
        }
        if machine.pc == CALLBACK_MISS_RETURN {
            println!(
                "phdr: asked for {OUTSIDE_IMAGE:#x}, an address outside the image, the same callback answered {}",
                machine.x[0]
            );
            if let Some(slot) = machine
                .mem
                .borrow_mut()
                .get_mut(handoff.cursor_target..handoff.cursor_target + 8)
            {
                slot.copy_from_slice(&handoff.real_target.to_le_bytes());
            }
            machine.x[0] = INFO_AT;
            machine.x[1] = 64;
            machine.x[2] = handoff.callback_data;
            machine.x[30] = CALLBACK_RETURN;
            machine.pc = handoff.callback_at;
            continue;
        }
        if machine.pc == CALLBACK_RETURN {
            let answer = machine.x[0];
            println!("phdr: the callback answered {answer} after {steps} steps");
            machine.pc = handoff.resume;
            machine.x[0] = answer;
            continue;
        }
        steps += 1;
        if steps > 100_000 {
            eprintln!("elfrun: the run did not reach the stop address within 100000 steps");
            return ExitCode::from(1);
        }
        if std::env::var("ELFRUN_TRACE").is_ok() {
            eprintln!(
                "trace pc {:#x} lr {:#x} x0 {:#x}",
                machine.pc, machine.x[30], machine.x[0]
            );
        }
        if let Err(trap) = machine.step() {
            if ring_len > 0 {
                print_ring(&ring);
            }
            match trap {
                Trap::Unimplemented { pc, word } => {
                    eprintln!("TRAP at {pc:#x}: word {word:#08x} is not implemented");
                }
                other => eprintln!("TRAP {other:?}"),
            }
            return ExitCode::from(1);
        }
    }
    println!(
        "stopped at {stop:#x} after {steps} steps, x0 {:#x}",
        machine.x[0]
    );
    ExitCode::SUCCESS
}
