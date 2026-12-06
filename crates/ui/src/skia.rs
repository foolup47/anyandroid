//! Skia CPU raster renderer: no GPU backend, text through Skia's `textlayout` (HarfBuzz + ICU) so
//! Arabic shaping and right-to-left order work from the first TextView. Fonts are the bundled
//! ones (see scripts/fetch-fonts.sh), never the system fonts, so measurements are the same everywhere.

use crate::renderer::{Face, Rect, Renderer, TextMetrics};
use skia_safe::textlayout::{
    FontCollection, Paragraph, ParagraphBuilder, ParagraphStyle, RectHeightStyle, RectWidthStyle,
    TextAlign, TextDirection, TextStyle, TypefaceFontProvider,
};
use skia_safe::{
    surfaces, AlphaType, Color, ColorType, EncodedImageFormat, FontMgr, ImageInfo, Paint, RRect,
    Surface,
};

/// Families in fallback order: Latin, Arabic, emoji.
pub const FAMILIES: [&str; 3] = ["Roboto", "Noto Sans Arabic", "Noto Emoji"];

/// The monospace face first, then the same fallbacks: what `android:typeface="monospace"` draws in
/// (docs/DECISIONS.md entry 73).
pub const MONOSPACE_FAMILIES: [&str; 4] =
    ["Roboto Mono", "Roboto", "Noto Sans Arabic", "Noto Emoji"];

/// The family list a face draws with.
fn families_for(face: Face) -> &'static [&'static str] {
    match face {
        Face::Default => &FAMILIES,
        Face::Monospace => &MONOSPACE_FAMILIES,
    }
}

pub struct SkiaRenderer {
    surface: Surface,
    fonts: FontCollection,
    size: (i32, i32),
    /// The bundled faces, with the line metrics each one's own `hhea` table states.
    faces: Vec<BundledFace>,
}

/// One bundled face: the family it was registered under, its own `hhea` metrics, and the typeface
/// itself so the renderer can ask which characters it covers.
struct BundledFace {
    family: &'static str,
    metrics: FaceMetrics,
    typeface: skia_safe::Typeface,
}

/// A face's own vertical metrics, in em units, taken from its `hhea` table.
///
/// `descent` is positive (the table stores it negative).
#[derive(Clone, Copy, Debug)]
struct FaceMetrics {
    ascent: f32,
    descent: f32,
    gap: f32,
}

impl FaceMetrics {
    /// The face's line height at `size_px`, rounded to a whole pixel.
    fn line_height_px(&self, size_px: f32) -> f32 {
        ((self.ascent + self.descent + self.gap) * size_px).round()
    }

    /// Where this face's baseline sits inside its own pinned line box, in pixels from the line's top.
    ///
    /// Entry 70 pinned the line's height and left the glyph's place inside that box to the text
    /// stack, which places it by the ascent and descent its font backend reports. That backend reads
    /// `hhea` on Linux and the `OS/2` win metrics on Windows, so the same 18px line put the glyph's
    /// top one row lower on Windows and `crates/ui/tests/caret.rs` failed there with 4 against 3
    /// (docs/DECISIONS.md entry 76). This is the same half-leading rule, from this face's own
    /// numbers, so both platforms draw the glyph on the same row.
    fn baseline_px(&self, size_px: f32) -> f32 {
        let ascent = self.ascent * size_px;
        let descent = self.descent * size_px;
        (self.line_height_px(size_px) - (ascent + descent)) / 2.0 + ascent
    }
}

/// The bytes of one SFNT table, by tag.
fn sfnt_table<'a>(bytes: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    let num_tables = u16::from_be_bytes([*bytes.get(4)?, *bytes.get(5)?]) as usize;
    for i in 0..num_tables {
        let rec = 12 + 16 * i;
        if bytes.get(rec..rec + 4)? == tag {
            let off = u32::from_be_bytes(bytes.get(rec + 8..rec + 12)?.try_into().ok()?) as usize;
            let len = u32::from_be_bytes(bytes.get(rec + 12..rec + 16)?.try_into().ok()?) as usize;
            return bytes.get(off..off.checked_add(len)?);
        }
    }
    None
}

/// Read a face's `hhea` metrics from its own bytes.
///
/// This is the table the device's text stack uses, and the one this build uses on Linux: FreeType
/// takes `hhea` unless the font sets `USE_TYPO_METRICS` (bit 7 of the `OS/2` table's `fsSelection`),
/// which the bundled Roboto does not (`fsSelection` is 0x0040). Windows' text stack instead takes
/// the `OS/2` win metrics, and for Roboto those are 1946/512 against `hhea`'s 1900/-500 per 2048
/// units, which at 14px is 16.80 against 16.41: a whole pixel of line height once rounded. Reading
/// the numbers here and handing the layout an explicit height keeps either backend's choice of
/// table out of a measurement (docs/DECISIONS.md entry 70).
fn read_face_metrics(bytes: &[u8]) -> Option<FaceMetrics> {
    let head = sfnt_table(bytes, b"head")?;
    let upem = u16::from_be_bytes([*head.get(18)?, *head.get(19)?]) as f32;
    if upem == 0.0 {
        return None;
    }
    let hhea = sfnt_table(bytes, b"hhea")?;
    let ascent = i16::from_be_bytes([*hhea.get(4)?, *hhea.get(5)?]) as f32;
    let descent = i16::from_be_bytes([*hhea.get(6)?, *hhea.get(7)?]) as f32;
    let gap = i16::from_be_bytes([*hhea.get(8)?, *hhea.get(9)?]) as f32;
    Some(FaceMetrics {
        ascent: ascent / upem,
        descent: -descent / upem,
        gap: gap / upem,
    })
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
        let mut faces: Vec<BundledFace> = Vec::new();
        for (file, family) in [
            ("Roboto.ttf", FAMILIES[0]),
            ("NotoSansArabic.ttf", FAMILIES[1]),
            ("NotoEmoji.ttf", FAMILIES[2]),
            ("RobotoMono.ttf", MONOSPACE_FAMILIES[0]),
        ] {
            let path = font_dir.join(file);
            let bytes =
                std::fs::read(&path).map_err(|_| FontError::Missing(path.display().to_string()))?;
            let tf = mgr
                .new_from_data(skia_safe::Data::new_copy(&bytes), None)
                .ok_or_else(|| FontError::Bad(path.display().to_string()))?;
            provider.register_typeface(tf.clone(), family);
            if let Some(metrics) = read_face_metrics(&bytes) {
                faces.push(BundledFace {
                    family,
                    metrics,
                    typeface: tf,
                });
            }
        }
        let mut fonts = FontCollection::new();
        // Only the bundled fonts: no system font manager, so nothing depends on the machine.
        fonts.set_asset_font_manager(Some(provider.into()));
        Ok(SkiaRenderer {
            surface,
            fonts,
            size: (width, height),
            faces,
        })
    }

    /// The bundled face that answers for this text, when the text is a single face: the first family
    /// in the list, and only if it covers every non-space character in the text.
    ///
    /// Only such a paragraph is pinned, in height and in baseline. When any character falls through to
    /// another bundled face the line holds two faces and its height is left to the text stack: Skia
    /// scales each run's ascent and descent to the pinned height using that run's own metrics, so a
    /// second face on the line takes the line past the pinned number (Roboto's 16 and Noto Sans
    /// Arabic's 30 at 14px measured 34 together, against 30 from the stack's own metrics). Pinning
    /// only the single-face case keeps this to the number it was meant to fix (docs/DECISIONS.md
    /// entry 70).
    fn pinned_face(&self, text: &str, families: &[&str]) -> Option<&BundledFace> {
        // The face that answers, not the face that was asked for. When the first requested family is
        // not one we bundle, the stack falls back to the first family the collection holds, which is
        // the first bundled one, and that face's numbers are the ones that decide the line: entry 69
        // measured it, an impossible family name gives Roboto's numbers. Taking the requested family
        // and giving up on a miss left exactly that paragraph unpinned, so its line height came from
        // the platform's table after all - 16 on Linux, 17 on Windows (docs/DECISIONS.md entry 78).
        let primary = self
            .faces
            .iter()
            .find(|f| families.first() == Some(&f.family))
            .or_else(|| self.faces.first())?;
        for c in text.chars() {
            if c.is_whitespace() {
                continue;
            }
            if primary.typeface.unichar_to_glyph(c as i32) == 0 {
                return None;
            }
        }
        Some(primary)
    }

    /// The line height this paragraph gets, in pixels, from that face's own `hhea` table.
    fn pinned_line_height_px(&self, text: &str, size_px: f32, families: &[&str]) -> Option<f32> {
        Some(
            self.pinned_face(text, families)?
                .metrics
                .line_height_px(size_px),
        )
    }

    /// A laid-out paragraph, with the distance its baseline has to move to sit where the face's own
    /// `hhea` table puts it. Every draw and every measurement of that baseline adds the shift, so the
    /// glyph's row is the same on every platform (docs/DECISIONS.md entries 70 and 76).
    fn paragraph(
        &mut self,
        text: &str,
        size_px: f32,
        argb: u32,
        max_width: Option<f32>,
        families: &[&str],
    ) -> (Paragraph, f32) {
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
        // Pin the line height from the faces' own tables, so no backend's choice of table reaches
        // the layout (docs/DECISIONS.md entry 70).
        if let Some(height) = self.pinned_line_height_px(text, size_px, families) {
            ts.set_height_override(true);
            ts.set_height(height / size_px);
        }
        ps.set_text_style(&ts);
        let mut b = ParagraphBuilder::new(&ps, self.fonts.clone());
        b.push_style(&ts);
        b.add_text(text);
        let mut p = b.build();
        p.layout(max_width.unwrap_or(100_000.0).max(1.0));
        let baseline_shift = match self.pinned_face(text, families) {
            Some(face) => face.metrics.baseline_px(size_px) - p.alphabetic_baseline(),
            None => 0.0,
        };
        (p, baseline_shift)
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
        let (mut p, _) = self.paragraph(text, size_px, 0xFF000000, None, families);
        (
            p.longest_line().max(0.0).ceil(),
            p.height(),
            p.unresolved_glyphs().unwrap_or(0),
        )
    }
}

impl SkiaRenderer {
    /// What the text stack resolved this text to, in one line, for the platform questions only a log
    /// can settle (docs/DECISIONS.md entry 77): the face that answered, the hinting, edging, subpixel
    /// and metric flags the paragraph's own font carries, and whether this Skia build has FreeType at
    /// all.
    ///
    /// The last one decides whether two platforms can rasterize a glyph identically. The scaler
    /// belongs to the font manager the build provides, not to anything this crate sets: the paragraph
    /// API exposes no hinting or edging control, and on a build without FreeType the typeface made
    /// from our own bytes is still scaled by the platform's own rasterizer.
    pub fn text_stack_report(&mut self, text: &str, size_px: f32, face: Face) -> String {
        let (p, _) = self.paragraph(text, size_px, 0xFF000000, None, families_for(face));
        let fonts = p.get_fonts();
        let f = &fonts[0].font;
        format!(
            "typeface={} hinting={:?} edging={:?} subpixel={} linear_metrics={} freetype_in_build={}",
            f.typeface().family_name(),
            f.hinting(),
            f.edging(),
            f.is_subpixel(),
            f.is_linear_metrics(),
            FontMgr::custom_empty().is_some(),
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
        let (mut p, baseline_shift) =
            self.paragraph(text, size_px, 0xFF000000, max_width, &FAMILIES);
        TextMetrics {
            // longest_line is the ink-box width; max_intrinsic_width would ignore wrapping. It is
            // about -3.4e38 for an empty paragraph, so it is clamped (docs/DECISIONS.md entry 50).
            width: p.longest_line().max(0.0).ceil(),
            height: p.height(),
            baseline: p.alphabetic_baseline() + baseline_shift,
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
        let (p, baseline_shift) = self.paragraph(text, size_px, argb, max_width, &FAMILIES);
        p.paint(self.surface.canvas(), (x, y + baseline_shift));
    }

    fn measure_text_face(
        &mut self,
        text: &str,
        size_px: f32,
        max_width: Option<f32>,
        face: Face,
    ) -> TextMetrics {
        if face == Face::Default {
            return self.measure_text(text, size_px, max_width);
        }
        let (mut p, baseline_shift) =
            self.paragraph(text, size_px, 0xFF000000, max_width, families_for(face));
        TextMetrics {
            width: p.longest_line().max(0.0).ceil(),
            height: p.height(),
            baseline: p.alphabetic_baseline() + baseline_shift,
            rtl: is_rtl(text),
            unresolved_glyphs: p.unresolved_glyphs().unwrap_or(0),
        }
    }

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
        if face == Face::Default {
            return self.draw_text(text, x, y, size_px, argb, max_width);
        }
        let (p, baseline_shift) =
            self.paragraph(text, size_px, argb, max_width, families_for(face));
        p.paint(self.surface.canvas(), (x, y + baseline_shift));
    }

    /// Where the pen stops after `text`, from the paragraph's own text boxes: the right edge of the
    /// range measured with the widest width, which is the advance and not the ink.
    fn caret_offset(&mut self, text: &str, size_px: f32, face: Face) -> f32 {
        let chars = text.chars().count();
        if chars == 0 {
            return 0.0;
        }
        let (p, _) = self.paragraph(text, size_px, 0xFF000000, None, families_for(face));
        let rects = p.get_rects_for_range(0..chars, RectHeightStyle::Tight, RectWidthStyle::Max);
        rects.iter().map(|b| b.rect.right).fold(0.0_f32, f32::max)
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
