//! The translator, against hand-built `UNWIND_INFO` headers: one test per operation it claims to translate, and one per
//! refusal it claims to make (docs/DECISIONS.md entry 442).
//!
//! A header here is built by hand rather than taken from an image, so the test runs on a host with no MSVC and no
//! `.pdata`, and so the expected rows are the header's own arithmetic rather than a recording of what the code did.

use anyandroid_native::unwind::{translate, Rule};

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

#[test]
fn a_push_is_a_save_of_that_register_one_slot_above_the_cfa() {
    // push rbx at prologue offset 1: rbx lands one slot above rsp, which is CFA-8.
    let translated = translate(&header(0x10, &[code(1, 0x0, 3)])).expect("a push translates");
    assert_eq!(
        translated.rules,
        vec![
            Rule::DefCfa {
                register: 7,
                offset: 8
            },
            Rule::AdvanceLoc { delta: 1 },
            Rule::Offset {
                register: 3,
                saved_at: 8
            },
        ]
    );
    assert!(translated.untranslated.is_empty());
    assert_eq!(translated.data_align, -8);
    assert_eq!(translated.return_register, 16);
}

#[test]
fn alloc_small_moves_the_cfa_by_the_bytes_it_allocates_and_its_position_must_lie_inside_the_prologue(
) {
    // sub rsp, 0x28 at offset 4: info 4 is 4*8+8 = 40 bytes, which fits a 0x30-byte prologue, so the CFA is rsp+0x30
    // from that point on. A frame that allocates and states no CFA is a frame whose return address a walker reads at
    // rsp, which is the allocation's own first byte (docs/DECISIONS.md entry 460).
    let translated =
        translate(&header(0x30, &[code(4, 0x2, 4)])).expect("an allocation translates");
    assert_eq!(
        translated.rules,
        vec![
            Rule::DefCfa {
                register: 7,
                offset: 8
            },
            Rule::AdvanceLoc { delta: 4 },
            Rule::DefCfa {
                register: 7,
                offset: 0x30
            },
        ]
    );
    // Entry 0's own shape from the probe's table: `sub rsp,0x18` is offset 4, op 2, info 0xc in a 4-byte prologue, and
    // it is an ordinary frame that has to translate. The arithmetic form of the rule refused it.
    let real =
        translate(&header(0x04, &[code(4, 0x2, 0xc)])).expect("the probe's entry 0 translates");
    assert_eq!(
        real.rules,
        vec![
            Rule::DefCfa {
                register: 7,
                offset: 8
            },
            Rule::AdvanceLoc { delta: 4 },
            Rule::DefCfa {
                register: 7,
                offset: 0x70
            },
        ]
    );
    // A code whose position is past the prologue is refused, and the refusal names both numbers.
    let refused = translate(&header(0x04, &[code(5, 0x2, 0x0)]))
        .expect_err("a code at offset 5 in a 4-byte prologue");
    assert_eq!(
        refused,
        "the code at offset 5 lies past the prologue's 4 byte(s)"
    );
}

#[test]
fn alloc_large_reads_its_size_from_the_next_slot_and_consumes_it() {
    // sub rsp, 0x20 at offset 5: info 0 means the next slot holds the size in 8-byte units, so 4 units = 32 bytes.
    let translated = translate(&header(0x40, &[code(5, 0x1, 0), 0x0004]))
        .expect("a large allocation translates");
    assert_eq!(
        translated.rules,
        vec![
            Rule::DefCfa {
                register: 7,
                offset: 8
            },
            Rule::AdvanceLoc { delta: 5 },
            Rule::DefCfa {
                register: 7,
                offset: 0x28
            },
        ]
    );
    // The slot is consumed, not read as a code: if it were read as one it would be a code at offset 64 in a 64-byte
    // prologue, and the run would report three rules for one allocation rather than two.
    assert_eq!(translated.rules.len(), 3);
}

#[test]
fn a_frame_pointer_redefines_the_cfa() {
    // lea rbp, [rsp+0x20] at offset 8 with frame register rbp and frame offset 2: the CFA becomes rbp+32.
    let mut bytes = header(0x20, &[code(8, 0x3, 0)]);
    bytes[3] = 0x26; // frame register 6 (rbp), frame offset 2
    let translated = translate(&bytes).expect("a frame pointer translates");
    assert_eq!(
        translated.rules,
        vec![
            Rule::DefCfa {
                register: 7,
                offset: 8
            },
            Rule::AdvanceLoc { delta: 8 },
            Rule::DefCfa {
                register: 6,
                offset: 32
            },
        ]
    );
}

#[test]
fn a_saved_register_names_the_slot_it_was_saved_in() {
    // mov [rsp+0x18], rsi at offset 7: the next slot is 3, so the register is saved at CFA-24.
    let translated =
        translate(&header(0x30, &[code(7, 0x4, 4), 0x0003])).expect("a save translates");
    assert_eq!(
        translated.rules,
        vec![
            Rule::DefCfa {
                register: 7,
                offset: 8
            },
            Rule::AdvanceLoc { delta: 7 },
            Rule::Offset {
                register: 4,
                saved_at: 24
            },
        ]
    );
}

#[test]
fn a_saved_xmm_register_is_a_row_at_the_slot_it_names() {
    // movaps [rsp+0x20], xmm3 at offset 6: the next slot is 2, in 16-byte units, so 32 bytes; xmm3 is DWARF register 20.
    let translated = translate(&header(0x30, &[code(6, 0x8, 3), 0x0002]))
        .expect("a saved XMM register translates");
    assert_eq!(
        translated.rules,
        vec![
            Rule::DefCfa {
                register: 7,
                offset: 8
            },
            Rule::AdvanceLoc { delta: 6 },
            Rule::Offset {
                register: 20,
                saved_at: 32
            },
        ]
    );
    assert!(translated.untranslated.is_empty());
}

#[test]
fn an_operation_this_module_does_not_translate_is_named_and_not_guessed() {
    // Operation 9 is UWOP_SAVE_XMM128_FAR, which is not translated: it appears in the list and states no rule.
    let translated = translate(&header(0x30, &[code(6, 0x9, 1), 0x0002, 0x0000]))
        .expect("an unknown operation is not a refusal");
    assert_eq!(translated.untranslated, vec![(0x9, 1)]);
    assert_eq!(
        translated.rules,
        vec![
            Rule::DefCfa {
                register: 7,
                offset: 8
            },
            Rule::AdvanceLoc { delta: 6 },
        ]
    );
}

#[test]
fn the_refusals_are_the_readers_refusals() {
    let mut version_three = header(0x10, &[code(1, 0x0, 3)]);
    version_three[0] = 0x03;
    assert_eq!(
        translate(&version_three).expect_err("version 3"),
        "unwind version 3 is not 1 or 2"
    );
    // Two codes announced, one present.
    let mut short = header(0x10, &[code(1, 0x0, 3)]);
    short[2] = 2;
    assert_eq!(
        translate(&short).expect_err("a code array past the end"),
        "2 unwind code(s) run past the end of the header"
    );
    // Ascending offsets.
    assert_eq!(
        translate(&header(0x30, &[code(2, 0x2, 0), code(3, 0x2, 0)]))
            .expect_err("ascending offsets"),
        "unwind code offsets are not in descending order (offset 3 after 2)"
    );
}

#[test]
fn what_is_emitted_parses_back_to_the_rows_it_came_from() {
    // Every operation the translator implements, in one header, emitted and read back: a translator tested only against
    // itself would pass whatever it wrote (docs/DECISIONS.md entry 450).
    let mut bytes = header(
        0x40,
        &[
            code(12, 0x8, 5), // movaps [rsp+0x20], xmm5
            0x0002,
            code(9, 0x4, 4), // mov [rsp+0x10], rsi
            0x0002,
            code(6, 0x2, 2), // sub rsp, 24
            code(2, 0x0, 3), // push rbx
        ],
    );
    bytes[3] = 0x00;
    let translated = translate(&bytes).expect("the header translates");
    assert!(translated.untranslated.is_empty());
    let encoded = translated.encode(0x1000, 0x40).expect("it encodes");
    let parsed = anyandroid_native::unwind::parse_back(&encoded).expect("it parses back");
    assert_eq!(parsed, translated.rules);
}

#[test]
fn an_untranslated_operation_is_refused_rather_than_emitted() {
    // Operation 9 is SAVE_XMM128_FAR, which has no rule here: encoding must fail, because a frame emitted with the rule
    // missing looks to a walker like a frame with nothing to restore.
    let translated =
        translate(&header(0x30, &[code(6, 0x9, 1), 0x0002, 0x0000])).expect("it translates");
    assert_eq!(translated.untranslated, vec![(0x9, 1)]);
    let refused = translated
        .encode(0x1000, 0x10)
        .expect_err("encoding a frame with no rule for an operation");
    assert_eq!(
        refused,
        "operation 0x9 (info 0x1) has no DWARF rule, so this frame is not emitted"
    );
}

#[test]
fn a_reader_that_meets_an_instruction_it_does_not_know_says_so() {
    let translated = translate(&header(0x20, &[code(4, 0x2, 2)])).expect("it translates");
    let mut encoded = translated.encode(0x1000, 0x20).expect("it encodes");
    encoded.fde.push(0x2f); // DW_CFA_expression, which this reader does not implement
    assert!(anyandroid_native::unwind::parse_back(&encoded).is_err());
}

#[test]
fn the_cie_keeps_its_code_alignment_data_alignment_and_return_register() {
    // The three CIE constants a walker reads before any row: if the emitter wrote a wrong code alignment, a wrong
    // signed data alignment or a wrong return register, the rows would still round-trip and the frame would still be
    // wrong (docs/DECISIONS.md entry 451).
    let translated = translate(&header(0x20, &[code(4, 0x2, 2)])).expect("it translates");
    let encoded = translated.encode(0x1000, 0x20).expect("it encodes");
    let (code_align, data_align, return_register) =
        anyandroid_native::unwind::parse_back_header(&encoded).expect("the header parses");
    assert_eq!((code_align, data_align, return_register), (1, -8, 16));
}

#[test]
fn the_fde_header_is_read_at_its_own_length_so_the_first_advance_is_the_first_code() {
    // The FDE header is 24 bytes. A reader that skips 16 reads the address range as instructions, and the first row it
    // reports is not the first code's offset (docs/DECISIONS.md entry 451).
    let translated = translate(&header(0x20, &[code(6, 0x2, 2)])).expect("it translates");
    let encoded = translated.encode(0x1000, 0x20).expect("it encodes");
    let parsed = anyandroid_native::unwind::parse_back(&encoded).expect("it parses back");
    assert_eq!(parsed[1], Rule::AdvanceLoc { delta: 6 });
}

#[test]
fn a_signed_data_alignment_keeps_a_save_offset_a_small_positive_number() {
    // With the data alignment read as an unsigned byte, -8 becomes 120 and every save offset comes back as a large
    // unsigned number rather than the bytes it was saved at (docs/DECISIONS.md entry 451).
    let translated = translate(&header(0x30, &[code(7, 0x4, 4), 0x0003])).expect("it translates");
    let encoded = translated.encode(0x1000, 0x30).expect("it encodes");
    let parsed = anyandroid_native::unwind::parse_back(&encoded).expect("it parses back");
    assert!(
        parsed.contains(&Rule::Offset {
            register: 4,
            saved_at: 24
        }),
        "the save came back as {parsed:?}"
    );
}

#[test]
fn the_cie_states_where_the_return_address_is_kept() {
    // The CIE's initial instructions as bytes: the CFA the frame starts from, and then the rule that says where the
    // return address was saved. Without the second one a walker leaves the return address in the register, so every
    // frame it unwinds reports the same pc while the CFA marches up the stack - which is what the throw row measured
    // before this rule existed, as a walk whose ip never advanced (docs/DECISIONS.md entry 461).
    let translated = translate(&header(0x20, &[code(4, 0x2, 2)])).expect("it translates");
    let encoded = translated.encode(0x1000, 0x20).expect("it encodes");
    // The CIE is the length, the CIE id, the version, the augmentation string, the code alignment, the data alignment
    // and the return register, and then the initial instructions.
    let instructions = &encoded.cie[13..];
    // The length first, so a CIE that lost the rule fails on the assertion below rather than on a slice range: the
    // sixteen-byte CIE this emits needs no padding, and a shorter one would panic here instead of naming what is missing.
    // Five bytes of rules and the CFA_NOP padding that brings the CIE to a four-byte boundary.
    assert_eq!(
        instructions.len(),
        7,
        "the CIE's initial instructions are {instructions:02x?}, and this test expects the CFA rule, the return address rule and nothing but padding after them"
    );
    assert_eq!(
        &instructions[5..],
        &[0x00, 0x00],
        "the bytes after the return address rule are padding, not a rule: {instructions:02x?}"
    );
    // DW_CFA_def_cfa rsp (7), 8; then DW_CFA_offset for the return register 16, factored one slot by the -8 data
    // alignment.
    let expected = [0x0c, 0x07, 0x08, 0x90, 0x01];
    assert_eq!(
        &instructions[..expected.len()],
        &expected[..],
        "the CIE's initial instructions are {instructions:02x?}, and a CIE without the return address rule describes a frame whose pc never advances"
    );
}
