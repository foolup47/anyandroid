//! AnyAndroid DEX interpreter (M2). Design decisions (approved by the user):
//! - object references are `u32` handles into one heap, 0 = null;
//! - interpreter registers are raw `u32` (wide values use two), so the collector treats any register
//!   value that matches a live handle as a root (conservative, no register type maps);
//! - strings are UTF-16 (`Vec<u16>`), converted from MUTF-8 at DEX load;
//! - the heap is a struct owned by the `Vm`, never a global.

pub mod files;
pub mod heap;
pub mod host;
mod jniadapter;
pub mod natives;
pub mod res;
pub mod stats;
pub mod ui;
pub mod vm;

pub use heap::{Heap, Obj};

/// The Java core library, compiled to a boot DEX by `scripts/build-boot-dex.sh` and shipped inside
/// the binary (hex, so the repository stays text-only). Boot classes win over app classes; see
/// [`Vm::with_boot`].
pub fn builtin_boot_dex() -> Vec<u8> {
    let hex = include_str!("../boot/classes.dex.hex");
    let b = hex.as_bytes();
    let mut out = Vec::with_capacity(b.len() / 2);
    let mut i = 0;
    while i + 1 < b.len() {
        let hi = (b[i] as char).to_digit(16);
        let lo = (b[i + 1] as char).to_digit(16);
        match (hi, lo) {
            (Some(h), Some(l)) => out.push((h * 16 + l) as u8),
            _ => break,
        }
        i += 2;
    }
    out
}
pub use vm::{java, java_name, on_big_stack, NativeFn, Vm, VmError, BIG_STACK, IMPLEMENTED};
