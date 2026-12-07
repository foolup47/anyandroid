//! Which objects the probe job loads call a name that can end the process, and which rows say how they
//! observe that (docs/DECISIONS.md entry 102).
//!
//! A shim refusal is deliberate: one line naming the call, then the process ends. A probe row that calls such
//! a name inline dies before it reports anything, which is what took the Windows probe job down at its
//! widened-shim step. So each row that loads an object has to declare, for each such name its object imports,
//! either that the call runs in a child or that the row does not call it. This row prints that table and fails
//! on an undeclared one.
//!
//! usage: probe-refusals <example>=<object> ... --declared <example>:<name>=<child|not-called|replaced> ...
//!
//! The objects are the ones the probe job's steps load, and `scripts/probe-refusals.sh` builds both lists
//! from `.github/workflows/native-loader.yml`, so a step added there without a declaration fails this row.

use std::collections::BTreeMap;

use anyandroid_native::{inspect, shim};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut rows: Vec<(String, String)> = Vec::new();
    let mut declared: BTreeMap<String, String> = BTreeMap::new();
    let mut reading_declarations = false;
    for arg in args {
        if arg == "--declared" {
            reading_declarations = true;
            continue;
        }
        if reading_declarations {
            let (key, how) = arg
                .split_once('=')
                .unwrap_or_else(|| panic!("a declaration is <example>:<name>=<how>: {arg}"));
            declared.insert(key.to_string(), how.to_string());
        } else {
            let (example, object) = arg
                .split_once('=')
                .unwrap_or_else(|| panic!("a row is <example>=<object>: {arg}"));
            rows.push((example.to_string(), object.to_string()));
        }
    }

    println!("probe refusals (docs/DECISIONS.md entry 102)");
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    let refusals = shim::call_refusals();
    println!(
        "names whose call ends the process: {} in this table, over {} rows of the probe job",
        refusals.len(),
        rows.len()
    );
    for (name, why, host) in &refusals {
        println!("  {name:<24} on {host}: {why}");
    }

    let mut undeclared: Vec<String> = Vec::new();
    let mut used: Vec<String> = Vec::new();
    let mut checked = 0usize;
    for (example, object) in &rows {
        let data = match std::fs::read(object) {
            Ok(d) => d,
            Err(e) => {
                println!("row {example}: {object} could not be read: {e}");
                continue;
            }
        };
        // The imports are read from the file, not from a load: a name that refuses at load is a different
        // report, and the question here is only what the object calls.
        let imports = match inspect(&data) {
            Ok(facts) => facts.imports,
            Err(e) => {
                println!("row {example}: {object} could not be read: {e}");
                continue;
            }
        };
        checked += 1;
        for import in &imports {
            let name = import.split('@').next().unwrap_or(import);
            let Some((_, _, host)) = refusals.iter().find(|(n, _, _)| n == name) else {
                continue;
            };
            let key = format!("{example}:{name}");
            let how = declared.get(&key).cloned();
            used.push(key.clone());
            match how.as_deref() {
                Some("child") => println!("row {example}: {name} (on {host}) is called in a child"),
                Some("not-called") => {
                    println!("row {example}: {name} (on {host}) is imported and never called")
                }
                Some("replaced") => println!(
                    "row {example}: {name} (on {host}) is replaced in this row's own table, so the shim's entry is not reached"
                ),
                _ => {
                    println!("row {example}: {name} (on {host}) is UNDECLARED");
                    undeclared.push(key);
                }
            }
        }
    }

    let unused: Vec<&String> = declared.keys().filter(|k| !used.contains(k)).collect();
    for key in &unused {
        println!("declared but not met in any object: {key}");
    }
    println!(
        "rows checked: {checked}, names met: {}, declared: {}, undeclared: {}, declarations never met: {}",
        used.len(),
        declared.len(),
        undeclared.len(),
        unused.len()
    );
    let ok = undeclared.is_empty() && unused.is_empty() && checked == rows.len();
    println!(
        "check: every name whose call can end the process is declared by the row that loads its object: {}",
        if ok { "ok" } else { "FAILED" }
    );
    if !ok {
        std::process::exit(1);
    }
}
