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
    /// (parent, child) in insertion order: enough to answer getChildCount and getChildAt.
    children: Vec<(i32, i32)>,
    /// The last handle the host focused, or 0: the caret's own seam (docs/DECISIONS.md entry 72).
    focused: i32,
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
    /// The first node of a kind, in handle order, which is what the host asks for when it has to find
    /// the editor to type into. This stub records a kind per node, so the search is over that record.
    fn first_of_kind(&self, kind: i32) -> i32 {
        match self.0.borrow().kinds.iter().position(|k| *k == kind) {
            Some(i) => i as i32,
            None => -1,
        }
    }
    fn bar(&self) -> i32 {
        -1
    }
    fn bar_set_subtitle(&mut self, _subtitle: &str) {}
    fn bar_set_home_as_up(&mut self, _enabled: bool) {}
    fn bar_set_show_custom(&mut self, _enabled: bool) {}
    fn bar_set_custom_view(&mut self, id: u32) -> Result<i32, String> {
        Err(format!(
            "this fixture has no layouts (asked for 0x{id:08x})"
        ))
    }
    fn bar_custom_view(&self) -> i32 {
        -1
    }
    fn view_id(&self, _h: i32) -> i32 {
        0
    }
    fn parent(&self, _h: i32) -> i32 {
        -1
    }
    fn child_count(&self, h: i32) -> i32 {
        self.0
            .borrow()
            .children
            .iter()
            .filter(|(p, _)| *p == h)
            .count() as i32
    }
    fn child_at(&self, h: i32, i: i32) -> i32 {
        self.0
            .borrow()
            .children
            .iter()
            .filter(|(p, _)| *p == h)
            .map(|(_, c)| *c)
            .nth(i as usize)
            .unwrap_or(-1)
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
    fn set_focused(&mut self, h: i32) {
        self.0.borrow_mut().focused = h;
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
    fn add_child(&mut self, parent: i32, child: i32, index: i32) -> Result<i32, String> {
        if parent == child {
            return Err("a view cannot be added to itself".into());
        }
        let mut n = self.0.borrow_mut();
        let kids: Vec<usize> = n
            .children
            .iter()
            .enumerate()
            .filter(|(_, (p, _))| *p == parent)
            .map(|(i, _)| i)
            .collect();
        let pos = if index < 0 {
            kids.len()
        } else {
            (index as usize).min(kids.len())
        };
        let at = if pos < kids.len() {
            kids[pos]
        } else {
            kids.last().map(|i| i + 1).unwrap_or(n.children.len())
        };
        n.children.insert(at, (parent, child));
        Ok(pos as i32)
    }
    fn remove_child(&mut self, parent: i32, child: i32) -> bool {
        let mut n = self.0.borrow_mut();
        let before = n.children.len();
        n.children.retain(|(p, c)| !(*p == parent && *c == child));
        n.children.len() != before
    }
    fn remove_child_at(&mut self, parent: i32, index: i32) -> bool {
        let mut n = self.0.borrow_mut();
        let kids: Vec<usize> = n
            .children
            .iter()
            .enumerate()
            .filter(|(_, (p, _))| *p == parent)
            .map(|(i, _)| i)
            .collect();
        if index < 0 || index as usize >= kids.len() {
            return false;
        }
        n.children.remove(kids[index as usize]);
        true
    }
    fn remove_all_children(&mut self, parent: i32) {
        let mut n = self.0.borrow_mut();
        n.children.retain(|(p, _)| *p != parent);
    }
    fn layout_generation(&self) -> u64 {
        0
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
        // Two EditTexts, each its own node of kind 7 (WidgetKinds.KIND_EDIT_TEXT: EditText has its
        // own kind now, not TextView's 2, because the host has to wrap an inflated node in
        // android.widget.EditText), each holding the text it was given: the handle the constructor
        // returned is the one setText and getText went through.
        assert_eq!(
            nodes.kinds,
            vec![7, 7, 1, 4, 5, 7, 7, 7],
            "two EditTexts (kind 7), a LinearLayout (1), a ScrollView (4) and a HorizontalScrollView (5)"
        );
        // Everything was removed from the LinearLayout; the two scrollers then took one freed child
        // each, and nothing else is left.
        assert_eq!(
            nodes.children.len(),
            2,
            "each scroller holds one of the freed views"
        );
        assert_eq!(
            nodes.texts,
            vec![
                "done".to_string(),
                "second".to_string(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                "hi!".to_string()
            ],
            "each EditText kept its own text; the containers hold none. The first one ends as \"done\" \
             because the fixture rewrites it through the Editable it got from getText(), which writes \
             to this node and nowhere else"
        );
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
group-count=2
group-first=true
group-index=1
group-after-remove=1,-1
group-after-clear=0
group-child-width=0
group-cycle=IllegalArgumentException
scroll-count=1
scroll-y=0
scroll-second=IllegalStateException
scroll-to=UnsupportedOperationException
hscroll-count=1
hscroll-x=0
hscroll-by=UnsupportedOperationException
edittext-selection=UnsupportedOperationException
edittext-rawinputtype=20001
edittext-selectable=true
edittext-typeface=true,0
typeface-create=true,false,true,0
editable-same=true
editable-length=5,first=h
editable-replace=hi
editable-insert=hi!
editable-append=hi! there
editable-delete= there
editable-clear=0
editable-text=done
editable-range=IndexOutOfBoundsException
scale-factor=1.0
scale-simple=false,true
scale-touch=UnsupportedOperationException
span-color=ff112233
layout=UnsupportedOperationException
observer-same=true
observer-called=true
dispatch-1=2 ran=a
observer-called=true
dispatch-2=1 ran=a
watch-append=B(ab,2,0,1)O(abc,2,0,1)A(abc)
watch-settext=B(abc,0,3,3)O(xyz,0,3,3)A(xyz)
watch-clear=B(xyz,0,3,0)O(,0,3,0)A()
watch-settext-empty=B(,0,0,0)O(,0,0,0)A(),0
watch-null=NullPointerException
watch-other-node=0
post-returned=true,true
post-deferred=0
post-ran=1,delayed-ran=0,pending=true
remove-returned=true,true
remove-ran=0,1
focus-stored=true
longclick-stored=true
watch-reentrant=BOABOA,hi!
sdk-int=34
";
    assert_eq!(out, expected);
}
