package android.text;

/**
 * Layout (written for AnyAndroid from the public API documentation). The host lays text out with
 * Skia inside its own view tree and does not hand a line table to Java, so every query here says it
 * is not implemented. Nothing constructs a Layout: TextView.getLayout throws for the same reason.
 */
public abstract class Layout {
    Layout() {
    }

    public abstract int getLineStart(int line);

    public final int getLineEnd(int line) {
        throw new UnsupportedOperationException(
                "android.text.Layout#getLineEnd is not implemented in AnyAndroid (the host keeps text layout in its view tree, not as a line table in Java)");
    }

    public final int getLineBaseline(int line) {
        throw new UnsupportedOperationException(
                "android.text.Layout#getLineBaseline is not implemented in AnyAndroid (the host keeps text layout in its view tree, not as a line table in Java)");
    }

    public int getLineForOffset(int offset) {
        throw new UnsupportedOperationException(
                "android.text.Layout#getLineForOffset is not implemented in AnyAndroid (the host keeps text layout in its view tree, not as a line table in Java)");
    }

    public int getLineForVertical(int vertical) {
        throw new UnsupportedOperationException(
                "android.text.Layout#getLineForVertical is not implemented in AnyAndroid (the host keeps text layout in its view tree, not as a line table in Java)");
    }

    public int getOffsetForHorizontal(int line, float horiz) {
        throw new UnsupportedOperationException(
                "android.text.Layout#getOffsetForHorizontal is not implemented in AnyAndroid (the host keeps text layout in its view tree, not as a line table in Java)");
    }
}
