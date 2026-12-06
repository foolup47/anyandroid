//! Build a view tree from a compiled layout and the resource table (what `LayoutInflater` does).

use crate::theme::{Theme, ATTR_TEXT_APPEARANCE, ATTR_TEXT_COLOR};
use crate::view::{View, ViewKind, MATCH_PARENT, WRAP_CONTENT};
use anyandroid_apk::arsc::{DeviceConfig, ResTable, Unit, Value};
use anyandroid_apk::layout::{Layout, Node};

// Framework attribute ids (android.R.attr), from the public API (android/R.java values).
const ATTR_ENABLED: u32 = 0x0101000e;
const ATTR_TEXT_SIZE: u32 = 0x01010095;
const ATTR_ORIENTATION: u32 = 0x010100c4;
const ATTR_ID: u32 = 0x010100d0;
const ATTR_PADDING: u32 = 0x010100d5;
const ATTR_PADDING_LEFT: u32 = 0x010100d6;
const ATTR_PADDING_TOP: u32 = 0x010100d7;
const ATTR_PADDING_RIGHT: u32 = 0x010100d8;
const ATTR_PADDING_BOTTOM: u32 = 0x010100d9;
const ATTR_LAYOUT_GRAVITY: u32 = 0x010100b3;
const ATTR_LAYOUT_WIDTH: u32 = 0x010100f4;
const ATTR_LAYOUT_HEIGHT: u32 = 0x010100f5;
const ATTR_TEXT: u32 = 0x0101014f;
const ATTR_LAYOUT_WEIGHT: u32 = 0x01010181;
const ATTR_LAYOUT_MARGIN: u32 = 0x010100f6;
const ATTR_LAYOUT_MARGIN_LEFT: u32 = 0x010100f7;
const ATTR_LAYOUT_MARGIN_TOP: u32 = 0x010100f8;
const ATTR_LAYOUT_MARGIN_RIGHT: u32 = 0x010100f9;
const ATTR_LAYOUT_MARGIN_BOTTOM: u32 = 0x010100fa;
const ATTR_GRAVITY: u32 = 0x010100af;
const ATTR_TYPEFACE: u32 = 0x01010096;
const ATTR_FILL_VIEWPORT: u32 = 0x0101017a;
const ATTR_INPUT_TYPE: u32 = 0x01010220;

/// The name of a framework attribute we know, for the report the inflater prints. An attribute that
/// is not here is printed by id alone, which is the honest form: we have no framework name table.
fn attr_name(id: u32) -> Option<&'static str> {
    Some(match id {
        ATTR_ENABLED => "enabled",
        ATTR_TEXT_SIZE => "textSize",
        ATTR_TEXT_COLOR => "textColor",
        ATTR_TEXT_APPEARANCE => "textAppearance",
        ATTR_ORIENTATION => "orientation",
        ATTR_ID => "id",
        ATTR_PADDING => "padding",
        ATTR_PADDING_LEFT => "paddingLeft",
        ATTR_PADDING_TOP => "paddingTop",
        ATTR_PADDING_RIGHT => "paddingRight",
        ATTR_PADDING_BOTTOM => "paddingBottom",
        ATTR_LAYOUT_GRAVITY => "layout_gravity",
        ATTR_LAYOUT_WIDTH => "layout_width",
        ATTR_LAYOUT_HEIGHT => "layout_height",
        ATTR_TEXT => "text",
        ATTR_LAYOUT_WEIGHT => "layout_weight",
        ATTR_LAYOUT_MARGIN => "layout_margin",
        ATTR_LAYOUT_MARGIN_LEFT => "layout_marginLeft",
        ATTR_LAYOUT_MARGIN_TOP => "layout_marginTop",
        ATTR_LAYOUT_MARGIN_RIGHT => "layout_marginRight",
        ATTR_LAYOUT_MARGIN_BOTTOM => "layout_marginBottom",
        ATTR_GRAVITY => "gravity",
        ATTR_TYPEFACE => "typeface",
        ATTR_FILL_VIEWPORT => "fillViewport",
        ATTR_INPUT_TYPE => "inputType",
        _ => return None,
    })
}

#[derive(Debug)]
pub enum InflateError {
    UnknownView(String),
}

impl std::fmt::Display for InflateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InflateError::UnknownView(t) => {
                write!(f, "view class not implemented in AnyAndroid: {t}")
            }
        }
    }
}

impl std::error::Error for InflateError {}

pub struct Context<'a> {
    pub table: &'a ResTable,
    pub device: &'a DeviceConfig,
    /// dpi / 160
    pub density: f32,
    /// The activity's theme id: its `android:theme`, or the application's. 0 means "no theme",
    /// which sends every `?attr` lookup to the documented table in `crate::theme` rather than
    /// answering nothing at all.
    pub theme_id: u32,
    /// What the inflater resolved rather than dropped, one line per tag: where a colour came from
    /// when it arrived through the theme. A framework value is documented rather than measured, and
    /// the line says so, which is the only way a reader of the log can tell the two apart.
    pub notes: std::cell::RefCell<Vec<String>>,
    /// What the inflater saw and did not apply, one line per tag. A silently dropped attribute makes
    /// a frame look wrong with no log line, which is the failure this exists to prevent; the inflater
    /// reports rather than throws, because Android itself ignores attributes it does not know.
    pub report: std::cell::RefCell<Vec<String>>,
}

impl Context<'_> {
    fn px(&self, v: &Value) -> Option<f32> {
        match self.table.resolve_value(v, self.device)? {
            Value::Dimension(x, Unit::Dp) | Value::Dimension(x, Unit::Sp) => Some(x * self.density),
            Value::Dimension(x, Unit::Px) => Some(x),
            Value::Dimension(x, Unit::Pt) => Some(x * self.density * 160.0 / 72.0),
            Value::Dimension(x, Unit::In) => Some(x * self.density * 160.0),
            Value::Dimension(x, Unit::Mm) => Some(x * self.density * 160.0 / 25.4),
            Value::Int(i) => Some(i as f32),
            _ => None,
        }
    }
    fn text(&self, v: &Value) -> String {
        match self.table.resolve_value(v, self.device) {
            Some(Value::String(s)) => s,
            _ => String::new(),
        }
    }
    fn dim(&self, v: &Value) -> i32 {
        match v {
            Value::Int(MATCH_PARENT) | Value::Hex(0xffff_ffff) => MATCH_PARENT,
            Value::Int(WRAP_CONTENT) => WRAP_CONTENT,
            Value::Int(0) => 0,
            other => self
                .px(other)
                .map(|f| f.round() as i32)
                .unwrap_or(WRAP_CONTENT),
        }
    }
    /// The activity's theme, for `?attr` values. Built per lookup rather than stored: the chain is
    /// two or three ids, and a stored one would put a lifetime on `Context` that every caller would
    /// have to carry for a walk this short.
    fn theme(&self) -> Theme<'_> {
        Theme::new(self.table, self.device, self.theme_id)
    }
    fn color(&self, v: &Value, default: u32) -> u32 {
        match self.table.resolve_value(v, self.device) {
            Some(Value::Color(c)) => c,
            _ => default,
        }
    }
}

pub fn inflate(layout: &Layout, ctx: &Context) -> Result<View, InflateError> {
    node(&layout.root, ctx)
}

fn node(n: &Node, ctx: &Context) -> Result<View, InflateError> {
    let size_px = n
        .attr_by_id(ATTR_TEXT_SIZE)
        .and_then(|a| ctx.px(&a.value))
        .unwrap_or(14.0 * ctx.density);
    // A text view's colour: its own `android:textColor`, else the colour of the style its
    // `android:textAppearance` names, else the literal Android starts every TextView with. The
    // appearance hop is where a device takes the action bar's light small text from, and each hop is
    // reported, because a colour that comes out of a framework style is documented, not measured
    // (crate::theme). The appearance is only consulted when the view does not name a colour itself:
    // on a device the view's own attribute wins over the style, and a note about a colour that was
    // not used would read as if it had been.
    let explicit = n
        .attr_by_id(ATTR_TEXT_COLOR)
        .map(|a| ctx.color(&a.value, 0xFF000000));
    let appearance = if explicit.is_some() {
        None
    } else {
        n.attr_by_id(ATTR_TEXT_APPEARANCE).and_then(|a| {
            match ctx.theme().text_color(&a.value) {
                Some((color, source)) => {
                    ctx.notes
                        .borrow_mut()
                        .push(format!("{} (line {}): textAppearance {source}", n.tag, n.line));
                    Some(color)
                }
                None => {
                    let id = match &a.value {
                        Value::Attribute(id) => *id,
                        Value::Reference(id) => *id,
                        _ => 0,
                    };
                    ctx.notes.borrow_mut().push(format!(
                        "{} (line {}): textAppearance 0x{id:08x} resolved to no colour, the literal stays",
                        n.tag, n.line
                    ));
                    None
                }
            }
        })
    };
    let color = explicit.or(appearance).unwrap_or(0xFF000000);
    let text = n
        .attr_by_id(ATTR_TEXT)
        .map(|a| ctx.text(&a.value))
        .unwrap_or_default();
    // The class comes from the one table (crates/ui/src/view_kinds.rs). A tag that table does not
    // have is the only thing the inflater throws on, because no node can stand in for a class that
    // does not exist; every attribute it cannot apply is reported instead.
    let mut kind = match ViewKind::from_tag(&n.tag, ctx.density) {
        Some(k) => k,
        None => return Err(InflateError::UnknownView(n.tag.clone())),
    };
    if let ViewKind::LinearLayout { vertical } = &mut kind {
        *vertical = matches!(
            n.attr_by_id(ATTR_ORIENTATION).map(|a| &a.value),
            Some(Value::Int(1)) | Some(Value::Hex(1))
        );
    }
    // The attributes only a text view carries. An EditText gets the same three, and its hint and
    // input type are reported below as not applied.
    if let ViewKind::TextView {
        text: t,
        size_px: s,
        color: c,
    }
    | ViewKind::Button {
        text: t,
        size_px: s,
        color: c,
    }
    | ViewKind::EditText {
        text: t,
        size_px: s,
        color: c,
    } = &mut kind
    {
        *t = text;
        *s = size_px;
        *c = color;
    }
    let mut v = View::new(kind, ctx.density);
    if let Some(a) = n.attr_by_id(ATTR_ID) {
        if let Value::Reference(id) = a.value {
            v.id = id;
        }
    }
    if let Some(a) = n.attr_by_id(ATTR_LAYOUT_WIDTH) {
        v.params.width = ctx.dim(&a.value);
    }
    if let Some(a) = n.attr_by_id(ATTR_LAYOUT_HEIGHT) {
        v.params.height = ctx.dim(&a.value);
    }
    if let Some(a) = n.attr_by_id(ATTR_LAYOUT_WEIGHT) {
        if let Value::Float(f) = a.value {
            v.params.weight = f;
        }
    }
    if let Some(a) = n.attr_by_id(ATTR_PADDING) {
        let p = ctx.px(&a.value).unwrap_or(0.0).round() as i32;
        v.padding = [p; 4];
    }
    // Per-side padding after `padding`, so a side that is named wins over the all-sides value, the
    // same order the margins use. Left and right are physical sides here: start/end are not read.
    for (id, i) in [
        (ATTR_PADDING_LEFT, 0),
        (ATTR_PADDING_TOP, 1),
        (ATTR_PADDING_RIGHT, 2),
        (ATTR_PADDING_BOTTOM, 3),
    ] {
        if let Some(a) = n.attr_by_id(id) {
            v.padding[i] = ctx.px(&a.value).unwrap_or(0.0).round() as i32;
        }
    }
    if let Some(a) = n.attr_by_id(ATTR_ENABLED) {
        v.enabled = !matches!(a.value, Value::Bool(false));
    }
    let margin = |id: u32| {
        n.attr_by_id(id)
            .and_then(|a| ctx.px(&a.value))
            .map(|f| f.round() as i32)
    };
    if let Some(m) = margin(ATTR_LAYOUT_MARGIN) {
        v.margins = [m; 4];
    }
    for (id, i) in [
        (ATTR_LAYOUT_MARGIN_LEFT, 0),
        (ATTR_LAYOUT_MARGIN_TOP, 1),
        (ATTR_LAYOUT_MARGIN_RIGHT, 2),
        (ATTR_LAYOUT_MARGIN_BOTTOM, 3),
    ] {
        if let Some(m) = margin(id) {
            v.margins[i] = m;
        }
    }
    if let Some(a) = n.attr_by_id(ATTR_GRAVITY) {
        v.gravity = match a.value {
            Value::Int(g) => g,
            Value::Hex(g) => g as i32,
            _ => 0,
        };
    }
    if let Some(a) = n.attr_by_id(ATTR_LAYOUT_GRAVITY) {
        v.layout_gravity = match a.value {
            Value::Int(g) => g,
            Value::Hex(g) => g as i32,
            _ => 0,
        };
    }
    if let Some(a) = n.attr_by_id(ATTR_TYPEFACE) {
        v.typeface = match a.value {
            Value::Int(t) => t,
            Value::Hex(t) => t as i32,
            _ => 0,
        };
        // 3 is monospace, and a monospace face is bundled: the editor's own layout asks for it
        // (docs/DECISIONS.md entry 73). 1 (sans) and 2 (serif) have no bundled face and stay
        // recorded only.
        v.face = crate::view::face_for_typeface(v.typeface);
    }
    if let Some(a) = n.attr_by_id(ATTR_FILL_VIEWPORT) {
        v.fill_viewport = matches!(a.value, Value::Bool(true));
    }
    // What this tag carries that we did not apply. Reported, not thrown: Android ignores attributes
    // it does not know, and an app that inflates must not stop for one.
    let mut unapplied: Vec<String> = Vec::new();
    for a in &n.attrs {
        let applied = a.res_id.is_some_and(|id| {
            matches!(
                id,
                ATTR_ID
                    | ATTR_LAYOUT_WIDTH
                    | ATTR_LAYOUT_HEIGHT
                    | ATTR_LAYOUT_WEIGHT
                    | ATTR_PADDING
                    | ATTR_PADDING_LEFT
                    | ATTR_PADDING_TOP
                    | ATTR_PADDING_RIGHT
                    | ATTR_PADDING_BOTTOM
                    | ATTR_ENABLED
                    | ATTR_TEXT
                    | ATTR_TEXT_SIZE
                    | ATTR_TEXT_COLOR
                    | ATTR_TEXT_APPEARANCE
                    | ATTR_ORIENTATION
                    | ATTR_LAYOUT_MARGIN
                    | ATTR_LAYOUT_MARGIN_LEFT
                    | ATTR_LAYOUT_MARGIN_TOP
                    | ATTR_LAYOUT_MARGIN_RIGHT
                    | ATTR_LAYOUT_MARGIN_BOTTOM
                    | ATTR_GRAVITY
                    | ATTR_LAYOUT_GRAVITY
                    | ATTR_FILL_VIEWPORT
                    | ATTR_TYPEFACE
            )
        });
        if !applied {
            let name = a
                .res_id
                .and_then(attr_name)
                .map(|s| s.to_string())
                .unwrap_or_else(|| match a.res_id {
                    Some(id) => format!("0x{id:08x}"),
                    None => a.name.clone(),
                });
            unapplied.push(name);
        }
    }
    if v.typeface != 0 && v.typeface != 3 {
        unapplied.push(format!(
            "typeface={} (recorded, not applied: no sans or serif face is bundled)",
            v.typeface
        ));
    }
    if !unapplied.is_empty() {
        ctx.report.borrow_mut().push(format!(
            "{} (line {}): {}",
            n.tag,
            n.line,
            unapplied.join(", ")
        ));
    }
    for c in &n.children {
        v.children.push(node(c, ctx)?);
    }
    Ok(v)
}
