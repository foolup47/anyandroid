//! A view built in code rather than inflated: `new TextView(context)` asks the host for a node, and
//! the handle it gets back is the one every later call goes through. Written from the seam's own
//! contract (there is no device oracle for view construction); the layout id comes from aapt2's dump
//! of the fixture in crates/apk/tests/resfix.resources.expected.

use anyandroid_apk::arsc::{DeviceConfig, ResTable};
use anyandroid_ui::bridge::{Bridge, Shared, UiState, CREATED_BASE};
use anyandroid_ui::skia::SkiaRenderer;
use anyandroid_vm::ui::UiBridge;
use std::cell::RefCell;
use std::io::Read;
use std::path::PathBuf;
use std::rc::Rc;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn unhex(s: &str) -> Vec<u8> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

fn entry(name: &str) -> Option<Vec<u8>> {
    let apk =
        unhex(&std::fs::read_to_string(root().join("crates/apk/tests/resfix.apk.hex")).unwrap());
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(apk)).unwrap();
    let mut v = Vec::new();
    z.by_name(name).ok()?.read_to_end(&mut v).ok()?;
    Some(v)
}

fn state(w: i32, h: i32) -> Shared {
    let table = ResTable::parse(&entry("resources.arsc").unwrap()).unwrap();
    let fonts = root().join("assets/fonts");
    let make = Box::new(move |w: i32, h: i32| -> Box<dyn anyandroid_ui::Renderer> {
        Box::new(SkiaRenderer::new(w, h, &fonts).expect("fonts: run scripts/fetch-fonts.sh"))
    });
    Rc::new(RefCell::new(UiState::new(
        table,
        DeviceConfig::default(),
        1.0,
        Box::new(entry),
        make,
        w,
        h,
    )))
}

const LAYOUT_MAIN: u32 = 0x7f06_0000;

#[test]
fn a_view_built_in_code_is_a_node_with_its_kind() {
    let mut b = Bridge(state(360, 640));
    let text = b.create(2).expect("a TextView node");
    assert_eq!(
        b.kind(text),
        2,
        "the node carries the kind the class asked for"
    );
    assert_eq!(b.parent(text), -1, "nothing has added it to a parent");
    assert_eq!(b.bounds(text), [0; 4], "nothing has measured it");
    assert!(b.enabled(text), "a new view starts enabled");

    b.set_text(text, "hello");
    assert_eq!(
        b.text(text).as_deref(),
        Some("hello"),
        "the text lives in the node"
    );

    let button = b.create(3).expect("a Button node");
    assert_ne!(text, button, "each view gets its own node");
    assert_eq!(b.kind(button), 3);
    assert_eq!(
        b.text(button).as_deref(),
        Some(""),
        "a new Button has no text"
    );

    let err = b.create(9).expect_err("an unknown kind is refused");
    assert!(err.contains('9'), "{err}");
}

#[test]
fn a_created_view_keeps_its_handle_when_a_layout_is_inflated() {
    let mut b = Bridge(state(360, 640));
    let field = b.create(2).expect("a TextView node");
    b.set_text(field, "typed");
    assert!(
        field >= CREATED_BASE,
        "created handles live above the tree's"
    );

    let root_handle = b.inflate(LAYOUT_MAIN).expect("the fixture layout inflates");
    assert_eq!(root_handle, 0);

    // The app still holds the same handle, and it still names its own node.
    assert_eq!(b.kind(field), 2);
    assert_eq!(b.text(field).as_deref(), Some("typed"));
    assert_eq!(b.parent(field), -1, "inflating did not adopt it");
}
