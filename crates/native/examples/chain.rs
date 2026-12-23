//! Which name the app reaches first once the load is allowed to complete (docs/DECISIONS.md entry 133).
//!
//! The measured object still cannot load: 76 of its 348 imports are names nothing provides, and the loader
//! refuses the load at the first of them, `vasprintf@LIBC`. That refusal is the shipping behaviour and this
//! probe does not change it. What it answers is the question the census cannot: of those 72 global names,
//! which does the object's own start-up code actually reach, and in what order. It answers it by building a
//! host table that binds every one of them to a trap, loading the object in a child of this process, and
//! reading which trap ended the child.
//!
//! The trap never returns a value. It prints one line naming the group it was bound to, or the name itself,
//! and calls `std::process::abort()`, so the child ends by a signal: the shape entry 105's refusal probe
//! established. A probe that returned a value could make an app look like it works, and that is the one thing
//! this project has not done.
//!
//! One trap cannot say which of 72 addresses it was called through, so the search is a bisection over the
//! object's own import order: half the names go to trap a and half to trap b, the child dies in one of them,
//! and the half that fired is the new candidate set. Seven runs narrow 72 names to one, and a final run binds
//! that one name to a trap that prints it. Every run is a fresh child, so nothing continues past a trap.
//!
//! The four names the object imports weak are left at zero, as the loader leaves them: the app tests those for
//! null before calling them, so binding them to a trap would manufacture a call the app does not make.

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyandroid_native::{inspect, register_host_module, shim, Host, Image};

/// A load that has not returned in this long is a hang, and the child is killed.
const TIMEOUT: Duration = Duration::from_secs(60);

/// The name the instrument self-test puts in the trap. Not a name from the object: the self-test is about the
/// trap, and a name the object carries would make a failure read as a finding about the object.
const SELF_TEST_NAME: &str = "the instrument self-test's own name";

/// The name the one-name trap prints. A trap cannot know which name it was bound to, so the child that binds
/// it puts the name here first; the address is the identity and the child is what holds it.
static ONE: Mutex<Option<String>> = Mutex::new(None);

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--child") {
        child(&args[2..]);
    }
    let path = match args.get(1) {
        Some(p) => p.clone(),
        None => {
            eprintln!("usage: chain <object.so>");
            std::process::exit(2);
        }
    };
    println!("start-up chain probe (docs/DECISIONS.md entry 133)");
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    println!(
        "trap: one line naming the group or the name, then std::process::abort(); it returns no value"
    );
    let data = std::fs::read(&path).expect("read the object");
    let facts = inspect(&data).expect("read the object's headers");
    println!("object: {path}, {} bytes", data.len());

    let offered = shim::names();
    let provided = facts.imports.iter().filter(|i| offered.contains(i)).count();
    let missing: Vec<String> = facts
        .imports
        .iter()
        .filter(|i| !offered.contains(i))
        .cloned()
        .collect();
    let weak: Vec<String> = missing
        .iter()
        .filter(|m| facts.weak_imports.contains(m))
        .cloned()
        .collect();
    let strong: Vec<String> = missing
        .iter()
        .filter(|m| !facts.weak_imports.contains(m))
        .cloned()
        .collect();
    println!(
        "imports: {}, the shim provides {} of them",
        facts.imports.len(),
        provided
    );
    println!(
        "nothing provides {} of them: {} the object imports global, {} weak",
        missing.len(),
        strong.len(),
        weak.len()
    );
    if !weak.is_empty() {
        println!("left at zero, as the loader leaves them, and not bound to a trap: {weak:?}");
    }
    println!(
        "the trap set, in the object's own import order: {} names",
        strong.len()
    );
    // Which refusal group put each name in the trap set, printed as a list rather than left as a total
    // (docs/DECISIONS.md entry 137): a trap that names `open` is only actionable if the log says which of the
    // reasons put it there, and on a Windows host the same set is five groups of different work. Every trapped
    // name is looked up in the shim's own refusal table, and a name that table does not account for is printed
    // as its own group rather than dropped, so the list is the whole set and not the part that has a reason.
    let mut groups: std::collections::BTreeMap<&str, Vec<&String>> =
        std::collections::BTreeMap::new();
    let refusal_groups = shim::refusals();
    let unaccounted: &str = "not in any refusal group";
    for name in &strong {
        let mut what = unaccounted;
        for group in &refusal_groups {
            let bare = name.split('@').next().unwrap_or(name);
            if group
                .names
                .iter()
                .any(|n| *n == name.as_str() || *n == bare)
            {
                what = group.what;
                break;
            }
        }
        groups.entry(what).or_default().push(name);
    }
    println!("the trap set by group: {} groups", groups.len());
    for (what, names) in &groups {
        println!("  {what}: {} names: {names:?}", names.len());
    }

    // The instrument, measured before the object is used: the trap called directly in a child, with a name in
    // it, so the row's claim about the trap does not rest on a run that happens to reach one.
    let instrument = run_child(&path, 0, &[], &[], &[], Some(SELF_TEST_NAME), true);
    println!("instrument: the trap called directly in a child, with the name {SELF_TEST_NAME}");
    println!(
        "instrument: the child ended: {}",
        ending(&instrument.status)
    );
    println!(
        "instrument: the child's stderr: {}",
        instrument.stderr.trim_end()
    );

    // The search. Each run binds a candidate set to two traps and the child dies in one of them.
    let mut candidates: Vec<String> = strong.clone();
    let mut runs = 0usize;
    // Every run must bind the whole trap set: a narrowed run that leaves names unbound refuses the load at the first of
    // them and measures nothing (docs/DECISIONS.md entry 721).
    let mut all_bound = true;
    // Read from the child's own bind lines rather than from the vectors this loop built: a sum over a split of a list and
    // its complement is a tautology, and it stayed true when the child was handed an empty third set - the defect itself
    // (docs/DECISIONS.md entry 721).
    let bound_in_child = |outcome: &Outcome| -> Option<usize> {
        let mut total = 0usize;
        let mut seen = 0usize;
        for line in outcome.stderr.lines() {
            for tag in [
                "chain: bound to trap a (",
                "chain: bound to trap b (",
                "chain: bound to trap c, outside the candidate set (",
            ] {
                if let Some(rest) = line.strip_prefix(tag) {
                    seen += 1;
                    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                    total += digits.parse::<usize>().unwrap_or(0);
                }
            }
        }
        if seen == 0 {
            None
        } else {
            Some(total)
        }
    };
    let mut trap_runs: Vec<Outcome> = Vec::new();
    let mut answer: Option<(String, Outcome)> = None;
    let mut returned: Option<Outcome> = None;
    let mut other: Option<Outcome> = None;
    let mut refused: Option<String> = None;
    while !candidates.is_empty() && answer.is_none() {
        runs += 1;
        if candidates.len() == 1 {
            let name = candidates[0].clone();
            println!("run {runs}: one name left, bound to the trap that prints it: {name}");
            let outside: Vec<String> = strong.iter().filter(|n| **n != name).cloned().collect();
            let outcome = run_child(&path, runs, &[], &[], &outside, Some(&name), false);
            report(&runs, &outcome);
            // The one name is bound to the naming trap, not to a, b or c, so the child's own count is one short of the set.
            match bound_in_child(&outcome) {
                Some(total) if total + 1 == strong.len() => {}
                _ => all_bound = false,
            }
            if outcome.stderr.contains("nothing provides") && outcome.stderr.contains(&name) {
                answer = Some((name, outcome));
            } else if let Some(line) = outcome
                .stdout
                .lines()
                .find(|l| l.starts_with("load refused"))
            {
                refused = Some(line.to_string());
            } else if outcome.stdout.contains("no trap fired") {
                returned = Some(outcome);
            } else {
                other = Some(outcome);
            }
            break;
        }
        let half = candidates.len() / 2;
        let a = candidates[..half].to_vec();
        let b = candidates[half..].to_vec();
        // Every name is bound in every run: the candidates to a trap that says which half, and the rest to a trap that
        // says the search was wrong. Leaving the rest unbound is what made a narrowed run refuse the load
        // (docs/DECISIONS.md entry 721).
        // The mutation the row drives: with `CHAIN_DROP_OUTSIDE` set, the child is handed an empty third set, which is the
        // 719 defect exactly. The bound check has to red on that, from the child's own lines
        // (docs/DECISIONS.md entry 721).
        let outside: Vec<String> = if std::env::var_os("CHAIN_DROP_OUTSIDE").is_some() {
            Vec::new()
        } else {
            strong
                .iter()
                .filter(|n| !candidates.contains(n))
                .cloned()
                .collect()
        };
        println!(
            "run {runs}: {} names bound to trap a, {} to trap b, {} outside the candidate set, {} in all of {} the trap set holds",
            a.len(),
            b.len(),
            outside.len(),
            a.len() + b.len() + outside.len(),
            strong.len()
        );
        let outcome = run_child(&path, runs, &a, &b, &outside, None, false);
        report(&runs, &outcome);
        match bound_in_child(&outcome) {
            Some(total) if total == strong.len() => {}
            _ => all_bound = false,
        }
        if outcome.stderr.contains("group a") {
            println!("run {runs}: the child reached a name in group a");
            println!(
                "run {runs}: group a held {} name(s): {}",
                a.len(),
                a.join(" ")
            );
            candidates = a;
            trap_runs.push(outcome);
        } else if outcome.stderr.contains("group b") {
            println!("run {runs}: the child reached a name in group b");
            println!(
                "run {runs}: group b held {} name(s): {}",
                b.len(),
                b.join(" ")
            );
            candidates = b;
            trap_runs.push(outcome);
        } else if outcome
            .stderr
            .contains("the object called a name outside the candidate set")
        {
            // The trap's own death line, not the phrase its bind line carries: the child prints that phrase before it
            // loads, so matching it here read every group-b death as a broken search (docs/DECISIONS.md entry 721).
            println!(
                "run {runs}: the child reached a name the search had already excluded, so the narrowing is wrong and this run measured nothing"
            );
            other = Some(outcome);
            break;
        } else if let Some(line) = outcome
            .stdout
            .lines()
            .find(|l| l.starts_with("load refused"))
        {
            refused = Some(line.to_string());
            break;
        } else if outcome.stdout.contains("no trap fired") {
            println!("run {runs}: the start-up code reached none of the names in the trap set");
            returned = Some(outcome);
            break;
        } else {
            println!(
                "run {runs}: the child ended without reaching a trap and without reporting that the load returned"
            );
            other = Some(outcome);
            break;
        }
    }

    // The conclusion, in the row's own words. The closing line is the claim and carries no count, so it does not
    // move when a name is implemented; the counts sit on the line under it, where a moving number belongs
    // (docs/DECISIONS.md entry 133).
    match (&answer, &returned, &other, &refused) {
        (Some((name, _)), _, _, _) => {
            let group = groups
                .iter()
                .find(|(_, names)| names.iter().any(|n| **n == *name))
                .map(|(what, _)| *what)
                .unwrap_or(unaccounted);
            println!(
                "the object's start-up code reaches {name} first, from the group {group}: the trap that ended the child named it"
            );
            println!(
                "  the search took {runs} runs over {} names nothing provides",
                strong.len()
            );
        }
        (None, Some(_), _, _) => {
            println!(
                "the object's start-up code reaches none of the names nothing provides: the load completes and every initializer returns"
            );
            println!(
                "  the trap set held {} names, and none of them was called",
                strong.len()
            );
        }
        (None, None, Some(o), _) => {
            println!(
                "the child ended without reaching a trap and without reporting that the load returned: the row does not claim which phase it was in"
            );
            println!(
                "  the ending was {}, and the trap set held {} names",
                ending(&o.status),
                strong.len()
            );
        }
        (None, None, None, Some(line)) => {
            println!("the load did not complete under this probe: {line}");
            println!("  the trap set held {} names", strong.len());
        }
        (None, None, None, None) => println!("the search ended without an answer"),
    }

    let mut checks: Vec<(String, bool)> = Vec::new();
    checks.push((
        "the accounting: every import is provided by the shim, bound to a trap, or a weak name left at zero"
            .to_string(),
        provided + strong.len() + weak.len() == facts.imports.len(),
    ));
    checks.push((
        "every name left at zero is one the object imports weak, so the probe binds none of them"
            .to_string(),
        weak.iter().all(|w| facts.weak_imports.contains(w)),
    ));
    checks.push((
        "the row reached one of the endings it names: a trap, a completed load, or an ending it prints"
            .to_string(),
        answer.is_some() || returned.is_some() || other.is_some(),
    ));
    let mut trap_outcomes: Vec<&Outcome> = trap_runs.iter().collect();
    if let Some((_, o)) = &answer {
        trap_outcomes.push(o);
    }
    checks.push((
        "the trap ends the process by a signal and prints the name it was given, so a reached name is a named name"
            .to_string(),
        died_by_signal(&instrument) && instrument.stderr.contains(SELF_TEST_NAME),
    ));
    checks.push((
        "every run that reached a trap ended by a signal, so no trap returned a value".to_string(),
        trap_outcomes.iter().all(|o| died_by_signal(o)),
    ));
    checks.push((
        "the load completed under the trap table, or a trap ended it, so every name nothing provides was bound - and every run bound the whole set, so a narrowed run still covered every name"
            .to_string(),
        all_bound
            && match (&returned, &answer, &other) {
                (Some(o), _, _) => o.stdout.contains("load was accepted"),
                (_, Some(_), _) => true,
                (_, _, Some(_)) => true,
                _ => false,
            },
    ));
    checks.push((
        "a trap that ended the child named the name the search narrowed to, and a completed load said so"
            .to_string(),
        match (&answer, &returned) {
            (Some((name, o)), _) => o.stderr.contains(name),
            (None, Some(o)) => o.stdout.contains("load was accepted"),
            (None, None) => other.is_some(),
        },
    ));
    checks.push((
        "no run was killed on the timeout, so no name in the chain is a hang".to_string(),
        trap_outcomes.iter().all(|o| !o.timed_out)
            && returned.as_ref().map(|o| !o.timed_out).unwrap_or(true)
            && other.as_ref().map(|o| !o.timed_out).unwrap_or(true),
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

/// What one child did.
struct Outcome {
    status: std::process::ExitStatus,
    stdout: String,
    stderr: String,
    timed_out: bool,
    seconds: f64,
}

/// Did the child end by a signal rather than by returning a value? On a host without signals the question is
/// whether it ended at all, and the row says which host it is on.
fn died_by_signal(outcome: &Outcome) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        outcome.status.signal() == Some(6)
    }
    #[cfg(not(unix))]
    {
        !outcome.status.success()
    }
}

/// Print what one run did, in the shape the other probe rows print: the ending, then the line the child left.
fn report(runs: &usize, outcome: &Outcome) {
    println!("run {runs}: the child ended: {}", ending(&outcome.status));
    println!(
        "run {runs}: the child finished in {:.2} seconds",
        outcome.seconds
    );
    if outcome.timed_out {
        println!(
            "run {runs}: the child was still running after {} seconds and was killed",
            TIMEOUT.as_secs()
        );
    }
    for line in outcome.stdout.lines() {
        println!("run {runs}: the child said: {line}");
    }
    if !outcome.stderr.is_empty() {
        println!(
            "run {runs}: the child's stderr: {}",
            outcome.stderr.trim_end()
        );
    }
}

/// The ending, in the form the entry quotes: the signal where the host has one, the exit code where it has one.
fn ending(status: &std::process::ExitStatus) -> String {
    let code = status.code();
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        match (ExitStatusExt::signal(status), code) {
            (Some(signal), None) => format!("signal {signal}, no exit code"),
            (None, Some(code)) => format!("exit code {code}, no signal"),
            (signal, code) => format!("signal {signal:?}, exit code {code:?}"),
        }
    }
    #[cfg(not(unix))]
    {
        match code {
            Some(code) => format!("exit code {code}, no signal"),
            None => "no exit code, no signal".to_string(),
        }
    }
}

/// Run this binary again as a child that binds `a` to trap a, `b` to trap b and `one` to the naming trap,
/// then loads the object, and collect what it did.
fn run_child(
    path: &str,
    runs: usize,
    a: &[String],
    b: &[String],
    c: &[String],
    one: Option<&str>,
    self_test: bool,
) -> Outcome {
    let dir = std::path::Path::new("target/chain");
    std::fs::create_dir_all(dir).expect("create target/chain");
    let out_path = dir.join(format!("run-{runs}.out"));
    let err_path = dir.join(format!("run-{runs}.err"));
    let out = std::fs::File::create(&out_path).expect("create the child's stdout");
    let err = std::fs::File::create(&err_path).expect("create the child's stderr");
    let exe = std::env::current_exe().expect("this binary's own path");
    let mut command = Command::new(exe);
    command.arg("--child").arg(path);
    // The names travel as one argument each, so a name with a version keeps its `@` and a name cannot be
    // confused with a flag.
    for name in a {
        command.arg("--a").arg(name);
    }
    for name in b {
        command.arg("--b").arg(name);
    }
    for name in c {
        command.arg("--c").arg(name);
    }
    if let Some(name) = one {
        if self_test {
            command.arg("--self-test").arg(name);
        } else {
            command.arg("--one").arg(name);
        }
    }
    // The child writes to files rather than to pipes: a pipe fills, and a child blocked on its own output
    // would read as a hang that is the row's fault rather than the object's.
    let mut child = command
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err))
        .spawn()
        .expect("spawn the child");
    let start = Instant::now();
    let mut timed_out = false;
    let status = loop {
        match child.try_wait().expect("ask the child how it went") {
            Some(s) => break s,
            None => {
                if start.elapsed() >= TIMEOUT {
                    timed_out = true;
                    let _ = child.kill();
                    break child.wait().expect("wait for the killed child");
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    };
    let seconds = start.elapsed().as_secs_f64();
    let stdout = std::fs::read_to_string(&out_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&err_path).unwrap_or_default();
    Outcome {
        status,
        stdout,
        stderr,
        timed_out,
        seconds,
    }
}

/// The child: bind the names it was given, load the object, and print what happened. If a trap fires, the
/// child ends inside the load and this function never returns.
fn child(args: &[String]) -> ! {
    let mut path: Option<String> = None;
    let mut a: Vec<String> = Vec::new();
    let mut b: Vec<String> = Vec::new();
    let mut c: Vec<String> = Vec::new();
    let mut one: Option<String> = None;
    let mut self_test = false;
    let mut at = 0;
    while at < args.len() {
        match args[at].as_str() {
            "--a" => {
                if let Some(n) = args.get(at + 1) {
                    a.push(n.clone());
                }
                at += 2;
            }
            "--b" => {
                if let Some(n) = args.get(at + 1) {
                    b.push(n.clone());
                }
                at += 2;
            }
            "--c" => {
                if let Some(n) = args.get(at + 1) {
                    c.push(n.clone());
                }
                at += 2;
            }
            "--one" => {
                one = args.get(at + 1).cloned();
                at += 2;
            }
            "--self-test" => {
                one = args.get(at + 1).cloned();
                self_test = true;
                at += 2;
            }
            other => {
                path = Some(other.to_string());
                at += 1;
            }
        }
    }
    // The set this child bound, named before the load: a trap cannot say which of its names was reached, and on a host
    // where the child dies before the search can narrow, the log has to carry the candidates or the run is a dead end
    // (docs/DECISIONS.md entry 720).
    if !a.is_empty() {
        eprintln!("chain: bound to trap a ({}): {}", a.len(), a.join(" "));
    }
    if !b.is_empty() {
        eprintln!("chain: bound to trap b ({}): {}", b.len(), b.join(" "));
    }
    if !c.is_empty() {
        eprintln!(
            "chain: bound to trap c, outside the candidate set ({}): {}",
            c.len(),
            c.join(" ")
        );
    }
    if self_test {
        if let Ok(mut slot) = ONE.lock() {
            *slot = one.clone();
        }
        trap_one();
    }
    let path = path.expect("the child needs an object");
    let data = std::fs::read(&path).expect("read the object");
    let facts = inspect(&data).expect("read the object's headers");
    for name in &facts.needed {
        register_host_module(name);
    }
    let mut host = shim::table();
    for name in &a {
        bind(&mut host, name, trap_a as *const () as usize);
    }
    for name in &b {
        bind(&mut host, name, trap_b as *const () as usize);
    }
    for name in &c {
        bind(&mut host, name, trap_c as *const () as usize);
    }
    if let Some(name) = &one {
        if let Ok(mut slot) = ONE.lock() {
            *slot = Some(name.clone());
        }
        bind(&mut host, name, trap_one as *const () as usize);
    }
    match Image::load_with(&path, data, &host) {
        Ok(image) => {
            println!("no trap fired: the load was accepted and the start-up code returned");
            println!(
                "  detail: {} bytes mapped, {} symbols resolved, started: {}",
                image.size,
                image.resolutions.len(),
                image.started
            );
        }
        Err(e) => println!("load refused: {e}"),
    }
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    // The child is a load and nothing else: it must not fall through into the parent's work.
    std::process::exit(0);
}

/// Bind one import, with the version it carries if it carries one: a versioned entry answers only that
/// version and an unversioned entry answers only an unversioned reference.
fn bind(host: &mut Host, printed: &str, addr: usize) {
    match printed.split_once('@') {
        Some((name, version)) => {
            host.add_version(name, version, addr);
        }
        None => {
            host.add(printed, addr);
        }
    }
}

/// The trap's one line and the end of the process. It never returns, and it never returns a value.
fn die(what: &str) -> ! {
    eprintln!(
        "chain: the object called {what}, a name nothing provides: the probe's trap ends the process here and returns no value"
    );
    std::process::abort()
}

extern "C" fn trap_a() -> ! {
    die("a name in group a")
}

extern "C" fn trap_b() -> ! {
    die("a name in group b")
}

/// The names outside the current candidate set. They are still bound, because a narrowed run that leaves half the
/// object's imports unbound refuses at the first of them and never reaches a trap at all - which is what happened on the
/// Windows probe at 719: run 2 bound 42 and 43 and the load stopped at `inet_pton`
/// (docs/DECISIONS.md entry 721). A child that dies here reached a name the search had already excluded, which is a
/// finding about the search and not a measurement.
extern "C" fn trap_c() -> ! {
    die("a name outside the candidate set")
}

extern "C" fn trap_one() -> ! {
    let name = ONE
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
        .unwrap_or_else(|| "the name under test".to_string());
    die(&name)
}
