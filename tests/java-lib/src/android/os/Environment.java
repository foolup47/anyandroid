package android.os;

import java.io.File;

/**
 * Environment (written for AnyAndroid from the public API documentation). Only the two members the
 * editor references.
 */
public class Environment {
    /**
     * The path the app sees. IO on it goes to the sandbox directory the host was given
     * (docs/DECISIONS.md entry 40); the same path is the mount in crates/vm/src/files.rs.
     */
    public static File getExternalStorageDirectory() {
        return new File("/storage/emulated/0");
    }

    /**
     * True: on a desktop host the process already has the user's file access, so there is no
     * permission to ask for. Our choice, not measured (docs/DECISIONS.md entry 40).
     */
    public static boolean isExternalStorageManager() {
        return true;
    }
}
