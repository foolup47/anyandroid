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
            root: None,
            detached: Vec::new(),
            next_handle: CREATED_BASE,
            layout_id: None,
            table,
            device,
            density,
            load,
            renderer,
            make_renderer,
            dirty: true,
            drawn: false,
        }
    }

    fn inflate_layout(&mut self, layout_id: u32) -> Result<View, String> {
        let path = match self.table.resolve(layout_id, &self.device) {
            Some(anyandroid_apk::arsc::Entry::Simple(Value::String(p))) => p.clone(),
            _ => return Err("not a layout resource".into()),
        };
        let bytes = (self.load)(&path).ok_or_else(|| format!("{path} is not in the APK"))?;
        let lay = anyandroid_apk::layout::parse(&bytes).map_err(|e| e.to_string())?;
        let ctx = Context {
            table: &self.table,
            device: &self.device,
            density: self.density,
            report: std::cell::RefCell::new(Vec::new()),
        };
        let view = inflate(
            &lay,
            &Context {
                table: &self.table,
                device: &self.device,
                density: self.density,
                report: std::cell::RefCell::new(Vec::new()),
            },
        )
        .map_err(|e| e.to_string())?;
        // A dropped attribute is the same species as a silent stub: it makes a frame look wrong with
        // no log line. Report what this layout carried and we did not apply.
        for line in ctx.report.borrow().iter() {
            eprintln!("inflater: did not apply {line}");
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
        let Some(id) = self.layout_id else { return };
        let mut texts = Vec::new();
        fn collect(v: &View, out: &mut Vec<Option<String>>) {
            out.push(match &v.kind {
                ViewKind::TextView { text, .. } | ViewKind::Button { text, .. } => {
                    Some(text.clone())
                }
                _ => None,
            });
            v.children.iter().for_each(|c| collect(c, out));
        }
        if let Some(r) = self.root.as_ref() {
            collect(r, &mut texts);
        }
        if let Ok(mut v) = self.inflate_layout(id) {
            // The inflated nodes are numbered again from 0, in the same pre-order, so a handle the
            // app holds for an inflated view names the same view after the density change.
            let mut next = 0;
            assign_handles(&mut v, &mut next);
            let mut i = 0;
            fn apply(v: &mut View, texts: &[Option<String>], i: &mut usize) {
                if let (
                    Some(Some(t)),
                    ViewKind::TextView { text, .. } | ViewKind::Button { text, .. },
                ) = (texts.get(*i), &mut v.kind)
                {
                    *text = t.clone();
                }
                *i += 1;
                v.children.iter_mut().for_each(|c| apply(c, texts, i));
            }
            apply(&mut v, &texts, &mut i);
            self.root = Some(v);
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

/// Pre-order handle: the root is 0.
fn get(v: &View, h: i32) -> Option<&View> {
    fn walk<'a>(v: &'a View, h: i32, n: &mut i32) -> Option<&'a View> {
        if *n == h {
            return Some(v);
        }
        *n += 1;
        v.children.iter().find_map(|c| walk(c, h, n))
    }
    if h < 0 {
        return None;
    }
    walk(v, h, &mut 0)
}

fn count(v: &View) -> i32 {
    1 + v.children.iter().map(count).sum::<i32>()
}

pub struct Bridge(pub Shared);

impl UiBridge for Bridge {
    fn inflate(&mut self, layout_id: u32) -> Result<i32, String> {
        let mut s = self.0.borrow_mut();
        let mut view = s.inflate_layout(layout_id)?;
        let mut next = 0;
        assign_handles(&mut view, &mut next);
        s.next_handle = s.next_handle.max(next);
        s.layout_id = Some(layout_id);
        s.root = Some(view);
        s.relayout();
        Ok(0)
    }

    fn create(&mut self, kind: i32) -> Result<i32, String> {
        let mut s = self.0.borrow_mut();
        let density = s.density;
        let k = match kind {
            0 => ViewKind::Plain,
            1 => ViewKind::LinearLayout { vertical: true },
            // 14sp is the default TextView text size the documentation gives, as the inflater uses.
            2 => ViewKind::TextView {
                text: String::new(),
                size_px: 14.0 * density,
                color: 0xFF00_0000,
            },
            4 => ViewKind::ScrollView { scroll_y: 0 },
            5 => ViewKind::HorizontalScrollView { scroll_x: 0 },
            6 => ViewKind::SeekBar {
                progress: 0,
                max: 100,
            },
            3 => ViewKind::Button {
                text: String::new(),
                size_px: 14.0 * density,
                color: 0xFF00_0000,
            },
            other => {
                return Err(format!(
                    "view kind {other} has no node in the host's view tree"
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
        (0..count(root))
            .find(|h| get(root, *h).is_some_and(|v| v.id == id && id != 0))
            .unwrap_or(-1)
    }

    fn kind(&self, h: i32) -> i32 {
        let s = self.0.borrow();
        match s.view(h).map(|v| &v.kind) {
            Some(ViewKind::LinearLayout { .. }) => 1,
            Some(ViewKind::TextView { .. }) => 2,
            Some(ViewKind::Button { .. }) => 3,
            Some(ViewKind::ScrollView { .. }) => 4,
            Some(ViewKind::HorizontalScrollView { .. }) => 5,
            Some(ViewKind::SeekBar { .. }) => 6,
            _ => 0,
        }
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
            Some(ViewKind::TextView { text, .. }) | Some(ViewKind::Button { text, .. }) => {
                Some(text.clone())
            }
            _ => None,
        }
    }

    fn set_text(&mut self, h: i32, new: &str) {
        let mut s = self.0.borrow_mut();
        let changed = match s.view_mut(h).map(|v| &mut v.kind) {
            Some(ViewKind::TextView { text, .. }) | Some(ViewKind::Button { text, .. }) => {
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
}
