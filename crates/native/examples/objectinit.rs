//! The measured object's own code, run for the first time (docs/DECISIONS.md entry 94).
//!
//! A load runs the object's start-up code: `DT_INIT`, then `DT_INIT_ARRAY` in ascending order. So the first
//! time a real third-party object's own code runs under this loader is the load itself, and that code can
//! return, abort or hang. This row runs the load in a child process of itself, gives it a hard timeout and
//! kills it if it is still running, then prints the child's status, its output and the last line it
//! printed. It reports what happened; it does not assert that the object starts.
//!
//! Two children, because one outcome is not a report. The first is the measured object. The second is the
//! start-up fixture whose initializers entry 88 already measured, and it is there so a refusal on the first
//! is the object's and not the row's: if the fixture's start-up code runs under the same table, the
//! machinery works and what the first child says is about the object.

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyandroid_native::{inspect, register_host_module, shim, Image};

/// The hard timeout. A load that has not returned in this long is a hang, and the child is killed.
const TIMEOUT: Duration = Duration::from_secs(60);

/// What one child did, as far as the checks need it: its output and whether the timeout killed it. The
/// status, the stderr and the time it took are printed for the entry rather than kept.
struct Outcome {
    stdout: String,
    timed_out: bool,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("child") {
        let path = args.get(2).expect("the child needs an object");
        child(path);
    }
    let (path, fixture) = match (args.get(1), args.get(2)) {
        (Some(p), Some(f)) => (p.clone(), f.clone()),
        _ => {
            eprintln!("usage: objectinit <object.so> <start-up-fixture.so>");
            std::process::exit(2);
        }
    };

    println!("real object start-up (docs/DECISIONS.md entry 94)");
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    println!(
        "timeout: {} seconds, hard: a child still running after that is killed",
        TIMEOUT.as_secs()
    );

    let object = run_child("object", &path);
    let fixture_outcome = run_child("fixture", &fixture);

    let mut checks: Vec<(String, bool)> = Vec::new();
    for (what, o) in [
        ("the measured object", &object),
        ("the start-up fixture", &fixture_outcome),
    ] {
        checks.push((
            format!(
                "{what}: the child finished inside the {} second timeout, so a hang fails the row instead of hanging CI",
                TIMEOUT.as_secs()
            ),
            !o.timed_out,
        ));
    }
    checks.push((
        "the start-up fixture's initializers ran under this table, so the row's machinery works"
            .to_string(),
        fixture_outcome.stdout.contains("started: true"),
    ));
    checks.push((
        "the measured object's child reported an outcome: the start-up code returned, or the load named a symbol".to_string(),
        object.stdout.contains("load accepted") || object.stdout.contains("load refused"),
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

/// Run one child to completion or to the timeout, print everything it did, and hand the outcome back.
fn run_child(tag: &str, path: &str) -> Outcome {
    println!("---- child: {tag}: {path}");
    let dir = std::path::Path::new("target/objectinit");
    std::fs::create_dir_all(dir).expect("create target/objectinit");
    let out_path = dir.join(format!("{tag}.out"));
    let err_path = dir.join(format!("{tag}.err"));
    let out = std::fs::File::create(&out_path).expect("create the child's stdout");
    let err = std::fs::File::create(&err_path).expect("create the child's stderr");
    let exe = std::env::current_exe().expect("this binary's own path");
    // The child writes to files rather than to pipes: a pipe fills, and a child blocked on its own output
    // would read as a hang that is the row's fault rather than the object's.
    let mut child = Command::new(exe)
        .arg("child")
        .arg(path)
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err))
        .spawn()
        .expect("spawn the child");

    let start = Instant::now();
    let mut timed_out = false;
    let status = loop {
        match child.try_wait().expect("ask the child how it went") {
            Some(s) => break Some(s),
            None => {
                if start.elapsed() >= TIMEOUT {
                    timed_out = true;
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    };
    let seconds = start.elapsed().as_secs_f64();
    let stdout = std::fs::read_to_string(&out_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&err_path).unwrap_or_default();

    println!("child finished in {seconds:.2} seconds");
    if timed_out {
        println!(
            "the child was still running after {} seconds and was killed: that is a hang",
            TIMEOUT.as_secs()
        );
    }
    match status {
        Some(s) => {
            println!("child exit status: {s:?}");
            #[cfg(unix)]
            {
                use std::os::unix::process::ExitStatusExt;
                println!("child exit code: {:?}, signal: {:?}", s.code(), s.signal());
            }
            #[cfg(windows)]
            println!("child exit code: {:?}", s.code());
        }
        None => println!("child exit status: none, killed on the timeout"),
    }
    let lines: Vec<&str> = stdout.lines().collect();
    println!("child stdout, {} lines:", lines.len());
    for line in &lines {
        println!("  | {line}");
    }
    let err_lines: Vec<&str> = stderr.lines().collect();
    println!("child stderr, {} lines:", err_lines.len());
    for line in &err_lines {
        println!("  | {line}");
    }
    println!(
        "the last line the child printed: {:?}",
        lines.last().copied().unwrap_or("")
    );

    Outcome { stdout, timed_out }
}

/// The child: load the object, which runs its start-up code, and print what happened. The tables are read
/// back off the image, so a load that refuses prints the refusal and not a table it never reached.
fn child(path: &str) {
    let data = std::fs::read(path).expect("read the object");
    // The same registration the measurement row makes: the process stands in for the modules the file
    // names, or the load stops at libc.so and says nothing about the object's own code.
    let facts = inspect(&data).expect("read the object's headers");
    for name in &facts.needed {
        register_host_module(name);
    }
    let host = shim::table();
    match Image::load_with(path, data, &host) {
        Ok(image) => {
            println!(
                "DT_INIT: {}, DT_INIT_ARRAY: {} entries",
                image
                    .init
                    .map(|v| format!("{v:#x}"))
                    .unwrap_or_else(|| "none".to_string()),
                image.init_array.len()
            );
            for (i, at) in image.init_array.iter().enumerate() {
                println!("  DT_INIT_ARRAY[{i}] at {at:#x}");
            }
            println!(
                "load accepted: {} bytes mapped, {} symbols resolved",
                image.size,
                image.resolutions.len()
            );
            println!(
                "started: {}: DT_INIT and every DT_INIT_ARRAY entry returned",
                image.started
            );
        }
        Err(e) => println!("load refused: {e}"),
    }
    let _ = std::io::stdout().flush();
    // The child is a load and nothing else: it must not fall through into the parent's work.
    std::process::exit(0);
}
