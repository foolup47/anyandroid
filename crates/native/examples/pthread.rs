//! The pthread subset, in Bionic's layouts (docs/DECISIONS.md entry 96).
//!
//! The layout table is printed from the shim's own declaration of Bionic's sizes, and the fixture prints
//! what it thinks the same type is, so the two have to agree and neither is taken on trust. Everything else
//! is the fixture's own numbers: the four mutex return codes, the canary after the mutex, a thread's return
//! value coming back through join, the handle `pthread_self` answers with, the once counter and the tag a
//! key destructor wrote when its thread finished.

use anyandroid_native::{shim, Image};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = match args.get(1) {
        Some(p) => p.clone(),
        None => {
            eprintln!("usage: pthread <pthread-fixture.so>");
            std::process::exit(2);
        }
    };
    println!("pthread probe (docs/DECISIONS.md entry 96)");
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    println!("object: {path}");

    println!("the layouts, from Bionic's bits/pthread_types.h at android-14.0.0_r1:");
    for (name, size, source) in shim::pthread::LAYOUT {
        println!("  {name:<20} {size:>3} bytes  {source}");
    }

    let data = std::fs::read(&path).expect("read the object");
    let image = match Image::load_with(&path, data, &shim::table()) {
        Ok(i) => i,
        Err(e) => {
            println!("load failed: {e}");
            std::process::exit(1);
        }
    };

    let mut checks: Vec<(String, bool)> = Vec::new();

    // The layout the object compiled against is Bionic's, and it is the one the shim implements.
    let fixture_size = unsafe { image.entry0("mutex_size").expect("mutex_size")() };
    println!("the fixture's own sizeof(bionic_mutex_t): {fixture_size}");
    let declared = shim::pthread::LAYOUT[0].1;
    checks.push((
        format!("the fixture and the shim both say a Bionic mutex is {declared} bytes"),
        fixture_size as usize == declared,
    ));

    let codes = unsafe { image.entry0("mutex_roundtrip").expect("mutex_roundtrip")() };
    println!("mutex_roundtrip: {codes} (0 means init, lock, unlock and destroy all returned 0)");
    checks.push((
        "init, lock, unlock and destroy all return 0".to_string(),
        codes == 0,
    ));

    let canary = unsafe { image.entry0("mutex_canary").expect("mutex_canary")() };
    println!("the canary after the mutex: {canary:#x}");
    checks.push((
        "the canary after Bionic's 40 bytes is untouched".to_string(),
        canary == 0x5151_5151_5151_5151,
    ));

    let joined = unsafe { image.entry0("thread_roundtrip").expect("thread_roundtrip")() };
    println!("thread_roundtrip: {joined:#x} (the start routine returns its argument plus one, so 0x5eed becomes 0x5eee)");
    checks.push((
        "a thread started through the shim returns its start routine's value through join"
            .to_string(),
        joined == 0x5eee,
    ));

    let me = unsafe { image.entry0("self_stable").expect("self_stable")() };
    println!("pthread_self, twice: {me} (zero if the two calls disagreed)");
    checks.push((
        "pthread_self answers with the same handle twice, and it is not zero".to_string(),
        me != 0,
    ));

    let once = unsafe { image.entry0("once_twice").expect("once_twice")() };
    println!("once_twice: {once} (the routine runs once however often it is asked)");
    checks.push((
        "the once routine runs exactly once across two calls".to_string(),
        once == 1,
    ));

    let tag = unsafe { image.entry0("key_roundtrip").expect("key_roundtrip")() };
    println!(
        "key_roundtrip: {tag:#x} (0xbeef is the value the thread set, written by its destructor)"
    );
    checks.push((
        "a key's destructor runs when the thread that set the value finishes".to_string(),
        tag == 0xbeef,
    ));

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
