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

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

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
    for index in 0..entries.min(3) {
        let at = base + index * 12;
        let (begin, end, unwind) = match (
            u32_at(&data, at),
            u32_at(&data, at + 4),
            u32_at(&data, at + 8),
        ) {
            (Some(begin), Some(end), Some(unwind)) => (begin, end, unwind),
            _ => continue,
        };
        let version = unwind & 0x7;
        let flags = (unwind >> 3) & 0x1f;
        let prolog = (unwind >> 8) & 0xff;
        let count = (unwind >> 16) & 0xff;
        let frame_register = (unwind >> 24) & 0xf;
        println!(
            "windows-pdata: entry {index}: {begin:#x}..{end:#x}, unwind info at rva {unwind:#x}, version {version}, flags {flags:#x}, prolog {prolog} byte(s), {count} unwind code(s), frame register {frame_register}"
        );
    }
    println!(
        "windows-pdata: this image's frames are described by .pdata and UNWIND_INFO, which a System V unwinder does not read"
    );
}
