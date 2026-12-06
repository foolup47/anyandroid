//! M4 4b end to end on Linux: inflate the aapt2-built layout fixture from its APK, measure, lay out
//! and draw it with Skia CPU raster and the bundled fonts, then check geometry and pixels.
//!
//! Geometry expectations are worked out by hand from Android's documented rules: NO Android oracle.
//! The fixture itself (resources.arsc + compiled XML) is real aapt2 output.

use anyandroid_apk::arsc::{DeviceConfig, ResTable};
use anyandroid_apk::layout;
use anyandroid_ui::inflate::{inflate, Context};
use anyandroid_ui::skia::SkiaRenderer;
use anyandroid_ui::{Renderer, View, ViewKind};
use std::io::Read;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn apk() -> Vec<u8> {
    let hex = std::fs::read_to_string(root().join("crates/apk/tests/resfix.apk.hex")).unwrap();
    let hex: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
    (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

fn entry(name: &str) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(apk())).unwrap();
    let mut v = Vec::new();
    z.by_name(name).unwrap().read_to_end(&mut v).unwrap();
    v
}

const W: i32 = 360;
const H: i32 = 640;

fn build(device: &DeviceConfig, density: f32) -> (View, SkiaRenderer) {
    let table = ResTable::parse(&entry("resources.arsc")).unwrap();
    let lay = layout::parse(&entry("res/layout/main.xml")).unwrap();
    let mut view = inflate(
        &lay,
        &Context {
            theme_id: 0,
            notes: std::cell::RefCell::new(Vec::new()),
            report: std::cell::RefCell::new(Vec::new()),
            table: &table,
            device,
            density,
        },
    )
    .unwrap();
    let mut r = SkiaRenderer::new(
        (W as f32 * density) as i32,
        (H as f32 * density) as i32,
        &root().join("assets/fonts"),
    )
    .expect("fonts: run scripts/fetch-fonts.sh");
    let (pw, ph) = r.size();
    view.measure_and_layout(&mut r, pw, ph);
    (view, r)
}

#[test]
fn inflates_the_fixture_layout() {
    let (v, _) = build(&DeviceConfig::default(), 1.0);
    assert!(matches!(v.kind, ViewKind::LinearLayout { vertical: true }));
    assert_eq!(v.children.len(), 3);
    assert!(matches!(&v.children[1].kind, ViewKind::Button { text, .. } if text == "Hello"));
    // padding @dimen/pad = 16dp at density 1
    assert_eq!(v.padding, [16; 4]);
    // The ids from android:id="@+id/title" and "@+id/go".
    assert!(v.find_by_id(0x7f04_0001).is_some() && v.find_by_id(0x7f04_0000).is_some());
}

#[test]
fn geometry_follows_the_documented_rules() {
    let (v, _) = build(&DeviceConfig::default(), 1.0);
    assert_eq!((v.measured.0, v.measured.1), (W, H)); // match_parent x match_parent
    let (title, button, arabic) = (&v.children[0], &v.children[1], &v.children[2]);
    // Children start inside the 16px padding, stacked top to bottom, without gaps.
    assert_eq!(title.bounds.left, 16.0);
    assert_eq!(title.bounds.top, 16.0);
    assert_eq!(button.bounds.top, title.bounds.bottom);
    assert_eq!(arabic.bounds.top, button.bounds.bottom);
    // The Button is match_parent wide: the content width.
    assert_eq!(button.measured.0, W - 32);
    assert_eq!(button.bounds.width(), (W - 32) as f32);
    // Its weight (1.5, the only weighted child) takes all remaining height: the stack fills the
    // padded content height exactly.
    assert_eq!(arabic.bounds.bottom, (H - 16) as f32);
    // And it is at least the 48dp minimum.
    assert!(button.measured.1 >= 48);
    // wrap_content text is as wide as its shaped text, not the window.
    assert!(title.measured.0 > 0 && title.measured.0 < W - 32);
}

#[test]
fn density_scales_dp_and_sp() {
    let (v1, _) = build(&DeviceConfig::default(), 1.0);
    let (v2, _) = build(&DeviceConfig::default(), 2.0);
    assert_eq!(v1.padding, [16; 4]);
    assert_eq!(v2.padding, [32; 4]);
    let size = |v: &View| match &v.children[0].kind {
        ViewKind::TextView { size_px, .. } => *size_px,
        _ => unreachable!(),
    };
    assert_eq!((size(&v1), size(&v2)), (18.0, 36.0)); // 18sp
}

#[test]
fn landscape_picks_the_smaller_padding() {
    let land = DeviceConfig {
        landscape: true,
        ..DeviceConfig::default()
    };
    let (v, _) = build(&land, 1.0);
    assert_eq!(v.padding, [8; 4]); // values-land/more.xml: 8dp
}

#[test]
fn arabic_emoji_and_mixed_text_are_fully_covered_by_the_bundled_fonts() {
    let mut r = SkiaRenderer::new(100, 100, &root().join("assets/fonts"))
        .expect("fonts: run scripts/fetch-fonts.sh");
    for text in [
        "Hello",
        "مرحبا",
        "😀",
        "Hello مرحبا 😀 world",
        "مرحبا 😀 literal",
    ] {
        let m = r.measure_text(text, 18.0, None);
        assert_eq!(m.unresolved_glyphs, 0, "missing glyphs in {text:?}");
        assert!(m.width > 0.0 && m.height > 0.0, "{text:?}");
    }
    assert!(r.measure_text("مرحبا", 18.0, None).rtl);
    assert!(!r.measure_text("Hello مرحبا", 18.0, None).rtl);
    // Shaping changes measurement: the Arabic word is not just one glyph per code point wide.
    let joined = r.measure_text("بببب", 18.0, None).width;
    let single = r.measure_text("ب", 18.0, None).width;
    assert!(
        joined < single * 4.0,
        "joining forms should be narrower than 4 isolated letters ({joined} vs 4*{single})"
    );
}

fn ink(px: &[u8], w: i32, x0: i32, y0: i32, x1: i32, y1: i32, bg: [u8; 4]) -> usize {
    let mut n = 0;
    for y in y0.max(0)..y1 {
        for x in x0.max(0)..x1.min(w) {
            let i = ((y * w + x) * 4) as usize;
            if px[i..i + 4] != bg {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn drawing_puts_ink_where_the_views_are_and_nowhere_else() {
    let (v, mut r) = build(&DeviceConfig::default(), 1.0);
    r.clear(0xFFFFFFFF);
    v.draw(&mut r, 0.0, 0.0);
    let px = r.pixels_bgra();
    let white = [255, 255, 255, 255];
    let b = |i: usize| {
        (
            v.children[i].bounds.left as i32,
            v.children[i].bounds.top as i32,
            v.children[i].bounds.right as i32,
            v.children[i].bounds.bottom as i32,
        )
    };
    for i in [0usize, 2] {
        let (l, t, rr, bb) = b(i);
        assert!(
            ink(&px, W, l, t, rr, bb, white) > 50,
            "text view {i} drew nothing"
        );
    }
    // The button background is filled (gray), over most of its box.
    let (l, t, rr, bb) = b(1);
    assert!(ink(&px, W, l, t, rr, bb, white) as i32 > (rr - l) * (bb - t) / 2);
    // Nothing is drawn in the 16px margin around the content.
    assert_eq!(ink(&px, W, 0, 0, W, 16, white), 0);
    assert_eq!(ink(&px, W, 0, 0, 16, H, white), 0);
    // The first TextView uses @color/accent (#336699): that colour is on the canvas.
    let accent = px
        .chunks(4)
        .filter(|p| p[2] == 0x33 && p[1] == 0x66 && p[0] == 0x99)
        .count();
    assert!(accent > 20, "accent-coloured text pixels: {accent}");
    // Not a stale or empty frame: PNG encodes and is non-trivial. Written for a human to look at.
    let png = r.encode_png();
    assert!(png.len() > 1000 && &png[1..4] == b"PNG");
    let out = root().join("target/ui-sample.png");
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    std::fs::write(out, png).unwrap();
}

#[test]
fn rtl_text_is_right_aligned_in_its_box() {
    let mut r = SkiaRenderer::new(200, 60, &root().join("assets/fonts")).expect("fonts");
    r.clear(0xFFFFFFFF);
    r.draw_text("مرحبا", 0.0, 0.0, 20.0, 0xFF000000, Some(200.0));
    let px = r.pixels_bgra();
    let white = [255, 255, 255, 255];
    let left = ink(&px, 200, 0, 0, 100, 60, white);
    let right = ink(&px, 200, 100, 0, 200, 60, white);
    assert!(
        right > 0 && left == 0,
        "Arabic should start at the right edge (left {left}, right {right})"
    );
}
