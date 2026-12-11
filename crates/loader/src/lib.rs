//! The 6a loader: the environment an Android x86_64 `.so` expects to wake up inside (docs/PLAN-M6.md,
//! stage A1).
//!
//! This crate is not the spike. `spike/fsgate` is a measurement instrument whose shape is dictated by what
//! the TLS gate had to print (docs/DECISIONS.md entries 113 to 117); what a loader has to be is decided by
//! the plan's acceptance proofs, and those are what this crate is built against.
//!
//! The first piece is [`protect`]: the per-page protection bookkeeping Windows forces on an ELF loader,
//! because the platform changes protection at 64 KB allocation granularity while an ELF's segments,
//! `PT_GNU_RELRO` range and W^X policy are all expressed at 4 KB.

pub mod elf;
pub mod image;
pub mod map;
pub mod platform;
pub mod protect;
