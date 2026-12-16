//! Which rung of the table answered a name, for the names that sit on more than one (docs/DECISIONS.md entry 497).
//!
//! The table has three rungs: what this slice implements, the trap column, and the host's own names. The first rung has to
//! win, and the way it wins is the exclusion set in `table()` rather than the order the entries were added. This prints,
//! for each name the row asks about, the address the table answers, the address this slice's own entry has, and the
//! address the host's libraries give - so a shadowed name is visible as a table address that equals the host's and not
//! this slice's.

use anyandroid_native::shim;
#[cfg(unix)]
use std::ffi::{c_char, c_void};

#[cfg(unix)]
extern "C" {
    #[cfg(unix)]
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

/// The host's own address for `name`, or zero where this host has no `dlsym`: the row that runs this asks the question on
/// Linux, where the table's host rung is populated, and a Windows build of the example has to link without `dlfcn.h`.
#[cfg(unix)]
fn host(name: &str) -> usize {
    let c = std::ffi::CString::new(name).expect("a symbol name with no interior nul");
    unsafe { dlsym(std::ptr::null_mut(), c.as_ptr()) as usize }
}

#[cfg(not(unix))]
fn host(_name: &str) -> usize {
    0
}

fn main() {
    let table = shim::table();
    let ours: std::collections::BTreeMap<String, usize> = shim::entries()
        .iter()
        .map(|e| (e.name.to_string(), e.addr))
        .collect();
    let names: Vec<String> = std::env::args().skip(1).collect();
    if names.is_empty() {
        eprintln!("shim precedence: name at least one symbol");
        std::process::exit(2);
    }
    let mut failures = 0;
    for name in names {
        let answered = table.lookup(&name, None).unwrap_or_else(|| {
            eprintln!("shim precedence: the table answers no address for {name}");
            std::process::exit(2);
        });
        let mine = ours.get(&name).copied().unwrap_or(0);
        let theirs = host(&name);
        let shadowed = mine != 0 && answered != mine && answered == theirs;
        println!(
            "shim precedence: {name}: table {answered:#x}, this slice {mine:#x}, host {theirs:#x}, {}",
            if shadowed { "SHADOWED by the host" } else if mine != 0 && answered == mine { "this slice's own" } else if answered == theirs { "the host's" } else { "another rung" }
        );
        if shadowed {
            failures += 1;
        }
    }
    if failures > 0 {
        println!("shim precedence: verdict - {failures} name(s) answered by a lower rung than the one that implements them");
        std::process::exit(1);
    }
    println!("shim precedence: verdict - every name asked about was answered by the rung that should answer it");
}
