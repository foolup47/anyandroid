//! `layout_gravity` on the action bar's custom view (docs/DECISIONS.md entry 50).
//!
//! The editor's custom view is a wrap_content TextView with paddingLeft and paddingRight 16dp and
//! layout_gravity 0x5 (right). The fixture `respad` carries three views of that shape, built by
//! aapt2: `bar_right` (the editor's own attributes), `bar_center` and `bar_left`. The layout ids are
//! read from aapt2's dump of the resource table, and the gravity value from aapt2's dump of the
//! compiled layout, not typed here. What there is no oracle for is where Android puts the view: the
//! expected positions are worked out from the documented meaning of RIGHT and CENTER_HORIZONTAL
//! inside a 360px-wide bar at density 1.

use anyandroid_apk::arsc::{DeviceConfig, ResTable};
use anyandroid_ui::bridge::{Bridge, Shared, UiState};
use anyandroid_ui::skia::SkiaRenderer;
use anyandroid_vm::ui::UiBridge;
use std::cell::RefCell;
use std::io::Read;
use std::path::PathBuf;
use std::rc::Rc;

fn root_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn apk() -> Vec<u8> {
    let hex = std::fs::read_to_string(root_dir().join("crates/apk/tests/respad.apk.hex")).unwrap();
    let hex: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
    (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

fn entry(name: &str) -> Option<Vec<u8>> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(apk())).unwrap();
    let mut v = Vec::new();
    z.by_name(name).ok()?.read_to_end(&mut v).ok()?;
    Some(v)
}

/// The id aapt2 gave `layout/<name>`, from its own dump of the resource table.
fn layout_id(name: &str) -> u32 {
    let dump =
        std::fs::read_to_string(root_dir().join("crates/apk/tests/respad.resources.expected"))
            .unwrap();
    let suffix = format!(" layout/{name}");
    let line = dump
        .lines()
        .find(|l| l.trim().starts_with("resource 0x") && l.ends_with(&suffix))
        .unwrap_or_else(|| panic!("aapt2's dump has no layout/{name}"));
    let hex = line.split_whitespace().nth(1).unwrap();
    u32::from_str_radix(hex.trim_start_matches("0x"), 16).unwrap()
}

fn state() -> Shared {
    let table = ResTable::parse(&entry("resources.arsc").unwrap()).unwrap();
    let fonts = root_dir().join("assets/fonts");
    let make = Box::new(move |w: i32, h: i32| -> Box<dyn anyandroid_ui::Renderer> {
        Box::new(SkiaRenderer::new(w, h, &fonts).expect("fonts: run scripts/fetch-fonts.sh"))
    });
    Rc::new(RefCell::new(UiState::new(
        table,
        DeviceConfig::default(),
        1.0,
        Box::new(entry),
        make,
        360,
        640,
    )))
}

/// (left, right, width) of the bar's custom view, and the bar's own width.
fn placed(name: &str) -> (f32, f32, f32, f32) {
    let s = state();
    let mut b = Bridge(s.clone());
    b.inflate(layout_id("pad")).unwrap();
    b.bar_set_custom_view(layout_id(name)).unwrap();
    let s = s.borrow();
    let bar = &s.root.as_ref().unwrap().children[0];
    let c = &bar.children[0];
    (
        c.bounds.left,
        c.bounds.right,
        c.bounds.width(),
        bar.bounds.width(),
    )
}

#[test]
fn the_oracle_says_the_editors_value_is_right() {
    let dump =
        std::fs::read_to_string(root_dir().join("crates/apk/tests/respad.bar_right.expected"))
            .unwrap();
    assert!(
        dump.contains("layout_gravity(0x010100b3)=0x00000005"),
        "aapt2 compiled layout_gravity right to 0x5, the value the pinned editor's layout has"
    );
}

#[test]
fn right_gravity_puts_the_view_at_the_bars_right_edge() {
    let (left, right, width, bar_w) = placed("bar_right");
    assert_eq!(bar_w, 360.0);
    // No text, so the box is the two 16dp paddings: 32px at density 1.
    assert_eq!(width, 32.0, "wrap_content, not the whole bar");
    assert_eq!((left, right), (328.0, 360.0), "flush with the right edge");
}

#[test]
fn center_gravity_centers_it_and_no_gravity_leaves_it_at_the_left() {
    let (left, right, width, _) = placed("bar_center");
    assert_eq!(width, 32.0);
    assert_eq!((left, right), (164.0, 196.0), "(360 - 32) / 2 = 164");
    let (left, right, width, _) = placed("bar_left");
    assert_eq!(width, 32.0);
    assert_eq!(
        (left, right),
        (0.0, 32.0),
        "no layout_gravity: where it was"
    );
}
