//! What an object asks for that this tree does not answer, all of it, in one run.
//!
//! Why it exists: a row that stops at the first unanswered name turns one family into a bundle per name, and it hides the
//! size of the gap from the machine that runs every tip. This prints the whole set: every name the object imports, minus
//! the ones this tree's table answers, minus the loader's own `__tls_get_addr`, minus the ones the object binds weak and
//! the loader therefore leaves at zero (docs/DECISIONS.md entry 408).
//!
//! The table is the answer to "what does this tree provide" because the loader resolves against it: the host's real
//! symbols are not a source here, so a name the host has and this table does not is unanswered, which is exactly the case
//! that made one host load the guest and another not.

use anyandroid_native::{inspect, shim};

fn main() {
    let object = match std::env::args().nth(1) {
        Some(path) => path,
        None => {
            eprintln!("unanswered: usage: unanswered <object>");
            std::process::exit(2);
        }
    };
    let data = match std::fs::read(&object) {
        Ok(data) => data,
        Err(e) => {
            eprintln!("unanswered: {object} could not be read: {e}");
            std::process::exit(2);
        }
    };
    let facts = match inspect(&data) {
        Ok(facts) => facts,
        Err(e) => {
            eprintln!("unanswered: {object} could not be read as an ELF object: {e}");
            std::process::exit(2);
        }
    };
    let table = shim::table();
    let answered: Vec<String> = table.names();
    let mut unanswered: Vec<&str> = Vec::new();
    for import in &facts.imports {
        let name = import.split('@').next().unwrap_or(import);
        let weak = facts.weak_imports.iter().any(|w| w == import);
        let provided = answered.iter().any(|n| n == name) || name == "__tls_get_addr";
        if !provided && !weak {
            unanswered.push(import);
        }
    }
    println!(
        "unanswered: {object} imports {}, {} of them weak, and {} are unanswered by this tree's table",
        facts.imports.len(),
        facts.weak_imports.len(),
        unanswered.len()
    );
    for name in &unanswered {
        println!("unanswered: {name}");
    }
}
