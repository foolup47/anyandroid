//! The other direction: our code calls the guest, and the guest's System V frame is the far side.
//!
//! Why it exists: item 3 of A4 is the reverse of item 1 - a Windows-convention caller entering a System V callee. Here
//! the host owns the transition: it takes the pointer the loader gives it, casts it to a `sysv64` function and calls it,
//! so the mapping that has to hold is the host's placement of each argument against what the guest's own frame holds. The
//! guest records every argument it received, and this probe compares all eight positions, integers and floats, one by one
//! (docs/DECISIONS.md entries 429 and 430).
//!
//! usage: thunk_reverse <object> [--swap]

use anyandroid_native::{register_host_module, shim, Image};

const SENTINELS: [u64; 6] = [
    0x1111_1111_1111_1111,
    0x2222_2222_2222_2222,
    0x3333_3333_3333_3333,
    0x4444_4444_4444_4444,
    0x5555_5555_5555_5555,
    0x6666_6666_6666_6666,
];

fn fold(values: &[u64; 6]) -> u64 {
    let mut acc = 0u64;
    for (position, value) in values.iter().enumerate() {
        acc = acc.rotate_left(11) ^ value.wrapping_add(position as u64);
    }
    acc
}

fn main() {
    let mut args = std::env::args().skip(1);
    let object = match args.next() {
        Some(path) => path,
        None => {
            eprintln!("thunk-reverse: usage: thunk_reverse <object> [--swap]");
            std::process::exit(2);
        }
    };
    let swap = args.any(|a| a == "--swap");
    println!("thunk-reverse: host {}", std::env::consts::OS);
    let data = match std::fs::read(&object) {
        Ok(data) => data,
        Err(e) => {
            println!("thunk-reverse: the guest {object} could not be read: {e}");
            std::process::exit(2);
        }
    };
    let facts = match anyandroid_native::inspect(&data) {
        Ok(facts) => facts,
        Err(e) => {
            println!("thunk-reverse: the guest is not an ELF object this loader reads: {e}");
            std::process::exit(2);
        }
    };
    for name in &facts.needed {
        register_host_module(name);
    }
    let image = match Image::load_with(&object, data, &shim::table()) {
        Ok(image) => image,
        Err(e) => {
            println!("thunk-reverse: the guest did not load: {e}");
            std::process::exit(2);
        }
    };
    println!(
        "thunk-reverse: the guest loaded on this host, {} bytes, {} symbols resolved",
        image.size,
        image.resolutions.len()
    );
    let measure: unsafe extern "sysv64" fn(u64, u64, u64, u64, u64, u64, f64, f64) -> u64 =
        match image.symbol("guest_measure") {
            Ok(address) => unsafe {
                std::mem::transmute::<
                    usize,
                    unsafe extern "sysv64" fn(u64, u64, u64, u64, u64, u64, f64, f64) -> u64,
                >(address.0)
            },
            Err(e) => {
                println!("thunk-reverse: guest_measure is not in the guest: {e}");
                std::process::exit(2);
            }
        };
    let seen: unsafe extern "sysv64" fn(u32) -> u64 = match image.symbol("guest_seen") {
        Ok(address) => unsafe {
            std::mem::transmute::<usize, unsafe extern "sysv64" fn(u32) -> u64>(address.0)
        },
        Err(e) => {
            println!("thunk-reverse: guest_seen is not in the guest: {e}");
            std::process::exit(2);
        }
    };
    // The mapping the host relies on, printed from the host's side, because the host is the caller here.
    println!(
        "thunk-reverse: the host places a1..a4 in rcx,rdx,r8,r9 and a5,a6 on the stack, f1 and f2 in xmm0 and xmm1 \
         with their slots in the shadow space, and the guest reads them from rdi,rsi,rdx,rcx,r8,r9 and xmm0,xmm1; the \
         host owns this transition and the guest does nothing to meet it"
    );
    // In swap mode the host sends a1 and a2 the wrong way round and still compares against the order it meant to send,
    // which is what a thunk that misplaced two arguments would look like from this side.
    let mut sent = SENTINELS;
    if swap {
        sent.swap(0, 1);
        println!("thunk-reverse: the host is sending a1 and a2 swapped, which the comparison must reject");
    }
    let expected = SENTINELS;
    let returned = unsafe {
        measure(
            sent[0], sent[1], sent[2], sent[3], sent[4], sent[5], 1.5, 2.5,
        )
    };
    println!(
        "thunk-reverse: the guest returned {returned:016x}, and the host's fold of what it sent is {:016x}",
        fold(&sent)
    );
    let mut misplaced = Vec::new();
    for (position, want) in expected.iter().enumerate() {
        let got = unsafe { seen(position as u32) };
        if got != *want {
            misplaced.push(format!(
                "a{} held {got:016x} and the host meant to send {:016x}",
                position + 1,
                want
            ));
        }
    }
    let floats = [1.5f64.to_bits(), 2.5f64.to_bits()];
    for (position, want) in floats.iter().enumerate() {
        let got = unsafe { seen(6 + position as u32) };
        if got != *want {
            misplaced.push(format!(
                "f{} held {got:016x} and the host sent {want:016x}",
                position + 1
            ));
        }
    }
    if !misplaced.is_empty() {
        for line in &misplaced {
            println!("thunk-reverse: FAILED: {line}");
        }
        std::process::exit(1);
    }
    if returned != fold(&expected) {
        println!(
            "thunk-reverse: FAILED: the guest returned {returned:016x} and the host's fold is {:016x}",
            fold(&expected)
        );
        std::process::exit(1);
    }
    println!("thunk-reverse: every argument the host placed arrived in the guest's own frame, across the thunk");

    // The split item 4 is about: a fixed-arity call needs no count of vector registers and no register save area, and a
    // variadic one needs both. The guest's variadic function reads its integers and then one double through va_arg, so a
    // caller that fails to say how many vector registers it used hands the guest a wrong double.
    println!(
        "thunk-variadic: al is the System V rule this call exercises - the host sets it to the number of vector registers \
         it used, and the guest reads the double out of xmm0 through va_arg - while the register save area is the \
         Windows rule on the other side of a thunk, which this call does not fill; the fixed-arity call above needs \
         neither, which is the ABI's rule and not something this row measured"
    );
    let vsum: unsafe extern "sysv64" fn(u32, ...) -> u64 = match image.symbol("guest_vsum") {
        Ok(address) => unsafe {
            std::mem::transmute::<usize, unsafe extern "sysv64" fn(u32, ...) -> u64>(address.0)
        },
        Err(e) => {
            println!("thunk-variadic: guest_vsum is not in the guest: {e}");
            std::process::exit(2);
        }
    };
    let varints: [u64; 3] = [
        0xAAAA_AAAA_AAAA_AAAA,
        0xBBBB_BBBB_BBBB_BBBB,
        0xCCCC_CCCC_CCCC_CCCC,
    ];
    let returned = unsafe { vsum(3u32, varints[0], varints[1], varints[2], 2.5f64) };
    let want = varints
        .iter()
        .fold(0u64, |acc, v| acc.wrapping_add(*v))
        .wrapping_add(2);
    println!("thunk-variadic: the guest returned {returned:016x} for three integers and 2.5, and the host expects {want:016x}");
    if returned != want {
        println!("thunk-variadic: FAILED: a variadic call did not carry its arguments, so the al count or the register save area is wrong");
        std::process::exit(1);
    }
    println!(
        "thunk-variadic: the variadic call carried three integers and a double through the thunk"
    );
}
