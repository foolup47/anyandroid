//! The Java core library (boot DEX embedded in the binary) against output of a real JVM.
//! `crates/vm/tests/fixtures/lib/*.dex.hex` are the compiled `tests/java-lib/*Test.java` programs and
//! `*.expected` is what a real JVM printed for them; `scripts/java-lib-test.sh --update-fixtures`
//! regenerates both and re-checks the match, so `cargo test` needs no JDK.
//! Also: the boot DEX must contain no `java.lang.Throwable` family stubs, and the box cache holds.

use anyandroid_dex::Dex;
use anyandroid_vm::{on_big_stack, Vm};
use std::path::Path;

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
fn library_programs_match_the_jvm() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/lib");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            e.file_name()
                .to_str()
                .and_then(|n| n.strip_suffix(".dex.hex").map(String::from))
        })
        .collect();
    names.sort();
    assert!(names.len() >= 5, "expected the library fixtures in {dir:?}");
    for name in names {
        let hex = std::fs::read_to_string(dir.join(format!("{name}.dex.hex"))).unwrap();
        let expected = std::fs::read_to_string(dir.join(format!("{name}.expected"))).unwrap();
        let class = format!("L{name};");
        let n2 = name.clone();
        let got = on_big_stack(move || {
            let boot = Dex::parse(anyandroid_vm::builtin_boot_dex()).unwrap();
            let app = Dex::parse(unhex(&hex)).unwrap();
            let buf = Buf::default();
            let boots = [boot];
            let mut vm = Vm::with_boot(&boots, &app, Box::new(buf.clone()));
            vm.use_big_stack_budget();
            vm.run_main(&class).unwrap_or_else(|e| panic!("{n2}: {e}"));
            let out = buf.0.lock().unwrap().clone();
            String::from_utf8(out).unwrap()
        });
        assert_eq!(
            got.trim_end(),
            expected.trim_end(),
            "{name}: output differs from the real JVM's"
        );
    }
}

#[test]
fn boot_dex_has_no_throwable_stubs() {
    let boot = Dex::parse(anyandroid_vm::builtin_boot_dex()).unwrap();
    for stub in [
        "Ljava/lang/Throwable;",
        "Ljava/lang/Exception;",
        "Ljava/lang/RuntimeException;",
        "Ljava/lang/Error;",
    ] {
        assert!(
            boot.find_class(stub).is_none(),
            "{stub} is provided by the VM, it must not be in the boot DEX"
        );
    }
    for must in [
        "Ljava/util/HashMap;",
        "Ljava/util/HashSet;",
        "Ljava/lang/Enum;",
        "Ljava/util/Collections;",
        "Ljava/util/Arrays;",
    ] {
        assert!(
            boot.find_class(must).is_some(),
            "{must} missing from the boot DEX"
        );
    }
}
