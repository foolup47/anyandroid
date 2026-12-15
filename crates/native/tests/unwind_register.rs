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
    let table = register::install(&encoded).expect("it installs");
    assert!(!table.is_empty());
    let inside = register::find((AT + 0x10) as usize);
    assert!(
        inside.is_some(),
        "the unwinder found no FDE for an address inside the frame it was given"
    );
    // The control: an address outside the range must not resolve to this table. Without it, a lookup that returns the
    // same answer for everything would pass the check above.
    let outside = register::find((AT + 0x1000) as usize);
    assert!(
        outside.is_none(),
        "the unwinder found an FDE for an address outside the frame's range"
    );
}
