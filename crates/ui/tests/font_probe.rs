//! What face a text measurement actually gets (docs/DECISIONS.md entry 52, the Windows finding).
//!
//! One line of 14px text measures 16px tall on Linux and 17px on Windows, which failed three tests
//! in bundle O2. This test asserts no metric. It prints what the renderer measures for four family
//! requests, the family name each bundled file carries inside itself, and the family names the
//! platform's own font manager offers, so a run on either platform says which world we are in:
//! the same face measured differently, or a different face served.
//!
//! What it does not print: the face a paragraph resolved to. skia-safe 0.158 exposes no resolved
//! typeface from a `Paragraph`, so that link stays a reading, not a measurement.

use anyandroid_ui::skia::SkiaRenderer;
use skia_safe::FontMgr;
use std::path::PathBuf;

fn root_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn print_what_each_family_request_measures() {
    let fonts = root_dir().join("assets/fonts");
    let mut r = SkiaRenderer::new(360, 56, &fonts).expect("fonts: run scripts/fetch-fonts.sh");

    println!("== bundled files, and the family name each carries");
    let mgr = FontMgr::new();
    for (file, family) in [
        ("Roboto.ttf", "Roboto"),
        ("NotoSansArabic.ttf", "Noto Sans Arabic"),
        ("NotoEmoji.ttf", "Noto Emoji"),
    ] {
        let path = fonts.join(file);
        let bytes = std::fs::read(&path).expect("font file");
        let tf = mgr
            .new_from_data(skia_safe::Data::new_copy(&bytes), None)
            .expect("typeface from file");
        println!(
            "registered as {family:?}: {file} says its own family is {:?}, {}",
            tf.family_name(),
            path.display()
        );
    }

    println!("== the platform font manager's families (the silent fallback)");
    let names: Vec<String> = mgr.family_names().take(12).collect();
    println!("first {} of them: {:?}", names.len(), names);

    println!("== measured through the renderer at 14px");
    for (label, families) in [
        ("registered Roboto", vec!["Roboto"]),
        ("framework sans-serif", vec!["sans-serif"]),
        ("impossible name", vec!["NoSuchFamilyAnyAndroidProbe"]),
        (
            "our three families",
            vec!["Roboto", "Noto Sans Arabic", "Noto Emoji"],
        ),
    ] {
        for text in ["0", "0\n0"] {
            let (w, h, unresolved) = r.measure_text_family(text, 14.0, &families);
            println!("{label} / {text:?}: w={w} h={h} unresolved={unresolved}");
            assert!(h > 0.0, "{label} / {text:?} measured a height of {h}");
        }
    }
}
