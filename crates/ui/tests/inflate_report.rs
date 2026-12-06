//! EditText in the inflation path, and the inflater's report actually reaching the caller.
//!
//! Two things are pinned here, both of which were wrong at once and neither of which any test saw:
//!
//! 1. A layout that names `EditText` inflates, to an `EditText` node and not a `TextView` one. The
//!    tag arm and the `ViewKind` variant exist for the same reason: an inflated node has to come back
//!    wrapped in `android.widget.EditText`, because the app casts what `findViewById` returns.
//! 2. An attribute the inflater does not apply lands in `Context::report`. `Bridge::inflate_layout`
//!    used to inflate with a second, throwaway `Context` and then print the first one's report, which
//!    was always empty: a diagnostic that could not run. The report has to be populated at this level
//!    for the app path to have anything to print.
//!
//! The layout here is built in Rust rather than compiled by aapt2, on purpose: the point is the
//! inflater's own behaviour with a tag and an attribute it was never given a fixture for. The
//! editor's real layouts are covered by `editor_tags.rs` (every tag has a class) and by
//! `scripts/editor-first-screen.sh` (the real activity, the real APK).

use anyandroid_apk::arsc::Value;
use anyandroid_apk::arsc::{DeviceConfig, ResTable};
use anyandroid_apk::layout::{Attr, Layout, Node};
use anyandroid_ui::inflate::{inflate, Context};
use anyandroid_ui::ViewKind;
use std::io::Read;
use std::path::PathBuf;

const ATTR_TYPEFACE: u32 = 0x01010096;
const ATTR_INPUT_TYPE: u32 = 0x01010220;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The resource table of the aapt2-built fixture APK. The inflater needs a table to resolve through;
/// these layouts carry literal values, so nothing in the test depends on what the table holds.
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

fn node(tag: &str, attrs: Vec<Attr>, children: Vec<Node>) -> Node {
    Node {
        tag: tag.to_string(),
        line: 1,
        attrs,
        children,
    }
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

/// ScrollView > HorizontalScrollView > EditText, the shape of the editor's first screen, with the two
/// attributes on the EditText that the inflater records and does not apply.
fn first_screen_layout() -> Layout {
    Layout {
        namespaces: Vec::new(),
        root: node(
            "ScrollView",
            Vec::new(),
            vec![node(
                "HorizontalScrollView",
                Vec::new(),
                vec![node(
                    "EditText",
                    vec![
                        attr(ATTR_TYPEFACE, "typeface", Value::Int(3)),
                        attr(ATTR_INPUT_TYPE, "inputType", Value::Int(0x00020001)),
                    ],
                    Vec::new(),
                )],
            )],
        ),
    }
}

fn inflate_with_report(layout: &Layout) -> (anyandroid_ui::View, Vec<String>) {
    let t = table();
    let device = DeviceConfig::default();
    let ctx = Context {
        table: &t,
        device: &device,
        density: 1.0,
        theme_id: 0,
        notes: std::cell::RefCell::new(Vec::new()),
        report: std::cell::RefCell::new(Vec::new()),
    };
    let view = inflate(layout, &ctx).expect("the first screen's tags all have a class");
    let report = ctx.report.borrow().clone();
    (view, report)
}

#[test]
fn edittext_inflates_to_an_edittext_node() {
    let (view, _) = inflate_with_report(&first_screen_layout());
    assert!(
        matches!(view.kind, ViewKind::ScrollView { .. }),
        "the root is a ScrollView, got {:?}",
        view.kind
    );
    let h = &view.children[0];
    assert!(
        matches!(h.kind, ViewKind::HorizontalScrollView { .. }),
        "its child is a HorizontalScrollView, got {:?}",
        h.kind
    );
    let e = &h.children[0];
    assert!(
        matches!(e.kind, ViewKind::EditText { .. }),
        "the EditText is an EditText node, not {:?}: a TextView here would come back from \
         findViewById as a TextView and the app's cast would fail one wall later",
        e.kind
    );
    assert_eq!(e.kind.kind_num(), 7, "EditText's own kind number");
}

#[test]
fn an_attribute_the_inflater_cannot_apply_is_recorded() {
    let (_, report) = inflate_with_report(&first_screen_layout());
    assert!(
        !report.is_empty(),
        "the report is empty: an unapplied attribute went somewhere and said nothing"
    );
    let line = report.join("\n");
    assert!(
        line.contains("EditText"),
        "the report has to name the tag it is about: {line}"
    );
    assert!(
        line.contains("inputType"),
        "the report has to name the attribute it did not apply: {line}"
    );
}

#[test]
fn a_tag_with_no_class_still_throws_the_named_error() {
    let t = table();
    let device = DeviceConfig::default();
    let ctx = Context {
        table: &t,
        device: &device,
        density: 1.0,
        theme_id: 0,
        notes: std::cell::RefCell::new(Vec::new()),
        report: std::cell::RefCell::new(Vec::new()),
    };
    let layout = Layout {
        namespaces: Vec::new(),
        root: node("NoSuchView", Vec::new(), Vec::new()),
    };
    let err = inflate(&layout, &ctx).expect_err("a tag with no class must not inflate");
    assert_eq!(
        err.to_string(),
        "view class not implemented in AnyAndroid: NoSuchView",
        "the sentence the CI log shows has to stay this sentence"
    );
}
