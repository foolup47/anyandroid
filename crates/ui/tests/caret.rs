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
    let (n, (_, _, x1, _)) = ink(&editor(false), &mut r);
    // The glyph's own ink stops where the glyph does; nothing is drawn past it.
    assert!(n > 0, "the character drew nothing");
    assert_eq!(
        x1, 7,
        "an unfocused editor's ink ends at the glyph ({x1}); a caret would reach further right"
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

    // Printed before it is asserted, so the numbers a reader of docs/DECISIONS.md entry 76 sees come
    // out of a log (run with -- --nocapture) and not out of the assertion alone.
    eprintln!(
        "caret: advance={advance} line_height={} baseline={} glyph_ink={} px box={:?} focused_ink={} px box={:?}",
        m.height,
        m.baseline,
        text_only.0,
        (text_only.1 .2, text_only.1 .1, text_only.1 .3),
        focused.0,
        (focused.1 .2, focused.1 .1, focused.1 .3)
    );
    assert_eq!(
        (text_only.1 .2, text_only.1 .1, text_only.1 .3),
        (7, 3, 13),
        "the glyph's ink box before the caret is added: right edge, top, bottom"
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
