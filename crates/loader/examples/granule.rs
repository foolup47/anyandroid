//! A1's mapping and protection half, measured on the real platform (docs/DECISIONS.md entry 304).
//!
//! An ELF expresses its protections per 4 KB page. Windows *reserves* at 64 KB, but the unit of a protection change
//! is the page on both hosts, so every page should hold what the ELF asked for. This loads a real object through the
//! real `Pages` and prints, for every page the load named, what the loader intended, what the platform reports (the
//! platform's own words, then the loader's name for them) and whether the two agree; plus the reservation's base and
//! size against the granule, and each segment's first and last byte against the file.
//!
//! The bytes are checked across the segment boundaries as well: the first and last byte of each segment must be what
//! the file says, and the byte just past a segment inside the same granule must be zero, which is what the loader's
//! zero-fill promises.

use anyandroid_loader::elf::Object;
use anyandroid_loader::map::load;
use anyandroid_loader::platform::Pages;
use anyandroid_loader::protect::{Protect, GRANULARITY, PAGE};

fn main() {
    let path = std::env::args().nth(1).expect("usage: granule <object>");
    let data = std::fs::read(&path).expect("read the object");
    let object = Object::parse(data.clone()).expect("parse the object");
    let mut pages = Pages::new();
    let loaded = load(&object, &mut pages, &|_| None).expect("load the object");

    println!(
        "granule: base {:#x}, {} the 64 KB granule, size {:#x}, {} a whole number of granules",
        loaded.base,
        if loaded.base.is_multiple_of(GRANULARITY) {
            "on"
        } else {
            "NOT on"
        },
        pages.size(),
        if pages.size().is_multiple_of(GRANULARITY) {
            "is"
        } else {
            "is NOT"
        }
    );

    let loads: Vec<_> = object
        .segments
        .iter()
        .filter(|s| s.kind == 1 && s.memsz > 0)
        .collect();
    println!("granule: {} PT_LOAD segment(s)", loads.len());
    for (i, segment) in loads.iter().enumerate() {
        let first = loaded.base + segment.vaddr;
        let last = first + segment.memsz - 1;
        let intended_first = loaded.protections.intended(first);
        let intended_last = loaded.protections.intended(last);
        // The segment's two congruences are printed beside its sizes: the ELF requires p_offset and p_vaddr to agree modulo
        // the page, and the plan's A1 says Windows' allocation granule is 64 KB against the ELF's 4 KB pages, so a segment
        // that agrees at 4 KB but not at 64 KB is the case the loader has to emulate rather than map (docs/DECISIONS.md
        // entry 683).
        println!(
            "granule: segment {i}: vaddr {:#x} memsz {:#x} filesz {:#x} offset {:#x} wants {:?}, offset and vaddr agree mod 4096: {}, mod 65536: {}",
            segment.vaddr,
            segment.memsz,
            segment.filesz,
            segment.offset,
            segment.protect(),
            segment.offset % 4096 == segment.vaddr % 4096,
            segment.offset % 65536 == segment.vaddr % 65536
        );
        println!(
            "granule: segment {i}: first page {:#x} intended {:?} hardware {}",
            first,
            intended_first,
            pages
                .hardware(first)
                .unwrap_or_else(|| "nothing".to_string())
                .trim()
        );
        println!(
            "granule: segment {i}: last page {:#x} intended {:?} hardware {}",
            last,
            intended_last,
            pages
                .hardware(last)
                .unwrap_or_else(|| "nothing".to_string())
                .trim()
        );
        // The bytes the file carries, at both ends of the segment, read through the mapping.
        let bytes =
            unsafe { std::slice::from_raw_parts(first as *const u8, segment.memsz as usize) };
        let file_first = data[segment.offset as usize];
        let file_last = data[(segment.offset + segment.filesz - 1) as usize];
        // The arithmetic, printed beside the bytes so a red run says which byte was compared with which: the address is
        // base + p_vaddr and the file byte is at p_offset, which is the same byte by the ELF's own definition (a segment's
        // first byte at its virtual address is the file's byte at its offset). So a difference here is the mapped contents,
        // not the comparison - the row that reads this line says so, and the Windows run that reddened on it printed
        // first byte 0x60 against file 0x00 (docs/DECISIONS.md entry 682).
        println!(
            "granule: segment {i}: byte at {:#x} is file[0x{:x}], because the address is base + p_vaddr {:#x} and the file byte is p_offset 0x{:x}",
            first,
            segment.offset,
            segment.vaddr,
            segment.offset
        );
        println!(
            "granule: segment {i}: first byte {:#04x} (file {:#04x}), last byte {:#04x} (file {:#04x}), zero-filled tail {}",
            bytes[0],
            file_first,
            bytes[segment.memsz as usize - 1],
            file_last,
            if segment.memsz > segment.filesz {
                format!("{} byte(s)", segment.memsz - segment.filesz)
            } else {
                "none".to_string()
            }
        );
        // The page after this segment, inside the same granule, must not be readable through the segment's own end.
        let next_page = (last / PAGE + 1) * PAGE;
        if next_page / GRANULARITY == last / GRANULARITY {
            println!(
                "granule: segment {i}: the page after it, {:#x}, is in the same granule, intended {:?}",
                next_page,
                loaded.protections.intended(next_page)
            );
        }
    }

    let mut named = 0usize;
    let mut differs = 0usize;
    for (page, intended, _told) in loaded.protections.pages() {
        let raw = match pages.hardware(page) {
            Some(raw) => raw,
            None => {
                eprintln!("granule: the platform reports nothing for page 0x{page:x}");
                std::process::exit(1);
            }
        };
        let actual = held(&raw);
        named += 1;
        let agrees = actual == Some(intended);
        if !agrees {
            differs += 1;
        }
        println!(
            "granule: page +0x{:x} intended {} hardware {} ({}) {}",
            page - loaded.base,
            intended,
            raw.trim(),
            match actual {
                Some(actual) => actual.to_string(),
                None => "unknown".to_string(),
            },
            if agrees { "match" } else { "MISMATCH" }
        );
    }
    println!(
        "granule: {named} named page(s), {differs} where the hardware protection is not the one the ELF asked for"
    );
    let mut counts = [0usize; 5];
    for (_, p, _) in loaded.protections.pages() {
        counts[match p {
            Protect::NoAccess => 0,
            Protect::ReadOnly => 1,
            Protect::ExecuteRead => 2,
            Protect::ReadWrite => 3,
            Protect::ExecuteReadWrite => 4,
        }] += 1;
    }
    println!(
        "granule: pages by intent: no-access {} read-only {} read-execute {} read-write {} read-write-execute {}",
        counts[0], counts[1], counts[2], counts[3], counts[4]
    );
}

/// What a protection the platform reported means in the loader's own terms. Unix reports `rwxp`-shaped permissions
/// from `/proc/self/maps` and Windows reports a name from `VirtualQuery`; both are accepted, and a string neither
/// form produces is `None` rather than a guess.
fn held(reported: &str) -> Option<Protect> {
    let reported = reported.trim();
    if reported.len() == 4 {
        let bytes = reported.as_bytes();
        return Some(
            match (bytes[0] == b'r', bytes[1] == b'w', bytes[2] == b'x') {
                (false, _, _) => Protect::NoAccess,
                (true, false, false) => Protect::ReadOnly,
                (true, true, false) => Protect::ReadWrite,
                (true, false, true) => Protect::ExecuteRead,
                (true, true, true) => Protect::ExecuteReadWrite,
            },
        );
    }
    Some(match reported.split_whitespace().next()? {
        "no-access" => Protect::NoAccess,
        "read-only" => Protect::ReadOnly,
        "read-write" => Protect::ReadWrite,
        "read-execute" => Protect::ExecuteRead,
        "read-write-execute" => Protect::ExecuteReadWrite,
        _ => return None,
    })
}
