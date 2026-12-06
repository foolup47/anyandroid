package java.io;

import java.util.ArrayList;

/**
 * java.io.File, written from the public API documentation and checked against a real JVM's path
 * behaviour (tests/java-lib/FileTest.java, run on a POSIX JVM by scripts/java-lib-test.sh). No
 * OpenJDK source is used.
 *
 * <b>Identity and IO are two things</b> (docs/DECISIONS.md entry 40). A File's identity is the
 * Android-style POSIX path it was built with: the separator is "/", the root is "/", and no host
 * path ever shows. The path logic below is explicit POSIX text handling, not java.nio.file.Path, so
 * it behaves the same on every host. IO goes through HostFiles with the canonical form of that path,
 * and the host answers only for paths under /storage/emulated/0, which it maps onto the sandbox
 * directory. Everything else answers as an empty place.
 *
 * Only the members the editor references are here, plus getParent, equals, hashCode and toString:
 * the last three are overrides of Object, and without them a File used as a key or in a string would
 * be wrong.
 */
public class File {
    public static final String separator = "/";

    /** What a relative path resolves against: Android's working directory is "/". */
    private static final String USER_DIR = "/";

    private final String path;

    public File(String pathname) {
        if (pathname == null) {
            throw new NullPointerException();
        }
        this.path = normalize(pathname);
    }

    public File(File parent, String child) {
        if (child == null) {
            throw new NullPointerException();
        }
        if (parent != null) {
            if (parent.path.length() == 0) {
                this.path = resolve("/", normalize(child));
            } else {
                this.path = resolve(parent.path, normalize(child));
            }
        } else {
            this.path = normalize(child);
        }
    }

    /** The path is already normalized. */
    private File(String normalized, boolean alreadyNormal) {
        this.path = normalized;
    }

    /** Collapses repeated separators and drops a trailing one (except for the root). */
    private static String normalize(String p) {
        int n = p.length();
        StringBuilder sb = new StringBuilder(n);
        char prev = 0;
        for (int i = 0; i < n; i++) {
            char c = p.charAt(i);
            if (c == '/' && prev == '/') {
                continue;
            }
            sb.append(c);
            prev = c;
        }
        int len = sb.length();
        if (len > 1 && sb.charAt(len - 1) == '/') {
            sb.setLength(len - 1);
        }
        return sb.toString();
    }

    private static String resolve(String parent, String child) {
        if (child.length() == 0) {
            return parent;
        }
        if (child.charAt(0) == '/') {
            if (parent.equals("/")) {
                return child;
            }
            return parent + child;
        }
        if (parent.equals("/")) {
            return parent + child;
        }
        return parent + "/" + child;
    }

    private int prefixLength() {
        return path.length() > 0 && path.charAt(0) == '/' ? 1 : 0;
    }

    public String getName() {
        int index = path.lastIndexOf('/');
        if (index < prefixLength()) {
            return path.substring(prefixLength());
        }
        return path.substring(index + 1);
    }

    public String getParent() {
        int index = path.lastIndexOf('/');
        int prefix = prefixLength();
        if (index < prefix) {
            if (prefix > 0 && path.length() > prefix) {
                return path.substring(0, prefix);
            }
            return null;
        }
        return path.substring(0, index);
    }

    public File getParentFile() {
        String p = getParent();
        if (p == null) {
            return null;
        }
        return new File(p, true);
    }

    public String getPath() {
        return path;
    }

    public boolean isAbsolute() {
        return prefixLength() == 1;
    }

    public String getAbsolutePath() {
        if (isAbsolute()) {
            return path;
        }
        return resolve(USER_DIR, path);
    }

    /**
     * The absolute path with "." and ".." removed. ".." at the root stays at the root. A real JVM also
     * resolves symbolic links; there are none here to resolve.
     */
    public String getCanonicalPath() throws IOException {
        return canonical();
    }

    /** getCanonicalPath without the IOException a real JVM may throw; nothing here can fail. */
    private String canonical() {
        String abs = getAbsolutePath();
        ArrayList<String> parts = new ArrayList<String>();
        int n = abs.length();
        int i = 0;
        while (i < n) {
            while (i < n && abs.charAt(i) == '/') {
                i++;
            }
            int start = i;
            while (i < n && abs.charAt(i) != '/') {
                i++;
            }
            if (i > start) {
                String seg = abs.substring(start, i);
                if (seg.equals(".")) {
                    continue;
                }
                if (seg.equals("..")) {
                    if (parts.size() > 0) {
                        parts.remove(parts.size() - 1);
                    }
                    continue;
                }
                parts.add(seg);
            }
        }
        if (parts.size() == 0) {
            return "/";
        }
        StringBuilder sb = new StringBuilder();
        for (int k = 0; k < parts.size(); k++) {
            sb.append('/').append(parts.get(k));
        }
        return sb.toString();
    }

    public File getCanonicalFile() throws IOException {
        return new File(canonical(), true);
    }

    // ----- IO: answered by the host for paths under the mount, an empty place for the rest ---------

    /** The path IO goes through, or null for the empty path, which names nothing. */
    private String io() {
        return path.length() == 0 ? null : canonical();
    }

    public boolean exists() {
        String p = io();
        return p != null && HostFiles.stat(p) != 0;
    }

    public boolean isDirectory() {
        String p = io();
        return p != null && HostFiles.stat(p) == 2;
    }

    public boolean isFile() {
        String p = io();
        return p != null && HostFiles.stat(p) == 1;
    }

    public boolean canRead() {
        String p = io();
        return p != null && HostFiles.canRead(p);
    }

    public long lastModified() {
        String p = io();
        return p == null ? 0L : HostFiles.lastModified(p);
    }

    public long length() {
        String p = io();
        return p == null ? 0L : HostFiles.length(p);
    }

    public boolean delete() {
        String p = io();
        return p != null && HostFiles.delete(p);
    }

    public boolean mkdirs() {
        String p = io();
        return p != null && HostFiles.mkdirs(p);
    }

    /** The files in a directory, sorted by name (the framework's order is unspecified), or null. */
    public File[] listFiles() {
        String p = io();
        String[] names = p == null ? null : HostFiles.list(p);
        if (names == null) {
            return null;
        }
        File[] out = new File[names.length];
        for (int i = 0; i < names.length; i++) {
            out[i] = new File(this, names[i]);
        }
        return out;
    }

    public boolean equals(Object obj) {
        return obj instanceof File && path.equals(((File) obj).path);
    }

    public int hashCode() {
        return path.hashCode() ^ 1234321;
    }

    public String toString() {
        return path;
    }
}
