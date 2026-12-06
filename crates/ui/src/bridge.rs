//! The window's view tree as the interpreter sees it: implements `anyandroid_vm::ui::UiBridge`
//! over the Rust-native `View` tree. The host keeps the other end of the `Rc` and calls `frame`
//! to get pixels for the window.

use crate::inflate::{inflate, Context};
use crate::renderer::Renderer;
use crate::view::{View, ViewKind};
use anyandroid_apk::arsc::{DeviceConfig, ResTable, Value};
use anyandroid_vm::ui::UiBridge;
use std::cell::RefCell;
use std::rc::Rc;

/// Reads an entry of the APK by path.
pub type Loader = Box<dyn Fn(&str) -> Option<Vec<u8>>>;
/// Makes a renderer for a window size.
pub type RendererFactory = Box<dyn Fn(i32, i32) -> Box<dyn Renderer>>;
pub type Shared = Rc<RefCell<UiState>>;

pub struct UiState {
    /// Counts finished layout passes; the host reports each new one to Java.
    pub layout_generation: u64,
    pub root: Option<View>,
    /// Views the app constructed in Java (`new TextView(context)`) that are not inside the inflated
    /// tree: either they were never added to a container, or they were removed from one. Each is a
    /// real node with its kind. Nothing draws them, because drawing starts at the root.
    pub detached: Vec<View>,
    /// The next handle to hand out for a view the app created. Handles are identities, not
    /// positions: a node keeps its handle when a child is added, when one is removed, and when a
    /// layout is inflated again.
    pub next_handle: i32,
    /// The layout resource last inflated, kept to inflate again when the density changes.
    pub layout_id: Option<u32>,
    /// The layout last inflated by its entry path instead of its id. `render-layout --window` inflates
    /// the way a person names a layout (`res/PG.xml`) rather than the way the app names it (an id), and
    /// a density change has to rebuild it the same way. Exactly one of this and `layout_id` is set.
    pub layout_path: Option<String>,
    pub table: ResTable,
    pub device: DeviceConfig,
    pub density: f32,
    /// Reads an entry of the APK (`res/layout/main.xml`).
    pub load: Loader,
    pub renderer: Box<dyn Renderer>,
    /// Makes a renderer for a new window size.
    pub make_renderer: RendererFactory,
    /// Set when the picture is out of date (inflate, text change, density, new size). `frame`
    /// draws only then, so the window does not repaint itself in a loop.
    pub dirty: bool,
    /// Whether a frame has ever been drawn. `frame_png` answers nothing until one has, so a caller
    /// cannot mistake an empty surface for the app's picture.
    pub drawn: bool,
    /// The bar's custom view, if the app set one. Kept as a node so rebuilding the window tree
    /// re-attaches this one instead of numbering a new one, which would change its handle.
    pub bar_custom: Option<View>,
    /// Stored on the bar and not drawn. The custom view replaces the title and the subtitle
    /// (documented behaviour of `setDisplayShowCustomEnabled`), so the subtitle is recorded and the
    /// tracker says "stored, not drawn" for it rather than pretending a strip draws it.
    /// The activity's theme id, from the manifest: the application's `android:theme` or the
    /// activity's own. 0 when the APK declares none, which leaves the inflater its documented
    /// defaults instead of a guess.
    pub theme_id: u32,
    pub bar_subtitle: String,
    pub bar_home_as_up: bool,
    pub bar_show_custom: bool,
}

impl UiState {
    pub fn new(
        table: ResTable,
        device: DeviceConfig,
        density: f32,
        load: Loader,
        make_renderer: RendererFactory,
        width: i32,
        height: i32,
    ) -> UiState {
        let renderer = make_renderer(width, height);
        UiState {
            layout_generation: 0,
            root: Some(window_root(density)),
            detached: Vec::new(),
            next_handle: CREATED_BASE,
            layout_id: None,
            layout_path: None,
            table,
            device,
            density,
            load,
            renderer,
            make_renderer,
            dirty: true,
            drawn: false,
            bar_custom: None,
            theme_id: 0,
            bar_subtitle: String::new(),
            bar_home_as_up: false,
            bar_show_custom: false,
        }
    }

    /// Put `content` under the bar and number the whole tree. The one place the window's shape is
    /// built: bar at index 0, content at index 1, always, so a rebuild cannot move a view.
    fn set_content(&mut self, content: View) {
        let mut root = window_root(self.density);
        if let Some(custom) = self.bar_custom.clone() {
            root.children[0].children.push(custom);
        }
        root.children.push(content);
        let mut next = 0;
        assign_handles(&mut root, &mut next);
        self.next_handle = self.next_handle.max(next);
        self.root = Some(root);
        self.relayout();
    }

    /// Inflate a layout by its entry path as the window's content and return its handle. This is the
    /// window tree the app gets: the bar, then this layout under it. Used by `render-layout --window`,
    /// which has no app and therefore no layout id.
    pub fn inflate_path(&mut self, path: &str) -> Result<i32, String> {
        let content = self.inflate_entry(path)?;
        self.layout_id = None;
        self.layout_path = Some(path.to_string());
        self.set_content(content);
        Ok(self
            .root
            .as_ref()
            .and_then(|r| r.children.get(1))
            .map_or(0, |c| c.handle))
    }

    /// The bar node. It exists from the moment the window does, before any content, because the app
    /// asks for the action bar in `onCreate` and may set a custom view before it inflates anything.
    fn bar(&self) -> Option<&View> {
        self.root.as_ref().and_then(|r| r.children.first())
    }

    fn bar_handle(&self) -> i32 {
        self.bar().map_or(-1, |b| b.handle)
    }

    fn bar_custom_handle(&self) -> i32 {
        self.bar()
            .and_then(|b| b.children.first())
            .map_or(-1, |c| c.handle)
    }

    /// Inflate `layout_id` into the bar's content region. Its nodes are numbered in `BAR_BASE`, so
    /// nothing the app already holds moves.
    fn set_bar_custom_view(&mut self, layout_id: u32) -> Result<i32, String> {
        let mut v = self.inflate_layout(layout_id)?;
        let mut next = BAR_BASE;
        assign_handles(&mut v, &mut next);
        self.bar_custom = Some(v.clone());
        if let Some(root) = self.root.as_mut() {
            if let Some(bar) = root.children.first_mut() {
                bar.children.clear();
                bar.children.push(v);
            }
        }
        self.relayout();
        Ok(self.bar_custom_handle())
    }

    fn inflate_layout(&mut self, layout_id: u32) -> Result<View, String> {
        let path = match self.table.resolve(layout_id, &self.device) {
            Some(anyandroid_apk::arsc::Entry::Simple(Value::String(p))) => p.clone(),
            _ => return Err("not a layout resource".into()),
        };
        self.inflate_entry(&path)
    }

    /// Inflate a compiled layout by its entry path (`res/PG.xml`). The same inflater, the same
    /// report; only the way the file is named differs from `inflate_layout`.
    fn inflate_entry(&mut self, path: &str) -> Result<View, String> {
        let bytes = (self.load)(path).ok_or_else(|| format!("{path} is not in the APK"))?;
        let lay = anyandroid_apk::layout::parse(&bytes).map_err(|e| e.to_string())?;
        let ctx = Context {
            table: &self.table,
            device: &self.device,
            density: self.density,
            theme_id: self.theme_id,
            notes: std::cell::RefCell::new(Vec::new()),
            report: std::cell::RefCell::new(Vec::new()),
        };
        // One context, and it is the one whose report is printed below. This used to inflate with a
        // second, throwaway Context, so the report was always empty and the "did not apply" lines
        // could never appear: a diagnostic that could not run, which is the failure it exists to
        // catch. crates/ui/tests/editor_layout.rs inflates the target app's real layout and asserts
        // the report is not empty, so it cannot go quiet again.
        let view = inflate(&lay, &ctx).map_err(|e| e.to_string())?;
        // A dropped attribute is the same species as a silent stub: it makes a frame look wrong with
        // no log line. Report what this layout carried and we did not apply.
        for line in ctx.report.borrow().iter() {
            eprintln!("inflater: did not apply {line}");
        }
        for line in ctx.notes.borrow().iter() {
            eprintln!("inflater: {line}");
        }
        Ok(view)
    }

    /// The window moved to a monitor with another scale: dp and sp mean other pixel sizes. The
    /// layout is inflated again at the new density and the texts the app set are carried over.
    pub fn set_density(&mut self, density: f32) {
        if (density - self.density).abs() < 1e-4 {
            return;
        }
        self.density = density;
        // Rebuild from the form the layout was inflated with: an id from the app, or a path from
        // `render-layout --window`. Neither set means there is no content to rebuild.
        let (id, path) = (self.layout_id, self.layout_path.clone());
        if id.is_none() && path.is_none() {
            return;
        }
        let mut texts = Vec::new();
        fn collect(v: &View, out: &mut Vec<Option<String>>) {
            out.push(match &v.kind {
                ViewKind::TextView { text, .. }
                | ViewKind::Button { text, .. }
                | ViewKind::EditText { text, .. } => Some(text.clone()),
                _ => None,
            });
            v.children.iter().for_each(|c| collect(c, out));
        }
        if let Some(r) = self.root.as_ref() {
            collect(r, &mut texts);
        }
        let rebuilt = match (id, path) {
            (Some(id), _) => self.inflate_layout(id),
            (None, Some(path)) => self.inflate_entry(&path),
            (None, None) => return,
        };
        if let Ok(v) = rebuilt {
            // The window is rebuilt at the new density, bar included, in the same shape, so a handle
            // the app holds for an inflated view still names the same view afterwards.
            self.set_content(v);
            fn apply(v: &mut View, texts: &[Option<String>], i: &mut usize) {
                if let (
                    Some(Some(t)),
                    ViewKind::TextView { text, .. }
                    | ViewKind::Button { text, .. }
                    | ViewKind::EditText { text, .. },
                ) = (texts.get(*i), &mut v.kind)
                {
                    *text = t.clone();
                }
                *i += 1;
                v.children.iter_mut().for_each(|c| apply(c, texts, i));
            }
            let mut i = 0;
            if let Some(root) = self.root.as_mut() {
                apply(root, &texts, &mut i);
            }
            self.relayout();
        }
    }

    /// The last frame as a PNG, if one has been drawn. It encodes the renderer's own surface, so the
    /// image is the pixels that were blitted, not a second drawing of the tree.
    pub fn frame_png(&mut self) -> Option<Vec<u8>> {
        if !self.drawn {
            return None;
        }
        Some(self.renderer.encode_png())
    }

    pub fn relayout(&mut self) {
        self.dirty = true;
        self.layout_generation += 1;
        let (w, h) = self.renderer.size();
        if let Some(root) = self.root.as_mut() {
            root.measure_and_layout(self.renderer.as_mut(), w, h);
        }
    }

    /// Draw the tree at this size. Returns BGRA pixels, top-down. A new size makes a new renderer
    /// and lays the tree out again.
    pub fn frame(&mut self, width: i32, height: i32) -> Option<(Vec<u8>, i32, i32)> {
        if width <= 0 || height <= 0 {
            return None;
        }
        if self.renderer.size() != (width, height) {
            self.renderer = (self.make_renderer)(width, height);
            self.relayout();
        }
        if !self.dirty {
            return None;
        }
        self.root.as_ref()?;
        self.dirty = false;
        self.drawn = true;
        self.renderer.clear(0xFFFF_FFFF);
        let root = self.root.as_ref()?;
        root.draw(self.renderer.as_mut(), 0.0, 0.0);
        Some((self.renderer.pixels_bgra(), width, height))
    }
}

/// Handles for views the app created start here, above any handle a pre-order walk of a layout can
/// produce, so a created view and an inflated one can never be confused for each other.
pub const CREATED_BASE: i32 = 0x1000_0000;

/// The action bar's height in dp: the documented `actionBarSize` for the Material theme. It is not
/// read from framework-res, because this repository has no framework-res oracle; the tracker and
/// docs/DECISIONS.md entry 29 say so in those words rather than presenting it as resolved.
pub const ACTION_BAR_HEIGHT_DP: f32 = 56.0;

/// The bar's background where the theme declares none. In a Material theme the action bar is drawn
/// with `?android:attr/colorPrimary`, and for the dark `Theme.Material` that is the documented
/// `primary_material_dark`, #212121. Written from the documentation: the value lives in framework-res,
/// which this repository has no oracle for (docs/DECISIONS.md entry 29). It is not resolved from the
/// app's theme, and the tracker says so.
pub const ACTION_BAR_DEFAULT_COLOR: u32 = 0xFF21_2121;

/// Handles for the bar's own subtree (a custom view). A separate range on purpose: putting a custom
/// view into the bar must not renumber the activity's content, because a handle the app already
/// holds has to keep naming the same view.
pub const BAR_BASE: i32 = 0x2000_0000;

/// The window's tree before any content: the bar, alone. The content is child 1 and is added by
/// `set_content`, which is the only place the shape is built, so every rebuild has the same shape and
/// the same handle numbers.
fn window_root(density: f32) -> View {
    let mut root = View::new(ViewKind::WindowRoot, density);
    let mut bar = View::new(
        ViewKind::ActionBar {
            color: ACTION_BAR_DEFAULT_COLOR,
        },
        density,
    );
    bar.params.height = (ACTION_BAR_HEIGHT_DP * density).round() as i32;
    root.children.push(bar);
    root
}

impl UiState {
    /// The node a handle names: a node of the inflated tree, or a view the app created or removed.
    /// -1 names nothing.
    fn view(&self, h: i32) -> Option<&View> {
        if h < 0 {
            return None;
        }
        if let Some(v) = self.root.as_ref().and_then(|r| find(r, h)) {
            return Some(v);
        }
        self.detached.iter().find_map(|v| find(v, h))
    }

    fn view_mut(&mut self, h: i32) -> Option<&mut View> {
        if h < 0 {
            return None;
        }
        if let Some(v) = self.root.as_mut().and_then(|r| find_mut(r, h)) {
            return Some(v);
        }
        self.detached.iter_mut().find_map(|v| find_mut(v, h))
    }

    /// Whether a handle names a node inside the inflated tree, which is the only thing that is
    /// measured, laid out and drawn.
    fn in_tree(&self, h: i32) -> bool {
        self.root.as_ref().is_some_and(|r| find(r, h).is_some())
    }

    fn parent_of(&self, h: i32) -> i32 {
        let p = self
            .root
            .as_ref()
            .and_then(|r| find_parent(r, h))
            .or_else(|| self.detached.iter().find_map(|v| find_parent(v, h)));
        p.unwrap_or(-1)
    }

    /// Takes the node with handle `h` out of wherever it is, a parent's child list or the created
    /// list, and returns it. A node that is already nowhere is an error, so a caller cannot quietly
    /// insert the same view twice.
    fn take(&mut self, h: i32) -> Option<View> {
        if let Some(r) = self.root.as_mut() {
            if let Some(v) = take_from(r, h) {
                return Some(v);
            }
        }
        for i in 0..self.detached.len() {
            if self.detached[i].handle == h {
                return Some(self.detached.remove(i));
            }
            if let Some(v) = take_from(&mut self.detached[i], h) {
                return Some(v);
            }
        }
        None
    }

    /// Puts `child` inside `parent` at `index` (-1 appends). The child keeps the handle it already
    /// had, and is taken out of wherever it was first, so one view is never in two places.
    fn add_child(&mut self, parent: i32, child: i32, index: i32) -> Result<i32, String> {
        if parent == child {
            return Err("a view cannot be added to itself".into());
        }
        if self.view(parent).is_none() {
            return Err(format!("no view with handle {parent}"));
        }
        // A view cannot be added inside itself or inside one of its own descendants.
        let mut at = parent;
        while at >= 0 {
            if at == child {
                return Err("a view cannot be added inside itself".into());
            }
            at = self.parent_of(at);
        }
        let node = self
            .take(child)
            .ok_or_else(|| format!("no view with handle {child}"))?;
        let p = self
            .view_mut(parent)
            .ok_or_else(|| format!("no view with handle {parent}"))?;
        let len = p.children.len() as i32;
        let at = if index < 0 { len } else { index.min(len) } as usize;
        p.children.insert(at, node);
        // Adding a child lays nothing out and paints nothing: a child of a container built in code
        // keeps zero bounds until the layout stage reaches it.
        Ok(at as i32)
    }

    fn remove_child(&mut self, parent: i32, child: i32) -> bool {
        let Some(p) = self.view_mut(parent) else {
            return false;
        };
        let Some(i) = p.children.iter().position(|c| c.handle == child) else {
            return false;
        };
        let node = p.children.remove(i);
        self.detached.push(node);
        true
    }

    fn remove_child_at(&mut self, parent: i32, index: i32) -> bool {
        let Some(p) = self.view_mut(parent) else {
            return false;
        };
        if index < 0 || index as usize >= p.children.len() {
            return false;
        }
        let node = p.children.remove(index as usize);
        self.detached.push(node);
        true
    }

    fn remove_all_children(&mut self, parent: i32) {
        let Some(p) = self.view_mut(parent) else {
            return;
        };
        let taken = std::mem::take(&mut p.children);
        self.detached.extend(taken);
    }
}

fn find(v: &View, h: i32) -> Option<&View> {
    if v.handle == h {
        return Some(v);
    }
    v.children.iter().find_map(|c| find(c, h))
}

fn find_mut(v: &mut View, h: i32) -> Option<&mut View> {
    if v.handle == h {
        return Some(v);
    }
    v.children.iter_mut().find_map(|c| find_mut(c, h))
}

fn find_parent(v: &View, h: i32) -> Option<i32> {
    if v.children.iter().any(|c| c.handle == h) {
        return Some(v.handle);
    }
    v.children.iter().find_map(|c| find_parent(c, h))
}

fn take_from(v: &mut View, h: i32) -> Option<View> {
    if let Some(i) = v.children.iter().position(|c| c.handle == h) {
        return Some(v.children.remove(i));
    }
    v.children.iter_mut().find_map(|c| take_from(c, h))
}

/// Numbers a freshly inflated tree from 0 in pre-order, which is the order the old positional
/// handles used, and tells the caller what the next free handle is.
fn assign_handles(v: &mut View, next: &mut i32) {
    v.handle = *next;
    *next += 1;
    for c in v.children.iter_mut() {
        assign_handles(c, next);
    }
}

/// The first node in the tree with this id. 0 is `View.NO_ID` and matches nothing.
fn find_id(v: &View, id: u32) -> Option<&View> {
    if v.id == id && id != 0 {
        return Some(v);
    }
    v.children.iter().find_map(|c| find_id(c, id))
}

pub struct Bridge(pub Shared);

impl UiBridge for Bridge {
    fn inflate(&mut self, layout_id: u32) -> Result<i32, String> {
        let mut s = self.0.borrow_mut();
        let content = s.inflate_layout(layout_id)?;
        s.layout_id = Some(layout_id);
        s.layout_path = None;
        s.set_content(content);
        // The handle of the view the app inflated, not of the window's own root: the app's tree is
        // the content, and the bar above it belongs to the window, as it does on Android.
        Ok(s.root
            .as_ref()
            .and_then(|r| r.children.get(1))
            .map_or(0, |c| c.handle))
    }

    fn create(&mut self, kind: i32) -> Result<i32, String> {
        let mut s = self.0.borrow_mut();
        let density = s.density;
        let k = match ViewKind::for_kind(kind, density) {
            Some(k) => k,
            None => {
                return Err(format!(
                    "view kind {kind} has no node in the host's view tree"
                ))
            }
        };
        let handle = s.next_handle;
        s.next_handle += 1;
        let mut node = View::new(k, density);
        node.handle = handle;
        s.detached.push(node);
        Ok(handle)
    }

    fn add_child(&mut self, parent: i32, child: i32, index: i32) -> Result<i32, String> {
        self.0.borrow_mut().add_child(parent, child, index)
    }

    fn remove_child(&mut self, parent: i32, child: i32) -> bool {
        self.0.borrow_mut().remove_child(parent, child)
    }

    fn remove_child_at(&mut self, parent: i32, index: i32) -> bool {
        self.0.borrow_mut().remove_child_at(parent, index)
    }

    fn remove_all_children(&mut self, parent: i32) {
        self.0.borrow_mut().remove_all_children(parent)
    }

    fn find_by_id(&self, id: u32) -> i32 {
        let s = self.0.borrow();
        let Some(root) = s.root.as_ref() else {
            return -1;
        };
        // A search by identity, not by position: a node's handle is its identity, and the bar's
        // custom view is numbered in its own range, so position and handle are not the same number.
        find_id(root, id).map_or(-1, |v| v.handle)
    }

    fn kind(&self, h: i32) -> i32 {
        let s = self.0.borrow();
        s.view(h).map_or(0, |v| v.kind.kind_num())
    }

    fn bar(&self) -> i32 {
        self.0.borrow().bar_handle()
    }

    fn bar_set_subtitle(&mut self, subtitle: &str) {
        self.0.borrow_mut().bar_subtitle = subtitle.to_string();
    }

    fn bar_set_home_as_up(&mut self, enabled: bool) {
        self.0.borrow_mut().bar_home_as_up = enabled;
    }

    fn bar_set_show_custom(&mut self, enabled: bool) {
        self.0.borrow_mut().bar_show_custom = enabled;
    }

    fn bar_set_custom_view(&mut self, layout_id: u32) -> Result<i32, String> {
        self.0.borrow_mut().set_bar_custom_view(layout_id)
    }

    fn bar_custom_view(&self) -> i32 {
        self.0.borrow().bar_custom_handle()
    }

    fn view_id(&self, h: i32) -> i32 {
        let s = self.0.borrow();
        s.view(h).map_or(0, |v| v.id as i32)
    }

    fn parent(&self, h: i32) -> i32 {
        self.0.borrow().parent_of(h)
    }

    fn child_count(&self, h: i32) -> i32 {
        let s = self.0.borrow();
        s.view(h).map_or(0, |v| v.children.len() as i32)
    }

    fn child_at(&self, h: i32, index: i32) -> i32 {
        let s = self.0.borrow();
        let Some(v) = s.view(h) else {
            return -1;
        };
        if index < 0 || index as usize >= v.children.len() {
            return -1;
        }
        v.children[index as usize].handle
    }

    fn bounds(&self, h: i32) -> [i32; 4] {
        let s = self.0.borrow();
        s.view(h).map_or([0; 4], |v| {
            let b = v.bounds;
            [b.left as i32, b.top as i32, b.right as i32, b.bottom as i32]
        })
    }

    fn enabled(&self, h: i32) -> bool {
        let s = self.0.borrow();
        s.view(h).is_some_and(|v| v.enabled)
    }

    fn text(&self, h: i32) -> Option<String> {
        let s = self.0.borrow();
        match s.view(h).map(|v| &v.kind) {
            Some(ViewKind::TextView { text, .. })
            | Some(ViewKind::Button { text, .. })
            | Some(ViewKind::EditText { text, .. }) => Some(text.clone()),
            _ => None,
        }
    }

    fn first_of_kind(&self, kind: i32) -> i32 {
        fn walk(v: &View, kind: i32, found: &mut i32) {
            if *found >= 0 {
                return;
            }
            if v.kind.kind_num() == kind {
                *found = v.handle;
                return;
            }
            for c in &v.children {
                walk(c, kind, found);
            }
        }
        let s = self.0.borrow();
        let mut found = -1;
        if let Some(root) = s.root.as_ref() {
            walk(root, kind, &mut found);
        }
        if found < 0 {
            for v in &s.detached {
                if v.kind.kind_num() == kind {
                    return v.handle;
                }
            }
        }
        found
    }

    fn layout_generation(&self) -> u64 {
        self.0.borrow().layout_generation
    }

    fn set_text(&mut self, h: i32, new: &str) {
        let mut s = self.0.borrow_mut();
        let changed = match s.view_mut(h).map(|v| &mut v.kind) {
            Some(ViewKind::TextView { text, .. })
            | Some(ViewKind::Button { text, .. })
            | Some(ViewKind::EditText { text, .. }) => {
                *text = new.to_string();
                true
            }
            _ => false,
        };
        // A view the app created is not in the tree, so a text change on it changes no pixels.
        if changed && s.in_tree(h) {
            s.relayout();
        }
    }

    /// Focus one view, the way a window does: one focus per window, and a focused editor draws a
    /// caret (docs/DECISIONS.md entry 72). No relayout: focus changes what the next frame draws, not
    /// where anything is measured or placed, so the host does not report a layout pass for it.
    fn set_focused(&mut self, h: i32) {
        let mut s = self.0.borrow_mut();
        if let Some(root) = s.root.as_mut() {
            root.clear_focus();
        }
        let focused = match s.view_mut(h) {
            Some(v) => {
                v.focused = true;
                true
            }
            None => false,
        };
        eprintln!("focus: handle {h} focused={focused}");
    }
}
