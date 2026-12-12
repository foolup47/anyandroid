//! When does a PLT slot whose symbol nothing provides fail? Measured, not described (entry 320).
//!
//! `pltslot <object>` loads the object twice through the real `map::load`:
//!
//!   with a resolver that answers nothing: the load must fail, naming the symbol
//!   with a resolver that answers: the load succeeds and the PLT slot holds the resolver's address, which the guest's
//!   own function is then called through
//!
//! The first line is the measurement this bundle exists for: our loader binds eagerly, so the failure lands at load
//! rather than at the first call. What bionic does is a separate question and is not claimed here.

use anyandroid_loader::elf::Object;
use anyandroid_loader::map::load;
use anyandroid_loader::platform::Pages;

extern "C" fn answer(value: i32) -> i32 {
    value * 2
}

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("usage: pltslot <object>");
        std::process::exit(2)
    });
    let data = std::fs::read(&path).expect("the object is readable");
    let object = Object::parse(data).expect("the object parses");

    let mut pages = Pages::new();
    match load(&object, &mut pages, &|_| None) {
        Err(error) => println!(
            "pltslot: with nothing providing the symbol, the load failed: {}",
            error
        ),
        Ok(_) => {
            println!("pltslot: with nothing providing the symbol, the load SUCCEEDED, so the failure would land later");
            std::process::exit(1);
        }
    }

    let address = answer as *const () as usize as u64;
    let mut pages = Pages::new();
    let loaded = match load(&object, &mut pages, &|name| {
        if name == "a1_absent" {
            Some(address)
        } else {
            None
        }
    }) {
        Ok(loaded) => loaded,
        Err(error) => {
            println!(
                "pltslot: with a resolver that answers, the load still failed: {}",
                error
            );
            std::process::exit(1);
        }
    };

    let entry = object
        .symbols
        .iter()
        .find(|symbol| symbol.defined && symbol.name == "a1_call_absent")
        .map(|symbol| loaded.base + symbol.value)
        .expect("the fixture exports a1_call_absent");
    let call: extern "C" fn(i32) -> i32 = unsafe { std::mem::transmute(entry) };
    println!(
        "pltslot: with a resolver that answers, the load succeeded and the call returned {}",
        call(21)
    );
}
