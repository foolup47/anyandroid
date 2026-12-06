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

    let scroller = b.create(4).expect("a ScrollView node");
    assert_eq!(b.kind(scroller), 4, "a ScrollView is its own kind");

    let bar = b.create(6).expect("a SeekBar node");
    assert_eq!(b.kind(bar), 6, "a SeekBar is its own kind");

    let sideways = b.create(5).expect("a HorizontalScrollView node");
    assert_eq!(b.kind(sideways), 5, "sideways scrolling is its own kind");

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

    let content_handle = b.inflate(LAYOUT_MAIN).expect("the fixture layout inflates");
    assert_eq!(
        content_handle, 2,
        "inflate answers the activity's content view: the window's root is 0, the action bar 1, the \
         content 2"
    );
    assert_eq!(
        b.parent(content_handle),
        0,
        "the content sits under the window's root, next to the bar"
    );

    // The app still holds the same handle, and it still names its own node.
    assert_eq!(b.kind(field), 2);
    assert_eq!(b.text(field).as_deref(), Some("typed"));
    assert_eq!(b.parent(field), -1, "inflating did not adopt it");
}

#[test]
fn a_container_takes_children_and_a_child_keeps_its_handle() {
    let mut b = Bridge(state(360, 640));
    let group = b.create(1).expect("a LinearLayout node");
    let first = b.create(2).expect("a TextView node");
    let second = b.create(2).expect("a TextView node");

    assert_eq!(b.add_child(group, first, -1).unwrap(), 0, "-1 appends");
    assert_eq!(
        b.add_child(group, second, 0).unwrap(),
        0,
        "index 0 goes first"
    );
    assert_eq!(b.child_count(group), 2);
    assert_eq!(b.child_at(group, 0), second, "the handle, not a position");
    assert_eq!(b.child_at(group, 1), first);
    assert_eq!(b.parent(first), group);
    assert_eq!(b.bounds(first), [0; 4], "adding a child lays nothing out");

    // Moving a view moves it: it is never in two places at once.
    let inner = b.create(1).expect("a second LinearLayout node");
    b.add_child(inner, first, -1).unwrap();
    assert_eq!(b.child_count(group), 1);
    assert_eq!(b.parent(first), inner);

    // A view cannot go inside itself, nor inside its own descendant.
    assert!(b.add_child(first, first, -1).is_err());
    assert!(b.add_child(first, inner, -1).is_err(), "inner holds first");
    assert!(
        b.add_child(group, 999, -1).is_err(),
        "an unknown handle is refused"
    );

    assert!(b.remove_child(inner, first));
    assert_eq!(b.parent(first), -1, "a removed view has no parent");
    assert_eq!(b.child_count(inner), 0);
    assert_eq!(b.kind(first), 2, "it is still a live node with its kind");

    b.remove_all_children(group);
    assert_eq!(b.child_count(group), 0);
    assert!(!b.remove_child_at(group, 0), "nothing left to remove");
}

#[test]
fn the_last_frame_can_be_kept_as_a_png() {
    let ui = state(240, 320);
    let mut b = Bridge(ui.clone());
    assert!(
        ui.borrow_mut().frame_png().is_none(),
        "no frame has been drawn, so there is nothing to keep"
    );
    b.inflate(LAYOUT_MAIN).expect("the fixture layout inflates");
    assert!(
        ui.borrow_mut().frame(240, 320).is_some(),
        "an inflated tree draws a frame"
    );
    let png = ui.borrow_mut().frame_png().expect("a frame was drawn");
    assert_eq!(
        &png[..8],
        &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a],
        "the bytes are a PNG"
    );
    assert!(
        png.len() > 200,
        "{} bytes is too small to be a picture",
        png.len()
    );
    assert!(
        ui.borrow_mut().frame(240, 320).is_none(),
        "an unchanged tree is not drawn again"
    );
    assert!(
        ui.borrow_mut().frame_png().is_some(),
        "the last frame is still available after the window stopped asking for new ones"
    );
}
