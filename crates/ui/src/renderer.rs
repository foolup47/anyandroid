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
    /// Premultiplied BGRA, row-major, `width * 4` bytes per row: what StretchDIBits wants.
    fn pixels_bgra(&mut self) -> Vec<u8>;
    fn encode_png(&mut self) -> Vec<u8>;
}
