//! What the loader writes for an `R_X86_64_64` and for a `JUMP_SLOT`, read back out of the mapped image (entry 322).
//!
//! `relocs <object>` loads the fixture once through the real `map::load`, with a resolver that names a real array for
//! `a2_external` and a real function for `a2_absent`, then:
//!
//!   reads the two `R_X86_64_64` slots out of the image and checks them against the resolver's address, the first with
//!   no addend and the second with the four-int addend the object states, and dereferences the second, so a dropped
//!   addend is a wrong pointer rather than a number nobody compares
//!   calls the fixture's own function, whose PLT slot is the only thing that can carry the resolver's address there
//!
//! Every check prints one fixed line on success and exits non-zero on the first failure, so a green run is a set of
//! sentences rather than a count.

use anyandroid_loader::elf::Object;
use anyandroid_loader::map::{load, Memory};
use anyandroid_loader::platform::Pages;

static ARRAY: [i32; 8] = [1, 2, 3, 4, 5, 6, 7, 8];

extern "C" fn answer(value: i32) -> i32 {
    value * 2
}

fn read_word(pages: &Pages, at: u64) -> u64 {
    let mut word = [0u8; 8];
    pages
        .read(at, &mut word)
        .expect("the slot is inside the image");
    u64::from_le_bytes(word)
}

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("usage: relocs <object>");
        std::process::exit(2)
    });
    let data = std::fs::read(&path).expect("the object is readable");
    let object = Object::parse(data).expect("the object parses");

    let array = ARRAY.as_ptr() as u64;
    let answer_address = answer as *const () as usize as u64;

    let mut pages = Pages::new();
    let loaded = match load(&object, &mut pages, &|name| match name {
        "a2_external" => Some(array),
        "a2_absent" => Some(answer_address),
        _ => None,
    }) {
        Ok(loaded) => loaded,
        Err(error) => {
            println!("relocs: the load failed: {}", error);
            std::process::exit(1);
        }
    };

    let address_of = |name: &str| {
        object
            .symbols
            .iter()
            .find(|symbol| symbol.defined && symbol.name == name)
            .map(|symbol| loaded.base + symbol.value)
            .unwrap_or_else(|| {
                println!("relocs: the fixture does not define {}", name);
                std::process::exit(1);
            })
    };

    let plain = read_word(&pages, address_of("a2_plain"));
    let offset = read_word(&pages, address_of("a2_offset"));
    println!(
        "relocs: resolver 0x{:x} addend-0 slot 0x{:x} addend-16 slot 0x{:x} difference {}",
        array,
        plain,
        offset,
        offset.wrapping_sub(plain)
    );

    let mut ok = true;
    if plain == array {
        println!("relocs: R_X86_64_64 with addend 0 holds the resolver's address");
    } else {
        println!(
            "relocs: R_X86_64_64 with addend 0 holds 0x{:x}, not the resolver's address 0x{:x}",
            plain, array
        );
        ok = false;
    }
    if offset == array + 16 {
        println!("relocs: R_X86_64_64 with addend 16 holds the resolver's address plus 16");
    } else {
        println!(
            "relocs: R_X86_64_64 with addend 16 holds 0x{:x}, not 0x{:x}",
            offset,
            array + 16
        );
        ok = false;
    }

    // The addend is the difference between a slot that points at the array and one that points four ints into it, so
    // the check that can fail on a dropped addend is the pointer, not the number beside it.
    let fifth = unsafe { *(offset as *const i32) };
    if fifth == 5 {
        println!(
            "relocs: the addend-16 slot reads 5, the fifth element of the array the resolver named"
        );
    } else {
        println!(
            "relocs: the addend-16 slot reads {}, not the fifth element of the array",
            fifth
        );
        ok = false;
    }

    let entry = address_of("a2_call_absent");
    let call: extern "C" fn(i32) -> i32 = unsafe { std::mem::transmute(entry) };
    let got = call(21);
    if got == 43 {
        println!("relocs: the JUMP_SLOT call returned 43");
    } else {
        println!("relocs: the JUMP_SLOT call returned {}, not 43", got);
        ok = false;
    }

    if !ok {
        std::process::exit(1);
    }
}
