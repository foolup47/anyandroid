package android.net;

import java.io.File;
import java.util.ArrayList;
import java.util.List;

/**
 * android.net.Uri, written from the public API documentation (no AOSP source read, no oracle:
 * java.net.URI is a different class with different rules, so nothing here is checked against a
 * JVM; docs/DECISIONS.md entry 41).
 *
 * A Uri is a value over the string it was parsed from. parse accepts any string without
 * validating it, and getScheme, getAuthority, getPath, getEncodedPath, getLastPathSegment and
 * getPathSegments read what that string says. No authority registry, no content:// resolution.
 * Only the members the editor references are here, apart from Uri.Builder, which is a separate
 * class and not added yet.
 */
public abstract class Uri {
    private static final String UNRESERVED = "_-!.~'()*";
    private static final char[] HEX = "0123456789ABCDEF".toCharArray();

    Uri() {
    }

    public abstract String toString();

    public abstract String getScheme();

    public abstract String getAuthority();

    public abstract String getEncodedPath();

    public String getPath() {
        String p = getEncodedPath();
        return p == null ? null : decode(p);
    }

    public List<String> getPathSegments() {
        ArrayList<String> out = new ArrayList<String>();
        String p = getEncodedPath();
        if (p == null) {
            return out;
        }
        int start = 0;
        int n = p.length();
        while (start <= n) {
            int slash = start;
            while (slash < n && p.charAt(slash) != '/') {
                slash++;
            }
            if (slash >= n) {
                slash = -1;
            }
            int end = slash < 0 ? n : slash;
            if (end > start) {
                out.add(decode(p.substring(start, end)));
            }
            if (slash < 0) {
                break;
            }
            start = slash + 1;
        }
        return out;
    }

    public String getLastPathSegment() {
        List<String> segs = getPathSegments();
        return segs.isEmpty() ? null : segs.get(segs.size() - 1);
    }

    public boolean equals(Object o) {
        return o instanceof Uri && toString().equals(o.toString());
    }

    public int hashCode() {
        return toString().hashCode();
    }

    /** A value over the given string, not validated. A null string is a NullPointerException. */
    public static Uri parse(String uriString) {
        if (uriString == null) {
            throw new NullPointerException("uriString");
        }
        return new StringUri(uriString);
    }

    /** "file://" plus the File's Android absolute path, percent-encoded with "/" kept. */
    public static Uri fromFile(File file) {
        if (file == null) {
            throw new NullPointerException("file");
        }
        return new StringUri("file://" + encode(file.getAbsolutePath(), "/"));
    }

    public static String encode(String s) {
        return encode(s, null);
    }

    /** Percent-encodes UTF-8 bytes, upper-case hex. Letters, digits and _-!.~'()* stay, plus allow. */
    public static String encode(String s, String allow) {
        if (s == null) {
            return null;
        }
        StringBuilder sb = new StringBuilder();
        int n = s.length();
        int i = 0;
        while (i < n) {
            char c = s.charAt(i);
            if ((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9')
                    || UNRESERVED.indexOf(c) >= 0 || (allow != null && allow.indexOf(c) >= 0)) {
                sb.append(c);
                i++;
                continue;
            }
            int cp = c;
            int used = 1;
            if (c >= 0xD800 && c < 0xDC00 && i + 1 < n && s.charAt(i + 1) >= 0xDC00 && s.charAt(i + 1) < 0xE000) {
                cp = 0x10000 + ((c - 0xD800) << 10) + (s.charAt(i + 1) - 0xDC00);
                used = 2;
            } else if (c >= 0xD800 && c < 0xE000) {
                cp = '?';
            }
            if (cp < 0x80) {
                pct(sb, cp);
            } else if (cp < 0x800) {
                pct(sb, 0xC0 | (cp >> 6));
                pct(sb, 0x80 | (cp & 0x3F));
            } else if (cp < 0x10000) {
                pct(sb, 0xE0 | (cp >> 12));
                pct(sb, 0x80 | ((cp >> 6) & 0x3F));
                pct(sb, 0x80 | (cp & 0x3F));
            } else {
                pct(sb, 0xF0 | (cp >> 18));
                pct(sb, 0x80 | ((cp >> 12) & 0x3F));
                pct(sb, 0x80 | ((cp >> 6) & 0x3F));
                pct(sb, 0x80 | (cp & 0x3F));
            }
            i += used;
        }
        return sb.toString();
    }

    private static void pct(StringBuilder sb, int b) {
        sb.append('%').append(HEX[(b >> 4) & 15]).append(HEX[b & 15]);
    }

    /** Decodes %XX as UTF-8. A malformed escape is kept as written. */
    public static String decode(String s) {
        if (s == null) {
            return null;
        }
        if (s.indexOf('%') < 0) {
            return s;
        }
        StringBuilder sb = new StringBuilder();
        int n = s.length();
        int i = 0;
        while (i < n) {
            char c = s.charAt(i);
            if (c != '%' || hexAt(s, i + 1) < 0) {
                sb.append(c);
                i++;
                continue;
            }
            int b = hexAt(s, i + 1);
            int need = b < 0x80 ? 0 : b >= 0xF0 && b < 0xF8 ? 3 : b >= 0xE0 ? 2 : b >= 0xC0 && b < 0xE0 ? 1 : -1;
            int cp = need == 0 ? b : need == 1 ? b & 0x1F : need == 2 ? b & 0x0F : b & 0x07;
            int j = i + 3;
            boolean ok = need >= 0 && !(b >= 0xF8);
            for (int k = 0; ok && k < need; k++) {
                int nb = j < n && s.charAt(j) == '%' ? hexAt(s, j + 1) : -1;
                if (nb < 0 || (nb & 0xC0) != 0x80) {
                    ok = false;
                } else {
                    cp = (cp << 6) | (nb & 0x3F);
                    j += 3;
                }
            }
            if (ok) {
                if (cp >= 0x10000) {
                    int v = cp - 0x10000;
                    sb.append((char) (0xD800 + (v >> 10)));
                    sb.append((char) (0xDC00 + (v & 0x3FF)));
                } else {
                    sb.append((char) cp);
                }
                i = j;
            } else {
                sb.append('\uFFFD');
                i += 3;
            }
        }
        return sb.toString();
    }

    private static int hexAt(String s, int i) {
        if (i + 1 >= s.length()) {
            return -1;
        }
        int a = hexVal(s.charAt(i));
        int b = hexVal(s.charAt(i + 1));
        return a < 0 || b < 0 ? -1 : a * 16 + b;
    }

    private static int hexVal(char c) {
        if (c >= '0' && c <= '9') {
            return c - '0';
        }
        if (c >= 'a' && c <= 'f') {
            return c - 'a' + 10;
        }
        if (c >= 'A' && c <= 'F') {
            return c - 'A' + 10;
        }
        return -1;
    }

    private static final class StringUri extends Uri {
        private final String text;
        private final String scheme;
        private final String authority;
        private final String path;

        StringUri(String text) {
            this.text = text;
            int n = text.length();
            int stop = 0;
            while (stop < n && "/?#".indexOf(text.charAt(stop)) < 0) {
                stop++;
            }
            int colon = text.indexOf(':');
            int pos = 0;
            String sch = null;
            if (colon >= 0 && colon < stop) {
                sch = text.substring(0, colon);
                pos = colon + 1;
            }
            String auth = null;
            if ((pos + 2 <= n && text.charAt(pos) == '/' && text.charAt(pos + 1) == '/')) {
                int s = pos + 2;
                int e = s;
                while (e < n && "/?#".indexOf(text.charAt(e)) < 0) {
                    e++;
                }
                auth = decode(text.substring(s, e));
                pos = e;
            }
            int e = pos;
            while (e < n && "?#".indexOf(text.charAt(e)) < 0) {
                e++;
            }
            this.scheme = sch;
            this.authority = auth;
            this.path = e > pos ? text.substring(pos, e) : (auth != null || sch != null ? "" : "");
        }

        public String toString() {
            return text;
        }

        public String getScheme() {
            return scheme;
        }

        public String getAuthority() {
            return authority;
        }

        public String getEncodedPath() {
            return path;
        }
    }
}
