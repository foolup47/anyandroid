package android.content;

import android.net.Uri;
import java.util.ArrayList;

/** Minimal Intent: an action, categories and data. Extras and flags are not implemented. */
public class Intent {
    private String action;
    private Uri data;
    private final ArrayList<String> categories = new ArrayList<String>();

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

    public Intent setAction(String action) {
        this.action = action;
        return this;
    }

    public Intent addCategory(String category) {
        if (!categories.contains(category)) {
            categories.add(category);
        }
        return this;
    }

    /** What the host launched with: action, categories, data. Package-private: not framework API. */
    String describeLaunch() {
        StringBuilder sb = new StringBuilder();
        sb.append("action=").append(action).append(" categories=[");
        for (int i = 0; i < categories.size(); i++) {
            if (i > 0) {
                sb.append(", ");
            }
            sb.append(categories.get(i));
        }
        sb.append("] data=").append(data == null ? "none" : data.toString());
        return sb.toString();
    }
}
