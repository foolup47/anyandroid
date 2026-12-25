//! The DEX half of the native-catch fixture: a class whose `main` calls a native inside a `try` and catches what it raises.
//!
//! The catch prints `caught` and the path where nothing was raised prints `not caught`, so a run says which one happened
//! rather than a reader inferring it. The native's export is in fixtures/jni-catch/catch.c, and the row that runs the two
//! together is scripts/row-jni-native-catch.sh.
//!
//! Four more classes follow it: the typo case, the cleared case, the uncaught case and a control that raises in Java.
//!
//! The second class is the typo case: a native asks for a class this VM cannot name and prints what the environment did.
//!
//! Usage: cargo run -p anyandroid-vm --example catch_dex -- out/classes.dex
use anyandroid_dex::build::{build, Class, Method, Op};

const PRINTLN: &str = "Ljava/io/PrintStream;->println(Ljava/lang/String;)V";
const OUT: &str = "Ljava/lang/System;->out:Ljava/io/PrintStream;";

fn main() {
    let path = match std::env::args().nth(1) {
        Some(path) => path,
        None => {
            eprintln!("usage: catch_dex <out.dex>");
            std::process::exit(2);
        }
    };
    let bytes = build(&[
        Class {
            name: "Lanyandroid/fixture/Catcher;",
            superclass: "Ljava/lang/Object;",
            methods: vec![
                // The native the guest exports, declared with the access a native has: public static native.
                Method {
                    sig: "Lanyandroid/fixture/Catcher;->raise()I",
                    access: 0x109,
                    regs: 1,
                    ins: 0,
                    outs: 0,
                    direct: true,
                    code: vec![],
                },
                // The native the call back into Java reaches, and the Java method that calls it: a native, inside a
                // native, inside Java. Both are here so the re-entry is exercised by the run rather than described.
                // Raise, check, clear, return: the exception the guest cleared must never reach Java.
                Method {
                    sig: "Lanyandroid/fixture/Catcher;->clear()I",
                    access: 0x109,
                    regs: 1,
                    ins: 0,
                    outs: 0,
                    direct: true,
                    code: vec![],
                },
                Method {
                    sig: "Lanyandroid/fixture/Catcher;->second()I",
                    access: 0x109,
                    regs: 1,
                    ins: 0,
                    outs: 0,
                    direct: true,
                    code: vec![],
                },
                Method {
                    sig: "Lanyandroid/fixture/Catcher;->reenter(Ljava/lang/String;I)V",
                    access: 0x9,
                    regs: 4,
                    ins: 2,
                    outs: 2,
                    direct: true,
                    code: vec![
                        // The argument the guest made comes back through the call and is printed, so the run shows the
                        // crossing carried it: `go`, from the C side, printed by the Java method the C side called.
                        Op::InvokeStatic(vec![], "Lanyandroid/fixture/Catcher;->second()I"),
                        Op::MoveResult(0),
                        Op::SgetObject(0, OUT),
                        Op::InvokeVirtual(vec![0, 2], PRINTLN),
                        Op::ReturnVoid,
                    ],
                },
                Method {
                    sig: "Lanyandroid/fixture/Catcher;->main([Ljava/lang/String;)V",
                    access: 0x9,
                    regs: 3,
                    ins: 1,
                    outs: 2,
                    direct: true,
                    code: vec![
                        // Code units 0 to 2 are the call, so the try covers them and the handler sits at 11.
                        Op::InvokeStatic(vec![], "Lanyandroid/fixture/Catcher;->raise()I"),
                        Op::ConstString(1, "not caught"),
                        Op::SgetObject(0, OUT),
                        Op::InvokeVirtual(vec![0, 1], PRINTLN),
                        Op::ReturnVoid,
                        Op::Try {
                            start: 0,
                            end: 3,
                            handlers: vec![(Some("Ljava/lang/RuntimeException;"), 11)],
                        },
                        Op::ConstString(1, "caught"),
                        Op::SgetObject(0, OUT),
                        Op::InvokeVirtual(vec![0, 1], PRINTLN),
                        Op::ReturnVoid,
                    ],
                },
            ],
        },
        // The typo case: a native asks for a class this VM cannot name, and the Java side prints what the environment
        // did about it. 0 is the answer that means NULL and a pending exception; anything else names the step that was
        // wrong, so the line a row reads is the guest's own verdict rather than a reader's inference.
        Class {
            name: "Lanyandroid/fixture/Missing;",
            superclass: "Ljava/lang/Object;",
            methods: vec![
                Method {
                    sig: "Lanyandroid/fixture/Missing;->missing()I",
                    access: 0x109,
                    regs: 1,
                    ins: 0,
                    outs: 0,
                    direct: true,
                    code: vec![],
                },
                Method {
                    sig: "Lanyandroid/fixture/Missing;->main([Ljava/lang/String;)V",
                    access: 0x9,
                    regs: 3,
                    ins: 1,
                    outs: 2,
                    direct: true,
                    code: vec![
                        Op::InvokeStatic(vec![], "Lanyandroid/fixture/Missing;->missing()I"),
                        Op::MoveResult(1),
                        Op::SgetObject(0, OUT),
                        Op::InvokeVirtual(vec![0, 1], "Ljava/io/PrintStream;->println(I)V"),
                        Op::ReturnVoid,
                    ],
                },
            ],
        },
        // The exception the guest raised and then cleared: Java must not see it, so the handler printing `caught a
        // cleared exception` is the failure this class is for.
        Class {
            name: "Lanyandroid/fixture/Cleared;",
            superclass: "Ljava/lang/Object;",
            methods: vec![Method {
                sig: "Lanyandroid/fixture/Cleared;->main([Ljava/lang/String;)V",
                access: 0x9,
                regs: 3,
                ins: 1,
                outs: 2,
                direct: true,
                code: vec![
                    Op::InvokeStatic(vec![], "Lanyandroid/fixture/Catcher;->clear()I"),
                    Op::MoveResult(0),
                    Op::ConstString(1, "cleared"),
                    Op::SgetObject(0, OUT),
                    Op::InvokeVirtual(vec![0, 1], PRINTLN),
                    Op::ReturnVoid,
                    Op::Try {
                        start: 0,
                        end: 3,
                        handlers: vec![(Some("Ljava/lang/RuntimeException;"), 12)],
                    },
                    Op::ConstString(1, "caught a cleared exception"),
                    Op::SgetObject(0, OUT),
                    Op::InvokeVirtual(vec![0, 1], PRINTLN),
                    Op::ReturnVoid,
                ],
            }],
        },
        // The exception the native raised and nobody caught: it has to leave the invoke as an uncaught exception, with
        // the class and the message the guest chose.
        Class {
            name: "Lanyandroid/fixture/Uncaught;",
            superclass: "Ljava/lang/Object;",
            methods: vec![Method {
                sig: "Lanyandroid/fixture/Uncaught;->main([Ljava/lang/String;)V",
                access: 0x9,
                regs: 3,
                ins: 1,
                outs: 2,
                direct: true,
                code: vec![
                    Op::InvokeStatic(vec![], "Lanyandroid/fixture/Catcher;->raise()I"),
                    Op::MoveResult(0),
                    Op::ConstString(1, "not raised"),
                    Op::SgetObject(0, OUT),
                    Op::InvokeVirtual(vec![0, 1], PRINTLN),
                    Op::ReturnVoid,
                ],
            }],
        },
        // The control: an exception Java raises itself, so the uncaught report of one raised natively can be compared
        // with the report of one raised in Java code.
        Class {
            name: "Lanyandroid/fixture/Control;",
            superclass: "Ljava/lang/Object;",
            methods: vec![Method {
                sig: "Lanyandroid/fixture/Control;->main([Ljava/lang/String;)V",
                access: 0x9,
                regs: 3,
                ins: 1,
                outs: 0,
                direct: true,
                code: vec![
                    Op::Const4(1, 1),
                    Op::Const4(2, 0),
                    // div-int v0, v1, v2: format 23x, so the first unit is the opcode and AA, the second BB and CC.
                    Op::Raw(vec![0x0093, 0x0201]),
                    Op::ReturnVoid,
                ],
            }],
        },
    ]);
    if let Err(e) = std::fs::write(&path, &bytes) {
        eprintln!("catch_dex: {path} could not be written: {e}");
        std::process::exit(1);
    }
    println!("catch_dex: wrote {path}, {} bytes", bytes.len());
}
