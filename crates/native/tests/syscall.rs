//! The shim's `syscall` answers one number and refuses the rest by name (docs/DECISIONS.md entry 146).

use anyandroid_native::shim::syscall::{syscall, SYS_GETTID};

/// The environment variable that turns this test binary into the child that makes the refused call.
const CHILD: &str = "ANYANDROID_SYSCALL_REFUSAL_CHILD";

#[test]
fn gettid_answers_with_a_positive_id_that_is_stable_on_a_thread_and_differs_between_threads() {
    let here = unsafe { syscall(SYS_GETTID, 0, 0, 0) };
    assert!(here > 0, "the id for this thread was {here}");
    assert_eq!(here, unsafe { syscall(SYS_GETTID, 0, 0, 0) });
    let there = std::thread::spawn(|| unsafe { syscall(SYS_GETTID, 0, 0, 0) })
        .join()
        .expect("the other thread");
    assert!(there > 0, "the id for the other thread was {there}");
    assert_ne!(here, there, "two live threads shared one id");
}

/// The child half: it makes the refused call and must never return from it.
#[test]
fn refused_number_child() {
    if let Ok(n) = std::env::var(CHILD) {
        let number: i64 = n.parse().expect("the number the parent chose");
        let returned = unsafe { syscall(number, 0, 0, 0) };
        // Reaching this line is the failure the parent looks for: a refusal that returned a value.
        println!("syscall({number}) returned {returned}");
        std::process::exit(0);
    }
}

#[test]
fn any_other_number_prints_itself_and_ends_the_process_without_returning() {
    let exe = std::env::current_exe().expect("this test binary");
    for number in [0_i64, 202, 999] {
        let out = std::process::Command::new(&exe)
            .args([
                "--exact",
                "refused_number_child",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD, number.to_string())
            .output()
            .expect("run the child");
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            !out.status.success(),
            "syscall({number}) returned: {stdout}"
        );
        assert!(
            !stdout.contains("returned"),
            "syscall({number}) returned a value: {stdout}"
        );
        assert!(
            stderr.contains(&format!(
                "shim: syscall: number {number} is not implemented"
            )),
            "the refusal did not name syscall and {number}: {stderr}"
        );
    }
}
