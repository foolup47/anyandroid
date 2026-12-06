package android.widget;

import android.content.Context;
import android.view.View;

/**
 * Simplified SeekBar (written for AnyAndroid, not copied from AOSP): a bar the user drags between 0
 * and max. Progress and max are fields. Nothing draws it and no drag reaches it, so the change
 * listener throws a named message and is listed in compat/tracker.json. The node exists so that a
 * layout containing a SeekBar inflates instead of stopping on a missing class.
 */
public class SeekBar extends View {
    /** What the listener hears. Declared so an app that implements it compiles and links. */
    public interface OnSeekBarChangeListener {
        void onProgressChanged(SeekBar seekBar, int progress, boolean fromUser);

        void onStartTrackingTouch(SeekBar seekBar);

        void onStopTrackingTouch(SeekBar seekBar);
    }

    private int progress;
    private int max = 100;

    public SeekBar(int handle) {
        super(handle);
    }

    public SeekBar(Context context) {
        super(context);
    }

    /** AnyAndroid internal: a SeekBar is its own node kind in the host's view tree. */
    protected int viewKind() {
        return WidgetKinds.KIND_SEEK_BAR;
    }

    public int getProgress() {
        return progress;
    }

    public void setProgress(int value) {
        progress = value;
    }

    public int getMax() {
        return max;
    }

    public void setMax(int value) {
        max = value;
    }

    public void setOnSeekBarChangeListener(OnSeekBarChangeListener listener) {
        throw new UnsupportedOperationException(
                "android.widget.SeekBar#setOnSeekBarChangeListener is not implemented in AnyAndroid (needs drag input in the host view tree)");
    }
}
