//! java.util.concurrent as the editor's launch path uses it: `Executors.newSingleThreadExecutor()`
//! returns an executor that runs each task on the calling thread. Written from the docs, with no
//! device oracle: Android's executor returns before the task starts, ours does not (DECISIONS entry
//! 35), and this test pins our choice rather than measuring Android's.
//! Fixture: `tests/concurrency/ConcurrencyTest.java`, built by `scripts/concurrency-fixtures.sh`.

use anyandroid_dex::Dex;
use anyandroid_vm::{on_big_stack, Vm};

fn unhex(s: &str) -> Vec<u8> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

#[derive(Clone, Default)]
struct Buf(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
impl std::io::Write for Buf {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn single_thread_executor_runs_on_the_calling_thread() {
    let out = on_big_stack(|| {
        let boot = [Dex::parse(anyandroid_vm::builtin_boot_dex()).unwrap()];
        let app = Dex::parse(unhex(include_str!("fixtures/concurrency/classes.dex.hex"))).unwrap();
        let buf = Buf::default();
        let mut vm = Vm::with_boot(&boot, &app, Box::new(buf.clone()));
        vm.use_big_stack_budget();
        vm.run_static("LConcurrencyTest;", "main", "([Ljava/lang/String;)V", &[0])
            .expect("the concurrency fixture runs");
        let out = buf.0.lock().unwrap().clone();
        String::from_utf8(out).unwrap()
    });
    let expected = "\
executor-created=true
executor-flags=false,false
inline-after-execute=a;
through-executor=a;b;
order=a;b;c;
executor-after-shutdown=true,true
executor-rejected=RejectedExecutionException
executor-shutdownnow=0,a;b;c;
";
    assert_eq!(out, expected);
}
