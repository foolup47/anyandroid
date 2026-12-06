//! The width of an empty string (docs/DECISIONS.md entry 50).
//!
//! Skia's paragraph reports the longest line of an empty paragraph as the most negative float,
//! about -3.4e38. `measure_text` passed that through, a wrap_content view turned it into
//! `i32::MIN + padding`, and the view measured a width of 0 or less whatever its padding was. The
//! editor's count TextView is empty until the app sets its text, so it measured 0 wide.
//! Written from the meaning of a width: no oracle, and none is needed for "not negative".

use anyandroid_ui::skia::SkiaRenderer;
use anyandroid_ui::Renderer;
use std::path::PathBuf;

fn renderer() -> SkiaRenderer {
    let fonts = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts");
    SkiaRenderer::new(100, 100, &fonts).expect("fonts: run scripts/fetch-fonts.sh")
}

#[test]
fn an_empty_string_is_zero_wide_not_negative() {
    let mut r = renderer();
    for max in [None, Some(328.0f32)] {
        let m = r.measure_text("", 14.0, max);
        assert_eq!(m.width, 0.0, "empty string, max_width {max:?}");
        assert!(
            m.height > 0.0,
            "an empty line still has a height: {}",
            m.height
        );
    }
}

#[test]
fn a_string_with_text_keeps_a_positive_width() {
    let mut r = renderer();
    let m = r.measure_text("x", 14.0, Some(328.0));
    assert!(m.width > 0.0 && m.width < 30.0, "{}", m.width);
}
