//! The drawing seam. Everything the views need from a graphics backend is here.

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub fn width(&self) -> f32 {
        self.right - self.left
    }
    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TextMetrics {
    pub width: f32,
    pub height: f32,
    /// Distance from the top of the text box to the alphabetic baseline.
    pub baseline: f32,
    /// Base direction is right-to-left.
    pub rtl: bool,
    /// Characters no font could draw (they would show as boxes). 0 means fully covered.
    pub unresolved_glyphs: usize,
}

pub trait Renderer {
    fn size(&self) -> (i32, i32);
    /// Fill everything with an ARGB colour.
    fn clear(&mut self, argb: u32);
    fn fill_rect(&mut self, r: Rect, argb: u32, corner_radius: f32);
    /// Shape and measure text, wrapping at `max_width` when given.
    fn measure_text(&mut self, text: &str, size_px: f32, max_width: Option<f32>) -> TextMetrics;
    /// Measure text in a chosen face. The default implementation ignores the face, which is what a
    /// backend with one face does.
    fn measure_text_face(
        &mut self,
        text: &str,
        size_px: f32,
        max_width: Option<f32>,
        face: Face,
    ) -> TextMetrics {
        let _ = face;
        self.measure_text(text, size_px, max_width)
    }
    /// Draw text with its top-left at (x, y), wrapped at `max_width` when given; right-to-left text
    /// is aligned to the right edge of `max_width`, as in Android's default start alignment.
    fn draw_text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        size_px: f32,
        argb: u32,
        max_width: Option<f32>,
    );
    /// Draw text in a chosen face. The default implementation ignores the face. The arguments are
    /// draw_texts own plus the face, which is why the count is one over the lints limit.
    #[allow(clippy::too_many_arguments)]
    fn draw_text_face(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        size_px: f32,
        argb: u32,
        max_width: Option<f32>,
        face: Face,
    ) {
        let _ = face;
        self.draw_text(text, x, y, size_px, argb, max_width);
    }
    /// The pen position after `text`, in pixels: where a caret at the end of it sits. Android's
    /// `Layout.getPrimaryHorizontal(offset)` is this number, and it is not the ink width
    /// `measure_text` reports. The default implementation falls back to that ink width.
    fn caret_offset(&mut self, text: &str, size_px: f32, face: Face) -> f32 {
        let _ = face;
        self.measure_text(text, size_px, None).width
    }
    /// Premultiplied BGRA, row-major, `width * 4` bytes per row: what StretchDIBits wants.
    fn pixels_bgra(&mut self) -> Vec<u8>;
    fn encode_png(&mut self) -> Vec<u8>;
}

/// Which face a text run is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Face {
    /// The renderer's normal family list: Latin, Arabic, emoji fallback.
    #[default]
    Default,
    /// The monospace face, for `android:typeface="monospace"`.
    Monospace,
}
