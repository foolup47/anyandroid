package java.io;

/**
 * The host's side of File: natives that answer for an absolute canonical Android path and refuse
 * anything outside the sandbox (crates/vm/src/files.rs). Package-private: the framework has no such
 * class, and File is the only caller.
 */
final class HostFiles {
    private HostFiles() {
    }

    /** 0 nothing there (or refused), 1 a file, 2 a directory. */
    static native int stat(String path);

    static native boolean canRead(String path);

    static native long lastModified(String path);

    static native long length(String path);

    static native boolean delete(String path);

    static native boolean mkdirs(String path);

    /** The names in a directory, sorted, or null when it is not a readable directory. */
    static native String[] list(String path);
}
