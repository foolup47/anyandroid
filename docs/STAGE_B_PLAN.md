# Stage B plan: layout and a first frame

Written before any Stage B code, so it can be decided on rather than reviewed after the fact. No code
in this document beyond naming the pieces.

## 1. What exists today in the paint path

- `crates/ui/src/renderer.rs`: the `Renderer` trait a view draws through. `clear`, `fill_rect`,
  `measure_text`, `draw_text` (shaping and wrapping, right-to-left aware), `pixels_bgra` (premultiplied
  BGRA, row-major, what `StretchDIBits` wants), `encode_png`.
- `crates/ui/src/skia.rs`: the only implementation, Skia CPU raster, with the three bundled OFL fonts
  loaded from `assets/fonts` (`Roboto.ttf`, `NotoSansArabic.ttf`, `NotoEmoji.ttf`). Missing fonts are
  a loud error at construction, not at the first frame.
- `crates/ui/src/view.rs`: `measure` / `layout` / `draw` for `Plain`, `LinearLayout` (weights),
  `TextView`, `Button`, and now `ScrollView` (measured and laid out as a vertical container, offset
  never applied). `TextView`/`Button` draw through `Renderer::draw_text`.
- `crates/ui/src/bridge.rs`: `UiState::frame(width, height)` clears to white, draws the root, and
  returns pixels; it returns `None` unless `dirty` is set, so a window is not repainted in a loop.
  `inflate` and `set_text` set `dirty`.
- `crates/platform/src/win32.rs`: the window. WM_PAINT blits the last frame with `StretchDIBits`
  (around line 167 to 200) and counts WM_PAINT, blits, scanlines, readback comparisons and non-white
  pixels (summary printed around line 520). The frame is fetched and `InvalidateRect` called when the
  fetch returns `Some` (around line 380 to 407), so a dirty tree is what produces a paint.
- `crates/cli/src/main.rs`: `ui_for_apk` (line ~726) builds the `Bridge` with the APK's resource table,
  its layout loader and a `SkiaRenderer` at the window size with `--fonts`. `WindowedApp::on_created`
  launches the activity, then pumps; `view_frame` (line ~147) logs the first three frames with a
  non-white pixel count.
- Probes that already draw: `anyandroid render-layout` (CLI, offline, PNG out) and
  `crates/ui/tests/render.rs` (inflate the aapt2 fixture, measure, lay out, draw, assert geometry and
  pixels).

## 2. Is the probe the same path the editor would take?

Mostly yes, and that is worth knowing before writing anything:

- Same inflater (`inflate::inflate`), same tree types, same measure/layout/draw, same `SkiaRenderer`,
  same fonts, same `pixels_bgra` output.
- Different in two ways: who calls `frame()` (the probe once, offline, from a PNG request; the window
  path from WM_PAINT-driven invalidation), and where the size and density come from (probe flags
  versus the real window and `WM_DPICHANGED`).
- The probe does not exercise the VM side at all: `Activity.setContentView` reaching `Bridge::inflate`
  through a native, and the app's own layout rather than the fixture's.

So the probe proves the paint code can put text pixels in a surface. It does not prove the editor's
tree ever gets laid out, and it says nothing about the paint trigger.

## 3. What a text-bearing view needs to put pixels in the client area

1. A node in the tree, from `setContentView` reaching `Bridge::inflate`. **Present.** The editor now
   gets this far (layout `0x7f060001` inflates) and then stops on a class the inflater does not know.
2. A tag the inflater knows. **Missing for whatever the editor's layout contains next**, which the run
   will name. This is the wall the last run found, and it is not a paint problem.
3. A measured and laid-out subtree, so bounds are non-zero. **Present for inflated trees**
   (`relayout` runs after `inflate`); **missing for code-built children** (Stage A deliberately lays
   nothing out).
4. A size, colour and font for the text. **Present**: 14sp default, black, bundled fonts, `draw_text`.
5. A clip for scrolling content. **Missing.** ScrollView's offset is a field nothing applies, so
   content is drawn where it lies, unclipped. Wrong pixels, not no pixels.
6. A paint trigger after the tree becomes dirty. **Present in shape** (frame fetch plus
   `InvalidateRect`), **unverified for the sequence** window created, activity sets content, first
   WM_PAINT. WM_PAINT 0 with a dirty tree would say the trigger is the gap.
7. Fonts on the runner. **Present** as long as the job passes `--fonts assets/fonts`; the binary fails
   loudly at startup otherwise.

## 4. The smallest change that could produce non-zero WM_PAINT and blits with the editor's layout

Two things, in this order:

1. The inflater covers the next tag the run names. One `match` arm and one `ViewKind` if it is a
   container or a text view, and a named message stays for everything else. No paint work.
2. Nothing else, unless the run shows WM_PAINT 0 with a dirty tree. In that case the fix is to
   invalidate the window once after the activity's content is set, which is one call in the CLI's
   `on_created`/`tick`, not a paint change.

That is the whole of it: the paint path can already draw text, so the first frame is gated on the
inflater reaching the end of the editor's layout, and possibly on the paint trigger firing once.

If the trigger is the gap, the invalidation is its own stage: the tree inflates completely, nothing is
missing, and WM_PAINT is still 0. It gets its own bundle with the call named and the reason it belongs
in the CLI rather than in the paint path written down, so a green run afterwards can say which of the
two changes did it.

Pixels will still be wrong in known ways: no scroll offset, no clipping, no ellipsize, no pressed
state, no drawables. A non-zero blit count with wrong pixels is still the measurement M5 needs, and it
must be reported as "wrong pixels", never as "drawn correctly".

## 5. What I would refuse to fake

- A placeholder rectangle or a clear-to-grey in place of the app's own content, counted as a frame.
- Counting WM_PAINT or a non-`None` frame as "drew", when no scanlines were copied.
- Synthesising a tree from the layout XML when the activity's own `setContentView` failed, so that a
  paint happens without the app having asked for one.
- Removing or relaxing the "frame is None" log, or the non-white pixel count, to make a run look
  green.
- Drawing text with a font that is not the one the view asked for, or a default font substituted
  silently when the bundled fonts are missing.
- Reporting a frame from `render-layout` (offline, fixture layout) as evidence about the editor's
  window.
- Saving a frame as an artifact and then describing it in prose without anyone having looked at the
  pixels. A saved image nobody opened is not evidence. The first frame the editor produces is kept as
  an image and looked at before anything is claimed about it.

## 6. What each step would be judged by

| Step | Judged by |
| --- | --- |
| Inflater covers the next tag | row 2 gets past it; the next stop, if any, is named in the same shape as `view class not implemented in AnyAndroid: ScrollView` |
| Paint trigger | WM_PAINT > 0, blits > 0, scanlines > 0 in the paint summary |
| A real frame | non-white pixels > 0 in the frame, with the count reported and the known-wrong list attached |
| Nothing at all | the run's own numbers, quoted, with what was built, run under Wine and tried on real Windows kept apart |
