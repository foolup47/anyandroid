//! Vertical `layout_gravity` on the action bar's custom view (docs/DECISIONS.md entry 52).
//!
//! The rule is the one `ActionBarView.onLayout` applies (read from AOSP frameworks/base, logged in
//! NOTICE): the vertical bits of the view's gravity decide, and a gravity of `NO_GRAVITY` is treated
//! as `CENTER_VERTICAL`. A gravity that carries only horizontal bits, such as the editor's own 0x5
//! (right), matches no arm and gets 0: the framework leaves such a view at the top of the bar.
//!
//! The fixture `respad` carries the layouts. The gravity values come from aapt2's dump of the
//! compiled layouts, not from this file, and the bar's height (56dp at density 1) from the bridge.
//! The two-line case uses the editor's own text (`"0\n0"`, what `Editor.wordCountText` formats for
//! an empty document) because a height is what makes vertical placement visible at all. There is no
//! Android oracle for where Android puts the view: the expected positions come from the rule above.

use anyandroid_apk::arsc::{DeviceConfig, ResTable};
use anyandroid_ui::bridge::{Bridge, Shared, UiState};
use anyandroid_ui::skia::SkiaRenderer;
use anyandroid_ui::Renderer;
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

/// (top, bottom) of the bar's custom view, and the bar's own height.
fn placed(name: &str) -> (f32, f32, f32) {
    let s = state();
    let mut b = Bridge(s.clone());
    b.inflate(layout_id("pad")).unwrap();
    b.bar_set_custom_view(layout_id(name)).unwrap();
    let s = s.borrow();
    let bar = &s.root.as_ref().unwrap().children[0];
    let c = &bar.children[0];
    (c.bounds.top, c.bounds.bottom, bar.bounds.height())
}

/// The height one run of text takes at the TextView default size, measured through the same
/// renderer the tree measures with.
fn text_height(text: &str) -> f32 {
    let fonts = root_dir().join("assets/fonts");
    let mut r = SkiaRenderer::new(360, 56, &fonts).expect("fonts: run scripts/fetch-fonts.sh");
    r.measure_text(text, 14.0, None).height.ceil()
}

#[test]
fn the_oracle_says_center_vertical_is_0x10() {
    let dump =
        std::fs::read_to_string(root_dir().join("crates/apk/tests/respad.bar_vcenter.expected"))
            .unwrap();
    assert!(
        dump.contains("layout_gravity(0x010100b3)=0x00000010"),
        "aapt2 compiled center_vertical to 0x10, the vertical bit the rule below switches on"
    );
}

#[test]
fn the_editors_own_gravity_leaves_two_lines_at_the_top() {
    let (top, bottom, bar_h) = placed("bar_right_two_lines");
    let one = text_height("0");
    let two = text_height("0\n0");
    assert_eq!(one, 16.0, "one line of 14px text");
    assert_eq!(two, 32.0, "two lines, not one");
    assert_eq!(bar_h, 56.0, "the bar at density 1");
    assert_eq!(
        (top, bottom),
        (0.0, 32.0),
        "layout_gravity 0x5 has no vertical bits, so the framework's switch matches no arm and the \
         view sits at the top: 32px of two-line text in a 56px bar"
    );
}

#[test]
fn center_vertical_centers_the_view_in_the_bar() {
    let (top, bottom, bar_h) = placed("bar_vcenter");
    assert_eq!(bottom - top, 16.0, "one line of empty text");
    assert_eq!(
        (top, bottom),
        (20.0, 36.0),
        "centred in the {bar_h}px bar: (56 - 16) / 2 = 20"
    );
}

#[test]
fn bottom_gravity_reaches_the_bottom_and_no_gravity_centers() {
    let (top, bottom, bar_h) = placed("bar_bottom");
    assert_eq!((top, bottom), (40.0, 56.0), "bottom of the {bar_h}px bar");
    let (top, bottom, _) = placed("bar_nogravity");
    assert_eq!(
        (top, bottom),
        (20.0, 36.0),
        "NO_GRAVITY is treated as CENTER_VERTICAL, not as the top"
    );
}
