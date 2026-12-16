//! The honest measurement: one real x86_64 Android object, counted (docs/DECISIONS.md entry 89).
//!
//! The object is fetched at run time from a pinned URL by `scripts/android-object.sh`, checked against a
//! pinned sha256 and never committed. This probe does not try to make it load: it measures what would have
//! to be true for it to load, and then measures the gap.
//!
//! It prints what the file says about itself — its soname, the modules it needs, the symbol table it
//! carries, and every name it imports with the version the reference carries — then how many of those
//! imports the shim satisfies, then the refusal the loader gives once the process stands in for the
//! modules the file names, and finally the imports the shim does not satisfy grouped by the Bionic header
//! each one comes from. The checks are that the counts add up, that the name in the refusal is a name the
//! object itself imports, and that every import outside the shim has a header: a row that could pass on an
//! empty object, or on a gap list with a name silently dropped, is not a measurement.

use std::collections::BTreeMap;

use anyandroid_native::{inspect, loaded_modules, register_host_module, shim, Host, Image};

/// The header table, when no second argument names one. Both the gate and the workflow run from the
/// repository root.
const HEADERS: &str = "crates/native/tests/fixture/bionic-headers.txt";

/// `name` without its `@VERSION`: the version belongs to the library, the name to the header.
/// The name the real object's load stops at as of entry 496. The wall has moved eight times: a platform name
/// (entry 92), the application's own dependency (entry 93), the C++ ABI's thread atexit registration
/// (entry 94), a pthread call (entry 95), the log call (entry 96), a time call whose struct was the host's
/// (entry 97), the va_list call the shim cannot build (entry 101), and now this one: `localeconv`, which the load
/// reaches because the table carries the host-forwarded column for the luanti census (entry 496) and this fixture's
/// own census is not that one, so a name it imports is left where it was. The row pins it, so a move cannot pass
/// unnoticed - and this move is the honest shape of a table generated per guest: the fixture's imports are answered
/// further than they were, not completely.
const WALL: &str = "localeconv";

fn bare(name: &str) -> &str {
    match name.find('@') {
        Some(at) => &name[..at],
        None => name,
    }
}

/// The header table: one line per header, `<header> :: <name> <name> ...`.
fn read_headers(path: &str) -> Result<BTreeMap<String, String>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((header, names)) = line.split_once(" :: ") else {
            return Err(format!("{path}: a line with no ' :: ' in it: {line}"));
        };
        for name in names.split_whitespace() {
            if let Some(previous) = out.insert(name.to_string(), header.to_string()) {
                return Err(format!(
                    "{path}: {name} is listed under both {previous} and {header}"
                ));
            }
        }
    }
    Ok(out)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = match args.next() {
        Some(p) => p,
        None => {
            eprintln!("usage: android <object.so> [bionic-headers.txt]");
            std::process::exit(2);
        }
    };
    let headers_path = args.next().unwrap_or_else(|| HEADERS.to_string());
    println!("real-object probe (docs/DECISIONS.md entry 89)");
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    let data = std::fs::read(&path).expect("read the object");
    println!("object: {path}, {} bytes", data.len());

    let facts = match inspect(&data) {
        Ok(f) => f,
        Err(e) => {
            println!("could not read the file: {e}");
            std::process::exit(1);
        }
    };
    println!("soname: {}", facts.soname);
    println!("needed: {:?}", facts.needed);
    println!("hash table: {}", facts.hash);
    println!("imports: {}", facts.imports.len());
    println!(
        "first imports: {:?}",
        &facts.imports[..facts.imports.len().min(8)]
    );
    let total_relocations: usize = facts.relocations.iter().map(|(_, n)| n).sum();
    println!(
        "relocations: {total_relocations}, by type: {:?}",
        facts.relocations
    );
    let versioned = facts.imports.iter().filter(|i| i.contains('@')).count();
    println!(
        "imports carrying a version: {versioned} of {}",
        facts.imports.len()
    );

    // Three counts, not two (docs/DECISIONS.md entry 93): a name the shim implements, a name the shim
    // binds as a platform stand-in and fails at the call, and a name the shim refuses at load. A stand-in
    // counted as implemented would be a lie about what the loader can do.
    let offered = shim::names();
    let stood = shim::platform_names();
    let appstood = shim::appdep_names();
    let standins: Vec<&String> = facts.imports.iter().filter(|i| stood.contains(i)).collect();
    let appstandins: Vec<&String> = facts
        .imports
        .iter()
        .filter(|i| appstood.contains(i))
        .collect();
    let satisfied: Vec<&String> = facts
        .imports
        .iter()
        .filter(|i| offered.contains(i) && !stood.contains(i) && !appstood.contains(i))
        .collect();
    let missing: Vec<&String> = facts
        .imports
        .iter()
        .filter(|i| !offered.contains(i))
        .collect();
    // The third bucket (docs/DECISIONS.md entries 126 and 132): a name the shim does not provide and the object
    // imports weak. Nothing provides it, so the loader leaves it at zero, which is the object's own answer rather
    // than a hole in this table. The four ZSTD tracing hooks are the case that put this bucket here.
    let weak_missing: Vec<&String> = missing
        .iter()
        .copied()
        .filter(|m| facts.weak_imports.contains(*m))
        .collect();
    println!(
        "imports the shim provides and implements: {} of {} (first ten: {:?})",
        satisfied.len(),
        facts.imports.len(),
        &satisfied[..satisfied.len().min(10)]
    );
    println!(
        "imports the shim binds as a platform stand-in: {} (first eight: {:?})",
        standins.len(),
        &standins[..standins.len().min(8)]
    );
    println!(
        "imports the shim binds as an application-dependency stand-in: {}: {:?}",
        appstandins.len(),
        appstandins
    );
    println!(
        "imports nothing provides and the object asked for weakly: {}: {:?}",
        weak_missing.len(),
        weak_missing
    );
    println!(
        "imports the shim does not provide: {} (first eight: {:?})",
        missing.len(),
        &missing[..missing.len().min(8)]
    );

    // The process stands in for the modules the file names: the shim is the C runtime this process
    // already runs on, so the names in DT_NEEDED are names this process answers to. Without this the
    // load would stop at libc.so and say nothing at all about the imports.
    for name in &facts.needed {
        register_host_module(name);
    }
    println!("modules the process stands in for: {:?}", loaded_modules());

    let host: Host = shim::table();
    let mut refusal = String::new();
    match Image::load_with(&path, data, &host) {
        Ok(_) => println!("the object loaded: that would be a shim, not a measurement"),
        Err(e) => {
            refusal = e.to_string();
            println!("load refused: {refusal}");
        }
    }

    // The measured gap list: the imports this object needs that the shim does not provide, grouped by
    // the Bionic header each name comes from, counted here and not guessed.
    let headers = match read_headers(&headers_path) {
        Ok(h) => h,
        Err(e) => {
            println!("could not read the header table: {e}");
            std::process::exit(1);
        }
    };
    println!(
        "header table: {headers_path}, {} names in {} groups",
        headers.len(),
        {
            let mut groups: Vec<&String> = headers.values().collect();
            groups.sort();
            groups.dedup();
            groups.len()
        }
    );
    let mut by_header: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut unmapped: Vec<&str> = Vec::new();
    for name in &missing {
        match headers.get(bare(name)) {
            Some(header) => by_header
                .entry(header.as_str())
                .or_default()
                .push(name.as_str()),
            None => unmapped.push(name.as_str()),
        }
    }
    println!(
        "the gap, by Bionic header ({} groups, {} imports, {} unmapped):",
        by_header.len(),
        missing.len() - unmapped.len(),
        unmapped.len()
    );
    let mut ordered: Vec<(&str, Vec<&str>)> = by_header.into_iter().collect();
    ordered.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(b.0)));
    for (header, names) in &ordered {
        println!("gap: {header}: {} imports: {names:?}", names.len());
    }
    if !unmapped.is_empty() {
        println!("gap: unmapped, no header in the table: {unmapped:?}");
    }
    let grouped: usize = ordered.iter().map(|(_, n)| n.len()).sum();
    // The other half of the table: every name the shim does not satisfy has to be a name the loader refuses
    // with a reason, or a name the object asked for weakly and nothing provides.
    let groups = shim::refusals();
    let refused_names: Vec<&str> = groups
        .iter()
        .flat_map(|g| g.names.iter().copied())
        .collect();
    // The refusal table names more than this object imports, so the bucket is the imports it refuses, not the table.
    let refused_missing: Vec<&String> = missing
        .iter()
        .copied()
        .filter(|m| refused_names.contains(&bare(m)))
        .collect();
    println!(
        "the gap adds up: {} grouped + {} unmapped = {} not provided; {} implemented + {} platform stand-ins + {} app-dependency stand-ins + {} refused of the {} in the table + {} weak imports nothing provides = {} imports",
        grouped,
        unmapped.len(),
        missing.len(),
        satisfied.len(),
        standins.len(),
        appstandins.len(),
        refused_missing.len(),
        refused_names.len(),
        weak_missing.len(),
        facts.imports.len()
    );
    let sizes = shim::host_sizes();
    for g in &groups {
        let width = match sizes.iter().find(|(n, _)| *n == g.measure) {
            Some((_, w)) => format!(" ({} is {w} bytes)", g.measure),
            None => String::new(),
        };
        println!(
            "refuses: {}: {} names{width}: {}",
            g.what,
            g.names.len(),
            g.why
        );
    }
    println!(
        "refused names: {} in {} groups",
        refused_names.len(),
        groups.len()
    );
    let undecided: Vec<&&String> = missing
        .iter()
        .filter(|m| {
            !refused_names.contains(&bare(m))
                && !stood.contains(*m)
                && !appstood.contains(*m)
                && !weak_missing.contains(*m)
        })
        .collect();
    println!(
        "imports the loader neither provides, stands in for, refuses, nor leaves at zero as a weak import: {undecided:?}"
    );

    // Where the wall sits (docs/DECISIONS.md entry 93). The load stops at the first refused name in the
    // object's own import order, and the next stage needs that name, its position against the platform
    // names and the group that refuses it, so all three are printed rather than described.
    let wall = refusal
        .strip_prefix("symbol: ")
        .and_then(|rest| rest.split(' ').next())
        .unwrap_or("");
    let position = |name: &str| {
        facts
            .imports
            .iter()
            .position(|i| bare(i) == name)
            .map(|p| p + 1)
    };
    println!(
        "the load stops at {wall}: import {} of {} in the object's order",
        position(bare(wall))
            .map(|p| p.to_string())
            .unwrap_or_else(|| "not in the list".to_string()),
        facts.imports.len()
    );
    match facts.imports.iter().position(|i| stood.contains(i)) {
        Some(p) => println!(
            "the first platform stand-in in the object's order: {}: import {} of {}",
            bare(&facts.imports[p]),
            p + 1,
            facts.imports.len()
        ),
        None => println!("the object imports no platform stand-in"),
    }
    match groups
        .iter()
        .find(|g| g.names.iter().any(|n| *n == bare(wall)))
    {
        Some(g) => println!(
            "the wall's group: {}: {} names: {}",
            g.what,
            g.names.len(),
            g.why
        ),
        None => println!("the wall's group: not in the refusal table"),
    }

    let named_import = facts.imports.iter().any(|i| refusal.contains(i.as_str()));
    let named_missing = missing.iter().any(|i| refusal.contains(i.as_str()));
    let checks: [(&str, bool); 15] = [
        (
            "the file names itself and at least one module it needs",
            !facts.soname.is_empty() && !facts.needed.is_empty(),
        ),
        (
            "the object imports more than a hundred names, so this is a real object and not an empty one",
            facts.imports.len() > 100,
        ),
        (
            "the counts add up: implemented, both kinds of stand-in, refused, and left at zero is the total",
            satisfied.len()
                + standins.len()
                + appstandins.len()
                + refused_missing.len()
                + weak_missing.len()
                == facts.imports.len(),
        ),
        (
            "no name is counted both as implemented and as a stand-in",
            !satisfied.iter().any(|i| stood.contains(i) || appstood.contains(i)),
        ),
        (
            "no name is counted as both kinds of stand-in at once",
            !standins.iter().any(|i| appstood.contains(i)),
        ),
        (
            "the file carries relocations, and the mix adds up to the total",
            total_relocations > 0 && facts.relocations.iter().all(|(_, n)| *n > 0),
        ),
        ("the shim satisfies at least one of its imports", !satisfied.is_empty()),
        (
            "some imports carry a version, which is what an Android object does",
            versioned > 0,
        ),
        (
            "the file carries both hash tables, and the loader reads the GNU one",
            facts.hash.contains("DT_GNU_HASH") && facts.hash.contains("DT_HASH"),
        ),
        (
            "the process stands in for exactly the modules the file names",
            loaded_modules() == facts.needed,
        ),
        ("the load is refused", !refusal.is_empty()),
        (
            "the refusal names a name the object imports and the shim does not satisfy",
            named_import && named_missing,
        ),
        (
            "every import the shim does not satisfy has a Bionic header, and the group counts are the gap",
            unmapped.is_empty() && grouped == missing.len(),
        ),
        (
            "every import the shim does not implement is a stand-in, a name the loader refuses, or a weak import nothing provides, with a reason",
            undecided.is_empty(),
        ),
        (
            "the load stops at the name the wall is pinned to, which is the first import the table does not answer",
            bare(wall) == WALL,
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
