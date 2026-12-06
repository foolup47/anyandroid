//! The seam between the interpreter and the view tree (M4 4c). The Java classes in `android.view`
//! hold an integer handle for each view and call the static natives of `android.view.ViewHost`;
//! those natives call this trait. The tree itself lives in the `anyandroid-ui` crate, which
//! implements the trait, so this crate does not depend on the renderer.
//!
//! A handle is the view's position in a pre-order walk of the inflated tree (the root is 0). The
//! tree's shape does not change after inflation (adding and removing views is not implemented), so
//! handles stay valid. -1 means "no view".

use crate::natives::units;
use crate::{java, Vm, VmError};

pub trait UiBridge {
    /// Inflate the layout resource `layout_id` as the window's content. Returns the root handle.
    fn inflate(&mut self, layout_id: u32) -> Result<i32, String>;
    fn find_by_id(&self, id: u32) -> i32;
    /// A view the app constructed in Java, not inflated: a node with this kind and no parent.
    /// Returns its handle. The handle is stable for the life of the tree.
    fn create(&mut self, kind: i32) -> Result<i32, String>;
    /// Puts `child` inside `parent` at `index` (-1 appends) and returns the index it landed at. The
    /// child keeps its handle.
    fn add_child(&mut self, parent: i32, child: i32, index: i32) -> Result<i32, String>;
    fn remove_child(&mut self, parent: i32, child: i32) -> bool;
    fn remove_child_at(&mut self, parent: i32, index: i32) -> bool;
    fn remove_all_children(&mut self, parent: i32);
    /// 0 plain View, 1 LinearLayout, 2 TextView, 3 Button.
    fn kind(&self, h: i32) -> i32;
    /// The action bar's node handle, or -1 when the window has no bar. The bar exists as soon as the
    /// window does, before any content, because an activity asks for it in `onCreate`.
    fn bar(&self) -> i32;
    /// Stored on the bar and not drawn: the custom view replaces the title and the subtitle, and the
    /// tracker records these three as stored rather than pretending the strip draws them.
    fn bar_set_subtitle(&mut self, subtitle: &str);
    fn bar_set_home_as_up(&mut self, enabled: bool);
    fn bar_set_show_custom(&mut self, enabled: bool);
    /// Inflate `layout_id` into the bar's content region and return that view's handle.
    fn bar_set_custom_view(&mut self, layout_id: u32) -> Result<i32, String>;
    /// The handle of the bar's custom view, or -1 when the app has not set one.
    fn bar_custom_view(&self) -> i32;
    fn view_id(&self, h: i32) -> i32;
    fn parent(&self, h: i32) -> i32;
    fn child_count(&self, h: i32) -> i32;
    fn child_at(&self, h: i32, index: i32) -> i32;
    /// left, top, right, bottom in pixels, relative to the parent.
    fn bounds(&self, h: i32) -> [i32; 4];
    fn enabled(&self, h: i32) -> bool;
    fn text(&self, h: i32) -> Option<String>;
    fn set_text(&mut self, h: i32, text: &str);
    /// Focus one view and clear the focus on every other, the way a window does (entry 72).
    fn set_focused(&mut self, h: i32);
    /// How many layout passes the tree has run. The host reports a finished pass to Java by
    /// comparing this with the value it saw last: a change means the tree was measured and placed
    /// again, which is the moment a device fires `ViewTreeObserver.OnGlobalLayoutListener`
    /// (docs/DECISIONS.md entry 53).
    fn layout_generation(&self) -> u64;
    /// The handle of the first view of this kind in the tree, or -1. Kind 7 is EditText.
    fn first_of_kind(&self, kind: i32) -> i32;
}

type Ret = Result<Option<u64>, VmError>;

fn ui<'a, 'v>(vm: &'a mut Vm<'v>) -> Result<&'a mut Box<dyn UiBridge>, VmError> {
    vm.ui.as_mut().ok_or_else(|| {
        java(
            "Ljava/lang/IllegalStateException;",
            Some("no window is attached: the host has not created a view tree"),
        )
    })
}

fn int(v: i32) -> Ret {
    Ok(Some(v as u32 as u64))
}

fn inflate(vm: &mut Vm, a: &[u32]) -> Ret {
    let id = a[0];
    match ui(vm)?.inflate(id) {
        Ok(h) => int(h),
        Err(e) => Err(java(
            "Ljava/lang/RuntimeException;",
            Some(&format!("inflating layout 0x{id:08x}: {e}")),
        )),
    }
}
fn create_view(vm: &mut Vm, a: &[u32]) -> Ret {
    let kind = a[0] as i32;
    let bridge = vm.ui.as_mut().ok_or_else(|| {
        java(
            "Ljava/lang/IllegalStateException;",
            Some("no view host: the host has not created a view tree, so a view cannot be created"),
        )
    })?;
    match bridge.create(kind) {
        Ok(h) => int(h),
        Err(e) => Err(java("Ljava/lang/IllegalArgumentException;", Some(&e))),
    }
}
fn add_child(vm: &mut Vm, a: &[u32]) -> Ret {
    let (parent, child, index) = (a[0] as i32, a[1] as i32, a[2] as i32);
    match ui(vm)?.add_child(parent, child, index) {
        Ok(at) => int(at),
        Err(e) => Err(java("Ljava/lang/IllegalArgumentException;", Some(&e))),
    }
}
fn remove_child(vm: &mut Vm, a: &[u32]) -> Ret {
    let (parent, child) = (a[0] as i32, a[1] as i32);
    Ok(Some(ui(vm)?.remove_child(parent, child) as u64))
}
fn remove_child_at(vm: &mut Vm, a: &[u32]) -> Ret {
    let (parent, index) = (a[0] as i32, a[1] as i32);
    Ok(Some(ui(vm)?.remove_child_at(parent, index) as u64))
}
fn remove_all_children(vm: &mut Vm, a: &[u32]) -> Ret {
    let parent = a[0] as i32;
    ui(vm)?.remove_all_children(parent);
    Ok(None)
}
fn find_by_id(vm: &mut Vm, a: &[u32]) -> Ret {
    let id = a[0];
    int(ui(vm)?.find_by_id(id))
}
fn kind(vm: &mut Vm, a: &[u32]) -> Ret {
    int(ui(vm)?.kind(a[0] as i32))
}
fn id_of(vm: &mut Vm, a: &[u32]) -> Ret {
    int(ui(vm)?.view_id(a[0] as i32))
}
fn parent(vm: &mut Vm, a: &[u32]) -> Ret {
    int(ui(vm)?.parent(a[0] as i32))
}
fn child_count(vm: &mut Vm, a: &[u32]) -> Ret {
    int(ui(vm)?.child_count(a[0] as i32))
}
fn child_at(vm: &mut Vm, a: &[u32]) -> Ret {
    int(ui(vm)?.child_at(a[0] as i32, a[1] as i32))
}
fn left(vm: &mut Vm, a: &[u32]) -> Ret {
    int(ui(vm)?.bounds(a[0] as i32)[0])
}
fn top(vm: &mut Vm, a: &[u32]) -> Ret {
    int(ui(vm)?.bounds(a[0] as i32)[1])
}
fn width(vm: &mut Vm, a: &[u32]) -> Ret {
    let b = ui(vm)?.bounds(a[0] as i32);
    int(b[2] - b[0])
}
fn height(vm: &mut Vm, a: &[u32]) -> Ret {
    let b = ui(vm)?.bounds(a[0] as i32);
    int(b[3] - b[1])
}
fn enabled(vm: &mut Vm, a: &[u32]) -> Ret {
    Ok(Some(ui(vm)?.enabled(a[0] as i32) as u64))
}
fn bar(vm: &mut Vm, _a: &[u32]) -> Ret {
    int(ui(vm)?.bar())
}
fn bar_set_subtitle(vm: &mut Vm, a: &[u32]) -> Ret {
    let subtitle = if a[0] == 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&units(vm, a[0])?)
    };
    ui(vm)?.bar_set_subtitle(&subtitle);
    Ok(None)
}
fn bar_set_home_as_up(vm: &mut Vm, a: &[u32]) -> Ret {
    ui(vm)?.bar_set_home_as_up(a[0] != 0);
    Ok(None)
}
fn bar_set_show_custom(vm: &mut Vm, a: &[u32]) -> Ret {
    ui(vm)?.bar_set_show_custom(a[0] != 0);
    Ok(None)
}
fn bar_set_custom_view(vm: &mut Vm, a: &[u32]) -> Ret {
    match ui(vm)?.bar_set_custom_view(a[0]) {
        Ok(h) => int(h),
        Err(e) => Err(java(
            "Ljava/lang/RuntimeException;",
            Some(&format!(
                "inflating layout 0x{:08x} into the action bar: {e}",
                a[0]
            )),
        )),
    }
}
fn bar_custom_view(vm: &mut Vm, _a: &[u32]) -> Ret {
    int(ui(vm)?.bar_custom_view())
}
fn get_text(vm: &mut Vm, a: &[u32]) -> Ret {
    match ui(vm)?.text(a[0] as i32) {
        Some(t) => Ok(Some(vm.new_string(&t)? as u64)),
        None => Ok(Some(0)),
    }
}
fn set_focused(vm: &mut Vm, a: &[u32]) -> Ret {
    ui(vm)?.set_focused(a[0] as i32);
    Ok(None)
}

fn set_text(vm: &mut Vm, a: &[u32]) -> Ret {
    let text = if a[1] == 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&units(vm, a[1])?)
    };
    ui(vm)?.set_text(a[0] as i32, &text);
    Ok(None)
}

pub fn register(vm: &mut Vm) {
    const C: &str = "Landroid/view/ViewHost;";
    let t: &[(&str, crate::NativeFn)] = &[
        ("inflate(I)I", inflate),
        ("create(I)I", create_view),
        ("addChild(III)I", add_child),
        ("removeChild(II)Z", remove_child),
        ("removeChildAt(II)Z", remove_child_at),
        ("removeAllChildren(I)V", remove_all_children),
        ("findById(I)I", find_by_id),
        ("kind(I)I", kind),
        ("idOf(I)I", id_of),
        ("parent(I)I", parent),
        ("childCount(I)I", child_count),
        ("childAt(II)I", child_at),
        ("left(I)I", left),
        ("top(I)I", top),
        ("width(I)I", width),
        ("height(I)I", height),
        ("isEnabled(I)Z", enabled),
        ("bar()I", bar),
        ("barSetSubtitle(Ljava/lang/String;)V", bar_set_subtitle),
        ("barSetHomeAsUp(Z)V", bar_set_home_as_up),
        ("barSetShowCustom(Z)V", bar_set_show_custom),
        ("barSetCustomView(I)I", bar_set_custom_view),
        ("barCustomView()I", bar_custom_view),
        ("getText(I)Ljava/lang/String;", get_text),
        ("setText(ILjava/lang/String;)V", set_text),
        ("setFocused(I)V", set_focused),
    ];
    for (sig, f) in t {
        vm.register_native(&format!("{C}->{sig}"), *f);
    }
}
