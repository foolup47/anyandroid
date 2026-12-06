package android.content;

import android.net.Uri;

/** Minimal Intent: an action and extras are not implemented yet; only the shell exists so signatures link. */
public class Intent {
    private String action;
    private Uri data;

    public Intent() {
    }

    public Intent(String action) {
        this.action = action;
    }

    public String getAction() {
        return action;
    }

    /** The data this Intent carries. The harness launches with none, so this is null, truthfully (DECISIONS entry 41). */
    public Uri getData() {
        return data;
    }

    public Intent setData(Uri data) {
        this.data = data;
        return this;
    }
}
