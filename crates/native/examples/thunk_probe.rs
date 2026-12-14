//! Measure the transition across a System V to Windows thunk, argument by argument.
//!
//! Why it exists: item 1 of A4 is a measured thunk for a fixed-arity host call, and a call that returns the right number
//! proves only that something carried the arguments. The guest puts a distinct sentinel in every integer argument
//! position and a distinct value in both float positions; the host function on the far side of the thunk reports what it
//! received in each named parameter and what it computed from them, so a swap shows up as a wrong value in a named
//! parameter rather than as a plausible number (docs/DECISIONS.md entries 425 and 428).
//!
//! The thunk is the compiler's: a `sysv64` function that forwards to a `win64` one, which is the mapping the stage needs
//! and the one this probe measures. What it prints is what it relied on and what it saw.

use anyandroid_native::{register_host_module, shim, Image};
use std::sync::atomic::{AtomicU64, Ordering};

static CHECKSUM: AtomicU64 = AtomicU64::new(0);
static FLOATS: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static RECEIVED: [AtomicU64; 6] = [
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
];
static SEEN: AtomicU64 = AtomicU64::new(0);

/// A checksum that changes if any argument changes, so a wrong value in one position cannot cancel another.
fn mix(acc: u64, value: u64, position: u64) -> u64 {
    acc.rotate_left(7)
        ^ value
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(position)
}

/// The Windows side of the boundary. The guest is System V; this function is entered with the Win64 convention, so its
/// first four integers arrive in rcx, rdx, r8 and r9, its floats in xmm0 and xmm1 with their slots in the shadow space,
/// and its fifth and sixth integers on the stack.
unsafe extern "win64" fn host_target(
    a1: u64,
    a2: u64,
    a3: u64,
    a4: u64,
    a5: u64,
    a6: u64,
    f1: f64,
    f2: f64,
) -> u64 {
    let mut seen = 0u64;
    for (position, value) in [a1, a2, a3, a4, a5, a6].iter().enumerate() {
        seen = mix(seen, *value, position as u64);
    }
    FLOATS[0].store(f1.to_bits(), Ordering::SeqCst);
    FLOATS[1].store(f2.to_bits(), Ordering::SeqCst);
    seen = mix(seen, f1.to_bits(), 6);
    seen = mix(seen, f2.to_bits(), 7);
    SEEN.store(seen, Ordering::SeqCst);
    // A positional fold, so two sentinels swapped between positions change the return: a plain sum cannot see a swap.
    let mut sum = 0u64;
    for (position, value) in [a1, a2, a3, a4, a5, a6].iter().enumerate() {
        RECEIVED[position].store(*value, Ordering::SeqCst);
        sum = sum.rotate_left(11) ^ value.wrapping_add(position as u64);
    }
    CHECKSUM.store(sum, Ordering::SeqCst);
    println!("thunk: host_target received a1..a6 {a1:016x} {a2:016x} {a3:016x} {a4:016x} {a5:016x} {a6:016x}");
    println!("thunk: host_target received f1 {:.1} f2 {:.1}", f1, f2);
    sum
}

/// The System V side of the boundary: the guest calls this pointer, and it forwards to the Windows function. This is the
/// thunk - a call entered with one convention that enters the other.
unsafe extern "sysv64" fn thunk(
    a1: u64,
    a2: u64,
    a3: u64,
    a4: u64,
    a5: u64,
    a6: u64,
    f1: f64,
    f2: f64,
) -> u64 {
    host_target(a1, a2, a3, a4, a5, a6, f1, f2)
}

fn main() {
    let object = match std::env::args().nth(1) {
        Some(path) => path,
        None => {
            eprintln!("thunk: usage: thunk_probe <object>");
            std::process::exit(2);
        }
    };
    println!("thunk: host {}", std::env::consts::OS);
    let data = match std::fs::read(&object) {
        Ok(data) => data,
        Err(e) => {
            println!("thunk: the guest {object} could not be read: {e}");
            std::process::exit(2);
        }
    };
    let facts = match anyandroid_native::inspect(&data) {
        Ok(facts) => facts,
        Err(e) => {
            println!("thunk: the guest is not an ELF object this loader reads: {e}");
            std::process::exit(2);
        }
    };
    for name in &facts.needed {
        register_host_module(name);
    }
    let image = match Image::load_with(&object, data, &shim::table()) {
        Ok(image) => image,
        Err(e) => {
            println!("thunk: the guest did not load: {e}");
            std::process::exit(2);
        }
    };
    println!(
        "thunk: the guest loaded on this host, {} bytes, {} symbols resolved",
        image.size,
        image.resolutions.len()
    );
    let call: unsafe extern "sysv64" fn(usize) -> u64 = match image.symbol("guest_call") {
        Ok(address) => unsafe {
            std::mem::transmute::<usize, unsafe extern "sysv64" fn(usize) -> u64>(address.0)
        },
        Err(e) => {
            println!("thunk: guest_call is not in the guest: {e}");
            std::process::exit(2);
        }
    };
    // The mapping the thunk relies on, printed before the call so a reader has it whether or not the call returns.
    println!(
        "thunk: the mapping this thunk relies on: guest rdi,rsi,rdx,rcx,r8,r9 -> host rcx,rdx,r8,r9,stack,stack; \
         guest xmm0,xmm1 -> host xmm0,xmm1 with slots in the shadow space; return rax on both sides"
    );
    let returned = unsafe { call(thunk as *const () as usize) };
    let sentinels: [u64; 6] = [
        0x1111_1111_1111_1111,
        0x2222_2222_2222_2222,
        0x3333_3333_3333_3333,
        0x4444_4444_4444_4444,
        0x5555_5555_5555_5555,
        0x6666_6666_6666_6666,
    ];
    let want: u64 = sentinels.iter().enumerate().fold(0u64, |acc, (i, v)| {
        acc.rotate_left(11) ^ v.wrapping_add(i as u64)
    });
    println!("thunk: the guest returned {returned:016x}, and the sentinels sum to {want:016x}");
    // Two different folds, each named for what it folds: the eight-value one covers the floats as bit patterns and is a
    // fingerprint of everything received, and the six-value one is what the return is compared against. Printing them
    // as if they should agree read as the host disagreeing with itself (docs/DECISIONS.md entry 429).
    println!(
        "thunk: the host function's eight-value fingerprint is {:016x}, and its six-integer fold, which the return is compared against, is {:016x}",
        SEEN.load(Ordering::SeqCst),
        CHECKSUM.load(Ordering::SeqCst)
    );
    let floats = [1.5f64.to_bits(), 2.5f64.to_bits()];
    for (position, want) in floats.iter().enumerate() {
        let got = FLOATS[position].load(Ordering::SeqCst);
        if got != *want {
            println!(
                "thunk: FAILED: f{} arrived with bits {got:016x} and the guest sent {want:016x}",
                position + 1
            );
            std::process::exit(1);
        }
    }
    let mut misplaced = Vec::new();
    for (position, sentinel) in sentinels.iter().enumerate() {
        let got = RECEIVED[position].load(Ordering::SeqCst);
        if got != *sentinel {
            misplaced.push(format!(
                "a{} was {got:016x} and the guest sent {sentinel:016x}",
                position + 1
            ));
        }
    }
    if !misplaced.is_empty() {
        for line in &misplaced {
            println!("thunk: FAILED: {line}");
        }
        std::process::exit(1);
    }
    if returned != want {
        println!("thunk: FAILED: the return {returned:016x} does not match the positional fold {want:016x}");
        std::process::exit(1);
    }
    println!("thunk: each of a1..a6 arrived in its own position, and f1 1.5 and f2 2.5 arrived as floats");
    println!("thunk: every sentinel arrived in the parameter position the guest put it in, across the thunk");
}
