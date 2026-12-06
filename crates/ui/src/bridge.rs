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
    /// Views the app constructed in Java (`new TextView(context)`). Each is a real node with its
    /// kind. It is not in the inflated tree and nothing draws it, because adding a view to a parent
    /// is not implemented. Their handles come from `CREATED_BASE`, so inflating a layout later
    /// cannot move a handle the app already holds.
    pub detached: Vec<View>,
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
            layout_id: None,
            table,
            device,
            density,
            load,
            renderer,
            make_renderer,
            dirty: true,
        }
    }

    fn inflate_layout(&mut self, layout_id: u32) -> Result<View, String> {
        let path = match self.table.resolve(layout_id, &self.device) {
            Some(anyandroid_apk::arsc::Entry::Simple(Value::String(p))) => p.clone(),
            _ => return Err("not a layout resource".into()),
        };
        let bytes = (self.load)(&path).ok_or_else(|| format!("{path} is not in the APK"))?;
        let lay = anyandroid_apk::layout::parse(&bytes).map_err(|e| e.to_string())?;
        inflate(
            &lay,
            &Context {
                table: &self.table,
                device: &self.device,
                density: self.density,
            },
        )
        .map_err(|e| e.to_string())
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
        self.renderer.clear(0xFFFF_FFFF);
        let root = self.root.as_ref()?;
        root.draw(self.renderer.as_mut(), 0.0, 0.0);
        Some((self.renderer.pixels_bgra(), width, height))
    }
}

/// Handles for views the app created start here, above any handle a pre-order walk of a layout can
/// produce, so a handle taken before `inflate` still names the same view afterwards.
pub const CREATED_BASE: i32 = 0x1000_0000;

impl UiState {
    /// A handle names either a node in the inflated tree (a pre-order index, root 0) or a view the
    /// app created (`CREATED_BASE` and up). -1 names nothing.
    fn view(&self, h: i32) -> Option<&View> {
        if h >= CREATED_BASE {
            return self.detached.get((h - CREATED_BASE) as usize);
        }
        self.root.as_ref().and_then(|r| get(r, h))
    }

    fn view_mut(&mut self, h: i32) -> Option<&mut View> {
        if h >= CREATED_BASE {
            return self.detached.get_mut((h - CREATED_BASE) as usize);
        }
        self.root.as_mut().and_then(|r| get_mut(r, h))
    }

    /// Whether a handle names a node in the inflated tree, which is the only thing that gets drawn.
    fn in_tree(&self, h: i32) -> bool {
        h < CREATED_BASE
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

fn get_mut(v: &mut View, h: i32) -> Option<&mut View> {
    fn walk<'a>(v: &'a mut View, h: i32, n: &mut i32) -> Option<&'a mut View> {
        if *n == h {
            return Some(v);
        }
        *n += 1;
        v.children.iter_mut().find_map(|c| walk(c, h, n))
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
        let view = s.inflate_layout(layout_id)?;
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
        s.detached.push(View::new(k, density));
        Ok(CREATED_BASE + (s.detached.len() as i32 - 1))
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
            _ => 0,
        }
    }

    fn view_id(&self, h: i32) -> i32 {
        let s = self.0.borrow();
        s.view(h).map_or(0, |v| v.id as i32)
    }

    fn parent(&self, h: i32) -> i32 {
        let s = self.0.borrow();
        let Some(root) = s.root.as_ref() else {
            return -1;
        };
        (0..count(root))
            .find(|p| {
                get(root, *p).is_some_and(|v| {
                    // The children of p start at p + 1 and follow each other by subtree size.
                    let mut at = *p + 1;
                    v.children.iter().any(|c| {
                        let me = at;
                        at += count(c);
                        me == h
                    })
                })
            })
            .unwrap_or(-1)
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
        let mut at = h + 1;
        for c in &v.children[..index as usize] {
            at += count(c);
        }
        at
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
