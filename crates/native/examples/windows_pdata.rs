//! What a Windows host's own frames are described by, read from the binary that is running.
//!
//! Item 10 of A4: on Windows our frames are `.pdata` and `UNWIND_INFO`, and a System V unwinder cannot read them. Before
//! teaching an unwinder anything, the row measures what there is to teach: this probe reads its own image, finds the
//! exception directory, counts the `RUNTIME_FUNCTION` entries and decodes the first `UNWIND_INFO` headers, so the number
//! and the shape come from the process the product is built as rather than from a document
//! (docs/DECISIONS.md entry 437).
//!
//! usage: windows_pdata [image]

use std::env;
#[cfg(windows)]
use std::ffi::c_void;

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// How many links a chain may take before the reader stops. A chain that runs deeper is reported rather than followed
/// forever, and a chain that revisits an rva is a cycle and stops at once (docs/DECISIONS.md entry 450).
const MAX_CHAIN: usize = 8;

fn rva_to_offset(sections: &[(u32, u32, u32)], rva: u32) -> Option<usize> {
    for (virtual_address, virtual_size, raw_pointer) in sections {
        if rva >= *virtual_address && rva < virtual_address + virtual_size.max(&0x1000) {
            return Some((raw_pointer + (rva - virtual_address)) as usize);
        }
    }
    None
}

fn main() {
    let image = match env::args().nth(1) {
        Some(path) => path,
        None => match env::current_exe() {
            Ok(path) => path.display().to_string(),
            Err(e) => {
                println!("windows-pdata: the running image could not be named: {e}");
                std::process::exit(2);
            }
        },
    };
    println!("windows-pdata: host {}", std::env::consts::OS);
    let data = match std::fs::read(&image) {
        Ok(data) => data,
        Err(e) => {
            println!("windows-pdata: {image} could not be read: {e}");
            std::process::exit(2);
        }
    };
    println!(
        "windows-pdata: the image is {image}, {} byte(s)",
        data.len()
    );
    let pe = match u32_at(&data, 0x3c) {
        Some(value) => value as usize,
        None => {
            println!("windows-pdata: the image is too short to carry a DOS header");
            std::process::exit(2);
        }
    };
    if data.get(pe..pe + 4) != Some(b"PE\0\0") {
        println!("windows-pdata: {image} is not a PE image, so it has no .pdata to read");
        std::process::exit(2);
    }
    let coff = pe + 4;
    let section_count = match u16_at(&data, coff + 2) {
        Some(value) => value as usize,
        None => std::process::exit(2),
    };
    let optional = coff + 20;
    let magic = match u16_at(&data, optional) {
        Some(value) => value,
        None => std::process::exit(2),
    };
    let directories = if magic == 0x20b {
        optional + 112
    } else {
        optional + 96
    };
    // Data directory 3 is the exception table, which is `.pdata`.
    let exception_rva = match u32_at(&data, directories + 3 * 8) {
        Some(value) => value,
        None => std::process::exit(2),
    };
    let exception_size = match u32_at(&data, directories + 3 * 8 + 4) {
        Some(value) => value,
        None => std::process::exit(2),
    };
    let mut sections = Vec::new();
    let section_table = optional + if magic == 0x20b { 240 } else { 224 };
    for index in 0..section_count {
        let at = section_table + index * 40;
        if let (Some(size), Some(address), Some(raw)) = (
            u32_at(&data, at + 8),
            u32_at(&data, at + 12),
            u32_at(&data, at + 20),
        ) {
            sections.push((address, size, raw));
        }
    }
    if exception_rva == 0 || exception_size == 0 {
        println!("windows-pdata: the image carries no exception directory, so its frames are not described by .pdata");
        std::process::exit(2);
    }
    let entries = exception_size as usize / 12;
    println!(
        "windows-pdata: the exception directory is at rva {exception_rva:#x}, {exception_size} byte(s), {entries} RUNTIME_FUNCTION entr(ies)"
    );
    let base = match rva_to_offset(&sections, exception_rva) {
        Some(offset) => offset,
        None => {
            println!(
                "windows-pdata: the exception directory's rva is in no section this reader maps"
            );
            std::process::exit(2);
        }
    };
    // Every entry is decoded and validated, and the run fails on the first one that breaks a rule rather than printing
    // numbers nobody can check. A prologue longer than the function it belongs to is the check that would have caught the
    // previous decode, which read the UnwindInfoAddress RVA as if it were the header
    // (docs/DECISIONS.md entries 437 and 438).
    let mut prologs: std::collections::BTreeMap<u8, usize> = std::collections::BTreeMap::new();
    let mut code_counts: std::collections::BTreeMap<u8, usize> = std::collections::BTreeMap::new();
    let mut with_frame_register = 0usize;
    // The volume question: which UNWIND_OP operations the image actually uses, counted across every entry
    // (docs/DECISIONS.md entry 440).
    let mut operations: std::collections::BTreeMap<u8, usize> = std::collections::BTreeMap::new();
    let mut decoded = 0usize;
    let mut invalid: Vec<String> = Vec::new();
    let mut semantic: Vec<String> = Vec::new();
    // Entries that chain to another function are counted and reported, not failed: refusing to follow one is a gap in
    // this reader, not a defect in the image (docs/DECISIONS.md entry 443).
    let mut chained = 0usize;
    let mut deepest = 0usize;
    let mut dropped = 0usize;
    let mut mismatched = false;

    for index in 0..entries {
        // Flushed and cleared per entry: appending once after the loop kept only the last entry's messages, so every
        // other rejection was thrown away uncounted and 17 entries vanished without a line
        // (docs/DECISIONS.md entries 443 and 445).
        invalid.append(&mut semantic);
        semantic.clear();
        let at = base + index * 12;
        let (begin, end, unwind_rva) = match (
            u32_at(&data, at),
            u32_at(&data, at + 4),
            u32_at(&data, at + 8),
        ) {
            (Some(begin), Some(end), Some(unwind)) => (begin, end, unwind),
            _ => {
                // The only exit that used to leave no line: an entry whose RUNTIME_FUNCTION triple is not inside the
                // image vanished from the counts and the row still went green (docs/DECISIONS.md entry 444).
                dropped += 1;
                println!(
                    "windows-pdata: entry {index}: its RUNTIME_FUNCTION triple at {at:#x} is not inside the image, so it was not read"
                );
                continue;
            }
        };
        let header = match rva_to_offset(&sections, unwind_rva) {
            Some(offset) => offset,
            None => {
                invalid.push(format!(
                    "entry {index}: unwind rva {unwind_rva:#x} is in no section"
                ));
                continue;
            }
        };
        let (version, flags, prolog, count, frame_register, frame_offset) = match (
            data.get(header),
            data.get(header + 1),
            data.get(header + 2),
            data.get(header + 3),
        ) {
            (Some(byte0), Some(byte1), Some(byte2), Some(byte3)) => (
                byte0 & 0x7,
                byte0 >> 3,
                *byte1,
                *byte2,
                byte3 & 0xf,
                byte3 >> 4,
            ),
            _ => {
                invalid.push(format!(
                    "entry {index}: the unwind header at {header:#x} is outside the image"
                ));
                continue;
            }
        };
        if flags & 0x4 != 0 {
            // UNW_FLAG_CHAININFO: the header's last slots are a RUNTIME_FUNCTION triple naming the function whose codes
            // describe this frame. It is followed, with a depth limit and a cycle refusal, because an emitter that stops
            // at the chain leaves the frame with no unwind info and a throw that crosses it fails
            // (docs/DECISIONS.md entries 443 and 450).
            chained += 1;
            let mut seen = std::collections::BTreeSet::new();
            seen.insert(unwind_rva);
            let mut links = 0usize;
            // The triple is (begin, end, unwind); the third word is the header that describes the frame
            // (docs/DECISIONS.md entry 450).
            let mut next = u32_at(&data, header + 4 + usize::from(count) * 2 + 8);
            loop {
                let Some(rva) = next else {
                    println!("windows-pdata: chain: entry {index} ends at a link that is not inside the image");
                    break;
                };
                if !seen.insert(rva) {
                    println!("windows-pdata: chain: entry {index} cycles back to rva {rva:#x} after {links} link(s), so it was not followed further");
                    break;
                }
                if links == MAX_CHAIN {
                    println!("windows-pdata: chain: entry {index} is deeper than {MAX_CHAIN} link(s), so it was not followed further");
                    break;
                }
                let Some(at) = rva_to_offset(&sections, rva) else {
                    println!("windows-pdata: chain: entry {index} points at rva {rva:#x}, which is not inside the image");
                    break;
                };
                let Some((_, _, further)) = (|| {
                    Some((
                        u32_at(&data, at)?,
                        u32_at(&data, at + 4)?,
                        u32_at(&data, at + 8)?,
                    ))
                })() else {
                    println!("windows-pdata: chain: entry {index} has a link at rva {rva:#x} whose triple is not inside the image");
                    break;
                };
                links += 1;
                let Some(link_header) = rva_to_offset(&sections, further) else {
                    break;
                };
                let Some(link_flags) = data.get(link_header).map(|byte| byte >> 3) else {
                    break;
                };
                if link_flags & 0x4 == 0 {
                    break;
                }
                let Some(link_count) = data.get(link_header + 2).copied() else {
                    break;
                };
                next = u32_at(&data, link_header + 4 + usize::from(link_count) * 2 + 8);
            }
            deepest = deepest.max(links);
            continue;
        }
        if version != 1 && version != 2 {
            invalid.push(format!(
                "entry {index}: unwind version {version} is not 1 or 2"
            ));
            continue;
        }
        let length = end.saturating_sub(begin);
        if u32::from(prolog) > length {
            invalid.push(format!(
                "entry {index}: prologue of {prolog} byte(s) is longer than the function's {length} byte(s)"
            ));
            continue;
        }
        let codes_at = header + 4;
        if data.len() < codes_at + usize::from(count) * 2 {
            invalid.push(format!(
                "entry {index}: {count} unwind code(s) run past the end of the image"
            ));
            continue;
        }
        // The semantic rule: a code's offset is a position inside the prologue, so it cannot be past the prologue's
        // length, and the codes run from the end of the prologue back towards its start (docs/DECISIONS.md entries 440
        // and 443). The first form of this rule added the allocation's size to its offset and compared that sum to the
        // prologue length, which fails on ordinary code - `sub rsp,0x18` at offset 4 is a 24-byte allocation inside a
        // 4-byte prologue and is correct.
        let mut codes = Vec::new();
        // Every slot word read for this entry, codes and data alike, so a rejection carries the bytes it read rather
        // than only the rule it broke (docs/DECISIONS.md entry 447).
        // The whole array, not the slots read so far: a rejection continues before the per-entry code line, so a
        // partial list leaves a reader trusting what happened to be read (docs/DECISIONS.md entry 449).
        let slots: Vec<u16> = (0..usize::from(count))
            .map(|slot| u16_at(&data, codes_at + slot * 2).unwrap_or(0))
            .collect();
        let mut previous_offset: Option<u8> = None;
        let mut code = 0usize;
        while code < usize::from(count) {
            let raw = u16_at(&data, codes_at + code * 2).unwrap_or(0);
            let operation = ((raw >> 8) & 0xf) as u8;
            let offset = (raw & 0xff) as usize;
            let info = (raw >> 12) & 0xf;
            *operations.entry(operation).or_insert(0) += 1;
            if let Some(previous) = previous_offset {
                if offset > usize::from(previous) {
                    semantic.push(format!(
                        "entry {index}: unwind code offsets increase (offset {offset} after {previous})"
                    ));
                    println!(
                        "windows-pdata: evidence: entry {index}: {count} code(s), the array is [{}], and it read codes [{}]",
                        slots
                            .iter()
                            .map(|word| format!("{word:#06x}"))
                            .collect::<Vec<_>>()
                            .join(" "),
                        codes.join("; ")
                    );
                    break;
                }
            }
            previous_offset = Some(offset as u8);
            // The position rule covers every code, not only the allocating ones: a code's offset is a position inside
            // the prologue, whatever the operation (docs/DECISIONS.md entry 444).
            if offset > usize::from(prolog) {
                semantic.push(format!(
                    "entry {index}: the code at offset {offset} lies past the prologue's {prolog} byte(s)"
                ));
                println!(
                    "windows-pdata: evidence: entry {index}: {count} code(s), the array is [{}], and it read codes [{}]",
                    slots
                        .iter()
                        .map(|word| format!("{word:#06x}"))
                        .collect::<Vec<_>>()
                        .join(" "),
                    codes.join("; ")
                );
                break;
            }
            let allocation = match (operation, info) {
                (0x2, info) => Some(usize::from(info) * 8 + 8),
                (0x1, 0) => {
                    u16_at(&data, codes_at + (code + 1) * 2).map(|raw| usize::from(raw) * 8)
                }
                (0x1, 1) => u32_at(&data, codes_at + (code + 1) * 2).map(|raw| raw as usize),
                _ => None,
            };
            if let Some(allocation) = allocation {
                let _ = allocation;
                code += match (operation, info) {
                    (0x1, 0) => 1,
                    (0x1, 1) => 2,
                    _ => 0,
                };
            }
            codes.push(format!("offset {offset} op {operation:#x} info {info:#x}"));
            // The operations that carry a value in the following slot(s) consume them, exactly as the translator does:
            // SAVE_NONVOL and SAVE_XMM128 and EPILOG take one, SAVE_NONVOL_FAR and SAVE_XMM128_FAR take two. Reading a
            // data slot as a code was what made 17 real entries fail the descending rule, because the slot's low byte is
            // a save offset in 8- or 16-byte units and lands after a smaller code offset
            // (docs/DECISIONS.md entry 443).
            code += match operation {
                0x4 | 0x6 | 0x8 => 1,
                0x5 | 0x9 => 2,
                _ => 0,
            };
            code += 1;
        }
        if !semantic.is_empty() {
            continue;
        }
        decoded += 1;
        *prologs.entry(prolog).or_insert(0) += 1;
        *code_counts.entry(count).or_insert(0) += 1;
        if frame_register != 0 {
            with_frame_register += 1;
        }
        if index < 3 || !invalid.is_empty() {
            println!(
                "windows-pdata: entry {index}: {begin:#x}..{end:#x} ({length} byte(s)), version {version}, flags {flags:#x}, prolog {prolog} byte(s), {count} code(s), frame register {frame_register} offset {frame_offset}, codes [{}]",
                codes.join("; ")
            );
        }
    }
    invalid.append(&mut semantic);
    // The readings print before any failure exit: a red row that has read the table should still say what the table
    // contains, and the histogram is the number the translator needs (docs/DECISIONS.md entry 443).
    if !invalid.is_empty() {
        for line in &invalid {
            println!("windows-pdata: FAILED: {line}");
        }
    }
    println!("windows-pdata: decoded and validated {decoded} of {entries} entr(ies)");
    println!("windows-pdata: {chained} entr(ies) chain to another RUNTIME_FUNCTION (UNW_FLAG_CHAININFO); the deepest chain took {deepest} link(s)");
    // The three counts have to add up to the table, so an entry cannot disappear between them
    // (docs/DECISIONS.md entry 444).
    println!(
        "windows-pdata: table of {entries}: {decoded} decoded, {chained} chained, {dropped} dropped, {} not read as codes",
        invalid.len()
    );
    if decoded + chained + dropped + invalid.len() != entries {
        // A FAILED line that leaves the process successful is a printed opinion: the mismatch sets the exit status
        // (docs/DECISIONS.md entry 445).
        println!(
            "windows-pdata: FAILED: the counts do not reconcile: {decoded} decoded + {chained} chained + {dropped} dropped + {} rejected is not {entries}",
            invalid.len()
        );
        mismatched = true;
    }
    println!(
        "windows-pdata: {} distinct prologue size(s), {} distinct code count(s), {with_frame_register} with a frame register",
        prologs.len(),
        code_counts.len()
    );
    let prolog_list: Vec<String> = prologs
        .iter()
        .map(|(size, count)| format!("{size}:{count}"))
        .collect();
    let code_list: Vec<String> = code_counts
        .iter()
        .map(|(size, count)| format!("{size}:{count}"))
        .collect();
    println!(
        "windows-pdata: prologue sizes (size:count) {}",
        prolog_list.join(" ")
    );
    println!(
        "windows-pdata: code counts (count:entries) {}",
        code_list.join(" ")
    );
    let operation_list: Vec<String> = operations
        .iter()
        .map(|(operation, count)| format!("op{operation}:{count}"))
        .collect();
    println!(
        "windows-pdata: {} distinct unwind operation(s) across the table: {}",
        operations.len(),
        operation_list.join(" ")
    );
    // What the host itself can see of its own stack, which is the frame count the .pdata table would have to describe.
    // `RtlCaptureStackBackTrace` is the Windows API for it; on another host this line says what is missing rather than
    // failing to link (docs/DECISIONS.md entry 438).
    #[cfg(windows)]
    {
        extern "system" {
            fn RtlCaptureStackBackTrace(
                frames_to_skip: u32,
                frames_to_capture: u32,
                back_trace: *mut *mut c_void,
                back_trace_hash: *mut u32,
            ) -> u16;
        }
        let mut frames: [*mut std::ffi::c_void; 16] = [std::ptr::null_mut(); 16];
        let captured =
            unsafe { RtlCaptureStackBackTrace(0, 16, frames.as_mut_ptr(), std::ptr::null_mut()) };
        println!("windows-pdata: this host's own backtrace captured {captured} frame(s), which is what .pdata would have to describe");
    }
    #[cfg(not(windows))]
    println!("windows-pdata: this host has no RtlCaptureStackBackTrace, so the frame count the table would describe was not measured here");
    println!(
        "windows-pdata: this image's frames are described by .pdata and UNWIND_INFO, which a System V unwinder does not read"
    );
    // The exit is last, after every reading has printed: the row is still red, and the numbers a reader needs are
    // above it rather than missing (docs/DECISIONS.md entry 443).
    if !invalid.is_empty() || mismatched {
        std::process::exit(1);
    }
}
