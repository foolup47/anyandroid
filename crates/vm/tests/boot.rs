//! Boot DEX: lookup priority, the app may not define platform classes, and calls cross DEX files.
use anyandroid_dex::build::{build, Class, Method, Op};
use anyandroid_dex::Dex;
use anyandroid_vm::{Vm, VmError};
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
impl Buf {
    fn text(&self) -> String {
        String::from_utf8(self.0.borrow().clone()).unwrap()
    }
}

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

/// A class with `static int value()` returning `v`.
fn value_class(name: &'static str, v: i8) -> Class {
    class(
        name,
        vec![m(
            &*format!("{name}->value()I").leak(),
            1,
            0,
            0,
            vec![Op::Const4(0, v), Op::Return(0)],
        )],
    )
}

/// `LApp;->main` prints `Lpkg/Boot;->value()`.
fn app_dex() -> Vec<u8> {
    build(&[
        value_class("Lpkg/Boot;", 2),
        class(
            "LApp;",
            vec![m(
                "LApp;->main([Ljava/lang/String;)V",
                4,
                1,
                2,
                vec![
                    Op::InvokeStatic(vec![], "Lpkg/Boot;->value()I"),
                    Op::MoveResult(0),
                    Op::SgetObject(1, OUT),
                    Op::InvokeVirtual(vec![1, 0], "Ljava/io/PrintStream;->println(I)V"),
                    Op::ReturnVoid,
                ],
            )],
        ),
    ])
}

fn run(boot: &[Dex], app: &Dex, class: &str) -> Result<String, VmError> {
    let out = Buf::default();
    let mut vm = Vm::with_boot(boot, app, Box::new(out.clone()));
    vm.run_main(class).map(|_| out.text())
}

#[test]
fn the_builtin_boot_dex_provides_java_util() {
    let boot = Dex::parse(anyandroid_vm::builtin_boot_dex()).unwrap();
    let app = Dex::parse(build(&[class(
        "LApp;",
        vec![m(
            "LApp;->main([Ljava/lang/String;)V",
            4,
            1,
            2,
            vec![
                Op::NewInstance(0, "Ljava/util/ArrayList;"),
                Op::InvokeDirect(vec![0], "Ljava/util/ArrayList;-><init>()V"),
                Op::InvokeVirtual(vec![0], "Ljava/util/ArrayList;->size()I"),
                Op::MoveResult(1),
                Op::SgetObject(2, OUT),
                Op::InvokeVirtual(vec![2, 1], "Ljava/io/PrintStream;->println(I)V"),
                Op::ReturnVoid,
            ],
        )],
    )]))
    .unwrap();
    assert_eq!(run(&[boot], &app, "LApp;").unwrap(), "0\n");
}

#[test]
fn boot_class_wins_over_the_app_copy() {
    let boot = Dex::parse(build(&[value_class("Lpkg/Boot;", 1)])).unwrap();
    let app = Dex::parse(app_dex()).unwrap();
    assert_eq!(run(&[boot], &app, "LApp;").unwrap(), "1\n");
}

#[test]
fn without_a_boot_dex_the_app_copy_is_used() {
    let app = Dex::parse(app_dex()).unwrap();
    assert_eq!(run(&[], &app, "LApp;").unwrap(), "2\n");
}

#[test]
fn app_classes_not_in_the_boot_dex_still_load() {
    let boot = Dex::parse(build(&[value_class("Lpkg/Other;", 1)])).unwrap();
    let app = Dex::parse(app_dex()).unwrap();
    assert_eq!(run(&[boot], &app, "LApp;").unwrap(), "2\n");
}

#[test]
fn app_may_not_define_platform_classes() {
    let app = Dex::parse(build(&[value_class("Ljava/lang/String;", 7)])).unwrap();
    assert_eq!(
        Vm::forbidden_app_classes(&app),
        vec!["Ljava/lang/String;".to_string()]
    );
    let boot = Dex::parse(build(&[value_class("Lpkg/Boot;", 1)])).unwrap();
    // The app's fake java.lang.String is not visible: a call to it does not resolve.
    let app2 = Dex::parse(build(&[
        value_class("Ljava/lang/String;", 7),
        class(
            "LApp;",
            vec![m(
                "LApp;->main([Ljava/lang/String;)V",
                2,
                1,
                0,
                vec![
                    Op::InvokeStatic(vec![], "Ljava/lang/String;->value()I"),
                    Op::MoveResult(0),
                    Op::ReturnVoid,
                ],
            )],
        ),
    ]))
    .unwrap();
    match run(&[boot], &app2, "LApp;") {
        Err(VmError::UnresolvedMethod(_)) | Err(VmError::UnresolvedClass(_)) => {}
        other => panic!("expected an unresolved error, got {other:?}"),
    }
}

#[test]
fn the_app_may_define_android_support_classes() {
    // android.support.* is the old support library, which apps bundle inside their own dex. It is
    // library code in the android.* namespace, not platform code, so it is not forbidden and it
    // resolves to the app's copy. org.billthefarmer.editor ships three such classes (FileProvider).
    let app = Dex::parse(build(&[value_class(
        "Landroid/support/v4/content/FileProvider;",
        5,
    )]))
    .unwrap();
    assert!(Vm::forbidden_app_classes(&app).is_empty());
    let boot = Dex::parse(build(&[value_class("Lpkg/Boot;", 1)])).unwrap();
    let app2 = Dex::parse(build(&[
        value_class("Landroid/support/v4/content/FileProvider;", 5),
        class(
            "LApp;",
            vec![m(
                "LApp;->main([Ljava/lang/String;)V",
                2,
                1,
                0,
                vec![
                    Op::InvokeStatic(
                        vec![],
                        "Landroid/support/v4/content/FileProvider;->value()I",
                    ),
                    Op::MoveResult(0),
                    Op::ReturnVoid,
                ],
            )],
        ),
    ]))
    .unwrap();
    // The call resolves and runs; a blocked class would fail with an unresolved error here.
    assert!(run(&[boot], &app2, "LApp;").is_ok());
}

#[test]
fn the_boot_dex_may_define_platform_classes() {
    // The block only applies to the app DEX: a platform class in the boot DEX is the normal case.
    let boot = Dex::parse(build(&[value_class("Ljava/lang/Thread;", 1)])).unwrap();
    let app = Dex::parse(build(&[class(
        "LApp;",
        vec![m(
            "LApp;->main([Ljava/lang/String;)V",
            4,
            1,
            2,
            vec![
                Op::InvokeStatic(vec![], "Ljava/lang/Thread;->value()I"),
                Op::MoveResult(0),
                Op::SgetObject(1, OUT),
                Op::InvokeVirtual(vec![1, 0], "Ljava/io/PrintStream;->println(I)V"),
                Op::ReturnVoid,
            ],
        )],
    )]))
    .unwrap();
    assert_eq!(run(&[boot], &app, "LApp;").unwrap(), "1\n");
}
