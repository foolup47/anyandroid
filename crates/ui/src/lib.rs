//! M4 4b: native view tree (View, ViewGroup, LinearLayout, TextView, Button) with Android's
//! measure / layout / draw passes, drawing through the `Renderer` trait. Skia CPU raster is the
//! first renderer (feature `skia`); a GPU renderer can be added without touching the views.
//!
//! The expected geometry in the tests is written from Android's documented measure/layout rules.
//! There is NO Android oracle for it (no device or emulator in the sandbox), unlike the resource
//! parsers, which are checked against aapt2.

pub mod bridge;
pub mod inflate;
pub mod renderer;
#[cfg(feature = "skia")]
pub mod skia;
pub mod theme;
pub mod view;
pub mod view_kinds;

pub use renderer::{Rect, Renderer, TextMetrics};
pub use view::{LayoutParams, MeasureSpec, View, ViewKind};
pub use view_kinds::{by_kind, by_tag, ViewClass, VIEW_CLASSES};
