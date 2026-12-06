//! Skia CPU raster renderer: no GPU backend, text through Skia's `textlayout` (HarfBuzz + ICU) so
//! Arabic shaping and right-to-left order work from the first TextView. Fonts are the bundled
//! ones (see scripts/fetch-fonts.sh), never the system fonts, so measurements are the same everywhere.

use crate::renderer::{Rect, Renderer, TextMetrics};
use skia_safe::textlayout::{
    FontCollection, Paragraph, ParagraphBuilder, ParagraphStyle, TextAlign, TextDirection,
    TextStyle, TypefaceFontProvider,
};
use skia_safe::{
    surfaces, AlphaType, Color, ColorType, EncodedImageFormat, FontMgr, ImageInfo, Paint, RRect,
    Surface,
};

/// Families in fallback order: Latin, Arabic, emoji.
pub const FAMILIES: [&str; 3] = ["Roboto", "Noto Sans Arabic", "Noto Emoji"];

pub struct SkiaRenderer {
    surface: Surface,
    fonts: FontCollection,
    size: (i32, i32),
}

#[derive(Debug)]
pub enum FontError {
    Missing(String),
    Bad(String),
}

impl std::fmt::Display for FontError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FontError::Missing(p) => {
                write!(f, "font file missing: {p} (run scripts/fetch-fonts.sh)")
            }
            FontError::Bad(p) => write!(f, "cannot load font: {p}"),
        }
    }
}

impl std::error::Error for FontError {}

/// First strong character decides the base direction (Unicode's rule P2/P3, simplified).
pub fn is_rtl(text: &str) -> bool {
    for c in text.chars() {
        let u = c as u32;
        if (0x0590..=0x08FF).contains(&u)
            || (0xFB1D..=0xFDFF).contains(&u)
            || (0xFE70..=0xFEFF).contains(&u)
        {
            return true;
        }
        if c.is_alphabetic() {
            return false;
        }
    }
    false
}

impl SkiaRenderer {
    /// `font_dir` holds Roboto.ttf, NotoSansArabic.ttf and NotoEmoji.ttf.
    pub fn new(
        width: i32,
        height: i32,
        font_dir: &std::path::Path,
    ) -> Result<SkiaRenderer, FontError> {
        let surface = surfaces::raster_n32_premul((width, height))
            .ok_or_else(|| FontError::Bad("surface".into()))?;
        let mgr = FontMgr::new();
        let mut provider = TypefaceFontProvider::new();
        for (file, family) in [
            ("Roboto.ttf", FAMILIES[0]),
            ("NotoSansArabic.ttf", FAMILIES[1]),
            ("NotoEmoji.ttf", FAMILIES[2]),
        ] {
            let path = font_dir.join(file);
            let bytes =
                std::fs::read(&path).map_err(|_| FontError::Missing(path.display().to_string()))?;
            let tf = mgr
                .new_from_data(skia_safe::Data::new_copy(&bytes), None)
                .ok_or_else(|| FontError::Bad(path.display().to_string()))?;
            provider.register_typeface(tf, family);
        }
        let mut fonts = FontCollection::new();
        // Only the bundled fonts: no system font manager, so nothing depends on the machine.
        fonts.set_asset_font_manager(Some(provider.into()));
        Ok(SkiaRenderer {
            surface,
            fonts,
            size: (width, height),
        })
    }

    fn paragraph(
        &mut self,
        text: &str,
        size_px: f32,
        argb: u32,
        max_width: Option<f32>,
        families: &[&str],
    ) -> Paragraph {
        let mut ps = ParagraphStyle::new();
        let rtl = is_rtl(text);
        ps.set_text_direction(if rtl {
            TextDirection::RTL
        } else {
            TextDirection::LTR
        });
        ps.set_text_align(TextAlign::Start);
        let mut ts = TextStyle::new();
        ts.set_font_size(size_px);
        ts.set_font_families(families);
        ts.set_color(Color::new(argb));
        ps.set_text_style(&ts);
        let mut b = ParagraphBuilder::new(&ps, self.fonts.clone());
        b.push_style(&ts);
        b.add_text(text);
        let mut p = b.build();
        p.layout(max_width.unwrap_or(100_000.0).max(1.0));
        p
    }
}

impl SkiaRenderer {
    /// Measure `text` with an explicit family list instead of [`FAMILIES`].
    ///
    /// The renderer measures with `FAMILIES` everywhere. This exists so a test can ask what a
    /// different family request measures, which is how the Linux-versus-Windows line-height
    /// difference was narrowed down (docs/DECISIONS.md entry 52). It returns
    /// `(width, height, unresolved_glyphs)` as `measure_text` does, unclamped width included.
    pub fn measure_text_family(
        &mut self,
        text: &str,
        size_px: f32,
        families: &[&str],
    ) -> (f32, f32, usize) {
        let mut p = self.paragraph(text, size_px, 0xFF000000, None, families);
        (
            p.longest_line().max(0.0).ceil(),
            p.height(),
            p.unresolved_glyphs().unwrap_or(0),
        )
    }
}

impl Renderer for SkiaRenderer {
    fn size(&self) -> (i32, i32) {
        self.size
    }

    fn clear(&mut self, argb: u32) {
        self.surface.canvas().clear(Color::new(argb));
    }

    fn fill_rect(&mut self, r: Rect, argb: u32, radius: f32) {
        let mut paint = Paint::default();
        paint.set_anti_alias(true);
        paint.set_color(Color::new(argb));
        let rect = skia_safe::Rect::new(r.left, r.top, r.right, r.bottom);
        self.surface
            .canvas()
            .draw_rrect(RRect::new_rect_xy(rect, radius, radius), &paint);
    }

    fn measure_text(&mut self, text: &str, size_px: f32, max_width: Option<f32>) -> TextMetrics {
        let mut p = self.paragraph(text, size_px, 0xFF000000, max_width, &FAMILIES);
        TextMetrics {
            // longest_line is the ink-box width; max_intrinsic_width would ignore wrapping. It is
            // about -3.4e38 for an empty paragraph, so it is clamped (docs/DECISIONS.md entry 50).
            width: p.longest_line().max(0.0).ceil(),
            height: p.height(),
            baseline: p.alphabetic_baseline(),
            rtl: is_rtl(text),
            unresolved_glyphs: p.unresolved_glyphs().unwrap_or(0),
        }
    }

    fn draw_text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        size_px: f32,
        argb: u32,
        max_width: Option<f32>,
    ) {
        let p = self.paragraph(text, size_px, argb, max_width, &FAMILIES);
        p.paint(self.surface.canvas(), (x, y));
    }

    fn pixels_bgra(&mut self) -> Vec<u8> {
        let (w, h) = self.size;
        let info = ImageInfo::new((w, h), ColorType::BGRA8888, AlphaType::Premul, None);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let ok = self
            .surface
            .read_pixels(&info, &mut buf, (w * 4) as usize, (0, 0));
        assert!(ok, "read_pixels failed");
        buf
    }

    fn encode_png(&mut self) -> Vec<u8> {
        let img = self.surface.image_snapshot();
        img.encode(None, EncodedImageFormat::PNG, None)
            .expect("png encode")
            .as_bytes()
            .to_vec()
    }
}
