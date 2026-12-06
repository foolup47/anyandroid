package android.text.style;

/**
 * BackgroundColorSpan (written for AnyAndroid from the public API documentation). It keeps its
 * colour. Nothing draws a span yet, so a text range marked with it shows no background.
 */
public class BackgroundColorSpan {
    private final int color;

    public BackgroundColorSpan(int color) {
        this.color = color;
    }

    public int getBackgroundColor() {
        return color;
    }
}
