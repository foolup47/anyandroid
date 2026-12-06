//! The caret a focused editor draws (docs/DECISIONS.md entry 72).
//!
//! The geometry is the framework's, read from AOSP `core/java/android/widget/Editor.java`
//! (`updateCursorPosition`: the caret sits at `layout.getPrimaryHorizontal(offset)` and runs from
//! the line's top to its bottom) and from `core/res/res/drawable/text_cursor_material.xml`, which
//! Theme.Material names as `textCursorDrawable`: a 2dp bar inside a 2dp inset.
//!
//! These tests build the editor view directly and draw it, so they say what our draw path does with
//! a focus flag. They do not say a device would show the caret in this frame: a device's caret
//! blinks (entry 72 says what we draw instead).
//!
//! What is asserted here is the layout: the line's height, the pen position, the baseline, the
//! caret's box and the area it adds, and the glyph's right edge and bottom. What is printed and not
//! asserted is how much ink the rasterizer lays down and on which rows, because that belongs to the
//! font scaler the platform's Skia build carries and not to anything this crate sets (entry 77).

use anyandroid_ui::renderer::{Face, Rect};
use anyandroid_ui::skia::SkiaRenderer;
use anyandroid_ui::view::{View, ViewKind};
use anyandroid_ui::Renderer;
use std::path::PathBuf;

const W: i32 = 200;
const H: i32 = 40;
const SIZE: f32 = 14.0;

fn fonts() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts")
}

/// The editor as the app's own layout inflates it: an EditText asking for monospace (entry 73).
fn editor(focused: bool) -> View {
    let mut v = View::new(
        ViewKind::EditText {
            text: "A".to_string(),
            size_px: SIZE,
            color: 0xFF00_0000,
        },
        1.0,
    );
    v.bounds = Rect {
        left: 0.0,
        top: 0.0,
        right: W as f32,
        bottom: H as f32,
    };
    v.measured = (W, H);
    v.face = Face::Monospace;
    v.focused = focused;
    v
}

/// Draw `v` on white and answer the ink: pixel count, and the box those pixels occupy.
fn ink(v: &View, r: &mut SkiaRenderer) -> (usize, (i32, i32, i32, i32)) {
    r.clear(0xFFFF_FFFF);
    v.draw(r, 0.0, 0.0);
    let px = r.pixels_bgra();
    let (mut n, mut x0, mut y0, mut x1, mut y1) = (0usize, i32::MAX, i32::MAX, -1i32, -1i32);
    for y in 0..H {
        for x in 0..W {
            let i = ((y * W + x) * 4) as usize;
            if px[i] != 0xFF || px[i + 1] != 0xFF || px[i + 2] != 0xFF {
                n += 1;
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    (n, (x0, y0, x1, y1))
}

#[test]
fn an_unfocused_editor_draws_only_its_text() {
    let mut r = SkiaRenderer::new(W, H, &fonts()).expect("fonts: run scripts/fetch-fonts.sh");
    let (n, (_, _, x1, y1)) = ink(&editor(false), &mut r);
    let m = r.measure_text_face("A", SIZE, None, Face::Monospace);
    // The glyph's own ink stops where the glyph does; nothing is drawn past it.
    assert!(n > 0, "the character drew nothing");
    assert_eq!(
        x1, 7,
        "an unfocused editor's ink ends at the glyph ({x1}); a caret would reach further right"
    );
    assert_eq!(
        y1,
        m.baseline.floor() as i32 - 1,
        "the glyph sits on the baseline, so its last ink row is the row above it"
    );
}

#[test]
fn a_focused_editor_draws_the_caret_at_the_pen_position() {
    let mut r = SkiaRenderer::new(W, H, &fonts()).expect("fonts: run scripts/fetch-fonts.sh");
    let text_only = ink(&editor(false), &mut r);
    let focused = ink(&editor(true), &mut r);

    // The pen position comes from the renderer, the 2dp bar and its 2dp inset from the framework's
    // cursor drawable, and the line's box from the measured text (entry 72).
    let advance = r.caret_offset("A", SIZE, Face::Monospace);
    let m = r.measure_text_face("A", SIZE, None, Face::Monospace);
    let left = advance + 2.0;
    let right = left + 2.0;
    let top = 2.0;
    let bottom = m.height - 2.0;

    // Printed before anything is asserted, and the two numbers that belong to the rasterizer are
    // named as such rather than quietly dropped (docs/DECISIONS.md entry 77).
    eprintln!(
        "caret: advance={advance} line_height={} baseline={} glyph_ink={} px box={:?} focused_ink={} px box={:?}",
        m.height, m.baseline, text_only.0, text_only.1, focused.0, focused.1
    );
    eprintln!(
        "caret: not asserted, they are the scaler's: the glyph's top row and its ink count. Asserted: advance, line height, baseline, the glyph's right edge and bottom, the caret's box, and the caret adding exactly its own rectangle."
    );
    eprintln!("caret: {}", r.text_stack_report("A", SIZE, Face::Monospace));

    // The line and the pen. The face's own hhea is 2146/-555/0 per 2048, so 18.4639 at 14px, pinned
    // to 18; the half-leading rule puts the baseline at (18 - 18.466)/2 + 14.671 = 14.437988, and the
    // run printed that same number on Linux and on Windows.
    assert_eq!(m.height, 18.0, "the monospace face's pinned line height");
    assert_eq!(advance, 8.4, "the advance of \"A\" in the monospace face");
    assert!(
        (m.baseline - 14.437988).abs() < 1e-4,
        "the baseline inside the pinned line, from the face's own hhea: {}",
        m.baseline
    );

    // The glyph's place in that line: its right edge where the advance puts it, its bottom on the
    // baseline. Both numbers agree on Linux and on Windows (entry 77).
    assert_eq!(
        (text_only.1 .2, text_only.1 .3),
        (7, m.baseline.floor() as i32 - 1),
        "the glyph's ink box before the caret is added: right edge, bottom"
    );

    assert_eq!(
        focused.1 .2,
        right.ceil() as i32 - 1,
        "the caret's right edge is the pen position plus its 2dp width, inset 2dp"
    );
    assert_eq!(
        focused.1 .1, top as i32,
        "the caret starts 2dp below the line top"
    );
    assert_eq!(
        focused.1 .3,
        bottom.ceil() as i32 - 1,
        "and ends 2dp above the line bottom"
    );

    // Every pixel of that bar is ink, and it is the only ink the caret adds.
    let columns = (right.ceil() as i32) - (left.floor() as i32);
    let rows = (bottom.ceil() as i32) - (top as i32);
    assert_eq!(
        focused.0 - text_only.0,
        (columns * rows) as usize,
        "the caret adds exactly its own rectangle: {columns} columns by {rows} rows"
    );
}
