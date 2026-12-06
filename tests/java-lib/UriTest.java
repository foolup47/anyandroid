import android.content.Intent;
import android.net.Uri;
import java.io.File;
import java.util.List;

/**
 * android.net.Uri and Intent.getData/setData. WRITTEN FROM THE DOCS: there is no Android oracle and
 * java.net.URI is a different class, so the expected values below are hand-written assertions, not
 * a JVM's answers. Running on a JVM only checks that the interpreter agrees with the JVM on this
 * Java code. Every line prints ok or FAIL with the case name.
 */
public class UriTest {
    static int fails;

    static void eq(String name, Object want, Object got) {
        boolean same = want == null ? got == null : want.equals(got);
        System.out.println((same ? "ok   " : "FAIL ") + name + (same ? "" : ": want " + want + " got " + got));
        if (!same) {
            fails++;
        }
    }

    static void roundTrip(String name, String path) {
        Uri u = Uri.fromFile(new File(path));
        eq(name + " scheme", "file", u.getScheme());
        eq(name + " getPath round trip", new File(path).getAbsolutePath(), u.getPath());
        eq(name + " reparsed", new File(path).getAbsolutePath(), Uri.parse(u.toString()).getPath());
    }

    public static void main(String[] args) {
        Uri a = Uri.parse("content://com.android.providers.media.documents/document/image%3A42?x=1#frag");
        eq("scheme", "content", a.getScheme());
        eq("authority", "com.android.providers.media.documents", a.getAuthority());
        eq("encodedPath", "/document/image%3A42", a.getEncodedPath());
        eq("path decoded", "/document/image:42", a.getPath());
        eq("last segment decoded", "image:42", a.getLastPathSegment());
        List<String> segs = a.getPathSegments();
        eq("segments", "[document, image:42]", segs.toString());
        eq("toString is the input", "content://com.android.providers.media.documents/document/image%3A42?x=1#frag", a.toString());

        Uri f = Uri.parse("file:///storage/emulated/0/a%20b.txt");
        eq("file path", "/storage/emulated/0/a b.txt", f.getPath());
        eq("file authority empty", "", f.getAuthority());
        eq("file last", "a b.txt", f.getLastPathSegment());

        Uri bare = Uri.parse("not a uri at all");
        eq("unvalidated scheme", null, bare.getScheme());
        eq("unvalidated path", "not a uri at all", bare.getPath());
        Uri empty = Uri.parse("");
        eq("empty path", "", empty.getPath());
        eq("empty last segment", null, empty.getLastPathSegment());
        eq("empty segments", "[]", empty.getPathSegments().toString());
        eq("slash only last", null, Uri.parse("/").getLastPathSegment());
        eq("colon after slash is no scheme", null, Uri.parse("/a:b").getScheme());
        eq("equals by string", true, Uri.parse("x:y").equals(Uri.parse("x:y")));
        eq("hash by string", Uri.parse("x:y").hashCode(), "x:y".hashCode());
        eq("not equal", false, Uri.parse("x:y").equals(Uri.parse("x:z")));

        eq("encode space", "a%20b", Uri.encode("a b"));
        eq("encode keeps unreserved", "a-b_c.d~e!f'g(h)i*j", Uri.encode("a-b_c.d~e!f'g(h)i*j"));
        eq("encode slash", "a%2Fb", Uri.encode("a/b"));
        eq("encode allow", "a/b%20c", Uri.encode("a/b c", "/"));
        eq("encode utf8 2 byte", "%C3%A9", Uri.encode("\u00e9"));
        eq("encode utf8 3 byte", "%E2%82%AC", Uri.encode("\u20ac"));
        eq("encode utf8 4 byte", "%F0%9F%98%80", Uri.encode("\ud83d\ude00"));
        eq("encode percent", "100%25", Uri.encode("100%"));
        eq("decode 3 byte", "\u20ac", Uri.decode("%E2%82%AC"));
        eq("decode 4 byte", "\ud83d\ude00", Uri.decode("%F0%9F%98%80"));
        eq("decode lower hex", "/", Uri.decode("%2f"));
        eq("decode bad escape kept", "50%zz", Uri.decode("50%zz"));
        eq("decode null", null, Uri.decode(null));

        // What fromFile encodes, getPath must decode back to the same path.
        roundTrip("plain", "/storage/emulated/0/notes.txt");
        roundTrip("space", "/storage/emulated/0/my notes.txt");
        roundTrip("percent", "/storage/emulated/0/100%/a.txt");
        roundTrip("hash and question", "/storage/emulated/0/a#b?c.txt");
        roundTrip("plus and ampersand", "/storage/emulated/0/a+b&c=d.txt");
        roundTrip("colon", "/storage/emulated/0/a:b");
        roundTrip("accent", "/storage/emulated/0/caf\u00e9.txt");
        roundTrip("euro", "/storage/emulated/0/\u20ac.txt");
        roundTrip("emoji", "/storage/emulated/0/\ud83d\ude00.txt");
        roundTrip("arabic", "/storage/emulated/0/\u0645\u0644\u0641.txt");
        roundTrip("normalised", "/storage/emulated/0/a/../b//c");
        eq("fromFile text", "file:///storage/emulated/0/a%20b", Uri.fromFile(new File("/storage/emulated/0/a b")).toString());

        Intent none = new Intent();
        eq("no intent data is null", null, none.getData());
        Intent act = new Intent("android.intent.action.MAIN");
        eq("action intent data is null", null, act.getData());
        Intent set = new Intent("android.intent.action.VIEW");
        eq("setData returns this", true, set.setData(f) == set);
        eq("getData after setData", true, set.getData() == f);

        System.out.println(fails == 0 ? "all ok" : fails + " failed");
        if (fails != 0) {
            throw new RuntimeException("UriTest failed");
        }
    }
}
