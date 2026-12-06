//! The colour a text view takes from its theme, and where that colour came from.
//!
//! Written from the docs, not against an oracle: the value at the end of the chain is the one AOSP's
//! resource files give the dark Material theme's small text, 70% white. What these tests prove is the
//! mechanism - an `?attr` on the view, a style the theme names, an `?attr` inside that style, and a
//! colour at the end of it, with every hop reported. What they do not prove is that a device draws
//! that colour; the Windows run's colour census is the measurement, and it is the only one.
//!
//! The table here is the aapt2-built fixture's, which holds no styles, so every hop is the
//! framework's: exactly the case a device answers and this repository has to write down.

use anyandroid_apk::arsc::{DeviceConfig, ResTable, Value};
use anyandroid_apk::layout::{Attr, Layout, Node};
use anyandroid_ui::inflate::{inflate, Context};
use anyandroid_ui::ViewKind;
use std::io::Read;
use std::path::PathBuf;

const ATTR_TEXT_APPEARANCE: u32 = 0x01010034;
const ATTR_TEXT_COLOR: u32 = 0x01010098;
/// android:textAppearanceSmall
const ATTR_TEXT_APPEARANCE_SMALL: u32 = 0x01010042;
/// android:style/Theme.Material
const THEME_MATERIAL: u32 = 0x01030224;
/// 70% white: what Theme.Material gives textColorTertiary, the item
/// TextAppearance.Material.Small sets as its textColor.
const DOCUMENTED: u32 = 0xB3FF_FFFF;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn table() -> ResTable {
    let hex = std::fs::read_to_string(root().join("crates/apk/tests/resfix.apk.hex")).unwrap();
    let hex: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes: Vec<u8> = (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
        .collect();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut arsc = Vec::new();
    z.by_name("resources.arsc")
        .unwrap()
        .read_to_end(&mut arsc)
        .unwrap();
    ResTable::parse(&arsc).unwrap()
}

fn attr(res_id: u32, name: &str, value: Value) -> Attr {
    Attr {
        ns: Some("http://schemas.android.com/apk/res/android".to_string()),
        name: name.to_string(),
        res_id: Some(res_id),
        raw: None,
        value,
    }
}

struct Inflated {
    view: anyandroid_ui::View,
    notes: Vec<String>,
    report: Vec<String>,
}

fn inflate_one(theme_id: u32, attrs: Vec<Attr>) -> Inflated {
    let t = table();
    let device = DeviceConfig::default();
    let ctx = Context {
        table: &t,
        device: &device,
        density: 1.0,
        theme_id,
        notes: std::cell::RefCell::new(Vec::new()),
        report: std::cell::RefCell::new(Vec::new()),
    };
    let layout = Layout {
        namespaces: Vec::new(),
        root: Node {
            tag: "TextView".to_string(),
            line: 12,
            attrs,
            children: Vec::new(),
        },
    };
    let view = inflate(&layout, &ctx).expect("a TextView inflates");
    let notes = ctx.notes.borrow().clone();
    let report = ctx.report.borrow().clone();
    Inflated {
        view,
        notes,
        report,
    }
}

fn color_of(v: &anyandroid_ui::View) -> u32 {
    match &v.kind {
        ViewKind::TextView { color, .. } => *color,
        other => panic!("expected a text view, got {other:?}"),
    }
}

#[test]
fn the_appearance_names_a_style_the_theme_answers_with_the_documented_colour() {
    let out = inflate_one(
        THEME_MATERIAL,
        vec![attr(
            ATTR_TEXT_APPEARANCE,
            "textAppearance",
            Value::Attribute(ATTR_TEXT_APPEARANCE_SMALL),
        )],
    );
    assert_eq!(color_of(&out.view), DOCUMENTED);
    assert_eq!(out.notes.len(), 1, "{:?}", out.notes);
    let note = &out.notes[0];
    // The note has to name the hops and say the value is documented: a framework value that looks
    // like a measurement is the mistake this line exists to prevent.
    assert!(note.contains("themes_material.xml"), "{note}");
    assert!(note.contains("styles_material.xml"), "{note}");
    assert!(note.contains("colors_material.xml"), "{note}");
    assert!(note.contains("documented, not measured"), "{note}");
    // Taking the colour is not applying the style: the item it also sets has to be named as left.
    assert!(
        note.contains("style items not applied: textSize 14sp"),
        "{note}"
    );
    // textAppearance is applied now, so it is not in the "did not apply" list any more.
    assert!(
        !out.report.iter().any(|l| l.contains("textAppearance")),
        "{:?}",
        out.report
    );
}

#[test]
fn a_view_with_no_theme_still_gets_the_documented_chain() {
    // No theme id at all: the chain is empty, and the answer comes from the documented table keyed by
    // the attribute. This is what makes the table, not the chain, the thing being tested.
    let out = inflate_one(
        0,
        vec![attr(
            ATTR_TEXT_APPEARANCE,
            "textAppearance",
            Value::Attribute(ATTR_TEXT_APPEARANCE_SMALL),
        )],
    );
    assert_eq!(color_of(&out.view), DOCUMENTED);
    assert!(out.notes[0].contains("documented, not measured"));
}

#[test]
fn an_explicit_text_color_wins_over_the_appearance() {
    let out = inflate_one(
        THEME_MATERIAL,
        vec![
            attr(
                ATTR_TEXT_APPEARANCE,
                "textAppearance",
                Value::Attribute(ATTR_TEXT_APPEARANCE_SMALL),
            ),
            attr(ATTR_TEXT_COLOR, "textColor", Value::Color(0xFF00_FF00)),
        ],
    );
    assert_eq!(color_of(&out.view), 0xFF00_FF00);
    // Nothing was resolved through the theme, so nothing claims to have been.
    assert!(out.notes.is_empty(), "{:?}", out.notes);
}

#[test]
fn a_text_view_with_neither_keeps_the_literal_black() {
    let out = inflate_one(THEME_MATERIAL, Vec::new());
    assert_eq!(color_of(&out.view), 0xFF00_0000);
    assert!(out.notes.is_empty(), "{:?}", out.notes);
}

#[test]
fn an_appearance_the_table_does_not_document_reports_that_it_resolved_nothing() {
    // textAppearanceMedium (0x01010041) is a real framework attribute this repository has not
    // written down. The colour must stay the literal and the note must say so rather than pass
    // silently.
    let out = inflate_one(
        THEME_MATERIAL,
        vec![attr(
            ATTR_TEXT_APPEARANCE,
            "textAppearance",
            Value::Attribute(0x0101_0041),
        )],
    );
    assert_eq!(color_of(&out.view), 0xFF00_0000);
    assert_eq!(out.notes.len(), 1, "{:?}", out.notes);
    assert!(
        out.notes[0].contains("resolved to no colour"),
        "{}",
        out.notes[0]
    );
}
