package android.content;

/** Minimal Intent: an action and extras are not implemented yet; only the shell exists so signatures link. */
public class Intent {
    private String action;

    public Intent() {
    }

    public Intent(String action) {
        this.action = action;
    }

    public String getAction() {
        return action;
    }
}
