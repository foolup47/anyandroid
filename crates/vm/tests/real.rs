//! Tests against bytecode that a real compiler produced, so a misreading of the DEX spec shared by
//! our parser and our test builder cannot hide.
//!
//! 1. `compiled_java_matches_the_jvm`: checked-in DEX built by javac + d8 from `tests/java/*.java`;
//!    the `.expected` files are the output of a real JVM running the same classes
//!    (regenerate and re-verify with `scripts/diff-test.sh`).
//! 2. `real_apk_static_functions_match_independent_oracles`: static functions from real APKs
//!    (R8/d8 output from the Android Gradle toolchain), checked against independent Rust
//!    implementations of their documented behaviour. The APKs are not in the repo (size, licences):
//!    set `ANYANDROID_TEST_APKS` to a directory holding them; otherwise this test is skipped.

use anyandroid_dex::Dex;
use anyandroid_vm::{on_big_stack, Vm, VmError};
use std::path::{Path, PathBuf};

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
fn compiled_java_matches_the_jvm() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/real");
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
    assert!(
        names.len() >= 6,
        "expected the compiled fixtures in {dir:?}"
    );
    for name in names {
        let hex = std::fs::read_to_string(dir.join(format!("{name}.dex.hex"))).unwrap();
        let expected = std::fs::read_to_string(dir.join(format!("{name}.expected"))).unwrap();
        let class = format!("L{name};");
        let got = on_big_stack(move || {
            let dex = Dex::parse(unhex(&hex)).unwrap();
            let buf = Buf::default();
            let mut vm = Vm::with_output(&dex, Box::new(buf.clone()));
            vm.use_big_stack_budget();
            vm.run_main(&class).unwrap_or_else(|e| panic!("{e}"));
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

/// What a static `(int...)` function is expected to do: a value, or throw.
type Oracle = fn(&[i32]) -> Option<i32>;

struct Target {
    class: &'static str,
    name: &'static str,
    proto: &'static str,
    inputs: Vec<Vec<i32>>,
    oracle: Oracle,
}

fn grid2(vals: &[i32]) -> Vec<Vec<i32>> {
    vals.iter()
        .flat_map(|&a| vals.iter().map(move |&b| vec![a, b]))
        .collect()
}
fn grid3(vals: &[i32]) -> Vec<Vec<i32>> {
    vals.iter()
        .flat_map(|&a| {
            vals.iter()
                .flat_map(move |&b| vals.iter().map(move |&c| vec![a, b, c]))
        })
        .collect()
}

fn targets() -> Vec<Target> {
    let v = [
        i32::MIN,
        i32::MIN + 1,
        -100000,
        -7,
        -1,
        0,
        1,
        2,
        3,
        7,
        37,
        100,
        65535,
        1 << 30,
        i32::MAX - 1,
        i32::MAX,
    ];
    let small = [-9, -3, -1, 0, 1, 2, 3, 5, 9, 40, 100];
    vec![
        // kotlin.ranges.coerceIn(value, min, max): IllegalArgumentException when min > max
        Target {
            class: "Lkotlin/ranges/RangesKt___RangesKt;",
            name: "coerceIn",
            proto: "(III)I",
            inputs: grid3(&small),
            oracle: |a| {
                if a[1] > a[2] {
                    None
                } else {
                    Some(a[0].max(a[1]).min(a[2]))
                }
            },
        },
        // joda FieldUtils: overflow-checked arithmetic throws ArithmeticException
        Target {
            class: "Lorg/joda/time/field/FieldUtils;",
            name: "safeAdd",
            proto: "(II)I",
            inputs: grid2(&v),
            oracle: |a| i32::try_from(a[0] as i64 + a[1] as i64).ok(),
        },
        Target {
            class: "Lorg/joda/time/field/FieldUtils;",
            name: "safeMultiply",
            proto: "(II)I",
            inputs: grid2(&v),
            oracle: |a| i32::try_from(a[0] as i64 * a[1] as i64).ok(),
        },
        Target {
            class: "Lorg/joda/time/field/FieldUtils;",
            name: "safeNegate",
            proto: "(I)I",
            inputs: v.iter().map(|&x| vec![x]).collect(),
            oracle: |a| a[0].checked_neg(),
        },
        // joda: wrap a value into [min, max]; IllegalArgumentException when min >= max
        Target {
            class: "Lorg/joda/time/field/FieldUtils;",
            name: "getWrappedValue",
            proto: "(III)I",
            inputs: grid3(&small),
            oracle: |a| {
                let (value, min, max) = (a[0] as i64, a[1] as i64, a[2] as i64);
                if min >= max {
                    return None;
                }
                let range = max - min + 1;
                Some(((value - min).rem_euclid(range) + min) as i32)
            },
        },
        // kotlin Intrinsics.compare: -1, 0 or 1
        Target {
            class: "Lkotlin/jvm/internal/Intrinsics;",
            name: "compare",
            proto: "(II)I",
            inputs: grid2(&v),
            oracle: |a| Some(a[0].cmp(&a[1]) as i32),
        },
        // kotlin progression end: last element of start..end step step; step 0 throws
        Target {
            class: "Lkotlin/internal/ProgressionUtilKt;",
            name: "getProgressionLastElement",
            proto: "(III)I",
            inputs: grid3(&small),
            oracle: |a| {
                let (start, end, step) = (a[0] as i64, a[1] as i64, a[2] as i64);
                if step == 0 {
                    return None;
                }
                if step > 0 {
                    if start >= end {
                        return Some(end as i32);
                    }
                    Some((end - (end - start).rem_euclid(step)) as i32)
                } else {
                    if start <= end {
                        return Some(end as i32);
                    }
                    Some((end + (start - end).rem_euclid(-step)) as i32)
                }
            },
        },
        // androidx.collection: smallest (1<<i)-12 >= need, for i in 4..32
        Target {
            class: "Landroidx/collection/internal/ContainerHelpersKt;",
            name: "idealByteArraySize",
            proto: "(I)I",
            inputs: [
                0,
                1,
                4,
                5,
                20,
                21,
                52,
                53,
                100,
                1000,
                4084,
                4085,
                1 << 20,
                1 << 29,
            ]
            .iter()
            .map(|&x| vec![x])
            .collect(),
            oracle: |a| {
                let need = a[0] as i64;
                Some(
                    (4..32)
                        .map(|i| (1i64 << i) - 12)
                        .find(|&c| need <= c)
                        .unwrap_or(need) as i32,
                )
            },
        },
        // markwon ColorUtils.applyAlpha(color, alpha): replace the alpha byte
        Target {
            class: "Lio/noties/markwon/utils/ColorUtils;",
            name: "applyAlpha",
            proto: "(II)I",
            inputs: grid2(&[
                0,
                1,
                100,
                255,
                0x00ff8800,
                0x7f102030u32 as i32,
                0xff000000u32 as i32,
            ]),
            oracle: |a| Some(((a[0] as u32 & 0x00ff_ffff) | ((a[1] as u32 & 0xff) << 24)) as i32),
        },
        // termux WcWidth.width(codepoint): terminal column width, checked at well-known code points
        Target {
            class: "Lcom/termux/terminal/WcWidth;",
            name: "width",
            proto: "(I)I",
            inputs: [
                0x41, 0x20, 0xe9, 0x645, 0x4e2d, 0x3042, 0xac00, 0xff21, 0x1f600, 0x301, 0x300,
            ]
            .iter()
            .map(|&x| vec![x])
            .collect(),
            oracle: |a| {
                Some(match a[0] {
                    0x41 | 0x20 | 0xe9 | 0x645 => 1,
                    0x4e2d | 0x3042 | 0xac00 | 0xff21 | 0x1f600 => 2,
                    _ => 0, // combining marks
                })
            },
        },
    ]
}

fn find_apks() -> Vec<PathBuf> {
    let Ok(dir) = std::env::var("ANYANDROID_TEST_APKS") else {
        return vec![];
    };
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "apk"))
        .collect();
    v.sort();
    v
}

#[test]
fn real_apk_static_functions_match_independent_oracles() {
    let apks = find_apks();
    if apks.is_empty() {
        eprintln!("skipped: set ANYANDROID_TEST_APKS to a directory with real APKs");
        return;
    }
    let mut checked = vec![];
    let report = on_big_stack(move || {
        let mut report = vec![];
        for t in targets() {
            let mut found = false;
            'apks: for apk in &apks {
                for i in 1..16 {
                    let entry = if i == 1 {
                        "classes.dex".to_string()
                    } else {
                        format!("classes{i}.dex")
                    };
                    let Ok(f) = std::fs::File::open(apk) else {
                        continue;
                    };
                    let Ok(bytes) = anyandroid_apk::read_entry(f, &entry, 256 << 20) else {
                        continue;
                    };
                    let dex = Dex::parse(bytes).unwrap();
                    let Some(def) = dex.find_class(t.class) else {
                        continue;
                    };
                    let cd = dex.class_data(def).unwrap();
                    let has = cd.direct_methods.iter().any(|m| {
                        let id = dex.methods[m.method_idx as usize];
                        dex.string(id.name_idx) == t.name
                            && dex.proto_sig(id.proto_idx as u32).unwrap() == t.proto
                            && m.code.is_some()
                    });
                    if !has {
                        continue;
                    }
                    let mut vm = Vm::with_output(&dex, Box::new(std::io::sink()));
                    vm.use_big_stack_budget();
                    vm.max_steps = 1_000_000;
                    for args in &t.inputs {
                        let words: Vec<u32> = args.iter().map(|&x| x as u32).collect();
                        let got = match vm.run_static(t.class, t.name, t.proto, &words) {
                            Ok(v) => Some(v.unwrap_or(0) as u32 as i32),
                            Err(VmError::Uncaught { .. }) => None,
                            Err(e) => panic!("{}->{}{:?}: {e}", t.class, t.name, args),
                        };
                        let want = (t.oracle)(args);
                        assert_eq!(
                            got,
                            want,
                            "{}->{}{} with {:?} (from {:?} {entry})",
                            t.class,
                            t.name,
                            t.proto,
                            args,
                            apk.file_name()
                        );
                    }
                    report.push(format!(
                        "{}->{} ({} inputs) from {:?} {entry}",
                        t.class,
                        t.name,
                        t.inputs.len(),
                        apk.file_name().unwrap()
                    ));
                    found = true;
                    break 'apks;
                }
            }
            if !found {
                report.push(format!("NOT FOUND {}->{}", t.class, t.name));
            }
        }
        report
    });
    for r in &report {
        eprintln!("{r}");
    }
    checked.extend(report.iter().filter(|r| !r.starts_with("NOT FOUND")));
    assert!(
        checked.len() >= 8,
        "only {} targets found in the supplied APKs",
        checked.len()
    );
}
