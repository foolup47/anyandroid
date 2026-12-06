# What the first frame should look like, written before the run

Written before any run produced a frame from the editor, so the image can be compared against a
prediction instead of being judged by whether it is non-empty.

`--frame-out` keeps the **last** frame, not the first: the row lets the app run for four seconds before
it closes, so any paint after the text is set lands in the same file. That makes a blank image a
stronger signal than "the document was not ready yet": it means either that no paint happened at all
(`blits 0`) or that a paint happened and drew nothing (blits above zero, zero non-white pixels). Those
are different bugs with different next steps, and the log says which one it is. A genuinely empty
document is only reachable if the app sets no text during those four seconds.

The window has two parts (docs/DECISIONS.md entry 29): a 56dp action bar strip across the top, and
the activity's content below it, starting at the bar's bottom edge. The bar is filled with the colour a
Material theme draws it in, `?android:attr/colorPrimary`, which for the dark `Theme.Material` the app
inherits is the documented `primary_material_dark` (#212121); that value is written from the
documentation, because this repository has no framework-res oracle yet, so a strip that is close to but
not exactly the platform's grey is expected and is not a bug in the tree.

Inside the content, the tree is ScrollView > HorizontalScrollView > EditText. The ScrollView's
`fillViewport` stretches its single child to the content box, and the HorizontalScrollView's does the
same for the EditText, so the EditText should fill the content area: one text node, 360x(800-56) dp at
100% scale, at the top left of the content. Expect a dark strip across the top, then a white text area
with the editor's own text starting at its top-left corner, drawn in Roboto at the 14sp default rather
than in the monospace face the layout asks for, with TOP gravity (which is where drawing already puts
it), no caret, no scrollbars, no selection, no padding beyond zero, and no clipping: anything wider
than the window runs off the right edge instead of being cut at it, because the offset is never applied
and nothing clips.

The bar also carries the app's custom view, `layout/custom`, inflated into the strip's content region.
It is a TextView with no text and no background, so it draws nothing and the strip looks uniform; a
custom view that paints would show inside the strip, not below it. A subtitle set by the app is stored
and not drawn (a custom view replaces it), so a missing subtitle in the strip is expected and is not a
drawing failure.

If the app has set no text at all in the four seconds before it closes, the expectation is a dark strip
over a uniformly white text area: zero non-white pixels below the strip, and the strip's own pixels
non-white. A white frame with `blits 0` means no paint ever reached the window; a white frame with
blits above zero and a document that should have had text means the drawing produced nothing; text
drawn under the strip, or a strip that covers the text, means the content was not measured into what
the bar leaves. The inflater's report line, the `host: skia frame ... N of ... pixels not white` line
and `platform: paint summary` are what tell these apart.
