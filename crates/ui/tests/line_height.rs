//! The line height a paragraph gets, from the requested face's own `hhea` table (entry 70).
//!
//! One line of 14px text measured 16px on Linux and 17px on Windows (entry 52), because each text
//! stack picked a different table out of the same file: FreeType takes `hhea` unless the font sets
//! `USE_TYPO_METRICS`, and the Windows stack takes the `OS/2` win metrics. The renderer now reads
//! `hhea` from the font file itself and hands the paragraph an explicit height, so the number no
//! longer depends on which table a backend would have picked.
//!
//! This test reads the same font file, works both numbers out for itself, checks that they disagree
//! (so a font that stopped qualifying fails loudly instead of passing quietly), and asserts the
//! measurement is the `hhea` one. The expected numbers are written from the tables, not from a
//! device: no Android oracle measures this line.

use anyandroid_ui::skia::SkiaRenderer;
use anyandroid_ui::Renderer;
use std::path::PathBuf;

fn root_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn table<'a>(font: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    let count = u16::from_be_bytes([*font.get(4)?, *font.get(5)?]) as usize;
    for i in 0..count {
        let rec = 12 + 16 * i;
        if font.get(rec..rec + 4)? == tag {
            let off = u32::from_be_bytes(font.get(rec + 8..rec + 12)?.try_into().ok()?) as usize;
            let len = u32::from_be_bytes(font.get(rec + 12..rec + 16)?.try_into().ok()?) as usize;
            return font.get(off..off.checked_add(len)?);
        }
    }
    None
}

fn i16_at(bytes: &[u8], at: usize) -> i16 {
    i16::from_be_bytes([bytes[at], bytes[at + 1]])
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([bytes[at], bytes[at + 1]])
}

/// The line height `hhea` states, and the one `OS/2`'s win metrics state, in whole pixels.
fn stated_line_heights(font: &[u8], size_px: f32) -> (f32, f32) {
    let upem = u16_at(table(font, b"head").unwrap(), 18) as f32;
    let hhea = table(font, b"hhea").unwrap();
    let hhea_px = (i16_at(hhea, 4) as f32 - i16_at(hhea, 6) as f32 + i16_at(hhea, 8) as f32) / upem;
    let os2 = table(font, b"OS/2").unwrap();
    let win_px = (u16_at(os2, 74) as f32 + u16_at(os2, 76) as f32) / upem;
    ((hhea_px * size_px).round(), (win_px * size_px).round())
}

#[test]
fn the_line_height_is_the_hhea_one_at_every_size() {
    let font = std::fs::read(root_dir().join("assets/fonts/Roboto.ttf")).expect("Roboto.ttf");
    let fonts = root_dir().join("assets/fonts");
    let mut r = SkiaRenderer::new(360, 56, &fonts).expect("fonts: run scripts/fetch-fonts.sh");

    // Sizes where the two tables round to different pixels: that is what makes the assertion below
    // discriminate between them.
    for size in [14.0f32, 20.0] {
        let (hhea, win) = stated_line_heights(&font, size);
        assert_ne!(
            hhea, win,
            "the two tables agree at {size}px, so this test could not tell them apart"
        );
        let measured = r.measure_text("0", size, None).height;
        assert_eq!(
            measured, hhea,
            "at {size}px the paragraph measured {measured}, not the {hhea} hhea states (the OS/2 \
             win metrics would give {win})"
        );
    }
}

#[test]
fn two_lines_are_two_line_heights() {
    let fonts = root_dir().join("assets/fonts");
    let mut r = SkiaRenderer::new(360, 56, &fonts).expect("fonts: run scripts/fetch-fonts.sh");
    let one = r.measure_text("0", 14.0, None).height;
    let two = r.measure_text("0\n0", 14.0, None).height;
    assert_eq!(one, 16.0, "one line of 14px text");
    assert_eq!(two, 32.0, "two lines, not one");
}

#[test]
fn a_fallback_face_on_the_line_is_left_to_the_text_stack() {
    // Arabic resolves to the bundled Noto Sans Arabic, so the line carries two faces. Its height is
    // the stack's own number, not Roboto's pinned one (entry 70 says what that leaves unsettled).
    let fonts = root_dir().join("assets/fonts");
    let mut r = SkiaRenderer::new(360, 56, &fonts).expect("fonts: run scripts/fetch-fonts.sh");
    let arabic = r
        .measure_text("\u{645}\u{631}\u{62d}\u{628}\u{627}", 14.0, None)
        .height;
    assert!(
        arabic > 16.0,
        "Arabic measured {arabic}, which is Roboto's pinned height, so a fallback line was pinned"
    );
}
