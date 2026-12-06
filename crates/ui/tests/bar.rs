//! The action bar strip: the window's tree is the bar above the activity's content, the content
//! starts where the bar ends, a custom view is laid out inside the bar, and a handle the app holds
//! still names its view when the whole tree is rebuilt at another density.
//!
//! Geometry expectations are written from Android's documented rules (a Material action bar is 56dp
//! at the top of the window). There is NO Android oracle here: docs/DECISIONS.md entry 29 says which
//! numbers are measured from the APK and which are written from the documentation.

use anyandroid_apk::arsc::{DeviceConfig, ResTable};
use anyandroid_ui::bridge::{Bridge, Shared, UiState, ACTION_BAR_HEIGHT_DP, BAR_BASE};
use anyandroid_ui::skia::SkiaRenderer;
use anyandroid_ui::view::ViewKind;
use anyandroid_vm::ui::UiBridge;
use std::cell::RefCell;
use std::io::Read;
use std::path::PathBuf;
use std::rc::Rc;

/// `layout/main` of the aapt2-built fixture APK, and the id of its title TextView.
const LAYOUT_MAIN: u32 = 0x7f060000;
const ID_TITLE: u32 = 0x7f040001;

fn root_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn unhex(s: &str) -> Vec<u8> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

fn apk() -> Vec<u8> {
    unhex(&std::fs::read_to_string(root_dir().join("crates/apk/tests/resfix.apk.hex")).unwrap())
}

fn entry(name: &str) -> Option<Vec<u8>> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(apk())).unwrap();
    let mut v = Vec::new();
    z.by_name(name).ok()?.read_to_end(&mut v).ok()?;
    Some(v)
}

fn state(density: f32) -> Shared {
    let table = ResTable::parse(&entry("resources.arsc").unwrap()).unwrap();
    let fonts = root_dir().join("assets/fonts");
    let make = Box::new(move |w: i32, h: i32| -> Box<dyn anyandroid_ui::Renderer> {
        Box::new(SkiaRenderer::new(w, h, &fonts).expect("fonts: run scripts/fetch-fonts.sh"))
    });
    Rc::new(RefCell::new(UiState::new(
        table,
        DeviceConfig::default(),
        density,
        Box::new(entry),
        make,
        360,
        640,
    )))
}

#[test]
fn the_window_has_a_bar_before_any_content() {
    let s = state(1.0);
    let s = s.borrow();
    let root = s
        .root
        .as_ref()
        .expect("the window has a tree from the moment it exists");
    assert!(
        matches!(root.kind, ViewKind::WindowRoot),
        "the window's root is its own node, got {:?}",
        root.kind
    );
    assert_eq!(
        root.children.len(),
        1,
        "before setContentView the tree is the bar and nothing else"
    );
    let bar = &root.children[0];
    assert!(
        matches!(bar.kind, ViewKind::ActionBar { .. }),
        "child 0 is the bar, got {:?}",
        bar.kind
    );
    assert_eq!(
        bar.params.height,
        (ACTION_BAR_HEIGHT_DP * 1.0).round() as i32,
        "a 56dp bar at density 1"
    );
}

#[test]
fn the_content_starts_below_the_bar() {
    let s = state(1.0);
    let content_handle = Bridge(s.clone()).inflate(LAYOUT_MAIN).unwrap();
    let s = s.borrow();
    let root = s.root.as_ref().unwrap();
    let bar = &root.children[0];
    let content = &root.children[1];
    assert_eq!(
        content.handle, content_handle,
        "inflate returns the handle of the view the app inflated, not the window's root"
    );
    assert_eq!(bar.bounds.top, 0.0, "the bar is at the top of the window");
    assert_eq!(
        bar.bounds.bottom,
        (ACTION_BAR_HEIGHT_DP * 1.0).round(),
        "the bar is 56px tall at density 1"
    );
    assert_eq!(
        content.bounds.top, bar.bounds.bottom,
        "the content starts at the bar's bottom edge: a strip that covers the app would be worse \
         than no strip"
    );
    assert_eq!(
        content.bounds.bottom, 640.0,
        "and the content runs to the bottom of the window"
    );
}

#[test]
fn a_custom_view_is_laid_out_inside_the_bar() {
    let s = state(1.0);
    let mut b = Bridge(s.clone());
    b.inflate(LAYOUT_MAIN).unwrap();
    let handle = b
        .bar_set_custom_view(LAYOUT_MAIN)
        .expect("a layout from the APK inflates into the bar");
    assert!(
        handle >= BAR_BASE,
        "the custom view is numbered in the bar's own range so the content keeps its handles, got {handle}"
    );
    assert_eq!(
        b.bar_custom_view(),
        handle,
        "getCustomView answers the view that was set"
    );
    let s = s.borrow();
    let bar = &s.root.as_ref().unwrap().children[0];
    assert_eq!(bar.children.len(), 1, "the bar holds the custom view");
    let custom = &bar.children[0];
    assert_eq!(custom.handle, handle);
    assert_eq!(
        (custom.bounds.width(), custom.bounds.height()),
        (360.0, (ACTION_BAR_HEIGHT_DP * 1.0).round()),
        "the custom view is measured into the bar's content box"
    );
    assert_eq!(
        (custom.bounds.top, custom.bounds.bottom),
        (0.0, (ACTION_BAR_HEIGHT_DP * 1.0).round()),
        "and laid out inside the bar, not below it"
    );
}

#[test]
fn a_handle_the_app_holds_still_names_its_view_after_the_tree_is_rebuilt() {
    let s = state(1.0);
    let mut b = Bridge(s.clone());
    b.inflate(LAYOUT_MAIN).unwrap();
    let title = b.find_by_id(ID_TITLE);
    assert!(title > 0, "the layout's title has a handle");
    let text_before = b.text(title).expect("a TextView has text");
    // The tree is rebuilt at another density: bar, content and every handle is renumbered.
    s.borrow_mut().set_density(2.0);
    let after = b.find_by_id(ID_TITLE);
    assert_eq!(
        after, title,
        "a handle the app holds must name the same view after the tree is rebuilt"
    );
    assert_eq!(
        b.text(after).unwrap(),
        text_before,
        "and the text the app set is carried across the rebuild"
    );
    let s = s.borrow();
    let bar = &s.root.as_ref().unwrap().children[0];
    assert_eq!(
        bar.params.height,
        (ACTION_BAR_HEIGHT_DP * 2.0).round() as i32,
        "and the bar is rebuilt at the new density"
    );
}

#[test]
fn the_stored_bar_members_are_recorded_and_draw_nothing() {
    let s = state(1.0);
    let mut b = Bridge(s.clone());
    b.inflate(LAYOUT_MAIN).unwrap();
    b.bar_set_subtitle("subtitle");
    b.bar_set_home_as_up(true);
    b.bar_set_show_custom(true);
    let s = s.borrow();
    assert_eq!(s.bar_subtitle, "subtitle", "the subtitle is stored");
    assert!(
        s.bar_home_as_up && s.bar_show_custom,
        "the flags are stored"
    );
    let bar = &s.root.as_ref().unwrap().children[0];
    assert!(
        bar.children.is_empty(),
        "none of the three adds a node: the strip draws its background and a custom view only"
    );
}

/// Every node's kind and bounds, depth first: enough to say two trees are the same tree.
fn shape(v: &anyandroid_ui::View) -> Vec<(i32, [f32; 4])> {
    let mut out = vec![(
        v.kind.kind_num(),
        [v.bounds.left, v.bounds.top, v.bounds.right, v.bounds.bottom],
    )];
    for c in &v.children {
        out.extend(shape(c));
    }
    out
}

#[test]
fn inflating_by_path_builds_the_same_tree_as_inflating_by_id() {
    // The app names a layout by id; `render-layout --window` names it by path. Both go through the
    // same inflater and the same window shape, so the tree must be identical, not merely similar.
    let by_id = state(1.0);
    let id_handle = Bridge(by_id.clone()).inflate(LAYOUT_MAIN).unwrap();
    let by_path = state(1.0);
    let path_handle = by_path
        .borrow_mut()
        .inflate_path("res/layout/main.xml")
        .unwrap();
    assert_eq!(
        id_handle, path_handle,
        "the content handle is the same either way"
    );
    let a = by_id.borrow();
    let b = by_path.borrow();
    assert_eq!(
        shape(a.root.as_ref().unwrap()),
        shape(b.root.as_ref().unwrap()),
        "the two window trees are the same tree"
    );
}

#[test]
fn a_layout_inflated_by_path_is_rebuilt_at_a_new_density() {
    let s = state(1.0);
    s.borrow_mut().inflate_path("res/layout/main.xml").unwrap();
    {
        let s = s.borrow();
        let root = s.root.as_ref().unwrap();
        assert_eq!(root.children[0].params.height, 56, "the bar at density 1");
        assert_eq!(root.children[1].bounds.top, 56.0, "content under the bar");
        assert!(
            !root.children[1].children.is_empty(),
            "the content is the layout's tree"
        );
    }
    // The window moved to a 200% monitor: the path has to be enough to rebuild the content, because
    // there is no layout id in this mode.
    s.borrow_mut().set_density(2.0);
    let s = s.borrow();
    let root = s.root.as_ref().unwrap();
    assert_eq!(root.children[0].params.height, 112, "the bar at density 2");
    assert_eq!(root.children[1].bounds.top, 112.0, "content still under it");
    assert!(
        !root.children[1].children.is_empty(),
        "the content was rebuilt from the path, not dropped"
    );
}
