import java.io.File;

/**
 * java.io.File's path behaviour against a real JVM (the oracle) and against our File. Path logic only:
 * nothing here touches a disk, because the real JVM would answer for its own disk and ours answers
 * for the sandbox. scripts/java-lib-test.sh runs the JVM side with -Duser.dir=/ (our working
 * directory) and only on a POSIX JVM: a Windows JVM would give Windows semantics, which is the wrong
 * answer to compare against.
 *
 * Left out on purpose, because the real JVM's answer is a quirk of its native canonicalizer and not
 * the POSIX rule (docs/DECISIONS.md entry 40): ".." that climbs above the root (the JVM keeps
 * "/../b" for "/a/../../b" but "/" for "/.."; ours is always POSIX realpath, which stays at the
 * root), and a path with a trailing separator that only File(parent, "/") can make (the JVM's
 * canonical form keeps the slash, ours drops it). Every path avoids names a real root has (etc, tmp, usr...), because a
 * real JVM resolves symbolic links in getCanonicalPath and ours has none to resolve.
 */
public class FileTest {
    static void show(String label, File f) throws Exception {
        System.out.println(label + " path=" + f.getPath() + " name=" + f.getName() + " parent=" + f.getParent()
                + " abs=" + f.isAbsolute() + " absPath=" + f.getAbsolutePath() + " canon=" + f.getCanonicalPath()
                + " hash=" + f.hashCode() + " str=" + f);
    }

    public static void main(String[] args) throws Exception {
        System.out.println("separator=" + File.separator);
        String[] paths = {
            "", "/", "//", "///", "a", "a/", "a//b", "/a/b/", "/a/./b", "/a/../b", "..", ".", "/..", "/../..",
            "a/../b", "///a///b///", "/zz-nx/a/b/../../../c", "x y/z", "/a/b.txt", ".hidden", "/a/b/..",
            "./a", "a/.", "/a/b/c/../../..", "..a", "a..", "/zz-nx/./."
        };
        for (int i = 0; i < paths.length; i++) {
            show("new[" + paths[i] + "]", new File(paths[i]));
        }
        String[] parents = {null, "", "/", "/a", "a", "/a/", "a/b", "//a", "/a/b/.."};
        String[] children = {"b", "/b", "", "b/", "//b", "../c", ".", "b/c"};
        for (int i = 0; i < parents.length; i++) {
            for (int j = 0; j < children.length; j++) {
                File parent = parents[i] == null ? null : new File(parents[i]);
                show("pc[" + parents[i] + "|" + children[j] + "]", new File(parent, children[j]));
            }
        }
        // getParentFile chains and canonical files
        String[] chains = {"/a/b/c", "a/b", "/a", "a", "/", "", "/a/../b/./c"};
        for (int i = 0; i < chains.length; i++) {
            StringBuilder sb = new StringBuilder();
            File f = new File(chains[i]);
            for (int k = 0; f != null && k < 8; k++) {
                sb.append('[').append(f.getPath()).append(']');
                f = f.getParentFile();
            }
            System.out.println("chain[" + chains[i] + "]=" + sb + " canonFile=" + new File(chains[i]).getCanonicalFile());
        }
        // equals and hashCode
        String[] eq = {"/a/b", "/a//b", "/a/b/", "a/b", "/a/./b", "/a/b/.."};
        for (int i = 0; i < eq.length; i++) {
            StringBuilder sb = new StringBuilder();
            for (int j = 0; j < eq.length; j++) {
                sb.append(new File(eq[i]).equals(new File(eq[j])) ? '1' : '0');
            }
            System.out.println("equals[" + eq[i] + "]=" + sb + " vsString=" + new File(eq[i]).equals("/a/b")
                    + " vsNull=" + new File(eq[i]).equals(null));
        }
        try {
            new File((String) null);
            System.out.println("null-path=no exception");
        } catch (NullPointerException e) {
            System.out.println("null-path=NullPointerException");
        }
        try {
            new File(new File("/a"), null);
            System.out.println("null-child=no exception");
        } catch (NullPointerException e) {
            System.out.println("null-child=NullPointerException");
        }
    }
}
