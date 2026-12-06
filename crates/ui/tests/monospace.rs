//! The monospace face (docs/DECISIONS.md entry 73).
//!
//! The editor's own layout asks for `android:typeface="3"` (monospace). A device resolves that to the
//! family `monospace`, which AOSP `data/fonts/fonts.xml` maps to DroidSansMono.ttf; we bundle Roboto
//! Mono and draw that. These tests say what our side does: the typeface value maps to the monospace
//! face, the bundled file is really the one that answers, and its advances are monospaced.

use anyandroid_ui::renderer::Face;
use anyandroid_ui::skia::SkiaRenderer;
use anyandroid_ui::view::face_for_typeface;
use anyandroid_ui::Renderer;
use std::path::PathBuf;

fn fonts() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts")
}

fn renderer() -> SkiaRenderer {
    SkiaRenderer::new(200, 40, &fonts()).expect("fonts: run scripts/fetch-fonts.sh")
}

#[test]
fn typeface_three_is_the_monospace_face_and_the_others_are_not() {
    assert_eq!(face_for_typeface(3), Face::Monospace, "monospace");
    for other in [0, 1, 2] {
        assert_eq!(
            face_for_typeface(other),
            Face::Default,
            "typeface {other} has no bundled face, so it draws in the default one"
        );
    }
}

#[test]
fn the_bundled_monospace_file_is_the_one_that_answers() {
    let mut r = renderer();
    // Roboto Mono's hhea is 2146/-555/0 per 2048 units: 18.4639 at 14px, which the pin rounds to 18.
    // Roboto's is 16.4062, which rounds to 16. A family that does not resolve falls back to Roboto,
    // so the two numbers tell a real resolution from a fallback.
    let mono = r.measure_text_face("A", 14.0, None, Face::Monospace);
    let default = r.measure_text_face("A", 14.0, None, Face::Default);
    let fallback = r.measure_text_family("A", 14.0, &["NoSuchFamilyAnyAndroidProbe"]);
    // Printed before it is asserted, because the run is what carries these numbers to a reader
    // (docs/DECISIONS.md entries 77 and 79).
    eprintln!(
        "monospace: line heights at 14px, bundled={} default={} impossible_name={}",
        mono.height, default.height, fallback.1
    );
    assert_eq!(mono.height, 18.0, "the monospace face's line height");
    assert_eq!(default.height, 16.0, "the default face's line height");
    assert_eq!(
        fallback.1, 16.0,
        "an impossible family falls back to Roboto, so 18 is our own file answering"
    );
}

#[test]
fn the_monospace_face_gives_every_character_the_same_advance() {
    let mut r = renderer();
    let narrow = r.caret_offset("iiii", 14.0, Face::Monospace);
    let wide = r.caret_offset("WWWW", 14.0, Face::Monospace);
    assert_eq!(
        narrow, wide,
        "four narrow and four wide characters advance alike"
    );
    // The same two strings in the default face do not: that is what makes this a test of the face
    // rather than of the strings.
    let narrow_default = r.caret_offset("iiii", 14.0, Face::Default);
    let wide_default = r.caret_offset("WWWW", 14.0, Face::Default);
    eprintln!(
        "monospace: advances, monospace iiii={narrow} WWWW={wide}, default iiii={narrow_default} WWWW={wide_default}"
    );
    assert!(
        wide_default > narrow_default,
        "the default face is proportional: {wide_default} against {narrow_default}"
    );
}
