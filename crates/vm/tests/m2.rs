use anyandroid_dex::build::{build, Class, Method, Op};
use anyandroid_dex::Dex;
use anyandroid_vm::{Heap, Obj, Vm, VmError, IMPLEMENTED};
use std::cell::RefCell;
use std::io::Write;
use std::rc::Rc;

#[derive(Clone, Default)]
struct Buf(Rc<RefCell<Vec<u8>>>);
impl Write for Buf {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

const PS: &str = "Ljava/io/PrintStream;";
const OUT: &str = "Ljava/lang/System;->out:Ljava/io/PrintStream;";
const PUBLIC_STATIC: u32 = 9;

fn m(sig: &'static str, regs: u16, ins: u16, outs: u16, code: Vec<Op>) -> Method {
    Method {
        sig,
        access: PUBLIC_STATIC,
        regs,
        ins,
        outs,
        direct: true,
        code,
    }
}
fn class(name: &'static str, methods: Vec<Method>) -> Class {
    Class {
        name,
        superclass: "Ljava/lang/Object;",
        methods,
    }
}

pub fn hello_dex() -> Vec<u8> {
    let _ = PS;
    build(&[class(
        "LHello;",
        vec![m(
            "LHello;->main([Ljava/lang/String;)V",
            4,
            1,
            2,
            vec![
                Op::SgetObject(0, OUT),
                Op::ConstString(1, "Hello, AnyAndroid"),
                Op::InvokeVirtual(
                    vec![0, 1],
                    "Ljava/io/PrintStream;->println(Ljava/lang/String;)V",
                ),
                Op::ConstString(1, "مرحبا 😀"),
                Op::InvokeVirtual(
                    vec![0, 1],
                    "Ljava/io/PrintStream;->println(Ljava/lang/String;)V",
                ),
                Op::InvokeVirtual(vec![1], "Ljava/lang/String;->length()I"),
                Op::MoveResult(2),
                Op::InvokeVirtual(vec![0, 2], "Ljava/io/PrintStream;->println(I)V"),
                Op::ReturnVoid,
            ],
        )],
    )])
}

fn run_hello(bytes: Vec<u8>) -> String {
    let dex = Dex::parse(bytes).unwrap();
    let buf = Buf::default();
    let mut vm = Vm::with_output(&dex, Box::new(buf.clone()));
    vm.run_main("LHello;").unwrap();
    let s = String::from_utf8(buf.0.borrow().clone()).unwrap();
    s
}

#[test]
fn hello_world_with_utf16_strings() {
    // Arabic + emoji: length() counts UTF-16 units (5 + 1 + 2 = 8), not bytes or code points.
    assert_eq!(run_hello(hello_dex()), "Hello, AnyAndroid\nمرحبا 😀\n8\n");
}

#[test]
fn checked_in_fixture_matches_builder_and_runs() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/hello.dex.hex");
    let built = hello_dex();
    let hex: String = built
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join("");
    if std::env::var("REGEN_FIXTURES").is_ok() {
        std::fs::write(path, format!("{hex}\n")).unwrap();
    }
    let t = std::fs::read_to_string(path).unwrap();
    assert_eq!(
        t.trim(),
        hex,
        "fixture out of date: run with REGEN_FIXTURES=1"
    );
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    assert_eq!(run_hello(bytes), "Hello, AnyAndroid\nمرحبا 😀\n8\n");
}

fn math_dex() -> Vec<u8> {
    build(&[class(
        "LMath;",
        vec![
            m(
                "LMath;->compute()I",
                4,
                0,
                0,
                vec![
                    Op::Const4(0, 5),
                    Op::Const16(1, 7),
                    Op::Raw(vec![0x90 | 2 << 8, 1 << 8]), // add-int v2, v0, v1
                    Op::Raw(vec![0xda | 2 << 8, 2 | 3 << 8]), // mul-int/lit8 v2, v2, 3
                    Op::Return(2),
                ],
            ),
            m(
                "LMath;->fact(I)I",
                3,
                1,
                1,
                vec![
                    Op::Raw(vec![0x39 | 2 << 8, 4]), // if-nez v2, +4
                    Op::Const4(0, 1),
                    Op::Return(0),
                    Op::Raw(vec![0xd8 | 1 << 8, 2 | 0xff << 8]), // add-int/lit8 v1, v2, -1
                    Op::InvokeStatic(vec![1], "LMath;->fact(I)I"),
                    Op::MoveResult(0),
                    Op::Raw(vec![0x92, 2 << 8]), // mul-int v0, v0, v2
                    Op::Return(0),
                ],
            ),
            m(
                "LMath;->forever()V",
                1,
                0,
                0,
                vec![Op::Raw(vec![0x28])], // goto +0
            ),
            m(
                "LMath;->divzero()I",
                2,
                0,
                0,
                vec![Op::Const4(0, 1), Op::Const4(1, 0), Op::Raw(vec![0x93, 1 << 8]), Op::Return(0)],
            ),
            m(
                "LMath;->builder()Ljava/lang/String;",
                4,
                0,
                2,
                vec![
                    Op::NewInstance(0, "Ljava/lang/StringBuilder;"),
                    Op::InvokeDirect(vec![0], "Ljava/lang/StringBuilder;-><init>()V"),
                    Op::ConstString(1, "n="),
                    Op::InvokeVirtual(vec![0, 1], "Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;"),
                    Op::Const16(2, 42),
                    Op::InvokeVirtual(vec![0, 2], "Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;"),
                    Op::InvokeVirtual(vec![0], "Ljava/lang/StringBuilder;->toString()Ljava/lang/String;"),
                    Op::MoveResultObject(1),
                    Op::ReturnObject(1),
                ],
            ),
        ],
    )])
}

#[test]
fn arithmetic_calls_recursion_builder() {
    let dex = Dex::parse(math_dex()).unwrap();
    let mut vm = Vm::with_output(&dex, Box::new(Buf::default()));
    assert_eq!(
        vm.run_static("LMath;", "compute", "()I", &[]).unwrap(),
        Some(36)
    );
    assert_eq!(
        vm.run_static("LMath;", "fact", "(I)I", &[5]).unwrap(),
        Some(120)
    );
    let h = vm
        .run_static("LMath;", "builder", "()Ljava/lang/String;", &[])
        .unwrap()
        .unwrap() as u32;
    match vm.heap.get(h).unwrap() {
        Obj::Str(u) => assert_eq!(String::from_utf16_lossy(u), "n=42"),
        o => panic!("{o:?}"),
    }
}

#[test]
fn runaway_loops_and_div_by_zero_are_errors_not_hangs() {
    let dex = Dex::parse(math_dex()).unwrap();
    let mut vm = Vm::with_output(&dex, Box::new(Buf::default()));
    vm.max_steps = 10_000;
    assert!(matches!(
        vm.run_static("LMath;", "forever", "()V", &[]),
        Err(VmError::StepLimit)
    ));
    let mut vm = Vm::with_output(&dex, Box::new(Buf::default()));
    assert!(matches!(
        vm.run_static("LMath;", "divzero", "()I", &[]),
        Err(VmError::Uncaught { class, .. }) if class == "java.lang.ArithmeticException"
    ));
    // deep recursion: fact(100000) must hit the depth limit cleanly
    let mut vm = Vm::with_output(&dex, Box::new(Buf::default()));
    assert!(matches!(
        vm.run_static("LMath;", "fact", "(I)I", &[100_000]),
        Err(VmError::StackOverflow)
    ));
}

#[test]
fn every_opcode_is_either_implemented_or_reports_a_clear_error() {
    for op in 0..=255u16 {
        let bytes = build(&[class(
            "LT;",
            vec![m("LT;->t()V", 8, 0, 0, vec![Op::Raw(vec![op])])],
        )]);
        let dex = Dex::parse(bytes).unwrap();
        let mut vm = Vm::with_output(&dex, Box::new(Buf::default()));
        vm.max_steps = 1000;
        let r = vm.run_static("LT;", "t", "()V", &[]);
        let unimpl =
            matches!(&r, Err(VmError::Unimplemented { opcode, .. }) if *opcode as u16 == op);
        assert_eq!(
            unimpl,
            !IMPLEMENTED.contains(&(op as u8)),
            "opcode 0x{op:02x}: {r:?}"
        );
        if unimpl {
            let msg = r.unwrap_err().to_string();
            assert!(
                msg.contains(&format!("0x{op:02x}")) && msg.contains("LT;->t()V"),
                "{msg}"
            );
        }
    }
}

#[test]
fn implemented_list_is_sane_and_matches_tracker() {
    let mut s = IMPLEMENTED.to_vec();
    s.sort();
    s.dedup();
    assert_eq!(s.len(), IMPLEMENTED.len(), "duplicates");
    assert!(IMPLEMENTED
        .iter()
        .all(|&o| anyandroid_vm::vm::is_base_opcode(o)));
    let total = (0..=255u8)
        .filter(|&o| anyandroid_vm::vm::is_base_opcode(o))
        .count();
    assert_eq!(total, 218);
    let t = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../compat/tracker.json"
    ))
    .unwrap();
    assert!(
        t.contains(&format!("\"implemented\": {}", IMPLEMENTED.len())),
        "update compat/tracker.json dex_opcodes.implemented to {}",
        IMPLEMENTED.len()
    );
}

#[test]
fn fuzz_every_byte_of_a_dex_never_panics() {
    let good = math_dex();
    let mut bytes = good.clone();
    for i in 0..bytes.len() {
        for flip in [0xffu8, 0x01, 0x80] {
            let old = bytes[i];
            bytes[i] = old ^ flip;
            if let Ok(dex) = Dex::parse_with(bytes.clone(), false) {
                for def in 0..dex.class_defs.len() {
                    let _ = dex.class_data(def);
                }
                let mut vm = Vm::with_output(&dex, Box::new(Buf::default()));
                vm.max_steps = 5_000;
                for (n, p, a) in [
                    ("compute", "()I", vec![]),
                    ("fact", "(I)I", vec![3]),
                    ("builder", "()Ljava/lang/String;", vec![]),
                ] {
                    let _ = vm.run_static("LMath;", n, p, &a);
                }
            }
            bytes[i] = old;
        }
    }
    for cut in 0..good.len() {
        let _ = Dex::parse_with(good[..cut].to_vec(), false);
    }
}

#[test]
fn hostile_dex_headers_are_rejected_without_allocating() {
    let mut b = hello_dex();
    b[0x38..0x3c].copy_from_slice(&u32::MAX.to_le_bytes()); // string_ids_size
    assert!(Dex::parse_with(b, false).is_err());
    let mut b = hello_dex();
    b[0x60..0x64].copy_from_slice(&0x7fff_ffffu32.to_le_bytes()); // class_defs_size
    assert!(Dex::parse_with(b, false).is_err());
    let mut b = hello_dex();
    let n = b.len();
    b[n - 5] ^= 0xff;
    assert!(Dex::parse(b).is_err(), "checksum must be verified");
}

#[test]
fn mutf8_known_bytes() {
    // U+1F600 is stored as two 3-byte surrogate units; U+0000 as C0 80
    let u = anyandroid_dex::mutf8_to_utf16(
        &[0xed, 0xa0, 0xbd, 0xed, 0xb8, 0x80, 0xc0, 0x80, 0xd9, 0x85],
        100,
    )
    .unwrap();
    assert_eq!(u, vec![0xd83d, 0xde00, 0x0000, 0x0645]);
    assert!(
        anyandroid_dex::mutf8_to_utf16(&[0xf0, 0x9f, 0x98, 0x80], 100).is_err(),
        "4-byte UTF-8 is not MUTF-8"
    );
    assert!(anyandroid_dex::mutf8_to_utf16(&[0xe0, 0x80], 100).is_err());
}

#[test]
fn heap_gc_is_conservative_and_never_hands_out_null() {
    let mut h = Heap::new();
    let a = h.alloc(Obj::Str(vec![1])).unwrap();
    let b = h.alloc(Obj::Str(vec![2])).unwrap();
    let c = h.alloc(Obj::Str(vec![3])).unwrap();
    let holder = h
        .alloc(Obj::Instance {
            class: "Ljava/lang/Object;".into(),
            fields: vec![c, 12345],
        })
        .unwrap();
    assert!(a != 0 && b != 0);
    // roots: the holder (keeps c via its field) and a raw integer that happens to equal a's handle
    let freed = h.collect(&[holder, a]);
    assert_eq!(freed, 1);
    assert!(h.get(b).is_err());
    assert!(h.get(c).is_ok() && h.get(a).is_ok());
    assert!(matches!(h.get(0), Err(VmError::NullPointer)));
    let again = h.alloc(Obj::Str(vec![9])).unwrap();
    assert_eq!(again, b, "freed slot reused");
}

#[test]
fn real_dex_files_parse_when_apk_provided() {
    let Ok(p) = std::env::var("ANYANDROID_TEST_APK") else {
        return;
    };
    let mut n = 0;
    for name in [
        "classes.dex",
        "classes2.dex",
        "classes3.dex",
        "classes4.dex",
    ] {
        let Ok(bytes) =
            anyandroid_apk::read_entry(std::fs::File::open(&p).unwrap(), name, 256 << 20)
        else {
            continue;
        };
        let dex = Dex::parse(bytes).unwrap(); // verifies checksum too
        let mut code_items = 0usize;
        for def in 0..dex.class_defs.len() {
            let cd = dex.class_data(def).unwrap();
            code_items += cd
                .direct_methods
                .iter()
                .chain(cd.virtual_methods.iter())
                .filter(|m| m.code.is_some())
                .count();
        }
        eprintln!(
            "{name}: {} strings, {} types, {} methods, {} classes, {} code items",
            dex.strings.len(),
            dex.types.len(),
            dex.methods.len(),
            dex.class_defs.len(),
            code_items
        );
        assert!(code_items > 0);
        n += 1;
    }
    assert!(n > 0, "no dex found");
}
