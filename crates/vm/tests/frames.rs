//! An uncaught exception names the Java frames it left, and a null receiver says which call had none
//! (docs/DECISIONS.md entry 43). The frames are checked against a DEX built here, so the expected
//! method names and addresses are written out, not read back from the VM.

use anyandroid_dex::build::{build, Class, Method, Op};
use anyandroid_dex::Dex;
use anyandroid_vm::{Vm, VmError};

fn m(sig: &'static str, regs: u16, outs: u16, code: Vec<Op>) -> Method {
    Method {
        sig,
        access: 9,
        regs,
        ins: 0,
        outs,
        direct: true,
        code,
    }
}

fn dex() -> Dex {
    let bytes = build(&[Class {
        name: "LT;",
        superclass: "Ljava/lang/Object;",
        methods: vec![
            // const/4 v0, 0 (1 unit at 0x0); invoke-virtual {v0} (3 units at 0x1)
            m(
                "LT;->inner()V",
                1,
                1,
                vec![
                    Op::Const4(0, 0),
                    Op::InvokeVirtual(vec![0], "Ljava/lang/String;->hashCode()I"),
                    Op::ReturnVoid,
                ],
            ),
            m(
                "LT;->middle()V",
                0,
                0,
                vec![Op::InvokeStatic(vec![], "LT;->inner()V"), Op::ReturnVoid],
            ),
            m(
                "LT;->outer()V",
                0,
                0,
                vec![Op::InvokeStatic(vec![], "LT;->middle()V"), Op::ReturnVoid],
            ),
            m("LT;->fine()V", 0, 0, vec![Op::ReturnVoid]),
        ],
    }]);
    Dex::parse(bytes).unwrap()
}

#[test]
fn an_uncaught_null_receiver_names_the_call_and_every_frame() {
    let d = dex();
    let mut vm = Vm::with_output(&d, Box::new(std::io::sink()));
    let r = vm.run_static("LT;", "outer", "()V", &[]);
    match r {
        Err(VmError::Uncaught { class, message }) => {
            assert_eq!(class, "java.lang.NullPointerException");
            assert_eq!(
                message,
                "Attempt to invoke virtual method 'int java.lang.String.hashCode()' on a null object reference"
            );
        }
        other => panic!("expected an uncaught NullPointerException, got {other:?}"),
    }
    assert_eq!(
        vm.uncaught_frames(),
        [
            "LT;->inner()V +0x1",
            "LT;->middle()V +0x0",
            "LT;->outer()V +0x0"
        ],
        "innermost first, each with the code-unit address of the call"
    );
}

#[test]
fn a_later_run_does_not_inherit_the_frames_of_an_earlier_exception() {
    let d = dex();
    let mut vm = Vm::with_output(&d, Box::new(std::io::sink()));
    assert!(vm.run_static("LT;", "outer", "()V", &[]).is_err());
    assert_eq!(vm.uncaught_frames().len(), 3);
    assert!(vm.run_static("LT;", "inner", "()V", &[]).is_err());
    assert_eq!(
        vm.uncaught_frames(),
        ["LT;->inner()V +0x1"],
        "one frame, not the three left over from the first exception"
    );
    assert!(vm.run_static("LT;", "fine", "()V", &[]).is_ok());
}
