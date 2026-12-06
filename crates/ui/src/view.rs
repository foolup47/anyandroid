//! View tree with Android's measure/layout/draw protocol. Written from the public API
//! documentation (View.MeasureSpec, LinearLayout weights, TextView, Button).

use crate::renderer::{Face, Rect, Renderer};

/// The face an `android:typeface` value draws in: 3 is monospace, and a monospace face is bundled,
/// so it is the one value that changes what is drawn. 1 (sans) and 2 (serif) have no bundled face
/// and draw in the default one (docs/DECISIONS.md entry 73).
pub fn face_for_typeface(typeface: i32) -> Face {
    match typeface {
        3 => Face::Monospace,
        _ => Face::Default,
    }
}

pub const MATCH_PARENT: i32 = -1;
pub const WRAP_CONTENT: i32 = -2;

/// `MeasureSpec` as Android packs it: 2 mode bits above a 30-bit size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeasureSpec(pub i32);

impl MeasureSpec {
    pub const UNSPECIFIED: i32 = 0;
    pub const EXACTLY: i32 = 1 << 30;
    pub const AT_MOST: i32 = 2 << 30;
    pub fn make(size: i32, mode: i32) -> MeasureSpec {
        MeasureSpec((size & 0x3fff_ffff) | mode)
    }
    pub fn mode(self) -> i32 {
        self.0 & (3 << 30)
    }
    pub fn size(self) -> i32 {
        self.0 & 0x3fff_ffff
    }
}

/// Reconcile a child's size request with the parent's constraint (`ViewGroup.getChildMeasureSpec`).
pub fn child_spec(parent: MeasureSpec, padding: i32, dim: i32) -> MeasureSpec {
    let size = (parent.size() - padding).max(0);
    match (parent.mode(), dim) {
        (_, d) if d >= 0 => MeasureSpec::make(d, MeasureSpec::EXACTLY),
        (MeasureSpec::EXACTLY, MATCH_PARENT) => MeasureSpec::make(size, MeasureSpec::EXACTLY),
        (MeasureSpec::EXACTLY, _) => MeasureSpec::make(size, MeasureSpec::AT_MOST),
        (MeasureSpec::AT_MOST, _) => MeasureSpec::make(size, MeasureSpec::AT_MOST),
        _ => MeasureSpec::make(0, MeasureSpec::UNSPECIFIED),
    }
}

/// `View.resolveSize`.
pub fn resolve_size(desired: i32, spec: MeasureSpec) -> i32 {
    match spec.mode() {
        MeasureSpec::AT_MOST => desired.min(spec.size()),
        MeasureSpec::EXACTLY => spec.size(),
        _ => desired,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutParams {
    pub width: i32,
    pub height: i32,
    pub weight: f32,
}

impl Default for LayoutParams {
    fn default() -> Self {
        LayoutParams {
            width: WRAP_CONTENT,
            height: WRAP_CONTENT,
            weight: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ViewKind {
    /// Plain View (no content).
    Plain,
    LinearLayout {
        vertical: bool,
    },
    /// ScrollView: a one-child vertical container. The offset is stored and never applied: clipping
    /// and scrolling are not written, so its content is laid out where it lies.
    ScrollView {
        scroll_y: i32,
    },
    /// SeekBar: a bar the user drags. The node exists so a layout with one inflates; nothing draws it
    /// and no drag reaches it yet.
    SeekBar {
        progress: i32,
        max: i32,
    },
    /// HorizontalScrollView: the same, sideways.
    HorizontalScrollView {
        scroll_x: i32,
    },
    TextView {
        text: String,
        size_px: f32,
        color: u32,
    },
    Button {
        text: String,
        size_px: f32,
        color: u32,
    },
    /// EditText: the text node a layout asks for by that name. It measures and draws as a TextView
    /// does; the hint, the input type and the caret are fields the shim keeps and nothing draws yet,
    /// and a click reaches it as it reaches a TextView (compat/tracker.json lists the rest). The
    /// separate variant exists because the shim has to wrap an inflated node in
    /// `android.widget.EditText`: the app casts what `findViewById` returns, so a TextView in its
    /// place would be a cast failure instead of a missing class.
    EditText {
        text: String,
        size_px: f32,
        color: u32,
    },
    /// The window's root: the action bar strip above the activity's content, stacked vertically.
    /// Host-only. No layout names it and no Java class wraps it, so `kind_num` reports the plain
    /// kind; the app never holds a handle to it except through `getParent`, which then gets a plain
    /// View, as it would from any internal decor view.
    WindowRoot,
    /// The action bar strip. Host-only for the same reason. It fills its bounds with `color` and
    /// lays its children out in its content box, which is where a custom view goes.
    ActionBar {
        color: u32,
    },
}

impl ViewKind {
    /// The kind number the Java shim passes over the bridge: the `VIEW_CLASSES` row this view belongs
    /// to. The numbers live in that table; this match is the enum-to-number binding, and
    /// `crates/ui/tests/view_kinds.rs` fails by name if the two ever disagree.
    pub fn kind_num(&self) -> i32 {
        match self {
            ViewKind::Plain => 0,
            ViewKind::LinearLayout { .. } => 1,
            ViewKind::TextView { .. } => 2,
            ViewKind::Button { .. } => 3,
            ViewKind::ScrollView { .. } => 4,
            ViewKind::HorizontalScrollView { .. } => 5,
            ViewKind::SeekBar { .. } => 6,
            ViewKind::EditText { .. } => 7,
            // Host-only nodes: nothing in a layout names them, so they have no row in the table and
            // no class of their own. They are containers, though, and they report a container kind
            // because of what `getParent` does with it: `View.getParent` casts its answer to
            // ViewGroup, so a plain kind here would make the activity's own content root throw a
            // ClassCastException. On Android the content's parent is a ViewGroup too (the content
            // frame inside the decor), so a LinearLayout is the closest honest answer.
            ViewKind::WindowRoot | ViewKind::ActionBar { .. } => 1,
        }
    }

    /// The node for a kind number, with the payload a view built in code starts with. `None` when the
    /// table has no such kind, which is the shim asking for a class that does not exist.
    pub fn for_kind(kind: i32, density: f32) -> Option<ViewKind> {
        // 14sp is the default text size the TextView documentation gives, as the inflater uses.
        Some(match kind {
            0 => ViewKind::Plain,
            1 => ViewKind::LinearLayout { vertical: true },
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
            4 => ViewKind::ScrollView { scroll_y: 0 },
            5 => ViewKind::HorizontalScrollView { scroll_x: 0 },
            6 => ViewKind::SeekBar {
                progress: 0,
                max: 100,
            },
            7 => ViewKind::EditText {
                text: String::new(),
                size_px: 14.0 * density,
                color: 0xFF00_0000,
            },
            _ => return None,
        })
    }

    /// The node a compiled layout's tag names, or `None` when AnyAndroid has no class for it. The
    /// inflater turns a tag into a node here and nowhere else, so `VIEW_CLASSES` is the tag list the
    /// inflater uses.
    pub fn from_tag(tag: &str, density: f32) -> Option<ViewKind> {
        ViewKind::for_kind(crate::view_kinds::by_tag(tag)?.kind, density)
    }
}

#[derive(Debug, Clone)]
pub struct View {
    /// The handle the interpreter holds for this view. It is the node's identity: adding a child or
    /// inflating again does not move it. -1 until the bridge assigns one.
    pub handle: i32,
    pub kind: ViewKind,
    /// Resource id from `android:id` (0 = none).
    pub id: u32,
    pub params: LayoutParams,
    /// left, top, right, bottom in px
    pub padding: [i32; 4],
    /// Space around the view inside its parent, left, top, right, bottom in px.
    pub margins: [i32; 4],
    /// `android:gravity` as the framework packs it. Applied to text placement; TOP (0x30) is what
    /// drawing already does, so an unset gravity and TOP look the same.
    pub gravity: i32,
    /// `android:layout_gravity`, as the framework packs it: how this view sits inside its parent's
    /// box. Only the action bar reads it (docs/DECISIONS.md entry 50), and only the horizontal bits
    /// (LEFT 3, CENTER_HORIZONTAL 1, RIGHT 5, the same low three bits for START and END). The
    /// vertical bits are stored and not used.
    pub layout_gravity: i32,
    /// `android:fillViewport` on a scrolling container: stretch a smaller child to the viewport.
    pub fill_viewport: bool,
    /// `android:typeface`: 0 normal, 1 sans, 2 serif, 3 monospace. 3 is applied as [`Face::Monospace`];
    /// 1 and 2 have no bundled face and stay recorded only (docs/DECISIONS.md entries 24 and 73).
    pub typeface: i32,
    /// The face this view's text draws in.
    pub face: Face,
    /// The window's focused view. One focus per window, and a focused EditText draws a caret
    /// (docs/DECISIONS.md entry 72).
    pub focused: bool,
    pub children: Vec<View>,
    pub enabled: bool,
    /// Filled in by `layout`: position relative to the parent.
    pub bounds: Rect,
    pub measured: (i32, i32),
    /// Density, used for the Button's default dp sizes.
    pub density: f32,
}

impl View {
    pub fn new(kind: ViewKind, density: f32) -> View {
        View {
            handle: -1,
            kind,
            id: 0,
            params: LayoutParams::default(),
            padding: [0; 4],
            margins: [0; 4],
            gravity: 0,
            layout_gravity: 0,
            fill_viewport: false,
            typeface: 0,
            face: Face::Default,
            focused: false,
            children: Vec::new(),
            enabled: true,
            bounds: Rect::default(),
            measured: (0, 0),
            density,
        }
    }

    fn dp(&self, v: f32) -> i32 {
        (v * self.density).round() as i32
    }

    /// Default Button look: min 88x48 dp and 8x4 dp... padding, per the Material button style documented
    /// for Android (values are approximations; there is no oracle here).
    fn effective_padding(&self) -> [i32; 4] {
        if matches!(self.kind, ViewKind::Button { .. }) && self.padding == [0; 4] {
            [self.dp(16.0), self.dp(8.0), self.dp(16.0), self.dp(8.0)]
        } else {
            self.padding
        }
    }

    fn min_size(&self) -> (i32, i32) {
        if matches!(self.kind, ViewKind::Button { .. }) {
            (self.dp(88.0), self.dp(48.0))
        } else {
            (0, 0)
        }
    }

    pub fn measure(&mut self, r: &mut dyn Renderer, wspec: MeasureSpec, hspec: MeasureSpec) {
        let pad = self.effective_padding();
        let (ph, pv) = (pad[0] + pad[2], pad[1] + pad[3]);
        match self.kind.clone() {
            ViewKind::Plain => {
                self.measured = (resolve_size(ph, wspec), resolve_size(pv, hspec));
            }
            ViewKind::TextView { text, size_px, .. }
            | ViewKind::Button { text, size_px, .. }
            | ViewKind::EditText { text, size_px, .. } => {
                let avail = (wspec.mode() != MeasureSpec::UNSPECIFIED)
                    .then(|| (wspec.size() - ph).max(0) as f32);
                let m = r.measure_text_face(&text, size_px, avail, self.face);
                let (minw, minh) = self.min_size();
                let w = (m.width.ceil() as i32 + ph).max(minw);
                let h = (m.height.ceil() as i32 + pv).max(minh);
                self.measured = (resolve_size(w, wspec), resolve_size(h, hspec));
            }
            ViewKind::LinearLayout { vertical } => self.measure_linear(r, wspec, hspec, vertical),
            ViewKind::ScrollView { .. } => self.measure_linear(r, wspec, hspec, true),
            ViewKind::HorizontalScrollView { .. } => self.measure_linear(r, wspec, hspec, false),
            // A SeekBar has no measured content of its own: it takes what the layout gives it.
            ViewKind::SeekBar { .. } => {
                self.measured = (resolve_size(0, wspec), resolve_size(0, hspec));
            }
            ViewKind::WindowRoot => self.measure_window_root(r, wspec, hspec),
            ViewKind::ActionBar { .. } => self.measure_action_bar(r, wspec, hspec),
        }
    }

    /// The window: the bar takes the height its params ask for, the content takes the rest. The bar
    /// is child 0 and the content child 1, which is the order `UiState` builds and re-builds.
    fn measure_window_root(
        &mut self,
        r: &mut dyn Renderer,
        wspec: MeasureSpec,
        hspec: MeasureSpec,
    ) {
        let w = if wspec.mode() == MeasureSpec::UNSPECIFIED {
            0
        } else {
            wspec.size()
        };
        let h = if hspec.mode() == MeasureSpec::UNSPECIFIED {
            0
        } else {
            hspec.size()
        };
        self.measured = (w, h);
        let bar_h = match self.children.first() {
            Some(bar) => {
                let bh = bar.params.height.max(0);
                self.children[0].measure(
                    r,
                    MeasureSpec::make(w, MeasureSpec::EXACTLY),
                    MeasureSpec::make(bh, MeasureSpec::EXACTLY),
                );
                self.children[0].measured.1
            }
            None => 0,
        };
        if let Some(content) = self.children.get_mut(1) {
            let rest = (h - bar_h).max(0);
            content.measure(
                r,
                MeasureSpec::make(w, MeasureSpec::EXACTLY),
                MeasureSpec::make(rest, MeasureSpec::EXACTLY),
            );
        }
    }

    /// The bar takes the height the window gave it and measures its children into its content box,
    /// which is what a custom view is laid out in.
    fn measure_action_bar(&mut self, r: &mut dyn Renderer, wspec: MeasureSpec, hspec: MeasureSpec) {
        let w = if wspec.mode() == MeasureSpec::UNSPECIFIED {
            0
        } else {
            wspec.size()
        };
        let h = if hspec.mode() == MeasureSpec::UNSPECIFIED {
            0
        } else {
            hspec.size()
        };
        self.measured = (w, h);
        let pad = self.effective_padding();
        let inner_w = (w - pad[0] - pad[2]).max(0);
        let inner_h = (h - pad[1] - pad[3]).max(0);
        // Each child is measured by what it asked for inside the content box, which is what
        // `layout_gravity` needs: a wrap_content child has a width of its own to be placed by. A
        // match_parent child gets the whole box exactly as before.
        let (box_w, box_h) = (
            MeasureSpec::make(inner_w, MeasureSpec::EXACTLY),
            MeasureSpec::make(inner_h, MeasureSpec::EXACTLY),
        );
        for c in &mut self.children {
            let (cw, ch) = (c.params.width, c.params.height);
            c.measure(r, child_spec(box_w, 0, cw), child_spec(box_h, 0, ch));
        }
    }

    fn measure_linear(
        &mut self,
        r: &mut dyn Renderer,
        wspec: MeasureSpec,
        hspec: MeasureSpec,
        vertical: bool,
    ) {
        let pad = self.effective_padding();
        let (ph, pv) = (pad[0] + pad[2], pad[1] + pad[3]);
        let (main_spec, cross_spec, main_pad, cross_pad) = if vertical {
            (hspec, wspec, pv, ph)
        } else {
            (wspec, hspec, ph, pv)
        };
        let total_weight: f32 = self.children.iter().map(|c| c.params.weight).sum();
        let mut used = 0i32;
        let mut cross_max = 0i32;
        // Pass 1: every child gets its natural size along the main axis (weighted children too when
        // the layout is not exactly sized: Android measures them with a zero main size only when
        // the main axis is EXACTLY and the child asks for 0 along it; here wrap/match children are
        // measured naturally, which is the documented behaviour for weight 0 children).
        for c in &mut self.children {
            let (cw, ch) = (c.params.width, c.params.height);
            let (main_dim, cross_dim) = if vertical { (ch, cw) } else { (cw, ch) };
            let weighted_zero = c.params.weight > 0.0 && main_dim == 0;
            let cs = child_spec(cross_spec, cross_pad, cross_dim);
            let ms = if weighted_zero {
                MeasureSpec::make(0, MeasureSpec::EXACTLY)
            } else if main_spec.mode() == MeasureSpec::UNSPECIFIED {
                child_spec(main_spec, 0, main_dim)
            } else {
                child_spec(
                    MeasureSpec::make(
                        (main_spec.size() - used - main_pad).max(0),
                        main_spec.mode(),
                    ),
                    0,
                    main_dim,
                )
            };
            if vertical {
                c.measure(r, cs, ms);
            } else {
                c.measure(r, ms, cs);
            }
            let (cm, cx) = if vertical {
                (c.measured.1, c.measured.0)
            } else {
                (c.measured.0, c.measured.1)
            };
            let (m_main, m_cross) = if vertical {
                (c.margins[1] + c.margins[3], c.margins[0] + c.margins[2])
            } else {
                (c.margins[0] + c.margins[2], c.margins[1] + c.margins[3])
            };
            used += cm + m_main;
            cross_max = cross_max.max(cx + m_cross);
        }
        // Pass 2: leftover main-axis space is shared by weight (only when the axis has a fixed size).
        if total_weight > 0.0 && main_spec.mode() == MeasureSpec::EXACTLY {
            let mut remaining = main_spec.size() - main_pad - used;
            let mut weight_left = total_weight;
            used = 0;
            for c in &mut self.children {
                let share = if c.params.weight > 0.0 && weight_left > 0.0 {
                    let s = (remaining as f32 * c.params.weight / weight_left) as i32;
                    remaining -= s;
                    weight_left -= c.params.weight;
                    s
                } else {
                    0
                };
                let (cur_main, cur_cross) = if vertical {
                    (c.measured.1, c.measured.0)
                } else {
                    (c.measured.0, c.measured.1)
                };
                let new_main = (cur_main + share).max(0);
                let cross_dim = if vertical {
                    c.params.width
                } else {
                    c.params.height
                };
                let cs = child_spec(cross_spec, cross_pad, cross_dim);
                let ms = MeasureSpec::make(new_main, MeasureSpec::EXACTLY);
                if c.params.weight > 0.0 {
                    if vertical {
                        c.measure(r, cs, ms);
                    } else {
                        c.measure(r, ms, cs);
                    }
                }
                let _ = cur_cross;
                let m_main = if vertical {
                    c.margins[1] + c.margins[3]
                } else {
                    c.margins[0] + c.margins[2]
                };
                used += new_main + m_main;
            }
        }
        let main_size = resolve_size(used + main_pad, main_spec);
        let cross_size = resolve_size(cross_max + cross_pad, cross_spec);
        self.measured = if vertical {
            (cross_size, main_size)
        } else {
            (main_size, cross_size)
        };
    }

    /// Place this view in (left, top, right, bottom) of its parent; lay out children.
    pub fn layout(&mut self, l: i32, t: i32, rr: i32, b: i32) {
        self.bounds = Rect {
            left: l as f32,
            top: t as f32,
            right: rr as f32,
            bottom: b as f32,
        };
        if matches!(self.kind, ViewKind::WindowRoot) {
            // Bar at the top, content directly under it, both the full width. The heights are the
            // measured ones, so the content never overlaps the bar: that is the invariant the bar
            // exists for, and `crates/ui/tests/bar.rs` asserts it.
            let w = self.bounds.width() as i32;
            let mut y = 0;
            for c in &mut self.children {
                let ch = c.measured.1;
                c.layout(0, y, w, y + ch);
                y += ch;
            }
            return;
        }
        if matches!(self.kind, ViewKind::ActionBar { .. }) {
            let pad = self.effective_padding();
            let (w, h) = (self.bounds.width() as i32, self.bounds.height() as i32);
            let inner_w = (w - pad[0] - pad[2]).max(0);
            let inner_h = (h - pad[1] - pad[3]).max(0);
            for c in &mut self.children {
                let (cw, ch) = c.measured;
                // Horizontal placement: the low three bits of layout_gravity, which is what RIGHT,
                // LEFT, CENTER_HORIZONTAL and their START/END spellings carry.
                let x = match c.layout_gravity & 0x07 {
                    0x05 => pad[0] + (inner_w - cw).max(0),
                    0x01 => pad[0] + (inner_w - cw).max(0) / 2,
                    _ => pad[0],
                };
                // Vertical placement: the vertical bits, as `ActionBarView.onLayout` reads them.
                // CENTER_VERTICAL (0x10) centres inside the content box, TOP (0x30) and BOTTOM (0x50)
                // are what they say, and a gravity of NO_GRAVITY is treated as CENTER_VERTICAL. A
                // gravity that carries only horizontal bits, such as the editor's 0x5, matches no
                // arm and gets 0, the top: that is the framework's behaviour, not an omission
                // (docs/DECISIONS.md entry 52).
                let vgravity = if c.layout_gravity == 0 {
                    0x10
                } else {
                    c.layout_gravity & 0x70
                };
                let y = match vgravity {
                    // The framework's own arithmetic for the centred case: it subtracts the child's
                    // height from the content height and halves that, without adding the top
                    // padding back. Kept as it is; the bar carries no padding here.
                    0x10 => (inner_h - ch) / 2,
                    0x30 => pad[1],
                    0x50 => h - pad[3] - ch,
                    _ => 0,
                };
                c.layout(x, y, x + cw, y + ch);
            }
            return;
        }
        let vertical = match self.kind {
            ViewKind::LinearLayout { vertical } => Some(vertical),
            ViewKind::ScrollView { .. } => Some(true),
            ViewKind::HorizontalScrollView { .. } => Some(false),
            _ => None,
        };
        if let Some(vertical) = vertical {
            let pad = self.effective_padding();
            let (mut x, mut y) = (pad[0], pad[1]);
            let one_child = self.children.len() == 1;
            let fill = self.fill_viewport;
            let (box_w, box_h) = (self.bounds.width() as i32, self.bounds.height() as i32);
            for c in &mut self.children {
                let (mut w, mut h) = c.measured;
                let (ml, mt, mr, mb) = (c.margins[0], c.margins[1], c.margins[2], c.margins[3]);
                // fillViewport: a single child smaller than the content box is stretched to fill it,
                // which is what the attribute means for a scrolling container.
                if fill && one_child {
                    let inner_w = (box_w - pad[0] - pad[2] - ml - mr).max(0);
                    let inner_h = (box_h - pad[1] - pad[3] - mt - mb).max(0);
                    if vertical {
                        h = h.max(inner_h);
                        w = w.max(inner_w);
                    } else {
                        w = w.max(inner_w);
                        h = h.max(inner_h);
                    }
                }
                c.layout(x + ml, y + mt, x + ml + w, y + mt + h);
                if vertical {
                    y += h + mt + mb;
                } else {
                    x += w + ml + mr;
                }
            }
        }
    }

    pub fn draw(&self, r: &mut dyn Renderer, ox: f32, oy: f32) {
        let (x, y) = (ox + self.bounds.left, oy + self.bounds.top);
        let (w, h) = (self.bounds.width(), self.bounds.height());
        let pad = self.effective_padding();
        match &self.kind {
            ViewKind::Plain
            | ViewKind::LinearLayout { .. }
            | ViewKind::ScrollView { .. }
            | ViewKind::HorizontalScrollView { .. }
            | ViewKind::SeekBar { .. }
            | ViewKind::WindowRoot => {}
            // The bar's own background. `color` is the theme's bar background where the theme
            // declares one; where it does not, it is the documented Material default, and the
            // tracker says which (docs/DECISIONS.md entry 29).
            ViewKind::ActionBar { color } => {
                r.fill_rect(
                    Rect {
                        left: x,
                        top: y,
                        right: x + w,
                        bottom: y + h,
                    },
                    *color,
                    0.0,
                );
            }
            ViewKind::TextView {
                text,
                size_px,
                color,
            }
            | ViewKind::EditText {
                text,
                size_px,
                color,
            } => {
                let avail = (w - (pad[0] + pad[2]) as f32).max(0.0);
                let m = r.measure_text_face(text, *size_px, Some(avail), self.face);
                let inner_h = (h - (pad[1] + pad[3]) as f32).max(0.0);
                // android:gravity. TOP (0x30) and LEFT are what drawing does with no gravity, so an
                // unset gravity and the framework's default look the same.
                let ty = match self.gravity & 0x70 {
                    0x50 => y + h - pad[3] as f32 - m.height,
                    0x10 => y + pad[1] as f32 + (inner_h - m.height) / 2.0,
                    _ => y + pad[1] as f32,
                };
                let slack = (avail - m.width).max(0.0);
                let tx = match self.gravity & 0x07 {
                    0x05 => x + pad[0] as f32 + slack,
                    0x01 => x + pad[0] as f32 + slack / 2.0,
                    _ => x + pad[0] as f32,
                };
                r.draw_text_face(text, tx, ty, *size_px, *color, Some(avail), self.face);
                if self.focused && matches!(self.kind, ViewKind::EditText { .. }) {
                    // The caret a device draws in a focused editor (docs/DECISIONS.md entry 72): the
                    // Material cursor drawable is a 2dp bar inset 2dp inside its own bounds, placed
                    // at the pen position, running from the line's top to its bottom.
                    let caret_x = tx + r.caret_offset(text, *size_px, self.face);
                    let inset = 2.0 * self.density;
                    let width = 2.0 * self.density;
                    r.fill_rect(
                        Rect {
                            left: caret_x + inset,
                            top: ty + inset,
                            right: caret_x + inset + width,
                            bottom: ty + m.height - inset,
                        },
                        *color,
                        0.0,
                    );
                }
            }
            ViewKind::Button {
                text,
                size_px,
                color,
            } => {
                let bg = if self.enabled { 0xFFD6D7D7 } else { 0xFFE6E6E6 };
                r.fill_rect(
                    Rect {
                        left: x,
                        top: y,
                        right: x + w,
                        bottom: y + h,
                    },
                    bg,
                    4.0 * self.density,
                );
                let avail = (w - (pad[0] + pad[2]) as f32).max(0.0);
                let m = r.measure_text(text, *size_px, Some(avail));
                // Centered in the button (Button's default gravity is center).
                let ty = y + (h - m.height) / 2.0;
                let tx = x + pad[0] as f32 + (avail - m.width) / 2.0;
                r.draw_text(text, tx, ty, *size_px, *color, Some(avail.max(m.width)));
            }
        }
        for c in &self.children {
            c.draw(r, x, y);
        }
    }

    /// Clear the focus flag on this view and every child: a window has one focused view.
    pub fn clear_focus(&mut self) {
        self.focused = false;
        for c in &mut self.children {
            c.clear_focus();
        }
    }

    pub fn find_by_id(&self, id: u32) -> Option<&View> {
        if self.id == id && id != 0 {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find_by_id(id))
    }

    /// Full pass for a window of the given size, as `ViewRootImpl.performTraversals` does.
    pub fn measure_and_layout(&mut self, r: &mut dyn Renderer, width: i32, height: i32) {
        let w = child_spec(
            MeasureSpec::make(width, MeasureSpec::EXACTLY),
            0,
            self.params.width,
        );
        let h = child_spec(
            MeasureSpec::make(height, MeasureSpec::EXACTLY),
            0,
            self.params.height,
        );
        self.measure(r, w, h);
        let (mw, mh) = self.measured;
        self.layout(0, 0, mw, mh);
    }
}
