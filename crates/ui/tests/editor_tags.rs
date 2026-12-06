//! Every XML tag the target app's own layouts use has a class in the inflater.
//!
//! The list is extracted from the pinned APK by `scripts/editor-layout-tags.sh`, not written by hand:
//! a fixture layout only proves the tags somebody remembered to put in it, which is exactly how
//! EditText stayed missing while every local test passed (docs/DECISIONS.md).

use anyandroid_ui::ViewKind;

const TAGS: &str = include_str!("fixtures/editor-layout-tags.txt");

#[test]
fn every_tag_the_editors_layouts_use_has_a_class() {
    let mut tags = 0;
    let mut missing = Vec::new();
    for line in TAGS.lines() {
        let tag = line.trim();
        if tag.is_empty() || tag.starts_with('#') {
            continue;
        }
        tags += 1;
        if ViewKind::from_tag(tag, 1.0).is_none() {
            missing.push(tag);
        }
    }
    assert!(tags >= 7, "the tag list is truncated: {tags} tags");
    assert!(
        missing.is_empty(),
        "the editor's layouts use tags with no class in the inflater: {missing:?}. \
         Add a row to crates/ui/src/view_kinds.rs and run scripts/gen-view-kinds.py."
    );
}

#[test]
fn the_list_says_which_apk_it_came_from() {
    let sha = "343d17e11d0914e1a7708df2781580a0413e52501c0a41d91f7ef725d9615fe9";
    assert!(
        TAGS.lines()
            .any(|l| l.starts_with("# Source:") && l.contains(sha)),
        "the tag list has to name the pinned APK and its sha256, so it cannot be hand-written"
    );
    assert!(
        TAGS.contains("scripts/editor-layout-tags.sh"),
        "the tag list has to name the script that extracts it"
    );
}
