//! Whether this host answers a name, asked of the same function the loader asks.
//!
//! Why an example: `sys::host_symbol` is the process's own table - `dlsym(RTLD_DEFAULT, ...)` on a Unix host, `GetProcAddress`
//! over the process's loaded modules on Windows - and the question "would the host answer this name here" is what decides
//! whether a name the shim does not answer needs a forwarder, a wrapper, or a fallthrough to this very function. The row that
//! asks it has to run on both hosts, so the answer comes from the code the loader uses and not from a Python table that
//! approximates it (docs/DECISIONS.md entry 538).
//!
//! What it does not measure: whether a *guest's* resolution reaches this function. It does not today - a guest's fallback is
//! the shim's static build-time table - and that is the gap this measurement exists to size.

fn main() {
    let names: Vec<String> = std::env::args().skip(1).collect();
    if names.is_empty() {
        println!("host-symbols: usage: host_symbols NAME [NAME ...]");
        std::process::exit(2);
    }
    let mut answered: Vec<&str> = Vec::new();
    let mut unanswered: Vec<&str> = Vec::new();
    for name in &names {
        match anyandroid_native::sys::host_symbol(name) {
            Some(_) => answered.push(name),
            None => unanswered.push(name),
        }
    }
    println!(
        "host-symbols: {} name(s) asked of this host, {} answered and {} answered by nothing",
        names.len(),
        answered.len(),
        unanswered.len()
    );
    println!("host-symbols: answered by this host ({}):", answered.len());
    for name in &answered {
        println!("  {name}");
    }
    println!("host-symbols: answered by nobody ({}):", unanswered.len());
    for name in &unanswered {
        println!("  {name}");
    }
}
