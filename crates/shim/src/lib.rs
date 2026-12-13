//! The native shim: the bionic ABI a guest calls, loaded ahead of the guest's own libraries.
//!
//! Three kinds of entry point and no fourth (docs/NATIVE_SHIM_PLAN.md): a forwarder calls the host's own
//! implementation, a bionic-shaped object does the real thing in the guest's layout, and everything else traps.
//! No entry point may return a plausible wrong value; a stub that lies is worse than a stub that fails.
//!
//! The layout and the reasoning behind the three families are in docs/NATIVE_SHIM_SPIKE.md and
//! docs/NATIVE_SHIM_PLAN.md, and the decisions taken while building this are in docs/DECISIONS.md.

pub mod trap;

mod assets;
mod forward;
mod locale;
mod looper;
mod pthread;
mod stdio;
mod window;
mod zstd_trace;

// One trap per symbol the census found that this crate does not implement. Generated at build time from
// the guest census and implemented.txt so the set cannot drift from the list by hand.
include!(concat!(env!("OUT_DIR"), "/traps.rs"));
