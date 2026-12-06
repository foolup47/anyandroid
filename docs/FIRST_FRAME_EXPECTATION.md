# What the first frame should look like, written before the run

Written before any run produced a frame from the editor, so the image can be compared against a
prediction instead of being judged by whether it is non-empty.

`--frame-out` keeps the **last** frame, not the first: the row lets the app run for four seconds before
it closes, so any paint after the text is set lands in the same file. That makes a blank image a
stronger signal than "the document was not ready yet": it means either that no paint happened at all
(`blits 0`) or that a paint happened and drew nothing (blits above zero, zero non-white pixels). Those
are different bugs with different next steps, and the log says which one it is. A genuinely empty
document is only reachable if the app sets no text during those four seconds.

The tree is ScrollView > HorizontalScrollView > EditText. The root is laid out at the window size, so
its 8dp margins do not move it. The ScrollView's `fillViewport` stretches its single child to the
content box, and the HorizontalScrollView's does the same for the EditText, so the EditText should fill
the client area: one text node, 360x800 dp at 100% scale, at the top left. Expect a white window with
the editor's own text starting at the very top-left corner, drawn in Roboto at the 14sp default rather
than in the monospace face the layout asks for, with TOP gravity (which is where drawing already puts
it), no caret, no scrollbars, no selection, no padding beyond zero, and no clipping: anything wider than
the window runs off the right edge instead of being cut at it, because the offset is never applied and
nothing clips. If the app has set no text at all in the four seconds before it closes, the
expectation is a uniformly white last frame with zero non-white pixels and blits above zero, which would
mean the pipeline worked and the document was empty; a white frame with `blits 0` means no paint ever
reached the window, and a white frame with blits above zero and a document that should have had text
means the drawing produced nothing. The inflater's report line and `host: skia frame ... 0 of ... pixels
not white` are what tell the three apart.
