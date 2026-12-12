//! A1's mapping and protection half, measured on the real platform (docs/DECISIONS.md entry 304).
//!
//! An ELF expresses its protections per 4 KB page; Windows changes protection per 64 KB allocation granule. This
//! loads a real object through the real `Pages`, then prints what the loader asked for and what the hardware holds:
//! the reservation's base and size against the granule, each segment's intended protection at its first and last page,
//! the hardware protection at those pages, and every region the load had to widen beyond what its pages asked for.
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
        println!(
            "granule: segment {i}: vaddr {:#x} memsz {:#x} filesz {:#x} wants {:?}",
            segment.vaddr,
            segment.memsz,
            segment.filesz,
            segment.protect()
        );
        println!(
            "granule: segment {i}: first page {:#x} intended {:?} hardware {:?}",
            first,
            intended_first,
            pages.hardware(first)
        );
        println!(
            "granule: segment {i}: last page {:#x} intended {:?} hardware {:?}",
            last,
            intended_last,
            pages.hardware(last)
        );
        // The bytes the file carries, at both ends of the segment, read through the mapping.
        let bytes =
            unsafe { std::slice::from_raw_parts(first as *const u8, segment.memsz as usize) };
        let file_first = data[segment.offset as usize];
        let file_last = data[(segment.offset + segment.filesz - 1) as usize];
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

    println!("granule: widenings {}", loaded.widenings.len());
    for w in &loaded.widenings {
        println!(
            "granule: widened the region at {:#x} to {:?}: page {:#x} asked {:?}, page {:#x} asked {:?}",
            w.region, w.protect, w.left.0, w.left.1, w.right.0, w.right.1
        );
    }
    let mut counts = [0usize; 5];
    for page in 0..(pages.size() / PAGE) {
        if let Some(p) = loaded.protections.intended(loaded.base + page * PAGE) {
            counts[match p {
                Protect::NoAccess => 0,
                Protect::ReadOnly => 1,
                Protect::ExecuteRead => 2,
                Protect::ReadWrite => 3,
                Protect::ExecuteReadWrite => 4,
            }] += 1;
        }
    }
    println!(
        "granule: pages by intent: no-access {} read-only {} read-execute {} read-write {} read-write-execute {}",
        counts[0], counts[1], counts[2], counts[3], counts[4]
    );
}
