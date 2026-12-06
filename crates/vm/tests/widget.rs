//! The widget classes that exist as plain data, exercised through the interpreter: menus add, find
//! and remove, and EditText keeps the fields it documents. Everything that needs a window or an input
//! connection must throw its named message, and that is asserted too.
//!
//! There is no device oracle for any of this. The expected output is what the classes document, and
//! `tests/widget/WidgetTest.java` (built by `scripts/widget-fixtures.sh`) is the fixture.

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
fn menus_are_data_and_unimplemented_members_say_so() {
    let out = on_big_stack(|| {
        let boot = [Dex::parse(anyandroid_vm::builtin_boot_dex()).unwrap()];
        let app = Dex::parse(unhex(include_str!("fixtures/widget/classes.dex.hex"))).unwrap();
        let buf = Buf::default();
        let mut vm = Vm::with_boot(&boot, &app, Box::new(buf.clone()));
        vm.use_big_stack_budget();
        vm.run_static("LWidgetTest;", "main", "([Ljava/lang/String;)V", &[0])
            .expect("the widget fixture runs");
        let text = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        text
    });

    let expected = "\
menu-size=3
menu-sub-item=About
menu-missing=null
menu-disabled=false
menu-after-remove=2,null
menu-dispatch=UnsupportedOperationException
edittext-hint=name
edittext-inputtype=1
edittext-selection=UnsupportedOperationException
";
    assert_eq!(out, expected);
}
