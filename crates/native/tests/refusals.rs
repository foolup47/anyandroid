//! The loader's refusals, which are as much of its contract as what it accepts (docs/DECISIONS.md
//! entry 82). These run without any object: they are about the header checks that come before a
//! single byte is mapped.

use anyandroid_native::{sys, Image, LoadError};

fn header(mut f: impl FnMut(&mut [u8])) -> Vec<u8> {
    let mut b = vec![0u8; 64];
    b[0..4].copy_from_slice(b"\x7fELF");
    b[4] = 2; // 64-bit
    b[5] = 1; // little-endian
    b[6] = 1; // version
    b[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
    b[18..20].copy_from_slice(&62u16.to_le_bytes()); // x86_64
    b[32..40].copy_from_slice(&64u64.to_le_bytes()); // e_phoff
    b[54..56].copy_from_slice(&56u16.to_le_bytes()); // e_phentsize
    b[56..58].copy_from_slice(&1u16.to_le_bytes()); // e_phnum
    f(&mut b);
    b
}

fn err(b: Vec<u8>) -> String {
    match Image::load("test", b) {
        Ok(_) => panic!("the loader accepted an object it should have refused"),
        Err(e) => e.to_string(),
    }
}

#[test]
fn something_that_is_not_elf_is_refused_by_name() {
    assert!(err(b"not an elf at all, not even close".to_vec()).contains("no ELF magic"));
}

#[test]
fn a_32_bit_object_is_refused_by_class() {
    let e = err(header(|b| b[4] = 1));
    assert!(e.contains("class 1"), "{e}");
}

#[test]
fn an_arm_object_is_refused_by_machine() {
    let e = err(header(|b| b[18..20].copy_from_slice(&183u16.to_le_bytes())));
    assert!(e.contains("e_machine 183"), "{e}");
}

#[test]
fn a_relocatable_object_is_refused_by_type() {
    let e = err(header(|b| b[16..18].copy_from_slice(&1u16.to_le_bytes())));
    assert!(e.contains("e_type 1"), "{e}");
}

#[test]
fn program_headers_that_run_past_the_file_are_refused() {
    let e = err(header(|b| b[56..58].copy_from_slice(&40u16.to_le_bytes())));
    assert!(e.contains("past the end of the file"), "{e}");
}

#[test]
fn the_alignment_helper_rounds_up() {
    assert_eq!(sys::align_up(0, 16), 0);
    assert_eq!(sys::align_up(1, 16), 16);
    assert_eq!(sys::align_up(16, 16), 16);
    assert_eq!(sys::align_up(17, 8), 24);
    assert_eq!(sys::align_up(5, 0), 5);
}

#[test]
fn a_load_error_says_which_relocation_it_refused() {
    let e = LoadError::Relocation {
        kind: 6,
        offset: 0x1234,
    }
    .to_string();
    assert!(e.contains("relocation type 6"), "{e}");
    assert!(e.contains("0x1234"), "{e}");
}
