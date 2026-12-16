//! The CIE and FDE this tree emits for the thunk, decoded instruction by instruction and printed as bytes.
//!
//! Why: a walker aborted asking for a register index above 17, which is what a mis-encoded or mis-parsed FDE produces
//! (docs/DECISIONS.md entry 468). The bound check names the class but not the instruction, so this prints every
//! instruction with the register it names, and prints the bytes so an independent reader - `readelf --debug-dump=frames`
//! - can decode the same bytes rather than trusting this tree's own reader.
//!
//! usage: fde_bytes
use anyandroid_native::unwind::{parse_back, parse_back_header, translate};

/// A header: version 1, `prolog` bytes of prologue, `count` codes, no frame register, then the codes.
fn header(prolog: u8, codes: &[u16]) -> Vec<u8> {
    let mut bytes = vec![0x01, prolog, codes.len() as u8, 0x00];
    for code in codes {
        bytes.extend_from_slice(&code.to_le_bytes());
    }
    bytes
}

/// A code word: offset, operation, info.
fn code(offset: u8, operation: u8, info: u8) -> u16 {
    u16::from(offset) | (u16::from(operation) << 8) | (u16::from(info) << 12)
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn main() -> std::process::ExitCode {
    // The same header the throw row builds: one UWOP_ALLOC_SMALL for 0x28 bytes at prologue offset 4.
    let translated = match translate(&header(0x04, &[code(4, 0x2, 4)])) {
        Ok(translated) => translated,
        Err(e) => {
            println!("fde-bytes: the header did not translate: {e}");
            return std::process::ExitCode::from(2);
        }
    };
    let encoded = match translated.encode(0x1000, 0x20) {
        Ok(encoded) => encoded,
        Err(e) => {
            println!("fde-bytes: the frame did not encode: {e}");
            return std::process::ExitCode::from(2);
        }
    };
    println!(
        "fde-bytes: cie {} byte(s): {}",
        encoded.cie.len(),
        hex(&encoded.cie)
    );
    println!(
        "fde-bytes: fde {} byte(s): {}",
        encoded.fde.len(),
        hex(&encoded.fde)
    );

    let (code_align, data_align, return_register) = match parse_back_header(&encoded) {
        Ok(header) => header,
        Err(e) => {
            println!("fde-bytes: the CIE header did not read back: {e}");
            return std::process::ExitCode::from(2);
        }
    };
    println!(
        "fde-bytes: cie code align {code_align}, data align {data_align}, return address column {return_register}"
    );
    // The return address column is a register number too, and the CIE carries a rule for it.
    println!("fde-bytes: instruction DW_CFA_offset register {return_register} (the return address column) at cfa-8");

    let rules = match parse_back(&encoded) {
        Ok(rules) => rules,
        Err(e) => {
            println!("fde-bytes: the frame did not read back: {e}");
            return std::process::ExitCode::from(2);
        }
    };
    let mut highest = return_register;
    for rule in &rules {
        match rule {
            anyandroid_native::unwind::Rule::DefCfa { register, offset } => {
                println!(
                    "fde-bytes: instruction DW_CFA_def_cfa register {register} offset {offset}"
                );
                highest = highest.max(*register);
            }
            anyandroid_native::unwind::Rule::Offset { register, saved_at } => {
                println!(
                    "fde-bytes: instruction DW_CFA_offset register {register} at cfa-{saved_at}"
                );
                highest = highest.max(*register);
            }
            anyandroid_native::unwind::Rule::AdvanceLoc { delta } => {
                println!("fde-bytes: instruction DW_CFA_advance_loc delta {delta}");
            }
        }
    }
    // The bound the walker enforces, checked here rather than discovered by a walker: x86_64 DWARF numbers 0..17 name a
    // register a walker can ask for, and anything above that is a frame the walker will abort on
    // (docs/DECISIONS.md entry 468).
    println!("fde-bytes: highest register index named {highest}");
    if highest > 17 {
        println!(
            "fde-bytes: FAILED: register index {highest} is above the 17 a walker can ask for"
        );
        return std::process::ExitCode::from(1);
    }
    println!("fde-bytes: every register index this frame names is 17 or below");
    std::process::ExitCode::SUCCESS
}
