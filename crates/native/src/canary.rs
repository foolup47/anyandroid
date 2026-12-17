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

/// The process-wide guard's address and value. One guard for the whole process, allocated beside the first image
/// that asks for one; a site that cannot reach it with a 32-bit displacement is refused and reported rather than
/// patched with a wrong address.
static GUARD_AT: AtomicUsize = AtomicUsize::new(0);
static GUARD_VALUE: AtomicU64 = AtomicU64::new(0);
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
    let guard = match guard_page(image.base, image.size) {
        Some(at) => at,
        None => {
            report.reason = Some(
                "no guard page could be placed beside the image, or no random value was available"
                    .to_string(),
            );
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
fn guard_page(base: usize, size: usize) -> Option<usize> {
    let at = GUARD_AT.load(Ordering::Relaxed);
    if at != 0 {
        return Some(at);
    }
    // A search, and the search is what makes the digest a function of k: the per-site displacement reduces to
    // align_up(base + size) - base - vaddr - i - 7 + k*page, which does not depend on the load base but does depend on which
    // candidate was free. Fixing the placement to the first candidate above the image was tried and refuses to patch on this
    // host at all - that page is taken - so the digest is reported together with k and a cross-host comparison compares the
    // pair, not the digest alone (docs/DECISIONS.md entry 511).
    let page = 4096usize;
    let after = (base + size + page - 1) & !(page - 1);
    let mut candidates: Vec<usize> = (0..8).map(|k| after + k * page).collect();
    for k in 1..8 {
        if let Some(below) = base.checked_sub(k * page) {
            candidates.push(below);
        }
    }
    for candidate in candidates {
        if sys::alloc_at(candidate, page).is_err() {
            continue;
        }
        return init_guard(candidate);
    }
    // Nothing beside the image was free, which is what a large image leaves behind. Take a page anywhere and let
    // the per-site displacement check decide: a site that cannot reach it is refused and reported, which is
    // visible in the row, where a patch that quietly did nothing is not.
    if let Ok(anywhere) = sys::alloc(page) {
        return init_guard(anywhere);
    }
    None
}

/// Write the random guard into the page that was taken, and return the page.
fn init_guard(page_at: usize) -> Option<usize> {
    let value = match sys::random_u64() {
        Some(v) if v != 0 => {
            RANDOM.store(1, Ordering::Relaxed);
            v
        }
        _ => return None,
    };
    unsafe {
        core::ptr::write_volatile(page_at as *mut u64, value);
    }
    GUARD_VALUE.store(value, Ordering::Relaxed);
    GUARD_AT.store(page_at, Ordering::Relaxed);
    Some(page_at)
}
