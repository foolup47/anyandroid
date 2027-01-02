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
mod c_exports;
mod forward;
mod locale;
mod looper;
pub mod msys;
// The flag constants and the three functions here are used from outside this crate - the DLL's export table aliases them -
// so a build that only sees this crate calls nothing, and dead-code analysis is not evidence about them.
#[allow(dead_code)]
mod posixfile;
mod pthread;
mod sha256;
mod stdio;
// The DLL's export table aliases these functions, so a build that only sees this crate calls nothing and dead-code analysis
// is not evidence about them - the same reason `posixfile` is marked (docs/DECISIONS.md entry 941).
#[allow(dead_code)]
mod trace_args;
mod window;
mod zstd_trace;

// One trap per symbol the census found that this crate does not implement. Generated at build time from
// the guest census and implemented.txt so the set cannot drift from the list by hand.
// Every function this shim exports is declared `extern "sysv64"`, because the object's calls use the SysV convention on
// every host and a body declared `extern "C"` reads the platform's registers - on Windows x64 those are rcx, rdx, r8 and r9,
// so the body read registers the caller never wrote (docs/DECISIONS.md entry 856). SysV is an x86_64 ABI, so the crate is
// x86_64-only and says so here rather than compiling a different convention on another architecture and looking fine.
#[cfg(not(target_arch = "x86_64"))]
compile_error!(
    "this shim's exports are declared extern \"sysv64\" because the object calls with that convention; a host that is not x86_64 needs a different declaration and not a different build of this one"
);
include!(concat!(env!("OUT_DIR"), "/traps.rs"));
