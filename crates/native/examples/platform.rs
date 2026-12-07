//! The platform stand-ins, both halves (docs/DECISIONS.md entry 93).
//!
//! Tolerance at load: an object that imports one EGL name and one OpenSLES name and never calls them has
//! to load, and the row prints what its imports resolved to. Refusal at call: an object that calls one of
//! them aborts with one line naming the call and the stack, and because a call that aborts cannot be
//! asserted inside this process, the row runs that half as a child of itself and reads the child's exit
//! status and stderr.

use anyandroid_native::{shim, Image};

/// The line a stand-in has to print. It is written out here, not taken from the shim, so a change to the
/// shim's wording fails this row instead of agreeing with itself.
const EXPECTED: &str = "shim: platform call: eglGetDisplay is from the platform's graphics stack (EGL), which is not implemented: the name is bound at load as a stand-in, so the first platform call the object reaches is a measurement rather than a wall";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("child") {
        let path = args
            .get(2)
            .expect("the child needs an object to call through");
        let data = std::fs::read(path).expect("read the object");
        let image = Image::load_with(path, data, &shim::table()).expect("load the object");
        let call = image.entry0("call_egl").expect("call_egl");
        unsafe { call() };
        unreachable!("a stand-in returned");
    }
    let imports_path = match args.get(1) {
        Some(p) => p.clone(),
        None => {
            eprintln!("usage: platform <imports-only.so> <calls-a-stand-in.so>");
            std::process::exit(2);
        }
    };
    let call_path = args.get(2).cloned().unwrap_or_default();

    println!("platform stand-in probe (docs/DECISIONS.md entry 93)");
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    let table = shim::table();
    let stood = shim::platform_names();
    let stand_in_entries = stood.len() / 2;
    // The application-dependency stand-ins are the other kind (entry 94): counted here so "implemented"
    // means implemented and not "everything that is not a platform stand-in".
    let app_stand_ins = shim::appdep_names().len() / 2;
    let implemented = shim::count() - stand_in_entries - app_stand_ins;
    println!("stand-ins in the table: {stand_in_entries}");
    for (stack, names) in shim::platform::by_stack() {
        println!("stand-ins in the {stack}: {}: {names:?}", names.len());
    }
    println!(
        "stand-ins that are data rather than a call: {}: {:?}",
        shim::platform::DATA.len(),
        shim::platform::DATA
    );
    println!("stand-ins of the other kind, the application's own dependency: {app_stand_ins}");
    println!("implemented names in the table: {implemented}");
    println!(
        "refused names in the table: {}",
        shim::refusals()
            .iter()
            .map(|g| g.names.len())
            .sum::<usize>()
    );

    let mut checks: Vec<(String, bool)> = Vec::new();

    // The tolerance half.
    let data = std::fs::read(&imports_path).expect("read the object");
    let loaded = Image::load_with(&imports_path, data, &table);
    let resolved = match &loaded {
        Ok(image) => {
            println!(
                "load completed: {} bytes mapped, {} symbols resolved",
                image.size,
                image.resolutions.len()
            );
            for line in &image.resolutions {
                println!("resolved: {line}");
            }
            Some(image.resolutions.join("\n"))
        }
        Err(e) => {
            println!("load failed: {e}");
            None
        }
    };
    checks.push((
        "the object that imports a platform name and never calls it loads".to_string(),
        resolved.is_some(),
    ));
    let text = resolved.unwrap_or_default();
    checks.push((
        "both platform imports resolved through the host's table".to_string(),
        text.contains("eglGetDisplay") && text.contains("slCreateEngine"),
    ));
    checks.push((
        "both resolved names are in the table's stand-in list".to_string(),
        stood.iter().any(|n| n == "eglGetDisplay") && stood.iter().any(|n| n == "slCreateEngine"),
    ));
    checks.push((
        format!("the table offers {stand_in_entries} platform stand-ins, more than none"),
        stand_in_entries > 0,
    ));

    // The call half, in a child process.
    let exe = std::env::current_exe().expect("this binary's own path");
    let child = std::process::Command::new(exe)
        .arg("child")
        .arg(&call_path)
        .output()
        .expect("spawn the child");
    let stderr = String::from_utf8_lossy(&child.stderr).into_owned();
    let first = stderr.lines().next().unwrap_or("").to_string();
    println!("child exit status: {:?}", child.status);
    println!("child stderr, first line: {first:?}");
    checks.push((
        "the child that calls a stand-in did not exit successfully".to_string(),
        !child.status.success(),
    ));
    checks.push((
        "the child's first stderr line names the call and the stack it belongs to, word for word"
            .to_string(),
        first == EXPECTED,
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
