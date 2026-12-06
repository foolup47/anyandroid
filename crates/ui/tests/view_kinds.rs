//! The one view-class table (`crates/ui/src/view_kinds.rs`) checked against the Rust enum and against
//! itself: every kind has a tag, every tag has a kind, every `ViewKind` has both.
//!
//! This is the test that would have caught EditText. It sat in the code-constructed path and out of
//! the inflation path for two bundles, and nothing failed, because the table was five hand-kept lists
//! and no test compared them. Every failure here names the entry that is on one side only.

use anyandroid_ui::view_kinds::{by_kind, by_tag, VIEW_CLASSES};
use anyandroid_ui::ViewKind;

/// Every `ViewKind` variant, with the tag a compiled layout uses for it. Hand-kept on purpose: this
/// list is what the table is compared against, so a variant added without a row fails here by name.
fn all_kinds() -> Vec<(ViewKind, &'static str)> {
    let text = |s: &str| String::from(s);
    vec![
        (ViewKind::Plain, "View"),
        (ViewKind::LinearLayout { vertical: true }, "LinearLayout"),
        (
            ViewKind::TextView {
                text: text("t"),
                size_px: 14.0,
                color: 0,
            },
            "TextView",
        ),
        (
            ViewKind::Button {
                text: text("b"),
                size_px: 14.0,
                color: 0,
            },
            "Button",
        ),
        (ViewKind::ScrollView { scroll_y: 0 }, "ScrollView"),
        (
            ViewKind::HorizontalScrollView { scroll_x: 0 },
            "HorizontalScrollView",
        ),
        (
            ViewKind::SeekBar {
                progress: 0,
                max: 100,
            },
            "SeekBar",
        ),
        (
            ViewKind::EditText {
                text: text("e"),
                size_px: 14.0,
                color: 0,
            },
            "EditText",
        ),
    ]
}

#[test]
fn the_table_has_one_row_per_kind_with_no_gaps() {
    let kinds: Vec<i32> = VIEW_CLASSES.iter().map(|c| c.kind).collect();
    let want: Vec<i32> = (0..VIEW_CLASSES.len() as i32).collect();
    assert_eq!(
        kinds, want,
        "the kind numbers must be 0..n in order, one row each"
    );
    for c in VIEW_CLASSES {
        assert!(!c.tag.is_empty(), "row {} has no tag", c.kind);
        assert!(!c.java.is_empty(), "row {} has no Java class", c.kind);
        assert_eq!(
            c.java.rsplit('.').next().unwrap_or(""),
            c.tag,
            "row {}: the tag has to be the Java class's simple name",
            c.kind
        );
    }
}

#[test]
fn every_view_kind_has_a_tag_and_a_row() {
    let mut wrong = Vec::new();
    for (kind, tag) in all_kinds() {
        let n = kind.kind_num();
        match by_kind(n) {
            Some(row) if row.tag == tag => {}
            Some(row) => wrong.push(format!(
                "kind {n}: the enum says {tag}, the table says {}",
                row.tag
            )),
            None => wrong.push(format!("kind {n} ({tag}): no row in VIEW_CLASSES")),
        }
    }
    assert!(
        wrong.is_empty(),
        "the enum and the table disagree: {wrong:?}"
    );
}

#[test]
fn every_tag_builds_a_kind_with_the_same_number() {
    let mut wrong = Vec::new();
    for (kind, tag) in all_kinds() {
        match ViewKind::from_tag(tag, 1.0) {
            Some(built) if built.kind_num() == kind.kind_num() => {}
            Some(built) => wrong.push(format!(
                "tag {tag}: built kind {}, expected {}",
                built.kind_num(),
                kind.kind_num()
            )),
            None => wrong.push(format!("tag {tag}: from_tag returned None")),
        }
    }
    assert!(
        wrong.is_empty(),
        "a tag does not build its own class: {wrong:?}"
    );
}

#[test]
fn every_row_builds_a_kind_that_reports_its_own_number() {
    let mut wrong = Vec::new();
    for row in VIEW_CLASSES {
        match ViewKind::from_tag(row.tag, 1.0) {
            Some(k) if k.kind_num() == row.kind => {}
            Some(k) => wrong.push(format!(
                "{}: from_tag gave kind {}, the row says {}",
                row.tag,
                k.kind_num(),
                row.kind
            )),
            None => wrong.push(format!("{}: from_tag returned None", row.tag)),
        }
        if by_tag(row.tag).map(|c| c.kind) != Some(row.kind) {
            wrong.push(format!("{}: by_tag disagrees with the row", row.tag));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// Kinds that exist only in the host's tree: no layout names them, so they have no row. They report
/// a container kind (LinearLayout), because the only way one of their handles reaches the shim is
/// through `getParent`, which casts to ViewGroup.
fn host_only_kinds() -> Vec<ViewKind> {
    vec![ViewKind::WindowRoot, ViewKind::ActionBar { color: 0 }]
}

#[test]
fn host_only_kinds_report_a_container_kind_and_have_no_row() {
    for kind in host_only_kinds() {
        assert_eq!(
            kind.kind_num(),
            1,
            "{kind:?} is host-only and a container: a plain kind would make getParent throw"
        );
    }
    assert!(
        VIEW_CLASSES
            .iter()
            .all(|c| c.tag != "WindowRoot" && c.tag != "ActionBar"),
        "a host-only kind must not appear in the table of classes app bytecode can see"
    );
}

#[test]
fn the_enum_covers_the_whole_table() {
    assert_eq!(
        all_kinds().len(),
        VIEW_CLASSES.len(),
        "every row needs a variant in this test's list, and every variant a row"
    );
}

#[test]
fn a_tag_with_no_class_is_none_and_not_a_guess() {
    assert!(ViewKind::from_tag("NoSuchView", 1.0).is_none());
    assert!(ViewKind::for_kind(99, 1.0).is_none());
}
