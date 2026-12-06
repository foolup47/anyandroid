//! Build a view tree from a compiled layout and the resource table (what `LayoutInflater` does).

use crate::view::{View, ViewKind, MATCH_PARENT, WRAP_CONTENT};
use anyandroid_apk::arsc::{DeviceConfig, ResTable, Unit, Value};
use anyandroid_apk::layout::{Layout, Node};

// Framework attribute ids (android.R.attr), from the public API (android/R.java values).
const ATTR_ENABLED: u32 = 0x0101000e;
const ATTR_TEXT_SIZE: u32 = 0x01010095;
const ATTR_TEXT_COLOR: u32 = 0x01010098;
const ATTR_ORIENTATION: u32 = 0x010100c4;
const ATTR_ID: u32 = 0x010100d0;
const ATTR_PADDING: u32 = 0x010100d5;
const ATTR_LAYOUT_WIDTH: u32 = 0x010100f4;
const ATTR_LAYOUT_HEIGHT: u32 = 0x010100f5;
const ATTR_TEXT: u32 = 0x0101014f;
const ATTR_LAYOUT_WEIGHT: u32 = 0x01010181;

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
    let color = n
        .attr_by_id(ATTR_TEXT_COLOR)
        .map(|a| ctx.color(&a.value, 0xFF000000))
        .unwrap_or(0xFF000000);
    let text = n
        .attr_by_id(ATTR_TEXT)
        .map(|a| ctx.text(&a.value))
        .unwrap_or_default();
    let kind = match n.tag.as_str() {
        "LinearLayout" => {
            let vertical = matches!(
                n.attr_by_id(ATTR_ORIENTATION).map(|a| &a.value),
                Some(Value::Int(1)) | Some(Value::Hex(1))
            );
            ViewKind::LinearLayout { vertical }
        }
        "TextView" => ViewKind::TextView {
            text,
            size_px,
            color,
        },
        "Button" => ViewKind::Button {
            text,
            size_px,
            color: if n.attr_by_id(ATTR_TEXT_COLOR).is_some() {
                color
            } else {
                0xFF000000
            },
        },
        // A ScrollView in a layout is a one-child vertical container whose offset is never applied.
        "ScrollView" => ViewKind::ScrollView { scroll_y: 0 },
        "HorizontalScrollView" => ViewKind::HorizontalScrollView { scroll_x: 0 },
        "View" => ViewKind::Plain,
        other => return Err(InflateError::UnknownView(other.to_string())),
    };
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
    if let Some(a) = n.attr_by_id(ATTR_ENABLED) {
        v.enabled = !matches!(a.value, Value::Bool(false));
    }
    for c in &n.children {
        v.children.push(node(c, ctx)?);
    }
    Ok(v)
}
