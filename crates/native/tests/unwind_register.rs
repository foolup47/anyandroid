//! The emitted table, registered with the DWARF unwinder and found by it (docs/DECISIONS.md entry 452).
//!
//! This is the first test that asks the walker rather than this module's own reader: `_Unwind_Find_FDE` is the lookup
//! libgcc's unwinder performs while unwinding, so a table it cannot find is a table that would never describe a frame.

#![cfg(unix)]

use anyandroid_native::unwind::{register, translate};

fn header(prolog: u8, codes: &[u16]) -> Vec<u8> {
    let mut bytes = vec![0x01, prolog, codes.len() as u8, 0x00];
    for code in codes {
        bytes.extend_from_slice(&code.to_le_bytes());
    }
    bytes
}

fn code(offset: u8, operation: u8, info: u8) -> u16 {
    u16::from(offset) | (u16::from(operation) << 8) | (u16::from(info) << 12)
}

#[test]
fn the_unwinder_finds_the_frame_the_emitter_wrote_and_not_one_outside_it() {
    // A frame at an address no real code occupies, so the lookup is about this table and nothing else.
    const AT: u64 = 0x0000_7f00_0000_1000;
    const RANGE: u64 = 0x40;
    let translated = translate(&header(0x20, &[code(4, 0x2, 2)])).expect("it translates");
    let encoded = translated.encode(AT, RANGE).expect("it encodes");
    let (table, installed_fde) = register::install(&encoded).expect("it installs");
    assert!(!table.is_empty());
    // The last byte of the range must find this FDE - the one we installed, not merely some FDE.
    let last = register::find((AT + RANGE - 1) as usize);
    assert_eq!(
        last,
        Some(installed_fde),
        "the unwinder found {last:?} for the last byte of the range instead of the FDE at {installed_fde:#x}"
    );
    // The control is the boundary, not a distant address: the first byte past the range must find nothing. A wrong range
    // - 0x20, 0x10, or 0x1000 instead of 0x40 - moves this boundary and fails here.
    let past = register::find((AT + RANGE) as usize);
    assert!(
        past.is_none(),
        "the unwinder found an FDE for the first byte past the frame's {RANGE}-byte range"
    );
}
