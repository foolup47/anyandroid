//! The C++ ABI's atexit list (docs/DECISIONS.md entry 95): the order the handlers run in, the dso scoping,
//! the thread-local variant, and the loader's own unload path.
//!
//! Every expected order here comes from the fixture's source, not from a previous run: `register_own`
//! registers tags 1, 2, 3 in that order, so a per-dso finalize has to produce 3, 2, 1; the second dso's tag
//! 4 must not appear until a null finalize; the thread-local tag 5 must appear only when this thread's
//! handlers are run. The probe reads the tags out of the object's own log through the loader's read, so what
//! it compares is what the handlers wrote.

use anyandroid_native::{shim, Image};

/// The tags, in the order the fixture's source registers them.
const OWN: [u64; 3] = [3, 2, 1];
const WITH_OTHER: [u64; 4] = [3, 2, 1, 4];
const WITH_THREAD: [u64; 5] = [3, 2, 1, 4, 5];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = match args.get(1) {
        Some(p) => p.clone(),
        None => {
            eprintln!("usage: atexit <atexit-fixture.so>");
            std::process::exit(2);
        }
    };
    println!("atexit probe (docs/DECISIONS.md entry 95)");
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    println!("object: {path}");

    let mut checks: Vec<(String, bool)> = Vec::new();
    let table = shim::table();
    let data = std::fs::read(&path).expect("read the object");
    let image = match Image::load_with(&path, data, &table) {
        Ok(i) => i,
        Err(e) => {
            println!("load failed: {e}");
            std::process::exit(1);
        }
    };

    // 1. Register, then finalize this dso. Reverse order, and the other dso's handler stays put.
    let registered = unsafe { image.entry0("register_own").expect("register_own")() };
    println!("register_own returned {registered} (0 means all three registered)");
    let other = unsafe { image.entry0("register_other").expect("register_other")() };
    println!("register_other returned {other} (0 means registered)");
    println!("registrations waiting: {}", shim::atexit::pending());
    unsafe { image.entry0("finalize_own").expect("finalize_own")() };
    println!(
        "after finalize_own, registrations waiting: {}",
        shim::atexit::pending()
    );
    let log = read_log(&image);
    println!("the order the handlers ran in: {log:?}");
    checks.push((
        "finalizing one dso runs its own handlers in reverse registration order, and only those"
            .to_string(),
        log == OWN,
    ));

    // 2. A null finalize runs the rest.
    unsafe { image.entry0("finalize_null").expect("finalize_null")() };
    println!(
        "after finalize_null, registrations waiting: {}",
        shim::atexit::pending()
    );
    let log = read_log(&image);
    println!("the order the handlers ran in: {log:?}");
    checks.push((
        "a null finalize runs the handlers the first finalize left, and nothing twice".to_string(),
        log == WITH_OTHER,
    ));

    // 3. The thread-local variant: registered against this thread, run by this thread's list.
    let tl = unsafe {
        image
            .entry0("register_thread_local")
            .expect("register_thread_local")()
    };
    println!("register_thread_local returned {tl} (0 means registered)");
    println!("registrations waiting: {}", shim::atexit::pending());
    shim::atexit::run_thread_locals();
    println!(
        "after this thread's handlers ran, registrations waiting: {}",
        shim::atexit::pending()
    );
    let log = read_log(&image);
    println!("the order the handlers ran in: {log:?}");
    checks.push((
        "the thread-local handler runs only when that thread's list is run, and last".to_string(),
        log == WITH_THREAD,
    ));

    // 4. The loader's own unload path: a fresh image, three handlers, no explicit finalize. Unloading has to
    // run them, because that is what a dso's unload means for the ABI's list.
    let data = std::fs::read(&path).expect("read the object");
    let mut second = Image::load_with(&path, data, &table).expect("load the object a second time");
    let registered = unsafe { second.entry0("register_own").expect("register_own")() };
    println!("second image: register_own returned {registered}");
    println!(
        "second image: registrations waiting: {}",
        shim::atexit::pending()
    );
    let before = read_log(&second);
    println!("second image: the log before unload: {before:?}");
    second.unload().expect("unload the second image");
    let after = read_log(&second);
    println!("second image: the log after unload: {after:?}");
    println!(
        "second image: registrations waiting: {}",
        shim::atexit::pending()
    );
    checks.push((
        "unloading the image runs that dso's handlers in reverse order without an explicit finalize"
            .to_string(),
        after == OWN,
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

/// Read the tags the fixture's handlers appended, out of the object's own memory.
fn read_log(image: &Image) -> Vec<u64> {
    let (at, _) = image.symbol("atexit_log").expect("atexit_log");
    let (len_at, _) = image.symbol("atexit_log_len").expect("atexit_log_len");
    let len = image.read_u64(len_at) as usize;
    (0..len.min(8))
        .map(|i| image.read_u64(at + i * 8))
        .collect()
}
