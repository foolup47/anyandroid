//! The canary patch (docs/DECISIONS.md entry 163): rewrite every stack-guard read in a loaded image so that it
//! reads one process-wide value through `%rip` instead of through `%fs`.
//!
//! On x86-64 a protected function reads the guard through the segment register, and on a host that does not keep
//! `%fs` for a guest that read faults: entries 153 and 159 measured the base taken away by a yield, by a
//! preemption and by a spin, and entry 161 counted every `%fs` access in this object at offset `0x28`.
//!
//! One encoding carries that read in every object measured so far: nine bytes, the `0x64` prefix, a REX byte,
//! an opcode, and a ModRM whose `rm` is 100 so a SIB byte follows: `64 48 8b 04 25 28 00 00 00` in a prologue
//! (`mov`, opcode `0x8b`) and `64 48 2b 04 25 28 00 00 00` in an epilogue (`sub`, opcode `0x2b`). Only the opcode
//! differs, so the two look like different shapes in a disassembly and are the same shape in bytes. A second
//! shape exists in the specification and not in these objects: eight bytes, `64 48 2b 15 28 00 00 00`, where the
//! ModRM is already the `%rip`-relative form (`rm` 101) and no SIB follows. Both are handled here because another
//! compiler emits the second, and the site's own opcode and register are copied rather than assumed, so a `sub`
//! stays a `sub`.
//!
//! `%rip`-relative rather than a 32-bit absolute because an absolute form only works if the guard lands below
//! 4 GB, which this loader cannot promise. The guard page is placed beside the image instead, so the
//! displacement fits.
//!
//! What this costs is in entry 163 and not hidden here: the canary stops being per-thread and becomes one
//! process-wide value at a known address. It still detects a smashed stack, because the prologue stores the value
//! it read and the epilogue compares against the same value, so anything that overwrote the stack copy still
//! differs. It no longer gives one thread a value another thread does not have.

use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use crate::{sys, Image};
use std::sync::Mutex;

/// The process-wide guard's address and value. One guard for the whole process, allocated beside the first image
/// that asks for one; a site that cannot reach it with a 32-bit displacement is refused and reported rather than
/// patched with a wrong address.
static GUARD_VALUE: AtomicU64 = AtomicU64::new(0);
/// Why the guard page could not be placed, when it could not: the address that failed and what the platform said.
static LAST_FAILURE: Mutex<String> = Mutex::new(String::new());
static RANDOM: AtomicUsize = AtomicUsize::new(0);

/// What the patch found and did, for a row to print.
#[derive(Debug, Clone)]
pub struct PatchReport {
    /// Instructions that read the guard through `%fs`.
    pub sites: usize,
    /// Sites rewritten by this call.
    pub patched: usize,
    /// Sites that already held the replacement. Always zero for a fresh image: a patched site no longer begins
    /// with the `0x64` prefix the scan is anchored on, so a second pass cannot see it and cannot patch the patch.
    pub already: usize,
    /// Sites in the 9-byte SIB shape, and in the 8-byte disp32 shape, printed separately so the count can be
    /// checked against a census that counted one of them. Both objects measured so far contain only the first.
    pub sib: usize,
    pub disp32: usize,
    /// Sites left alone, each with its reason.
    pub refused: Vec<String>,
    /// Every guard read this image carries, as (address, instruction length), in the order the scan found them. The list
    /// an oracle needs to apply the same rewrite to the file's own bytes (docs/DECISIONS.md entry 509).
    pub sites_at: Vec<(usize, usize)>,
    /// The guard's address, or 0 where no guard could be placed.
    pub guard: usize,
    /// The guard's value, for the row to print so a reader can see it is not a constant.
    pub guard_value: u64,
    /// Whether the value came from the platform's random source. Where it did not, nothing is patched.
    pub random: bool,
    /// Why nothing was patched, where nothing was.
    pub reason: Option<String>,
}

impl PatchReport {
    /// One line for the row, so a run says what the patch did without a reader having to infer it.
    pub fn line(&self) -> String {
        if let Some(reason) = &self.reason {
            return format!("canary: nothing patched: {reason}");
        }
        let refused = if self.refused.is_empty() {
            "none refused".to_string()
        } else {
            format!(
                "{} refused: {}",
                self.refused.len(),
                self.refused.join("; ")
            )
        };
        format!(
            "canary: {} sites ({} in the 9-byte SIB shape, {} in the 8-byte disp32 shape), {} patched, {} already patched, guard 0x{:x} = 0x{:016x} ({}), {refused}",
            self.sites,
            self.sib,
            self.disp32,
            self.patched,
            self.already,
            self.guard,
            self.guard_value,
            if self.random {
                "randomised at load"
            } else {
                "not randomised"
            }
        )
    }
}

/// One site: where a guard read starts and how long the instruction is.
#[derive(Clone, Copy)]
struct Site {
    at: usize,
    /// 9 for the SIB shape, 8 for the disp32 shape.
    len: usize,
}

/// Rewrite every guard read in this image. Idempotent: the scan is anchored on the `0x64` prefix, which a
/// patched site no longer has.
pub fn patch(image: &Image) -> PatchReport {
    let mut report = PatchReport {
        sites: 0,
        patched: 0,
        already: 0,
        sib: 0,
        disp32: 0,
        refused: Vec::new(),
        sites_at: Vec::new(),
        guard: 0,
        guard_value: 0,
        random: false,
        reason: None,
    };
    let sites = find(image);
    report.sites = sites.len();
    // Every site, by address and instruction length, so a reader - or an oracle - can apply the same rewrite to the file's
    // own bytes at the same offsets. A digest over patched text is only comparable with a digest over the file if the
    // transform can be reproduced, and this is the list that makes it reproducible (docs/DECISIONS.md entry 509).
    report.sites_at = sites.iter().map(|site| (site.at, site.len)).collect();
    report.sib = sites.iter().filter(|s| s.len == 9).count();
    report.disp32 = report.sites - report.sib;
    if sites.is_empty() {
        return report;
    }
    let guard = match guard_page(image) {
        Some(at) => at,
        None => {
            let said = LAST_FAILURE.lock().map(|m| m.clone()).unwrap_or_default();
            report.reason = Some(if said.is_empty() {
                "no guard page could be placed and no random value was available, so nothing was patched".to_string()
            } else {
                format!("{said}, so nothing was patched")
            });
            return report;
        }
    };
    report.guard = guard;
    report.guard_value = GUARD_VALUE.load(Ordering::Relaxed);
    report.random = RANDOM.load(Ordering::Relaxed) != 0;

    // Every site first, as bytes to write, so the segment's protection changes once and not once per site.
    let mut writes: Vec<(usize, Vec<u8>)> = Vec::new();
    for site in sites {
        let disp = guard as i64 - (site.at as i64 + 7);
        if disp < i32::MIN as i64 || disp > i32::MAX as i64 {
            report.refused.push(format!(
                "0x{:x} cannot reach the guard at 0x{guard:x} with a 32-bit displacement",
                site.at
            ));
            continue;
        }
        writes.push((site.at, replacement(&site, disp as i32)));
    }
    if writes.is_empty() {
        return report;
    }
    // The text is read and executed; make it writable, write, put it back the way it was, and flush.
    let mut ranges: Vec<(usize, usize, u32)> = Vec::new();
    for seg in &image.segments {
        if seg.prot & sys::PROT_EXEC == 0 {
            continue;
        }
        let start = seg.mapped_at;
        let end = seg.mapped_at + seg.memsz as usize;
        if writes.iter().any(|(at, _)| *at >= start && *at < end) {
            ranges.push((start, end - start, seg.prot));
        }
    }
    for (start, size, prot) in &ranges {
        if let Err(e) = sys::protect(*start, *size, *prot | sys::PROT_WRITE | sys::PROT_READ) {
            report.reason = Some(format!("the text could not be made writable: {e}"));
            return report;
        }
    }
    for (at, bytes) in &writes {
        unsafe {
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), *at as *mut u8, bytes.len());
        }
        report.patched += 1;
    }
    let _ = sys::flush_instructions(
        ranges.first().map(|(start, _, _)| *start).unwrap_or(0),
        ranges.iter().map(|(_, size, _)| *size).sum(),
    );
    for (start, size, prot) in &ranges {
        let _ = sys::protect(*start, *size, *prot);
    }
    report
}

fn read(at: usize, len: usize) -> Vec<u8> {
    let mut out = vec![0u8; len];
    unsafe {
        core::ptr::copy_nonoverlapping(at as *const u8, out.as_mut_ptr(), len);
    }
    out
}

/// Every instruction in the image's executable segments that reads the guard through `%fs`.
fn find(image: &Image) -> Vec<Site> {
    let mut sites = Vec::new();
    for seg in &image.segments {
        if seg.prot & sys::PROT_EXEC == 0 {
            continue;
        }
        let start = seg.mapped_at;
        let len = seg.memsz as usize;
        if len < 10 {
            continue;
        }
        let bytes = unsafe { core::slice::from_raw_parts(start as *const u8, len) };
        let mut i = 0;
        while i + 9 <= bytes.len() {
            if bytes[i] != 0x64 || (bytes[i + 1] & 0xf8) != 0x48 {
                i += 1;
                continue;
            }
            let modrm = bytes[i + 3];
            let sib =
                (modrm & 7) == 4 && bytes[i + 4] == 0x25 && bytes[i + 5..i + 9] == [0x28, 0, 0, 0];
            let disp = (modrm & 0xc7) == 0x05 && bytes[i + 4..i + 8] == [0x28, 0, 0, 0];
            if sib {
                sites.push(Site {
                    at: start + i,
                    len: 9,
                });
                i += 9;
            } else if disp {
                sites.push(Site {
                    at: start + i,
                    len: 8,
                });
                i += 8;
            } else {
                i += 1;
            }
        }
    }
    sites
}

/// The bytes that replace one site, `disp` being the guard's displacement from the end of the instruction.
fn replacement(site: &Site, disp: i32) -> Vec<u8> {
    let b = read(site.at, site.len);
    let d = disp.to_le_bytes();
    if site.len == 9 {
        // 64 REX op <modrm rm=100> 25 disp32 -> REX op <modrm rm=101> disp32 90 90
        let reg = (b[3] >> 3) & 7;
        vec![
            b[1],
            b[2],
            (reg << 3) | 0x05,
            d[0],
            d[1],
            d[2],
            d[3],
            0x90,
            0x90,
        ]
    } else {
        // 64 REX op <modrm rm=101> disp32 -> REX op <modrm rm=101> disp32 90
        vec![b[1], b[2], b[3], d[0], d[1], d[2], d[3], 0x90]
    }
}

/// One page for the guard, beside the image so a 32-bit displacement reaches it. Allocated once per process; a
/// later image reuses it and reports the sites it cannot reach rather than patching them with a wrong address.
/// How many pages above the image's own span the guard page is placed.
///
/// The number is part of the design rather than a property of the run, and that is the whole point: every patched site is
/// written as `guard - (at + 7)`, so with the guard at `base + K` and a site at `base + off` the displacement is `K - off - 7`
/// and the base cancels. A fixed K therefore makes the patched bytes a function of the object and this constant alone - not of
/// the load base, not of what else is mapped around the image, not of the host - which is what lets the patched digest be one
/// pinned value for every host instead of a table (docs/DECISIONS.md entry 532).
///
/// One page, immediately above the image: the loader reserves the image's span plus this many pages, so the page is inside
/// our own reservation and committing it cannot fail for want of address space. The search this replaced took the first free
/// page beside the image, and its distance from the base moved between runs - five values were measured - which made the
/// patched digest move with it.
pub const GUARD_PAGES_ABOVE_IMAGE: usize = 1;

/// The page size this placement is expressed in.
pub const GUARD_PAGE: usize = 4096;

/// The page the guard lives in: `GUARD_PAGES_ABOVE_IMAGE` pages above the image's own span, inside the loader's reservation.
///
/// There is no search here, and a failure is reported rather than worked around: the loader reserved this page, so failing to
/// commit it means the reservation and this constant disagree, which is a defect to see and not one to route around
/// (docs/DECISIONS.md entry 532).
fn guard_page(image: &Image) -> Option<usize> {
    // Per image, not once per process: the page has to be at a fixed distance from *this* image's base for the displacement
    // to be a property of this object. The value in it is the process's, so every image's page holds the same canary and a
    // site in any of them reads the same number (docs/DECISIONS.md entry 532).
    // The end of the image's own span, which is not `image.size`: that is the span's length, and the segments start at the
    // image's own lowest virtual address, which is not zero for every object.
    let end = image
        .segments
        .iter()
        .map(|s| s.vaddr as usize + s.memsz as usize)
        .max()
        .unwrap_or(image.size);
    let at = guard_for(image.base, end);
    // Inside our own reservation, or refused: `sys::map_at` on Linux is mmap(MAP_FIXED), which replaces whatever is mapped at
    // the address instead of refusing, so a wrong placement would silently take a page from something else - which is what a
    // mutation that pointed this at a fixed base did, and the row hung rather than failing. The bounds check makes the refusal
    // the same on both hosts; Windows additionally refuses an occupied page (docs/DECISIONS.md entry 533).
    let (low, high) = image.reserved;
    if at < low || at + GUARD_PAGE > high {
        if let Ok(mut said) = LAST_FAILURE.lock() {
            *said = format!(
                "the guard page would be at {at:#x}, which is outside the loader's reservation for this image ({low:#x}..{high:#x}), so it was refused instead of replacing whatever is mapped there"
            );
        }
        return None;
    }
    // `map_at`, not `alloc_at`: this page is inside the loader's own reservation, and MAP_FIXED_NOREPLACE refuses a page that
    // is already mapped - which this one is, as reserved and uncommitted. Committing it is the whole point of reserving it.
    if let Err(e) = sys::map_at(at, GUARD_PAGE, sys::PROT_READ | sys::PROT_WRITE) {
        // The address is in the message: this is the one failure the placement rule can have, and a reader needs the number
        // that failed to tell "K is wrong on this host" from "the reservation was not made" (docs/DECISIONS.md entry 532).
        if let Ok(mut said) = LAST_FAILURE.lock() {
            *said = format!(
                "the guard page at {at:#x} ({GUARD_PAGES_ABOVE_IMAGE} page(s) above the image's span at {end:#x}) could not be committed: {e}"
            );
        }
        return None;
    }
    init_guard(at)
}

/// Write the random guard into the page that was taken, and return the page.
fn init_guard(page_at: usize) -> Option<usize> {
    let mut value = GUARD_VALUE.load(Ordering::Relaxed);
    if value == 0 {
        match sys::random_u64() {
            Some(v) if v != 0 => {
                RANDOM.store(1, Ordering::Relaxed);
                value = v;
            }
            _ => return None,
        }
    }
    unsafe {
        core::ptr::write_volatile(page_at as *mut u64, value);
    }
    GUARD_VALUE.store(value, Ordering::Relaxed);
    Some(page_at)
}

/// Where the guard page goes for an image whose span ends at `end`: its own base plus `GUARD_PAGES_ABOVE_IMAGE` pages above
/// the end of that span.
///
/// A function of the image alone, which is what the tests below check: two images in one process get two different pages, each
/// one its own base plus its own span, so neither can inherit the other's.
fn guard_for(base: usize, end: usize) -> usize {
    sys::align_up(base + end, GUARD_PAGE) + (GUARD_PAGES_ABOVE_IMAGE - 1) * GUARD_PAGE
}

#[cfg(test)]
mod tests {
    use super::{guard_for, GUARD_PAGE, GUARD_PAGES_ABOVE_IMAGE};

    /// Two images in one process get two pages, and each is its own base plus its own span: the property the process-wide
    /// cache broke, when the shim's page answered for the guest (docs/DECISIONS.md entry 532).
    #[test]
    fn two_images_get_two_guards_each_its_own_base_plus_its_own_span() {
        let first = guard_for(0x7f00_0000_0000, 0x0014_8d000);
        let second = guard_for(0x7f00_1000_0000, 0x0002_0000);
        assert_eq!(first - 0x7f00_0000_0000, 0x0014_8d000);
        assert_eq!(second - 0x7f00_1000_0000, 0x0002_0000);
        assert_ne!(first, second, "two images cannot share one guard page");
        assert_eq!(GUARD_PAGES_ABOVE_IMAGE, 1);
        assert_eq!(first % GUARD_PAGE, 0, "the page has to be page-aligned");
    }

    /// The placement is the first page above the span, and a span that does not end on a page boundary is rounded up rather
    /// than overlapped: the page holding the last byte of the image is the image's, not the guard's.
    #[test]
    fn the_guard_is_the_first_page_above_the_span() {
        let base = 0x7f00_2000_0000;
        assert_eq!(guard_for(base, 0x3000), base + 0x3000);
        assert_eq!(guard_for(base, 0x3001), base + 0x4000);
    }
}
