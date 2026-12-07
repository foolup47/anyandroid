//! The start-up probe: the object's own code, which a loader runs before anything calls into it, and the
//! protection the GOT lives under (docs/DECISIONS.md entry 88).
//!
//! Two loads. The first is an object built with `-z nodelete`, a flag this loader does not honour, and
//! the refusal has to name it. The second is the fixture, and what it prints is:
//!
//! - the flags the file sets and this loader's verdict on each of them;
//! - the start-up and shutdown entries the file declares, with the order they are called in;
//! - the `PT_GNU_RELRO` range, and the protection the platform reports for it afterwards, read back from
//!   `/proc/self/maps` or `VirtualQuery` rather than asserted;
//! - the order the object's own functions ran in, read out of the object's data before any call is made
//!   into it, and again after it is unloaded.
//!
//! Every number the checks compare against comes from the fixture's source: the sequence is 1 to 6, the
//! constructor writes 0xc0de1234 and the destructor 0xf1f1f1f1.

use anyandroid_native::sys;
use anyandroid_native::{Host, Image};

/// The value the constructor writes, and the value the destructor writes. Nothing else writes either.
const CTOR: u64 = 0xc0de1234;
const DTOR: u64 = 0xf1f1f1f1;

fn main() {
    let mut args = std::env::args().skip(1);
    let (path, refused_path) = match (args.next(), args.next()) {
        (Some(p), Some(r)) => (p, r),
        _ => {
            eprintln!("usage: init <object.so> <object-with-a-flag-the-loader-refuses.so>");
            std::process::exit(2);
        }
    };
    println!("start-up probe (docs/DECISIONS.md entry 88)");
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);

    // 1. The flag this loader refuses. Nothing is mapped: the flags are read before a page is committed.
    let refused_bytes = std::fs::read(&refused_path).expect("read the refused object");
    println!(
        "object with a refused flag: {refused_path}, {} bytes",
        refused_bytes.len()
    );
    let mut refused_named = false;
    match Image::load_with(&refused_path, refused_bytes, &Host::new()) {
        Ok(_) => {
            println!("load accepted an object with a flag it does not honour: that is the defect")
        }
        Err(e) => {
            println!("load refused: {e}");
            refused_named = e.to_string().contains("DF_1_NODELETE");
        }
    }

    // 2. The fixture.
    let data = std::fs::read(&path).expect("read the object");
    println!("object: {path}, {} bytes", data.len());
    let image = match Image::load_with(&path, data, &Host::new()) {
        Ok(i) => i,
        Err(e) => {
            println!("load failed: {e}");
            std::process::exit(1);
        }
    };
    println!(
        "load base: {:#x}, span {} bytes ({} pages)",
        image.base,
        image.size,
        image.size / 4096
    );
    for line in &image.flag_lines {
        println!("flag: {line}");
    }
    let dynv = |v: Option<u64>| match v {
        Some(v) => format!("{v:#x}"),
        None => "absent".to_string(),
    };
    println!(
        "dynamic: DT_INIT {}, DT_INIT_ARRAY {} entries, DT_FINI_ARRAY {} entries, DT_FINI {}",
        dynv(image.init),
        image.init_array.len(),
        image.fini_array.len(),
        dynv(image.fini)
    );
    match image.relro {
        Some((vaddr, memsz)) => println!("pt_gnu_relro: vaddr {vaddr:#x} size {memsz}"),
        None => println!("pt_gnu_relro: absent"),
    }
    println!("relro: {}", image.relro_note);

    // The platform's own answer about the two pages that matter: the one the relro range made
    // read-only, and a data page outside it, which must stay writable. A loader's word for either
    // would prove nothing.
    let mut relro_bits = None;
    if let Some((start, end)) = image.relro_applied {
        match sys::protection_of(start) {
            Some((bits, detail)) => {
                println!(
                    "protection at {start:#x} (relro {start:#x}..{end:#x}): {} ({detail})",
                    perms(bits)
                );
                relro_bits = Some(bits);
            }
            None => println!(
                "protection at {start:#x}: the platform would not report it on {} {}",
                std::env::consts::OS,
                std::env::consts::ARCH
            ),
        }
    }
    let data_at = image.symbol("init_order").expect("init_order").0;
    let mut data_bits = None;
    match sys::protection_of(data_at) {
        Some((bits, detail)) => {
            println!(
                "protection at {data_at:#x} (the object's data): {} ({detail})",
                perms(bits)
            );
            data_bits = Some(bits);
        }
        None => println!(
            "protection at {data_at:#x}: the platform would not report it on {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        ),
    }

    // The order the object's own functions ran in, read out of its data. No call has been made into the
    // object yet: this is the loader's own read, so a value here is a value the loader's start-up path
    // produced.
    let order_at = image.symbol("init_order").expect("init_order").0;
    let order_len_at = image.symbol("init_order_len").expect("init_order_len").0;
    let after_load = sequence(&image, order_at, order_len_at);
    println!("start-up order after the load, before any call: {after_load:?}");
    let ctor_before = image.read_u64(image.symbol("ctor_slot").expect("ctor_slot").0);
    println!("ctor_slot before any call: {ctor_before:#x}");
    let dtor_before = image.read_u64(image.symbol("dtor_slot").expect("dtor_slot").0);
    println!("dtor_slot before unload: {dtor_before:#x}");

    // Now the calls.
    let ctor_value = image.entry0("ctor_value").expect("ctor_value");
    let order_len_value = image.entry0("order_len_value").expect("order_len_value");
    let order_at_call = image.entry1("order_at").expect("order_at");
    let dtor_value = image.entry0("dtor_value").expect("dtor_value");
    let ctor_called = unsafe { ctor_value() };
    let len_called = unsafe { order_len_value() };
    let mut called = Vec::new();
    for i in 0..len_called.max(0) {
        called.push(unsafe { order_at_call(i) });
    }
    println!("ctor_value() returned {ctor_called:#x}");
    println!("order_len_value() returned {len_called}");
    println!("order_at() read back through the object: {called:?}");

    // 3. Unload: the shutdown code, in the order a loader uses.
    let mut image = image;
    match image.unload() {
        Ok(()) => println!(
            "unload: ran {} .fini_array entries in reverse, then DT_FINI",
            image.fini_array.len()
        ),
        Err(e) => {
            println!("unload failed: {e}");
            std::process::exit(1);
        }
    }
    let after_unload = sequence(&image, order_at, order_len_at);
    println!("start-up and shutdown order after unload: {after_unload:?}");
    let dtor_after = image.read_u64(image.symbol("dtor_slot").expect("dtor_slot").0);
    let dtor_called = unsafe { dtor_value() };
    println!("dtor_slot after unload: {dtor_after:#x}");
    println!("dtor_value() returned {dtor_called:#x}");

    let honours = |name: &str| {
        image
            .flag_lines
            .iter()
            .any(|l| l.starts_with(name) && l.contains("honoured"))
    };
    let checks: [(&str, bool); 10] = [
        (
            "an object that sets DF_1_NODELETE is refused, and the refusal names it",
            refused_named,
        ),
        (
            "the object sets DF_BIND_NOW and the loader honours it",
            image.flags & 0x8 != 0 && honours("DF_BIND_NOW"),
        ),
        (
            "the object sets DF_1_NOW and the loader honours it",
            image.flags_1 & 0x1 != 0 && honours("DF_1_NOW"),
        ),
        (
            "the PT_GNU_RELRO range was made read-only, a whole number of pages of it",
            matches!(image.relro_applied, Some((s, e)) if e > s && (e - s) % 4096 == 0),
        ),
        (
            "the platform reports the relro page as readable, not writable, not executable",
            relro_bits == Some(sys::PROT_READ),
        ),
        (
            "the platform reports the object's data page outside the relro range as writable",
            matches!(data_bits, Some(b) if b & sys::PROT_WRITE != 0),
        ),
        (
            "DT_INIT ran before DT_INIT_ARRAY, and the array in ascending order",
            after_load == vec![1, 2, 3],
        ),
        (
            "the constructor's value is there before the first call into the object",
            ctor_before == CTOR && ctor_called == CTOR as i64,
        ),
        (
            "the destructor's value is not there before the unload",
            dtor_before == 0,
        ),
        (
            "the array ran in reverse and DT_FINI last, after the unload",
            after_unload == vec![1, 2, 3, 4, 5, 6] && dtor_after == DTOR,
        ),
    ];
    let failed = checks.iter().filter(|(_, ok)| !*ok).count();
    for (what, ok) in &checks {
        println!("check: {what}: {}", if *ok { "ok" } else { "FAILED" });
    }
    println!(
        "checks: {} of {} passed",
        checks.len() - failed,
        checks.len()
    );
    if failed > 0 {
        std::process::exit(1);
    }
}

/// The object's own start-up sequence, read out of its data through the loader.
fn sequence(image: &Image, order_at: usize, order_len_at: usize) -> Vec<u64> {
    let len = image.read_u64(order_len_at) as usize;
    (0..len.min(8))
        .map(|i| image.read_u64(order_at + i * 8))
        .collect()
}

fn perms(p: u32) -> String {
    format!(
        "{}{}{}",
        if p & sys::PROT_READ != 0 { 'r' } else { '-' },
        if p & sys::PROT_WRITE != 0 { 'w' } else { '-' },
        if p & sys::PROT_EXEC != 0 { 'x' } else { '-' }
    )
}
