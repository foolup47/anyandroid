//! View tree with Android's measure/layout/draw protocol. Written from the public API
//! documentation (View.MeasureSpec, LinearLayout weights, TextView, Button).

use crate::renderer::{Rect, Renderer};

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
            ViewKind::TextView { text, size_px, .. } | ViewKind::Button { text, size_px, .. } => {
                let avail = (wspec.mode() != MeasureSpec::UNSPECIFIED)
                    .then(|| (wspec.size() - ph).max(0) as f32);
                let m = r.measure_text(&text, size_px, avail);
                let (minw, minh) = self.min_size();
                let w = (m.width.ceil() as i32 + ph).max(minw);
                let h = (m.height.ceil() as i32 + pv).max(minh);
                self.measured = (resolve_size(w, wspec), resolve_size(h, hspec));
            }
            ViewKind::LinearLayout { vertical } => self.measure_linear(r, wspec, hspec, vertical),
            ViewKind::ScrollView { .. } => self.measure_linear(r, wspec, hspec, true),
            ViewKind::HorizontalScrollView { .. } => self.measure_linear(r, wspec, hspec, false),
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
            used += cm;
            cross_max = cross_max.max(cx);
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
                used += new_main;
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
        let vertical = match self.kind {
            ViewKind::LinearLayout { vertical } => Some(vertical),
            ViewKind::ScrollView { .. } => Some(true),
            ViewKind::HorizontalScrollView { .. } => Some(false),
            _ => None,
        };
        if let Some(vertical) = vertical {
            let pad = self.effective_padding();
            let (mut x, mut y) = (pad[0], pad[1]);
            for c in &mut self.children {
                let (w, h) = c.measured;
                c.layout(x, y, x + w, y + h);
                if vertical {
                    y += h;
                } else {
                    x += w;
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
            | ViewKind::HorizontalScrollView { .. } => {}
            ViewKind::TextView {
                text,
                size_px,
                color,
            } => {
                let avail = (w - (pad[0] + pad[2]) as f32).max(0.0);
                r.draw_text(
                    text,
                    x + pad[0] as f32,
                    y + pad[1] as f32,
                    *size_px,
                    *color,
                    Some(avail),
                );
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
