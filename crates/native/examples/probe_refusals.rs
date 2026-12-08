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
    // The table's length is entries and not names: the platform and application-dependency groups push every
    // name twice, once bare and once as `name@<bionic version>`, so a name dropped from one of them takes two
    // entries with it and a count that fell by eight is a change of four (docs/DECISIONS.md entry 136). Both
    // numbers are counted here rather than written down, and the split is printed because the total moves with
    // the class a stand-in belongs to and a reader who sees only the total cannot tell which group moved.
    let mut names: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    let (mut platform, mut appdep, mut variadic, mut singleton) = (0usize, 0usize, 0usize, 0usize);
    for (name, why, _host) in &refusals {
        names.insert(name.split('@').next().unwrap_or(name));
        if why.starts_with("a platform stand-in") {
            platform += 1;
        } else if why.starts_with("an application-dependency stand-in") {
            appdep += 1;
        } else if why.starts_with("the variadic forward") {
            variadic += 1;
        } else {
            singleton += 1;
        }
    }
    println!(
        "names whose call ends the process: {} entries for {} names in this table, over {} rows of the probe job",
        refusals.len(),
        names.len(),
        rows.len()
    );
    println!(
        "  the table by group: platform stand-ins {platform} entries, application-dependency stand-ins {appdep}, variadic forwards {variadic}, singletons {singleton}"
    );
    for (name, why, host) in &refusals {
        println!("  {name:<24} on {host}: {why}");
    }

    let mut undeclared: Vec<String> = Vec::new();
    let mut used: Vec<String> = Vec::new();
    let mut wildcards_used: Vec<String> = Vec::new();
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
            used.push(key.clone());
            // A row whose every load happens in a child declares that once, for every name its object imports:
            // `<example>:*=child`. The wildcard is a statement about the row and not about a name, so the line it
            // prints says it was the wildcard that covered this name and the summary counts how many it covered
            // (docs/DECISIONS.md entry 136). An exact declaration still wins, so a wildcard cannot hide a row
            // that treats one name differently.
            let wildcard = format!("{example}:*");
            let mut how = declared.get(&key).cloned();
            let mut by_wildcard = false;
            if how.is_none() {
                if let Some(rule) = declared.get(&wildcard) {
                    how = Some(rule.clone());
                    by_wildcard = true;
                    if !wildcards_used.contains(&wildcard) {
                        wildcards_used.push(wildcard.clone());
                    }
                }
            }
            match how.as_deref() {
                Some("child") if by_wildcard => println!(
                    "row {example}: {name} (on {host}) is called in a child, by the row's wildcard declaration"
                ),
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

    let unused: Vec<&String> = declared
        .keys()
        .filter(|k| !used.contains(k) && !wildcards_used.contains(k))
        .collect();
    for key in &unused {
        println!("declared but not met in any object: {key}");
    }
    for key in &wildcards_used {
        println!(
            "wildcard declaration {key} covered {} names",
            used.iter()
                .filter(|k| k.starts_with(key.trim_end_matches('*')))
                .count()
        );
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
