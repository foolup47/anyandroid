//! The widget classes that exist as plain data, exercised through the interpreter: menus add, find
//! and remove, and EditText keeps the fields it documents. Everything that needs a window or an input
//! connection must throw its named message, and that is asserted too.
//!
//! Since M5 stage 2 `new EditText(context)` asks the host for a node, so this test supplies the
//! smallest host that can answer: it records the kind of each node and keeps its text. That stub is
//! the oracle for the seam's own contract only; there is no device oracle for view construction.
//!
//! There is no device oracle for any of this. The expected output is what the classes document, and
//! `tests/widget/WidgetTest.java` (built by `scripts/widget-fixtures.sh`) is the fixture.

use anyandroid_dex::Dex;
use anyandroid_vm::ui::UiBridge;
use anyandroid_vm::{on_big_stack, Vm};
use std::cell::RefCell;
use std::rc::Rc;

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

/// What the host recorded: the kind of every node the app created, and the text each one holds.
#[derive(Default)]
struct Nodes {
    kinds: Vec<i32>,
    texts: Vec<String>,
}

#[derive(Clone, Default)]
struct StubUi(Rc<RefCell<Nodes>>);

impl UiBridge for StubUi {
    fn inflate(&mut self, id: u32) -> Result<i32, String> {
        Err(format!(
            "this fixture has no layouts (asked for 0x{id:08x})"
        ))
    }
    fn find_by_id(&self, _id: u32) -> i32 {
        -1
    }
    fn kind(&self, h: i32) -> i32 {
        self.0.borrow().kinds.get(h as usize).copied().unwrap_or(0)
    }
    fn view_id(&self, _h: i32) -> i32 {
        0
    }
    fn parent(&self, _h: i32) -> i32 {
        -1
    }
    fn child_count(&self, _h: i32) -> i32 {
        0
    }
    fn child_at(&self, _h: i32, _i: i32) -> i32 {
        -1
    }
    fn bounds(&self, _h: i32) -> [i32; 4] {
        [0; 4]
    }
    fn enabled(&self, _h: i32) -> bool {
        true
    }
    fn text(&self, h: i32) -> Option<String> {
        self.0.borrow().texts.get(h as usize).cloned()
    }
    fn set_text(&mut self, h: i32, text: &str) {
        if let Some(t) = self.0.borrow_mut().texts.get_mut(h as usize) {
            *t = text.to_string();
        }
    }
    fn create(&mut self, kind: i32) -> Result<i32, String> {
        let mut n = self.0.borrow_mut();
        n.kinds.push(kind);
        n.texts.push(String::new());
        Ok((n.kinds.len() - 1) as i32)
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
        let ui = StubUi::default();
        vm.ui = Some(Box::new(ui.clone()));
        vm.run_static("LWidgetTest;", "main", "([Ljava/lang/String;)V", &[0])
            .expect("the widget fixture runs");
        let text = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        let nodes = ui.0.borrow();
        // Two EditTexts, each its own node of kind 2, each holding the text it was given: the handle
        // the constructor returned is the one setText and getText went through.
        assert_eq!(
            nodes.kinds,
            vec![2, 2],
            "each EditText asked for a TextView node"
        );
        assert_eq!(nodes.texts, vec!["hello".to_string(), "second".to_string()]);
        text
    });

    let expected = "\
menu-size=3
menu-sub-item=About
menu-missing=null
menu-disabled=false
menu-after-remove=2,null
menu-dispatch=UnsupportedOperationException
edittext-handle-set=true
edittext-hint=name
edittext-inputtype=1
edittext-text=hello
edittext-id=-1
edittext-parent=null
edittext-width=0
edittext-independent=second,hello
edittext-selection=UnsupportedOperationException
";
    assert_eq!(out, expected);
}
