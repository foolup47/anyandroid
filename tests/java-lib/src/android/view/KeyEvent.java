package android.view;

/**
 * Simplified KeyEvent (written for AnyAndroid from the public API documentation). Only what the host
 * needs to deliver one typed character: the action, the key code, and the character the key stands
 * for. A real KeyEvent carries a device id, a meta state, repeat counts and a character map; none of
 * that exists here yet, and the tracker does not claim it does.
 */
public class KeyEvent {
    public static final int ACTION_DOWN = 0;
    public static final int ACTION_UP = 1;
    public static final int KEYCODE_UNKNOWN = 0;

    private final int action;
    private final int code;
    private final int unicode;

    public KeyEvent(int action, int code) {
        this(action, code, 0);
    }

    public KeyEvent(int action, int code, int unicode) {
        this.action = action;
        this.code = code;
        this.unicode = unicode;
    }

    public final int getAction() {
        return action;
    }

    public final int getKeyCode() {
        return code;
    }

    /** The character this key produces, or 0 when it produces none. */
    public int getUnicodeChar() {
        return unicode;
    }
}
