//! The one table of view classes: the tag a compiled layout names, the kind number the Java shim and
//! the host pass over the bridge, and the Java class the shim wraps a node in.
//!
//! This fact used to be written out five times by hand: the inflater's tag match, the bridge's
//! kind-to-`ViewKind` and `ViewKind`-to-kind matches, `ViewHost.wrap`'s switch and each widget's
//! `viewKind()`. The copies disagreed. `EditText` was in the code-constructed path and missing from
//! the inflation path, which is the only path the editor app takes, so a green suite hid a screen
//! that could not open at all.
//!
//! Adding a class is one row here. The Rust side reads this table; `scripts/gen-view-kinds.py`
//! writes the Java side (`android/widget/WidgetKinds.java`) from it; `crates/ui/tests/view_kinds.rs`
//! fails by name when a kind, a tag or a `ViewKind` variant is on one side only.

/// One row: a class AnyAndroid can hold, the tag a layout uses for it, and its Java name.
pub struct ViewClass {
    /// The kind number the Java shim passes over the bridge. 0 to 6 are the numbers the shim already
    /// used; EditText is 7 because they were taken.
    pub kind: i32,
    /// The XML tag, which in this set is also the Java class's simple name (the test checks that).
    pub tag: &'static str,
    /// The Java class the shim constructs for a node of this kind.
    pub java: &'static str,
}

pub const VIEW_CLASSES: &[ViewClass] = &[
    ViewClass {
        kind: 0,
        tag: "View",
        java: "android.view.View",
    },
    ViewClass {
        kind: 1,
        tag: "LinearLayout",
        java: "android.widget.LinearLayout",
    },
    ViewClass {
        kind: 2,
        tag: "TextView",
        java: "android.widget.TextView",
    },
    ViewClass {
        kind: 3,
        tag: "Button",
        java: "android.widget.Button",
    },
    ViewClass {
        kind: 4,
        tag: "ScrollView",
        java: "android.widget.ScrollView",
    },
    ViewClass {
        kind: 5,
        tag: "HorizontalScrollView",
        java: "android.widget.HorizontalScrollView",
    },
    ViewClass {
        kind: 6,
        tag: "SeekBar",
        java: "android.widget.SeekBar",
    },
    ViewClass {
        kind: 7,
        tag: "EditText",
        java: "android.widget.EditText",
    },
];

/// The row for a tag, or `None` when a layout uses a class AnyAndroid does not have.
pub fn by_tag(tag: &str) -> Option<&'static ViewClass> {
    VIEW_CLASSES.iter().find(|c| c.tag == tag)
}

/// The row for a kind number, or `None` when the shim sends a number the table does not have.
pub fn by_kind(kind: i32) -> Option<&'static ViewClass> {
    VIEW_CLASSES.iter().find(|c| c.kind == kind)
}
