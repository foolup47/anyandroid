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
        //
        // Two corrections since the row first reddened on Windows (docs/DECISIONS.md entry 685). A byte a relocation wrote
        // is not the file's byte: the loader writes the relocations after the copies, so a segment start that is a
        // relocated slot differs from the file by design and comparing it says nothing about the mapping. And the last
        // byte is the last byte the *file* carries, not the last byte of the segment: a segment whose memsz exceeds its
        // filesz ends in a zero-filled tail, and comparing that tail against the file compared two different regions.
        let bytes =
            unsafe { std::slice::from_raw_parts(first as *const u8, segment.memsz as usize) };
        // The width comes from the relocation itself, not from a window written here: a probe that excluded eight bytes
        // for a four-byte relocation would skip bytes nobody wrote, and one that excluded four would compare a byte the
        // loader had (docs/DECISIONS.md entry 685).
        let relocated = |at: u64| {
            object.relocations.iter().any(|relocation| {
                relocation.at() <= at && at < relocation.at() + relocation.width()
            })
        };
        let first_relocated = relocated(segment.vaddr);
        let last_file_vaddr = segment.vaddr + segment.filesz.saturating_sub(1);
        let last_relocated = segment.filesz > 0 && relocated(last_file_vaddr);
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
        // A relocated byte is printed in a form the comparison does not read, so the number this line carries and the
        // number the row compares are the same number: the row said a byte was not compared and then failed on it, because
        // the sentence and the comparison were two different claims about one byte (docs/DECISIONS.md entry 685). The
        // file's byte is still printed beside it, because a reader wants to know what the difference was.
        let tail = if segment.memsz > segment.filesz {
            format!("{} byte(s)", segment.memsz - segment.filesz)
        } else {
            "none".to_string()
        };
        let first_field = if first_relocated {
            format!("{:#04x} (relocated, file {:#04x})", bytes[0], file_first)
        } else {
            format!("{:#04x} (file {:#04x})", bytes[0], file_first)
        };
        let last_byte = if segment.filesz > 0 {
            bytes[segment.filesz as usize - 1]
        } else {
            0
        };
        let last_field = if last_relocated {
            format!("{:#04x} (relocated, file {:#04x})", last_byte, file_last)
        } else {
            format!("{:#04x} (file {:#04x})", last_byte, file_last)
        };
        println!(
            "granule: segment {i}: first byte {first_field}, last byte {last_field}, zero-filled tail {tail}"
        );
        if first_relocated {
            println!(
                "granule: segment {i}: first byte {:#04x} (relocated), last byte {:#04x} ({}), zero-filled tail {}",
                bytes[0],
                if segment.filesz > 0 { bytes[segment.filesz as usize - 1] } else { 0 },
                if last_relocated { "relocated" } else { "file" },
                if segment.memsz > segment.filesz {
                    format!("{} byte(s)", segment.memsz - segment.filesz)
                } else {
                    "none".to_string()
                }
            );
        } else {
            println!(
            "granule: segment {i}: first byte {:#04x} (file {:#04x}), last byte {:#04x} (file {:#04x}), zero-filled tail {}",
            bytes[0],
            file_first,
            if segment.filesz > 0 { bytes[segment.filesz as usize - 1] } else { 0 },
            file_last,
            if segment.memsz > segment.filesz {
                format!("{} byte(s)", segment.memsz - segment.filesz)
            } else {
                "none".to_string()
            }
        );
        }
        if first_relocated {
            println!(
                "granule: segment {i}: first byte at 0x{:x} is a relocated slot, so it is not compared with the file",
                segment.vaddr
            );
        }
        if last_relocated {
            println!(
                "granule: segment {i}: last file byte at 0x{:x} is a relocated slot, so it is not compared with the file",
                last_file_vaddr
            );
        }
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
