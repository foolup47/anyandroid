//! M4 4c: a Java Activity (tests/ui-activity/ClickActivity.java, compiled by scripts/ui-fixtures.sh)
//! inflates the aapt2-built layout, finds views, sets listeners, and gets mouse events as
//! MotionEvents. Written from the Android documentation: there is NO device oracle for touch
//! dispatch or click semantics (press inside, release inside = click). The resource ids come from
//! aapt2's own dump of the fixture (crates/apk/tests/resfix.resources.expected).

use anyandroid_apk::arsc::{DeviceConfig, ResTable};
use anyandroid_dex::Dex;
use anyandroid_ui::bridge::{Bridge, Shared, UiState};
use anyandroid_ui::skia::SkiaRenderer;
use anyandroid_ui::view::ViewKind;
use anyandroid_vm::host::ActivityHost;
use anyandroid_vm::{on_big_stack, Vm};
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
fn apk() -> Vec<u8> {
    unhex(&std::fs::read_to_string(root().join("crates/apk/tests/resfix.apk.hex")).unwrap())
}
fn entry(name: &str) -> Option<Vec<u8>> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(apk())).unwrap();
    let mut v = Vec::new();
    z.by_name(name).ok()?.read_to_end(&mut v).ok()?;
    Some(v)
}

#[derive(Clone, Default)]
struct Buf(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
impl std::io::Write for Buf {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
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

fn run(f: impl FnOnce(&mut Vm, &mut ActivityHost, &Shared, &Buf) + Send + 'static) {
    on_big_stack(move || {
        let boot = [Dex::parse(anyandroid_vm::builtin_boot_dex()).unwrap()];
        let app = Dex::parse(unhex(include_str!("fixtures/ui-activity/classes.dex.hex"))).unwrap();
        let buf = Buf::default();
        let mut vm = Vm::with_boot(&boot, &app, Box::new(buf.clone()));
        vm.use_big_stack_budget();
        let ui = state(360, 640);
        vm.ui = Some(Box::new(Bridge(ui.clone())));
        let mut host = ActivityHost::launch(&mut vm, "LClickActivity;", "org.test.ui").unwrap();
        f(&mut vm, &mut host, &ui, &buf);
    })
}

fn out(b: &Buf) -> String {
    String::from_utf8(b.0.lock().unwrap().clone()).unwrap()
}

/// The middle of child `i` of the activity's content. The window's root holds the action bar at 0
/// and the content at 1, so the app's own tree starts one level down.
fn center(ui: &Shared, i: usize) -> (f32, f32) {
    let s = ui.borrow();
    let b = s.root.as_ref().unwrap().children[1].children[i].bounds;
    ((b.left + b.right) / 2.0, (b.top + b.bottom) / 2.0)
}

#[test]
fn java_sees_the_inflated_tree() {
    run(|_, _, ui, buf| {
        let s = ui.borrow();
        let r = s.root.as_ref().unwrap();
        // children[0] is the action bar, children[1] the content the activity inflated.
        let b = r.children[1].children[1].bounds;
        let go =
            format!("go bounds={},{},{},{}", b.left, b.top, b.right, b.bottom).replace(".0", "");
        let want = format!(
            "title=Hello \u{645}\u{631}\u{62d}\u{628}\u{627} \u{1F600} world go=Hello\nsame wrapper=true\nmissing=null\nchildren=3 rootParentIsNull=false\n{go}\n"
        );
        // The println bytes are UTF-8 of the Java string; compare as text.
        assert!(
            out(buf).starts_with(&want),
            "got:\n{}\nwant start:\n{}",
            out(buf),
            want
        );
    });
}

#[test]
fn press_and_release_inside_clicks_and_text_changes() {
    run(|vm, host, ui, buf| {
        let (x, y) = center(ui, 1);
        assert!(host.touch(vm, 0, x, y, 100, 100).unwrap());
        assert!(!out(buf).contains("click"), "a press alone is not a click");
        assert!(host.touch(vm, 1, x, y, 100, 130).unwrap());
        assert!(out(buf).ends_with("click 1 on go=true\n"), "{}", out(buf));
        // setText went through the native tree.
        match &ui.borrow().root.as_ref().unwrap().children[1].children[0].kind {
            ViewKind::TextView { text, .. } => assert_eq!(text, "clicked 1"),
            k => panic!("{k:?}"),
        }
        // A second click counts again.
        host.touch(vm, 0, x, y, 200, 200).unwrap();
        host.touch(vm, 1, x, y, 200, 210).unwrap();
        assert!(out(buf).ends_with("click 2 on go=true\n"));
    });
}

#[test]
fn leaving_the_button_before_release_cancels_the_click() {
    run(|vm, host, ui, buf| {
        let (x, y) = center(ui, 1);
        host.touch(vm, 0, x, y, 100, 100).unwrap();
        // The gesture stays with the button: it gets MOVE and UP in its own coordinates.
        host.touch(vm, 2, 1.0, 1.0, 100, 110).unwrap();
        host.touch(vm, 1, 1.0, 1.0, 100, 120).unwrap();
        assert!(!out(buf).contains("click 1"), "{}", out(buf));
    });
}

#[test]
fn a_textview_with_a_listener_is_clickable_and_a_plain_one_is_not() {
    run(|vm, host, ui, buf| {
        let (x, y) = {
            let s = ui.borrow();
            let b = s.root.as_ref().unwrap().children[1].children[0].bounds;
            (b.left + 2.0, b.top + 2.0)
        };
        host.touch(vm, 0, x, y, 1, 1).unwrap();
        host.touch(vm, 1, x, y, 1, 2).unwrap();
        assert!(out(buf).ends_with("title clicked\n"));
        // Third child: no click listener, only a touch listener that returns false. Not handled.
        let (tx, ty, local) = {
            let s = ui.borrow();
            let b = s.root.as_ref().unwrap().children[1].children[2].bounds;
            (b.left + 7.0, b.top + 5.0, (7.0f32, 5.0f32))
        };
        assert!(!host.touch(vm, 0, tx, ty, 5, 5).unwrap());
        assert!(
            out(buf).ends_with(&format!(
                "third touch action=0 x={:?} y={:?}\n",
                local.0, local.1
            )),
            "{}",
            out(buf)
        );
        // Outside every child (the root's padding): nobody handles it.
        assert!(!host.touch(vm, 0, 2.0, 2.0, 6, 6).unwrap());
    });
}

#[test]
fn without_a_window_the_native_says_so() {
    on_big_stack(|| {
        let boot = [Dex::parse(anyandroid_vm::builtin_boot_dex()).unwrap()];
        let app = Dex::parse(unhex(include_str!("fixtures/ui-activity/classes.dex.hex"))).unwrap();
        let mut vm = Vm::with_boot(&boot, &app, Box::new(Buf::default()));
        vm.use_big_stack_budget();
        let e = ActivityHost::launch(&mut vm, "LClickActivity;", "org.test.ui")
            .err()
            .expect("no view tree attached");
        assert!(format!("{e:?}").contains("no window is attached"), "{e:?}");
    });
}

#[test]
fn a_frame_is_drawn_only_when_something_changed() {
    run(|vm, host, ui, _| {
        // The window repaints itself after every frame it gets, so an unchanged tree must not
        // produce another one (this was a busy repaint loop on Windows: hundreds of blits a second).
        assert!(ui.borrow_mut().frame(360, 640).is_some());
        assert!(ui.borrow_mut().frame(360, 640).is_none());
        // A click that changes the title text makes the picture stale again.
        let (x, y) = center(ui, 1);
        host.touch(vm, 0, x, y, 1, 1).unwrap();
        host.touch(vm, 1, x, y, 1, 2).unwrap();
        assert!(ui.borrow_mut().frame(360, 640).is_some());
        assert!(ui.borrow_mut().frame(360, 640).is_none());
        // A new window size does too.
        assert!(ui.borrow_mut().frame(300, 500).is_some());
    });
}
